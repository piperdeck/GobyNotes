//! Settings ▸ Sync (specs/features/sync.md): connecting to a server and signing in, the first sync, and the account.
use crate::draw::Gfx;
use crate::form::{Control, Row, Text, Value};
use crate::sync::{self, Account, Pending, State};
use crate::{links, stamps};
use goby_core::api::Device;
use goby_core::ffi::{FoundServer, SyncFailure, look_up};
use goby_core::session::SyncStatus;
use std::sync::{LazyLock, Mutex, MutexGuard};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

const COLORS: [(&str, u32); 8] = [("Red", 0xE5484D), ("Orange", 0xF76B15), ("Yellow", 0xD6A000), ("Green", 0x30A46C), ("Teal", 0x12A594), ("Blue", 0x0090FF), ("Purple", 0x6E56CF), ("Pink", 0xD6409F)];
const SHORTEST: usize = 10;

/// What's typed so far, and what's been found out. The server's asked on other threads, which put the answer here.
#[derive(Default)]
struct Draft {
    /// Counts what's been asked, so that an answer nobody's waiting for any more is dropped.
    turn: u64,
    busy: Option<&'static str>, problem: Option<String>, done: Option<String>,
    address: String, found: Option<FoundServer>,
    username: String, password: String, inviting: bool, code: String, name: String,
    /// The password was a temporary one: a new one's to be chosen.
    temporary: bool, new: String, again: String,
    pending: Option<Pending>,
    // Signed in:
    called: Option<String>, device: Option<String>, devices: Option<Vec<Device>>, changing: bool,
}
static DRAFT: LazyLock<Mutex<Draft>> = LazyLock::new(Mutex::default);
fn draft() -> MutexGuard<'static, Draft> { DRAFT.lock().unwrap_or_else(|e| e.into_inner()) }

/// Settings closed: nothing typed is kept, passwords least of all, and a sign-in that wasn't gone on with is undone.
pub fn closed() {
    let mut d = draft();
    if let Some(p) = d.pending.take() { sync::cancel(p); }
    *d = Draft { turn: d.turn + 1, ..Default::default() };
}

/// Asks the server something, and puts its answer in the draft (none: it's not waited for any more).
fn ask<T: 'static>(d: &mut Draft, busy: &'static str, work: impl FnOnce() -> T + Send + 'static, then: impl FnOnce(Option<&mut Draft>, T) + Send + 'static) {
    d.turn += 1;
    (d.busy, d.problem, d.done) = (Some(busy), None, None);
    let turn = d.turn;
    std::thread::spawn(move || {
        let answer = work();
        { let mut d = draft(); if d.turn == turn { d.busy = None; then(Some(&mut d), answer); } else { then(None, answer); } }
        sync::tell();
    });
}

fn sign_in(d: &mut Draft) {
    let Some(found) = d.found.clone() else { return };
    let (username, password, invite) = (d.username.trim().to_string(), d.password.clone(), d.inviting.then(|| (d.code.trim().to_string(), d.name.trim().to_string())));
    ask(d, "Signing in…", move || sync::sign_in(&found.address, &found.info, &username, &password, invite), |d, answer| match (d, answer) {
        (Some(d), Ok(p)) => if p.plan.server_is_empty || p.plan.upload == 0 && p.plan.download == 0 { begin(d, p, false) } else { d.pending = Some(p) },
        // (Settings closed meanwhile.)
        (None, Ok(p)) => sync::cancel(p),
        (Some(d), Err(SyncFailure::Server { code, .. })) if code == "password_change_required" => { d.temporary = true; d.inviting = false; }
        (Some(d), Err(e)) => d.problem = Some(e.to_string()),
        (None, Err(_)) => {}
    });
}
fn begin(d: &mut Draft, p: Pending, replace: bool) {
    ask(d, "Backing up your notes…", move || { let r = sync::begin(&p, replace); (p, r) }, |d, (p, r)| match (d, r) {
        (Some(d), Ok(_)) => *d = Draft { turn: d.turn, ..Default::default() },
        (Some(d), Err(e)) => { d.problem = Some(e); d.pending = Some(p); }
        (None, Err(_)) => sync::cancel(p),
        (None, Ok(_)) => {}
    });
}
/// Something done to the account, saying so.
fn change(d: &mut Draft, done: &'static str, work: impl FnOnce() -> std::result::Result<(), SyncFailure> + Send + 'static, then: impl FnOnce(&mut Draft) + Send + 'static) {
    ask(d, "Saving…", work, move |d, r| {
        let Some(d) = d else { return };
        match r { Ok(()) => { d.done = Some(done.into()); then(d); sync::refresh(); } Err(e) => d.problem = Some(e.to_string()) }
    });
}

// MARK: What's shown

fn secret(id: &str, name: &str, text: &str) -> Row { Row::new(name).with(id, "", Control::Text(Text { text: text.into(), width: 240.0, secret: true, ..Default::default() })) }
fn new_password(d: &Draft) -> [Row; 2] { [secret("new", "New password", &d.new), secret("again", "New password again", &d.again)] }
fn notes(n: u32) -> String { if n == 1 { "1 note".into() } else { format!("{n} notes") } }
fn size(bytes: u64) -> String { match bytes { 0..1_000_000 => format!("{} KB", bytes.div_ceil(1000)), 0..1_000_000_000 => format!("{:.1} MB", bytes as f64 / 1e6), _ => format!("{:.1} GB", bytes as f64 / 1e9) } }
fn when(seconds: i64) -> String {
    let ago = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64) - seconds;
    match ago { ..60 => "Just now".into(), 60..120 => "1 minute ago".into(), 120..3600 => format!("{} minutes ago", ago / 60), 3600..7200 => "1 hour ago".into(), 7200..86400 => format!("{} hours ago", ago / 3600), 86400..172800 => "Yesterday".into(), _ => format!("{} days ago", ago / 86400) }
}
fn status(s: &State) -> String { match &s.status { SyncStatus::Connected => "Connected".into(), SyncStatus::Connecting => "Connecting…".into(), SyncStatus::Offline => "Offline · changes saved here".into(), SyncStatus::Failed { message } => message.clone() } }

pub fn rows() -> Vec<Row> {
    let (d, s) = (draft(), sync::state());
    let mut out = match &s.account { Some(a) => account(&d, &s, a), None => connecting(&d) };
    let said = d.busy.map(String::from).or_else(|| d.problem.clone()).or_else(|| d.done.clone());
    out.extend(said.map(|w| Row::words(&w)));
    if s.account.is_some() || d.found.is_some() { out.push(Row::words("Beta: Your notes are encrypted on their way to the server. Whoever runs the server can read them, so don't store anything you wouldn't want them to see.")); }
    // (Settings' other sections have controls of their own by some of these names.)
    for p in out.iter_mut().flat_map(|r| &mut r.parts) { if !p.id.is_empty() { p.id.insert_str(0, "sync "); } }
    out
}

fn connecting(d: &Draft) -> Vec<Row> {
    let free = d.busy.is_none();
    let Some(found) = &d.found else {
        return vec![
            Row::words("Back up, sync, and share your notes with a Goby Server: your own, or one you've been invited to."),
            Row::new("Server").text("address", "", &d.address, "notes.example.com", 280.0).main_button("connect", "Connect").only_if(free && !d.address.trim().is_empty()),
        ];
    };
    let server = Row::new(&found.info.name).help(&found.address).button("elsewhere", "Change").only_if(free);
    if let Some(p) = &d.pending {
        return vec![server, Row::heading(&format!("Upload {} from this PC and download {} from the server?", notes(p.plan.upload), notes(p.plan.download))),
            Row::words("Your notes are copied to a backup folder first. Notes on both are merged, never duplicated."),
            Row::new("").button("cancel", "Cancel").only_if(free).button("replace", "Replace This PC's Notes with the Server's").only_if(free).main_button("sync", "Sync").only_if(free)];
    }
    if d.temporary {
        let mut out = vec![server, Row::words(&format!("Your password is a temporary one. Choose your own, at least {SHORTEST} characters, to keep using this account."))];
        out.extend(new_password(d));
        out.push(Row::new("").button("cancel", "Cancel").only_if(free).main_button("own", "Change Password and Sign In").only_if(free));
        return out;
    }
    let mut out = vec![server, Row::new("Have an invite code?").switch("inviting", d.inviting)];
    if d.inviting {
        out.push(Row::new("Invite code").inner().text("code", "", &d.code, "", 240.0));
        out.push(Row::new("Your name").inner().text("name", "", &d.name, "As others will see it", 240.0));
    }
    out.push(Row::new("Username").text("username", "", &d.username, "", 240.0));
    out.push(secret("password", "Password", &d.password));
    let ready = free && !d.username.trim().is_empty() && !d.password.is_empty() && (!d.inviting || !d.code.trim().is_empty() && !d.name.trim().is_empty());
    out.push(Row::new("").main_button("sign in", if d.inviting { "Join" } else { "Sign In" }).only_if(ready));
    out
}

fn account(d: &Draft, s: &State, a: &Account) -> Vec<Row> {
    let (free, here) = (d.busy.is_none(), sync::number() != 0);
    let mut out = vec![Row::new("Server").help(&a.server).said(&a.server_name), Row::new("Signed in as").said(&a.username)];
    out.push(Row::new("Status").help(&s.last_error.clone().unwrap_or_default()).said(&status(s)).button("now", "Sync Now").only_if(here));
    if let Some(t) = s.last_synced { out.push(Row::new("Last synced").said(&when(t))); }
    if let Some(me) = &s.me { out.push(Row::new("Storage").said(&match me.quota { Some(q) => format!("{} of {}", size(me.used), size(q)), None => size(me.used) })); }
    if let Some(p) = s.profile.as_ref().filter(|_| here) {
        let name = d.called.as_ref().unwrap_or(&p.display_name);
        let color = u32::from_str_radix(p.color.trim_start_matches('#'), 16).unwrap_or(0);
        let mut all: Vec<(String, Option<u32>)> = COLORS.iter().map(|c| (c.0.into(), Some(c.1))).collect();
        let at = COLORS.iter().position(|c| c.1 == color).unwrap_or_else(|| { all.push(("Its own".into(), Some(color))); COLORS.len() });
        out.push(Row::heading("You, as others see you"));
        out.push(Row::new("Name").text("called", "", name, "", 200.0).button("call", "Save").only_if(free && !name.trim().is_empty() && *name != p.display_name));
        out.push(Row::new("Color").help("Your cursor's, and your badge's.").with("color", "", Control::Choice { all, at }).only_if(free));
        let photo = Row::new("Photo").button("photo", "Choose…").only_if(free);
        out.push(if p.photo.is_some() { photo.button("no photo", "Remove").only_if(free) } else { photo });
    }
    out.push(Row::heading("This PC"));
    if here {
        let name = d.device.as_ref().unwrap_or(&a.device_name);
        out.push(Row::new("Name").text("device", "", name, "", 200.0).button("rename", "Save").only_if(free && !name.trim().is_empty() && *name != a.device_name));
        out.push(Row::new("Devices").help("Everything signed in to your account.").button("devices", if d.devices.is_some() { "Hide" } else { "Show" }).only_if(free));
        for v in d.devices.iter().flatten() {
            let mut about = vec![v.platform.clone()];
            about.extend(v.app_version.clone());
            if v.current == Some(true) { about.push("This PC".into()); } else if let Some(t) = v.last_seen.as_deref().and_then(|t| stamps::stamp(t, false)) { about.push(format!("Last seen {t}")); }
            let row = Row::new(&v.name).inner().help(&about.join(" · "));
            out.push(if v.current == Some(true) { row } else { row.button(&format!("out {}", v.id), "Sign Out").only_if(free) });
        }
        out.push(Row::new("Password").button("changing", if d.changing { "Cancel" } else { "Change…" }).only_if(free));
        if d.changing {
            out.push(secret("password", "Current password", &d.password).inner());
            out.extend(new_password(d).map(Row::inner));
            out.push(Row::new("").inner().main_button("change", "Change Password").only_if(free));
        }
    }
    out.push(Row::new("Sign out").help("Your notes stay on this PC.").button("sign out", "Sign Out…"));
    out
}

// MARK: What's done

/// Whether a new password can be, both times.
fn is_new(d: &mut Draft) -> bool {
    d.problem = if d.new.chars().count() < SHORTEST { Some(format!("Choose a password of at least {SHORTEST} characters.")) } else if d.new != d.again { Some("The new passwords aren't the same.".into()) } else { None };
    d.problem.is_none()
}
fn sure(window: HWND, text: &str) -> bool { unsafe { MessageBoxW(Some(window), &HSTRING::from(text), w!("Goby"), MB_OKCANCEL | MB_ICONWARNING | MB_DEFBUTTON2) == IDOK } }

/// Nothing here may hold the draft while a box or a dialog's open: the form's drawn from it meanwhile.
pub fn act(id: &str, value: Value, window: HWND, gfx: &Gfx) {
    if let Value::Text(t) = value {
        let mut d = draft();
        match id {
            "address" => d.address = t, "username" => d.username = t, "password" => d.password = t, "code" => d.code = t, "name" => d.name = t, "new" => d.new = t, "again" => d.again = t,
            "called" => d.called = Some(t), "device" => d.device = Some(t), _ => {}
        }
        return;
    }
    if draft().busy.is_some() { return; }
    match (id, value) {
        ("connect", _) => {
            let mut d = draft();
            let typed = d.address.trim().to_string();
            if !typed.is_empty() { ask(&mut d, "Looking for server…", move || sync::wait(look_up(typed)), |d, r| if let Some(d) = d { match r { Ok(f) => { d.found = Some(f); if d.username.is_empty() { d.username = sync::last_username(); } } Err(e) => d.problem = Some(e.to_string()) } }); }
        }
        ("elsewhere", _) => { let address = draft().address.clone(); closed(); draft().address = address; }
        ("cancel", _) => {
            let mut d = draft();
            if let Some(p) = d.pending.take() { sync::cancel(p); }
            *d = Draft { turn: d.turn + 1, address: std::mem::take(&mut d.address), found: d.found.take(), username: std::mem::take(&mut d.username), ..Default::default() };
        }
        ("inviting", Value::On(on)) => draft().inviting = on,
        ("sign in", _) => {
            let open = draft().found.as_ref().is_some_and(|f| f.address.starts_with("http://"));
            if open && !sure(window, "This connection isn't encrypted.\n\nYour password and notes will travel over your network without encryption. Only connect if you trust this network.\n\nConnect anyway?") { return; }
            let mut d = draft();
            if d.inviting && d.password.chars().count() < SHORTEST { d.problem = Some(format!("Choose a password of at least {SHORTEST} characters.")); return; }
            sign_in(&mut d);
        }
        ("own", _) => {
            let mut d = draft();
            if !is_new(&mut d) { return; }
            let Some(found) = d.found.clone() else { return };
            let (username, now, new) = (d.username.trim().to_string(), d.password.clone(), d.new.clone());
            ask(&mut d, "Changing your password…", move || sync::replace_password(&found.address, &username, &now, &new).map(|_| new), |d, r| if let Some(d) = d {
                match r { Ok(new) => { d.password = new; d.temporary = false; (d.new, d.again) = Default::default(); sign_in(d); } Err(e) => d.problem = Some(e.to_string()) }
            });
        }
        ("sync", _) => { let mut d = draft(); if let Some(p) = d.pending.take() { begin(&mut d, p, false); } }
        ("replace", _) => {
            if !sure(window, "Replace this PC's notes with the server's?\n\nThe notes on this PC go, and the server's take their place. A copy of this PC's is kept in a backup folder.") { return; }
            let mut d = draft();
            if let Some(p) = d.pending.take() { begin(&mut d, p, true); }
        }
        ("now", _) => sync::sync_now(),
        ("sign out", _) => {
            let s = sync::state();
            let Some(a) = &s.account else { return };
            let shared = s.notes.values().filter(|n| n.role != "owner").count();
            let mut text = format!("Sign out of {}?\n\nYour notes stay on this PC.", a.server_name);
            if shared > 0 { text += &format!(" Notes shared with you ({shared}) will be removed from this PC."); }
            if sure(window, &text) { closed(); sync::sign_out(); }
        }
        ("changing", _) => { let mut d = draft(); d.changing = !d.changing; d.problem = None; (d.password, d.new, d.again) = Default::default(); }
        (id, value) => if let Some(server) = sync::server() {
            // The photo's picked before the draft's held.
            let photo = if id == "photo" { match links::pick(window, w!("Choose your photo")).and_then(|b| b.map(|b| links::square(&gfx.wic, &b, 256, true)).transpose()) { Ok(Some(p)) => Some(p), Ok(None) => return, Err(_) => { draft().problem = Some("Windows can't read that picture.".into()); return; } } } else { None };
            let mut d = draft();
            match (id, value) {
                ("photo", _) => change(&mut d, "Photo saved.", move || sync::wait(server.update_profile(None, None, photo, false)), |_| {}),
                ("no photo", _) => change(&mut d, "Photo removed.", move || sync::wait(server.update_profile(None, None, None, true)), |_| {}),
                ("color", Value::At(n)) => if let Some(c) = COLORS.get(n) { let c = format!("#{:06X}", c.1); change(&mut d, "Color saved.", move || sync::wait(server.update_profile(None, Some(c), None, false)), |_| {}) },
                ("call", _) => if let Some(name) = d.called.clone() { change(&mut d, "Name saved.", move || sync::wait(server.update_profile(Some(name.trim().into()), None, None, false)), |_| {}) },
                ("rename", _) => if let Some(name) = d.device.clone() { change(&mut d, "Name saved.", move || sync::rename_device(name.trim()), |d| d.device = None) },
                ("devices", _) => if d.devices.take().is_none() { ask(&mut d, "Looking…", move || sync::wait(server.devices()), |d, r| if let Some(d) = d { match r { Ok(all) => d.devices = Some(all), Err(e) => d.problem = Some(e.to_string()) } }) },
                ("change", _) => if is_new(&mut d) {
                    let (now, new) = (d.password.clone(), d.new.clone());
                    change(&mut d, "Password changed.", move || sync::wait(server.change_password(now, new)), |d| { d.changing = false; (d.password, d.new, d.again) = Default::default(); });
                },
                (out, _) => if let Some(device) = out.strip_prefix("out ").map(String::from) {
                    let gone = device.clone();
                    change(&mut d, "Signed out.", move || sync::wait(server.sign_out(device)), move |d| if let Some(all) = &mut d.devices { all.retain(|v| v.id != gone); });
                },
            }
        },
    }
}
