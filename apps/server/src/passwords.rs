//! Passwords, tokens, and how often someone may get them wrong.

use argon2::{Algorithm, Argon2, Params, Version};
use base64::prelude::*;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::time::{Duration, Instant};
use subtle::ConstantTimeEq;
use tokio::sync::Semaphore;

// OWASP's suggested Argon2id settings: 19 MiB, 2 passes; fine on a Raspberry Pi 4.
const MEMORY: u32 = 19456;
const PASSES: u32 = 2;
const LANES: u32 = 1;

/// A hash no password has, checked for a username that isn't there, so a wrong one takes as long as a wrong password.
const NOBODYS: &str = "$argon2id$v=19$m=19456,t=2,p=1$c3RpY2tsZXJzdGlja2xlcg$Qw3m0lJ8GzqT1Xh2C1jRUhJ3gHqvPq1L5n9Cz7cJm1A";

/// How many are worked out at once: each takes 19 MiB and a core.
static HASHING: Semaphore = Semaphore::const_new(4);

/// An Argon2id hash, as `$argon2id$v=19$m=…,t=…,p=…$<nonce>$<hash>` in base64url without padding.
pub async fn hash(password: &str) -> String {
    let (password, nonce) = (password.to_string(), random::<16>());
    let hash = off_the_side(move || argon2id(&password, &nonce, (MEMORY, PASSES, LANES), 32)).await.expect("the settings are valid");
    format!("$argon2id$v=19$m={MEMORY},t={PASSES},p={LANES}${}${}", BASE64_URL_SAFE_NO_PAD.encode(nonce), BASE64_URL_SAFE_NO_PAD.encode(hash))
}

/// Whether a password is the one `stored` was made from; for nobody's (none), it takes as long to say no.
pub async fn verify(password: &str, stored: Option<&str>) -> bool {
    let Some((settings, nonce, want)) = parse(stored.unwrap_or(NOBODYS)) else { return false };
    let password = password.to_string();
    let same = off_the_side(move || argon2id(&password, &nonce, settings, want.len()).is_some_and(|got| got.ct_eq(&want).into())).await;
    same && stored.is_some()
}

type Settings = (u32, u32, u32);

fn parse(stored: &str) -> Option<(Settings, Vec<u8>, Vec<u8>)> {
    let mut parts = stored.strip_prefix("$argon2id$v=19$")?.split('$');
    let (settings, nonce, hash) = (parts.next()?, parts.next()?, parts.next()?);
    let mut numbers = settings.split(',').zip(["m=", "t=", "p="]).map(|(s, name)| s.strip_prefix(name)?.parse().ok());
    Some(((numbers.next()??, numbers.next()??, numbers.next()??), BASE64_URL_SAFE_NO_PAD.decode(nonce).ok()?, BASE64_URL_SAFE_NO_PAD.decode(hash).ok()?))
}

fn argon2id(password: &str, nonce: &[u8], (memory, passes, lanes): Settings, length: usize) -> Option<Vec<u8>> {
    let mut out = vec![0; length];
    let settings = Params::new(memory, passes, lanes, Some(length)).ok()?;
    Argon2::new(Algorithm::Argon2id, Version::V0x13, settings).hash_password_into(password.as_bytes(), nonce, &mut out).ok()?;
    Some(out)
}

/// Runs slow work where it holds nothing else up.
async fn off_the_side<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    let _turn = HASHING.acquire().await.expect("never closed");
    tokio::task::spawn_blocking(work).await.expect("hashing doesn't panic")
}

fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).expect("the system has randomness");
    bytes
}

/// 256 random bits, as a device's token, an admin's session or the setup link has them.
pub fn new_token() -> String { BASE64_URL_SAFE_NO_PAD.encode(random::<32>()) }

/// What's stored of a token, so the database doesn't hold any that work.
pub fn token_hash(token: &str) -> String { hex(&Sha256::digest(token)) }

/// A device's ID.
pub fn new_device_id() -> String { hex(&random::<8>()) }

/// A new document's 16 bytes (`docid`).
pub fn new_document_bytes() -> [u8; 16] { random() }

/// An invite: five groups of four from an unambiguous alphabet, easy to read out, 100 bits.
pub fn new_invite_code() -> String {
    const ALPHABET: &[u8; 32] = b"23456789ABCDEFGHJKLMNPQRSTUVWXYZ";
    let letters = random::<20>().map(|b| ALPHABET[usize::from(b % 32)] as char);
    letters.chunks(4).map(|group| group.iter().collect::<String>()).collect::<Vec<_>>().join("-")
}

pub fn hex(bytes: &[u8]) -> String { bytes.iter().map(|b| format!("{b:02x}")).collect() }

/// Whether two secrets are the same, taking as long whatever they share.
pub fn same(a: &str, b: &str) -> bool { a.as_bytes().ct_eq(b.as_bytes()).into() }

/// What's wrong with a new account's names and password, if anything.
pub fn problem(username: &str, password: &str) -> Option<&'static str> { username_problem(username).or_else(|| password_problem(password)) }

pub fn password_problem(password: &str) -> Option<&'static str> {
    (password.chars().count() < 10).then_some("The password needs at least 10 characters.")
}

fn username_problem(username: &str) -> Option<&'static str> {
    let fine = (1..=40).contains(&username.len()) && username.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b));
    (!fine).then_some("A username is letters, digits, “.”, “_” and “-”.")
}

/// Failed sign-ins, per username or per address. In memory: a restart forgets them, which only gives an attacker a
/// fresh window after something they can't cause.
pub struct RateLimit {
    failures: HashMap<String, Vec<Instant>>,
    limit: usize,
}

const WINDOW: Duration = Duration::from_secs(15 * 60);

impl RateLimit {
    /// `limit` failures in 15 minutes.
    pub fn new(limit: usize) -> RateLimit { RateLimit { failures: HashMap::new(), limit } }

    /// Seconds to wait before trying again, or 0.
    pub fn wait(&mut self, key: &str) -> u64 { self.wait_at(key, Instant::now()) }

    fn wait_at(&mut self, key: &str, now: Instant) -> u64 {
        let Some(times) = self.failures.get_mut(key) else { return 0 };
        times.retain(|t| now.duration_since(*t) < WINDOW);
        match times.first() {
            None => { self.failures.remove(key); 0 }
            Some(first) if times.len() >= self.limit => (WINDOW - now.duration_since(*first)).as_secs_f64().ceil() as u64,
            Some(_) => 0,
        }
    }

    pub fn fail(&mut self, key: &str) {
        let now = Instant::now();
        // Names tried once and never again don't pile up.
        self.failures.retain(|_, times| times.last().is_some_and(|t| now.duration_since(*t) < WINDOW));
        self.failures.entry(key.to_string()).or_default().push(now);
    }

    pub fn clear(&mut self, key: &str) { self.failures.remove(key); }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn passwords_from_the_node_server_still_work() {
        let stored = "$argon2id$v=19$m=19456,t=2,p=1$Bdu20WOsUxTcPl8aFUiLXg$AFm8zHSG0VKnXQ_Kj9bQnReTxS8DGsedaTe9kl883Wc";
        assert!(verify("correct horse battery", Some(stored)).await);
        assert!(!verify("correct horse batteries", Some(stored)).await);
    }

    #[tokio::test]
    async fn a_password_verifies_against_its_own_hash_only() {
        let stored = hash("pässword 🐟").await;
        assert!(verify("pässword 🐟", Some(&stored)).await);
        assert!(!verify("password", Some(&stored)).await);
        for broken in ["", "$argon2id$v=19$m=1$x$y", "$argon2id$v=19$m=19456,t=2,p=1$$"] { assert!(!verify("", Some(broken)).await, "{broken}"); }
        assert!(!verify("anything", None).await);
        assert!(parse(NOBODYS).is_some(), "nobody's takes as long as somebody's");
    }

    #[test]
    fn a_limit_lifts_as_failures_get_old() {
        let mut limit = RateLimit::new(2);
        let start = Instant::now();
        limit.fail("ann");
        assert_eq!(limit.wait("ann"), 0);
        limit.fail("ann");
        assert!((890..=900).contains(&limit.wait("ann")));
        assert_eq!(limit.wait("bea"), 0);
        assert_eq!(limit.wait_at("ann", start + WINDOW + Duration::from_secs(5)), 0);
        assert!(limit.failures.is_empty());
    }

    #[test]
    fn invite_codes_are_five_groups_of_four() {
        let code = new_invite_code();
        assert_eq!(code.split('-').map(str::len).collect::<Vec<_>>(), [4; 5], "{code}");
        assert_ne!(code, new_invite_code());
    }
}
