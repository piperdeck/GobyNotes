//! This device's account on a Goby Server (specs/features/sync.md): signing in and out, the core's sync, and what the
//! windows show of it. The core does the syncing, on threads of its own; what it says is put in `STATE`, or left for the
//! windows' thread to take in (`waiting`), which is told with a message.
use crate::files::Files;
use crate::{places, prefs};
use goby_core::api::{Info, Me, NoteEntry, Profile};
use goby_core::engine::{Stored, SyncHost};
use goby_core::ffi::{Server, SyncClient, SyncFailure, start_sync};
use goby_core::library::NoteLibrary;
use goby_core::session::{Peer, Plan, SyncEvent, SyncStatus, TextRange};
use serde_json::{Map, Value as Json, json};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, mpsc};
use windows::Win32::Foundation::*;
use windows::Win32::Security::Credentials::*;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

/// Sent to Goby's windows when what they show of the account, the connection or who's in a note changed.
pub const CHANGED: u32 = WM_APP + 11;
/// Sent to the app's own window when something's `waiting`.
pub const ARRIVED: u32 = WM_APP + 12;

#[derive(Clone, PartialEq, Debug)]
pub struct Account { pub server: String, pub server_name: String, pub username: String, pub device: String, pub device_name: String }
impl Account {
    fn json(&self) -> Json { json!({ "server": self.server, "serverName": self.server_name, "username": self.username, "device": self.device, "deviceName": self.device_name }) }
    fn from(v: &Json) -> Option<Account> {
        let get = |k: &str| v[k].as_str().map(String::from);
        Some(Account { server: get("server")?, server_name: get("serverName")?, username: get("username")?, device: get("device")?, device_name: get("deviceName")? })
    }
}

/// What's shown. `status` is only looked at with an account.
#[derive(Clone)]
pub struct State {
    pub account: Option<Account>, pub status: SyncStatus, pub last_synced: Option<i64>, pub last_error: Option<String>,
    pub profile: Option<Profile>, pub me: Option<Me>,
    /// By note ID: the server's entry for each, who else is in each, and the ones paused here.
    pub notes: HashMap<String, NoteEntry>, pub peers: HashMap<String, Vec<Peer>>, pub paused: HashSet<String>,
}
impl Default for State {
    fn default() -> State { State { account: None, status: SyncStatus::Offline, last_synced: None, last_error: None, profile: None, me: None, notes: HashMap::new(), peers: HashMap::new(), paused: HashSet::new() } }
}
impl State {
    pub fn role(&self, id: &str) -> Option<&str> { self.notes.get(id).map(|n| n.role.as_str()) }
    /// Who shared a note with this person, if it isn't theirs.
    pub fn shared_by(&self, id: &str) -> Option<String> { self.notes.get(id).filter(|n| n.role != "owner").map(|n| n.owner.as_ref().map_or("someone who's gone".into(), |o| o.display_name.clone())) }
}

/// What the core's asked to do, in order, once it's started (straight away, usually).
enum Job { Do(Box<dyn FnOnce(&SyncClient) + Send>), SignOut }
struct Session { number: u64, server: Arc<Server>, jobs: mpsc::Sender<Job> }

#[derive(Default)]
struct Shared {
    state: State,
    session: Option<Session>,
    /// The last one's thread: the next waits for it, since signing out clears what it kept.
    last: Option<std::thread::JoinHandle<()>>,
    /// How many sessions there have been: what an older one says is ignored.
    number: u64,
    /// The windows' thread, and the app's own window.
    thread: u32, window: isize,
    files: Option<(Arc<Files>, Arc<NoteLibrary>)>,
    /// For the windows' thread: notes that changed or went, and the account's settings.
    arrived: BTreeSet<String>, settings: Option<String>,
    /// People's pictures, by their paths on the server; none while it's being fetched, or couldn't be.
    photos: HashMap<String, Option<Arc<Vec<u8>>>>,
}
static SHARED: LazyLock<Mutex<Shared>> = LazyLock::new(Mutex::default);
fn shared() -> MutexGuard<'static, Shared> { SHARED.lock().unwrap_or_else(|e| e.into_inner()) }

pub fn state() -> State { shared().state.clone() }
/// Looks at the state without copying it. Nothing in `f` may call this module.
pub fn with<T>(f: impl FnOnce(&State) -> T) -> T { f(&shared().state) }
/// Which session this is: 0, none.
pub fn number() -> u64 { let s = shared(); if s.session.is_some() { s.number } else { 0 } }
/// The server's API, signed in as this device.
pub fn server() -> Option<Arc<Server>> { shared().session.as_ref().map(|s| s.server.clone()) }

/// Waits for something of the core's, which does it on threads of its own.
pub fn wait<T>(f: impl Future<Output = T>) -> T {
    struct Wakes(std::thread::Thread);
    impl std::task::Wake for Wakes { fn wake(self: Arc<Self>) { self.0.unpark(); } }
    let waker = Arc::new(Wakes(std::thread::current())).into();
    let (mut f, mut cx) = (std::pin::pin!(f), std::task::Context::from_waker(&waker));
    loop { match f.as_mut().poll(&mut cx) { std::task::Poll::Ready(v) => return v, std::task::Poll::Pending => std::thread::park() } }
}

/// Tells the windows that something they show changed.
pub fn tell() { let to = shared().thread; if to != 0 { prefs::tell_windows(to, CHANGED); } }
fn poke() { let w = shared().window; if w != 0 { unsafe { let _ = PostMessageW(Some(HWND(w as *mut _)), ARRIVED, WPARAM(0), LPARAM(0)); } } }

/// A note changed or went (`Files::changed`). What the windows' own thread did it shows by itself.
pub fn arrived(id: String) {
    { let mut s = shared(); if s.thread == unsafe { GetCurrentThreadId() } { return; } s.arrived.insert(id); }
    poke();
}
/// Takes what's waiting for the windows' thread. A note that can't be shown just now is put back with `later`.
pub fn waiting() -> (Vec<String>, Option<Map<String, Json>>) {
    let mut s = shared();
    (std::mem::take(&mut s.arrived).into_iter().collect(), s.settings.take().and_then(|t| serde_json::from_str(&t).ok()))
}
pub fn later(id: String) { shared().arrived.insert(id); }

// MARK: Starting

/// On the windows' thread, once: where the notes are, and the app's window (none: the checks').
pub fn know(files: Arc<Files>, library: Arc<NoteLibrary>, window: HWND) {
    let mut s = shared();
    (s.thread, s.window, s.files) = (unsafe { GetCurrentThreadId() }, window.0 as isize, Some((files, library)));
}

const ACCOUNT: &str = "Account";
/// Goes on where the last run left off, if this device is signed in. A folder of notes of its own (`GOBY_NOTES_DIR`)
/// never syncs as the account the real one does.
pub fn resume() {
    if places::KEY.get().is_none() { return; }
    let Some(account) = places::text(ACCOUNT).and_then(|t| Account::from(&serde_json::from_str(&t).ok()?)) else { return };
    match token(&account.server) {
        Some(t) => start(account, t),
        None => { let mut s = shared(); s.state.status = SyncStatus::Failed { message: "Signed out. Sign in again to keep syncing.".into() }; s.state.account = Some(account); }
    }
}
/// Who was signed in last, for the sign-in form.
const LAST: &str = "LastUsername";
pub fn last_username() -> String { places::text(LAST).unwrap_or_default() }
fn keep(account: Option<&Account>) { if places::KEY.get().is_some() { places::keep_text(ACCOUNT, &account.map_or(String::new(), |a| a.json().to_string())); } }

fn start(account: Account, token: String) {
    let server = Server::new(account.server.clone(), Some(token));
    let (jobs, inbox) = mpsc::channel();
    let (number, files, library) = {
        let mut s = shared();
        let Some((files, library)) = s.files.clone() else { return };
        s.number += 1;
        s.session = Some(Session { number: s.number, server: server.clone(), jobs });
        s.state = State { account: Some(account.clone()), status: SyncStatus::Connecting, ..Default::default() };
        (s.number, files, library)
    };
    tell();
    let host = Arc::new(Host { number, files, library: library.clone() });
    let before = shared().last.take();
    let thread = std::thread::spawn(move || {
        if let Some(b) = before { let _ = b.join(); }
        let client = wait(start_sync(host, library, server.clone(), account.username, account.device));
        let client = match client {
            Ok(c) => c,
            Err(e) => {
                update(number, |s| s.status = SyncStatus::Failed { message: e.to_string() });
                // (Still signed out of the server, once that's asked for.)
                if inbox.into_iter().any(|j| matches!(j, Job::SignOut)) { let _ = wait(server.sign_out("current".into())); }
                return;
            }
        };
        let (paused, notes) = (wait(client.paused()), wait(client.notes()));
        update(number, |s| {
            s.paused = paused.into_iter().collect();
            if s.notes.is_empty() { s.notes = by_id(notes); }
        });
        refresh();
        for job in inbox { match job { Job::Do(f) => f(&client), Job::SignOut => { wait(client.sign_out()); return; } } }
    });
    shared().last = Some(thread);
}
fn by_id(notes: Vec<NoteEntry>) -> HashMap<String, NoteEntry> { notes.into_iter().map(|n| (n.id.to_uppercase(), n)).collect() }

/// Changes what's shown, unless it's from a session that's over.
fn update(number: u64, f: impl FnOnce(&mut State)) {
    { let mut s = shared(); if s.session.as_ref().is_none_or(|x| x.number != number) { return; } f(&mut s.state); }
    tell();
}
fn ask(f: impl FnOnce(&SyncClient) + Send + 'static) { if let Some(s) = &shared().session { let _ = s.jobs.send(Job::Do(Box::new(f))); } }

// MARK: Signing in

/// Signed in, but nothing's changed here until the person says so (`begin`).
pub struct Pending { pub account: Account, token: String, pub plan: Plan }

pub fn device_name() -> String { std::env::var("COMPUTERNAME").unwrap_or_else(|_| "PC".into()) }
fn sign_into(server: &Server, username: &str, password: &str) -> std::result::Result<goby_core::api::SignedIn, SyncFailure> {
    wait(server.sign_in(username.into(), password.into(), device_name(), "Windows".into(), env!("CARGO_PKG_VERSION").into()))
}
/// Signs in, or joins with an invite (its code, and what the person's called), and works out what the first sync does.
pub fn sign_in(address: &str, info: &Info, username: &str, password: &str, invite: Option<(String, String)>) -> std::result::Result<Pending, SyncFailure> {
    let server = Server::new(address.into(), None);
    let signed = match invite {
        Some((code, name)) => wait(server.accept_invite(code, username.into(), name, password.into(), device_name(), "Windows".into(), env!("CARGO_PKG_VERSION").into()))?,
        None => sign_into(&server, username, password)?,
    };
    let here = shared().files.as_ref().map_or(vec![], |f| f.1.ids());
    match wait(server.plan(here)) {
        Ok(plan) => Ok(Pending { account: Account { server: address.into(), server_name: info.name.clone(), username: signed.user.profile.username, device: signed.device.id, device_name: signed.device.name }, token: signed.token, plan }),
        // Not signed in after all (a temporary password, say): the device it made goes.
        Err(e) => { let _ = wait(server.sign_out("current".into())); Err(e) }
    }
}
/// Puts the person's own password in place of a temporary one, as a device that's signed out again.
pub fn replace_password(address: &str, username: &str, now: &str, new: &str) -> std::result::Result<(), SyncFailure> {
    let server = Server::new(address.into(), None);
    sign_into(&server, username, now)?;
    let done = wait(server.change_password(now.into(), new.into()));
    let _ = wait(server.sign_out("current".into()));
    done
}
/// The person said no to the first sync.
pub fn cancel(p: Pending) { std::thread::spawn(move || wait(Server::new(p.account.server, Some(p.token)).sign_out("current".into()))); }

/// The first sync: the notes are backed up, then go up and come down. `replace`: this device's go first. An error: the
/// backup or the token couldn't be kept, and nothing's changed.
pub fn begin(p: &Pending, replace: bool) -> std::result::Result<PathBuf, String> {
    let (files, library) = shared().files.clone().ok_or("There are no notes.")?;
    let ids = library.ids();
    let backup = files.back_up().map_err(|e| format!("Couldn't back up your notes first, so nothing was synced: {e}"))?;
    if places::KEY.get().is_some() { keep_token(&p.account.server, Some(&p.token)).map_err(|e| format!("Windows couldn't keep the sign-in, so nothing was synced: {e}"))?; }
    if replace {
        for id in &ids { library.delete(id.clone()); places::forget(id); }
        shared().arrived.extend(ids);
        poke();
    }
    keep(Some(&p.account));
    start(p.account.clone(), p.token.clone());
    Ok(backup)
}

/// Keeps the notes this person owns, removes the ones shared with them, and gives up the token.
pub fn sign_out() {
    let (account, session) = { let mut s = shared(); let account = s.state.account.take(); s.state = State::default(); s.photos.clear(); (account, s.session.take()) };
    let Some(account) = account else { return };
    // (None: signed out elsewhere already, or its token was lost.)
    if let Some(s) = session { let _ = s.jobs.send(Job::SignOut); }
    let _ = keep_token(&account.server, None);
    keep(None);
    if places::KEY.get().is_some() { places::keep_text(LAST, &account.username); }
    tell();
}

// MARK: While signed in

/// A note was saved or deleted here. (What's typed goes up by itself.)
pub fn saved(id: &str) { let id = id.to_string(); ask(move |c| if let Err(e) = wait(c.note_changed(id)) { eprintln!("Goby: a note not synced yet: {e}"); }); }
pub fn sync_now() { ask(|c| wait(c.sync_now())); }
/// A synced setting changed here (`null`: back to its default).
pub fn setting(key: &str, value: &Json) {
    let changes = json!({ key: value }).to_string();
    ask(move |c| if let Err(e) = wait(c.settings_changed(changes)) { eprintln!("Goby: a setting not synced yet: {e}"); });
}
/// This device is in a note, with its cursors there; or has left it.
pub fn present(id: &str, ranges: Vec<TextRange>) { let id = id.to_string(); ask(move |c| c.present(id, ranges)); }
pub fn leave(id: &str) {
    shared().state.peers.remove(id);
    let id = id.to_string();
    ask(move |c| wait(c.leave(id)));
}
pub fn pause(id: &str, on: bool) {
    {
        let mut s = shared();
        if s.session.is_none() || !(if on { s.state.paused.insert(id.into()) } else { s.state.paused.remove(id) }) { return; }
        if on { s.state.peers.remove(id); }
    }
    tell();
    let id = id.to_string();
    ask(move |c| if let Err(e) = wait(c.set_paused(id.clone(), on)) { eprintln!("Goby: {id} not paused or resumed: {e}"); });
}
/// Asks for the account again: its profile, and what it's using.
pub fn refresh() {
    let Some((number, server)) = shared().session.as_ref().map(|s| (s.number, s.server.clone())) else { return };
    std::thread::spawn(move || if let Ok(me) = wait(server.me()) { update(number, |s| { s.profile = Some(me.profile.clone()); s.me = Some(me); }) });
}
pub fn rename_device(name: &str) -> std::result::Result<(), SyncFailure> {
    let Some(server) = server() else { return Ok(()) };
    wait(server.rename_device(name.into()))?;
    let account = { let mut s = shared(); if let Some(a) = &mut s.state.account { a.device_name = name.into(); } s.state.account.clone() };
    if account.is_some() { keep(account.as_ref()); }
    Ok(())
}
/// Someone's picture, once it's here: it's asked for the first time.
pub fn photo(of: &Profile) -> Option<Arc<Vec<u8>>> {
    let path = of.photo.clone()?;
    let server = {
        let mut s = shared();
        if let Some(p) = s.photos.get(&path) { return p.clone(); }
        let server = s.session.as_ref()?.server.clone();
        s.photos.insert(path.clone(), None);
        server
    };
    std::thread::spawn(move || match wait(server.data(path.clone())) {
        Ok(data) => { shared().photos.insert(path, Some(Arc::new(data))); tell(); }
        // Asked for again a minute on, if it's still wanted.
        Err(_) => { std::thread::sleep(std::time::Duration::from_secs(60)); shared().photos.remove(&path); }
    });
    None
}

// MARK: The core's side

struct Host { number: u64, files: Arc<Files>, library: Arc<NoteLibrary> }

/// An image's name as Goby makes them, so none that came in someone's note reaches outside the folder (or names a device).
fn is_image(name: &str) -> bool {
    name.split_once('.').is_some_and(|(stem, kind)| !stem.is_empty() && !kind.is_empty() && stem.len() + kind.len() < 100 && (stem.chars().all(|c| c.is_ascii_hexdigit()) || stem.len() > 8 && stem.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')) && kind.chars().all(|c| c.is_ascii_alphanumeric()))
}
/// The images in a note, wherever they are in it: its own, its tables' and its checklists'.
fn images(v: &Json, out: &mut BTreeSet<String>) {
    match v {
        Json::Object(o) => for (k, v) in o { if k == "images" { for i in v.as_array().into_iter().flatten() { if let Some(f) = i["file"].as_str() { out.insert(f.into()); } } } images(v, out); },
        Json::Array(a) => for v in a { images(v, out); },
        _ => {}
    }
}

impl SyncHost for Host {
    // Each edit's in the library as it's made.
    fn flush_edits(&self, _id: String) {}
    /// As this person's new notes are, but without a window.
    fn shared_note_arrives(&self, note: String) -> String {
        let Ok(Json::Object(mut n)) = serde_json::from_str(&note) else { return note };
        for k in ["archivedAt", "trashedAt"] { n.remove(k); }
        n.insert("closed".into(), true.into());
        n.insert("color".into(), prefs::get("defaultColor"));
        n.insert("fontSize".into(), prefs::get("defaultFontSize"));
        Json::Object(n).to_string()
    }
    fn image_names(&self) -> Vec<String> {
        let mut out = BTreeSet::new();
        for id in self.library.ids() { if let Some(n) = self.library.note(id).and_then(|n| serde_json::from_str(&n).ok()) { images(&n, &mut out); } }
        out.into_iter().collect()
    }
    fn read_image(&self, name: String) -> Option<Vec<u8>> { if is_image(&name) { self.files.load_image(&name) } else { None } }
    fn write_image(&self, name: String, data: Vec<u8>) { if is_image(&name) && let Err(e) = self.files.save_image(&name, &data) { eprintln!("Goby: image {name} not saved: {e}"); } }
    fn load(&self, key: String) -> Option<Vec<u8>> { goby_core::library::LibraryHost::load(&*self.files, key) }
    fn load_prefix(&self, prefix: String) -> Vec<Stored> { goby_core::library::LibraryHost::load_prefix(&*self.files, prefix) }
    fn put(&self, key: String, data: Vec<u8>) { goby_core::library::LibraryHost::put(&*self.files, key, data) }
    fn remove(&self, key: String) { goby_core::library::LibraryHost::remove(&*self.files, key) }
    fn event(&self, event: SyncEvent) {
        update(self.number, |s| match event {
            SyncEvent::Status { status, last_synced, last_error } => (s.status, s.last_synced, s.last_error) = (status, last_synced, last_error),
            SyncEvent::Peers { note, peers } => { if peers.is_empty() { s.peers.remove(&note); } else { s.peers.insert(note, peers); } }
            SyncEvent::Profile { profile } => s.profile = Some(profile),
            SyncEvent::Notes { notes } => s.notes = by_id(notes),
        });
    }
    fn settings(&self) -> String { Json::Object(prefs::synced()).to_string() }
    fn apply_settings(&self, json: String) {
        { let mut s = shared(); if s.session.as_ref().is_none_or(|x| x.number != self.number) { return; } s.settings = Some(json); }
        poke();
    }
}

// MARK: The token, in Windows Credential Manager

fn target(server: &str) -> HSTRING { HSTRING::from(format!("{}/{server}", places::KEY.get().unwrap_or(&"Goby-checks"))) }
fn token(server: &str) -> Option<String> {
    unsafe {
        let mut found = std::ptr::null_mut();
        CredReadW(&target(server), CRED_TYPE_GENERIC, None, &mut found).ok()?;
        let c = &*found;
        let text = String::from_utf8(std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize).to_vec()).ok();
        CredFree(found as _);
        text
    }
}
fn keep_token(server: &str, token: Option<&str>) -> Result<()> {
    let mut name = target(server).to_vec();
    name.push(0);
    unsafe {
        let Some(token) = token else { return CredDeleteW(PCWSTR(name.as_ptr()), CRED_TYPE_GENERIC, None) };
        let mut blob = token.as_bytes().to_vec();
        CredWriteW(&CREDENTIALW { Type: CRED_TYPE_GENERIC, TargetName: PWSTR(name.as_mut_ptr()), CredentialBlobSize: blob.len() as u32, CredentialBlob: blob.as_mut_ptr(), Persist: CRED_PERSIST_LOCAL_MACHINE, ..Default::default() }, 0)
    }
}
