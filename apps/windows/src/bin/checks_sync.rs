//! The checks of sync, sharing and others' cursors, against a real server: `apps/server/scripts/test-server.sh`, running on the Mac and
//! reached from the VM (apps/windows/CLAUDE.md, "Checking sync"). GOBY_TEST_SERVER is the line it prints; without it, none
//! are run.
use goby_core::engine::{Stored, SyncHost};
use goby_core::ffi::{Server, SyncClient, start_sync};
use goby_core::library::{LibraryHost, NoteLibrary};
use goby_core::session::{SyncEvent, SyncStatus, TextRange};
use goby_win32::draw::{Gfx, save};
use goby_win32::form::{Control, Form, Row, Spot, Value};
use goby_win32::sync::{self, wait};
use goby_win32::{files::Files, home::{self, Home}, places, prefs, settings, share, sync_form, window};
use serde_json::{Value as Json, json};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Security::Credentials::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::HSTRING;

#[path = "../checks_kit.rs"]
#[macro_use]
mod checks_kit;
use checks_kit::Done;

type Failure = Box<dyn std::error::Error>;
fn server() -> Json { serde_json::from_str(&std::env::var("GOBY_TEST_SERVER").unwrap_or_default()).unwrap_or_default() }
fn get<'a>(v: &'a Json, k: &str) -> &'a str { v[k].as_str().unwrap_or("") }

/// Someone else's device, in memory: its library, and what sync told it.
#[derive(Default)]
struct Memory { kept: Mutex<BTreeMap<String, Vec<u8>>>, settings: Mutex<Vec<Json>>, peers: Mutex<Vec<Vec<TextRange>>> }
impl LibraryHost for Memory {
    fn load(&self, key: String) -> Option<Vec<u8>> { self.kept.lock().unwrap().get(&key).cloned() }
    fn load_prefix(&self, prefix: String) -> Vec<Stored> { self.kept.lock().unwrap().iter().filter(|(k, _)| k.starts_with(&prefix)).map(|(k, v)| Stored { key: k.clone(), data: v.clone() }).collect() }
    fn keys(&self, prefix: String) -> Vec<String> { self.kept.lock().unwrap().keys().filter(|k| k.starts_with(&prefix)).cloned().collect() }
    fn put(&self, key: String, data: Vec<u8>) { self.kept.lock().unwrap().insert(key, data); }
    fn remove(&self, key: String) { self.kept.lock().unwrap().remove(&key); }
    fn stamp_text(&self, date: String, _: String) -> String { date }
    fn legacy_ids(&self) -> Vec<String> { vec![] }
    fn read_legacy(&self, _: String) -> Option<String> { None }
    fn backup_legacy(&self, _: String) {}
    fn changed(&self, _: String, _: Option<String>) {}
    fn links_changed(&self, _: Vec<String>) {}
}
struct Host(Arc<Memory>);
impl SyncHost for Host {
    fn flush_edits(&self, _: String) {}
    fn shared_note_arrives(&self, note: String) -> String { note }
    fn image_names(&self) -> Vec<String> { vec![] }
    fn read_image(&self, _: String) -> Option<Vec<u8>> { None }
    fn write_image(&self, _: String, _: Vec<u8>) {}
    fn load(&self, key: String) -> Option<Vec<u8>> { LibraryHost::load(&*self.0, key) }
    fn load_prefix(&self, prefix: String) -> Vec<Stored> { LibraryHost::load_prefix(&*self.0, prefix) }
    fn put(&self, key: String, data: Vec<u8>) { LibraryHost::put(&*self.0, key, data) }
    fn remove(&self, key: String) { LibraryHost::remove(&*self.0, key) }
    fn event(&self, e: SyncEvent) { if let SyncEvent::Peers { peers, .. } = e { self.0.peers.lock().unwrap().push(peers.into_iter().map(|p| p.ranges).next().unwrap_or_default()); } }
    fn settings(&self) -> String { "{}".into() }
    fn apply_settings(&self, json: String) { self.0.settings.lock().unwrap().extend(serde_json::from_str(&json).ok()); }
}
struct Other { memory: Arc<Memory>, library: Arc<NoteLibrary>, server: Arc<Server>, client: Arc<SyncClient> }
impl Other {
    fn new(username: &str, password: &str) -> std::result::Result<Other, Failure> {
        let base = get(&server(), "base").to_string();
        let signed = wait(Server::new(base.clone(), None).sign_in(username.into(), password.into(), "Other".into(), "macOS".into(), "0".into()))?;
        let memory = Arc::new(Memory::default());
        let library = NoteLibrary::new(memory.clone());
        library.load();
        let server = Server::new(base, Some(signed.token));
        let client = wait(start_sync(Arc::new(Host(memory.clone())), library.clone(), server.clone(), username.into(), signed.device.id))?;
        Ok(Other { memory, library, server, client })
    }
    fn text(&self, id: &str) -> String { text(&self.library, id) }
    fn write(&self, id: &str, how: impl FnOnce(&mut Json)) {
        let mut n: Json = self.library.note(id.into()).and_then(|n| serde_json::from_str(&n).ok()).unwrap_or_else(|| checks_kit::full(id, json!({ "createdAt": "2026-01-01T00:00:00Z", "modifiedAt": "2026-01-01T00:00:00Z", "text": "" })));
        how(&mut n);
        assert!(self.library.save(n.to_string()));
        wait(self.client.note_changed(id.into())).unwrap();
    }
}
fn text(library: &NoteLibrary, id: &str) -> String { library.note(id.into()).and_then(|n| serde_json::from_str::<Json>(&n).ok()).map(|n| get(&n, "text").to_string()).unwrap_or_default() }

/// Takes messages, and what's come from the server, as the app does, until something's so.
fn until(home: &'static RefCell<Home>, what: &str, mut so: impl FnMut() -> bool) -> Done {
    let start = Instant::now();
    loop {
        unsafe { let mut m = MSG::default(); while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() { let _ = TranslateMessage(&m); DispatchMessageW(&m); } }
        home::arrived(home);
        if so() { return Ok(()); }
        if start.elapsed() > Duration::from_secs(15) { return Err(format!("waited 15 s, but not {what} ({:?})", sync::with(|s| (s.status.clone(), s.last_error.clone()))).into()); }
        std::thread::sleep(Duration::from_millis(10));
    }
}
/// What's in Credential Manager for a server, as these checks.
fn credential(server: &str) -> Option<String> {
    unsafe {
        let mut found = std::ptr::null_mut();
        CredReadW(&HSTRING::from(format!("Goby-checks-sync/{server}")), CRED_TYPE_GENERIC, None, &mut found).ok()?;
        let text = String::from_utf8_lossy(std::slice::from_raw_parts((*found).CredentialBlob, (*found).CredentialBlobSize as usize)).into_owned();
        CredFree(found as _);
        Some(text)
    }
}
fn has(rows: &[Row], id: &str) -> bool { rows.iter().flat_map(|r| &r.parts).any(|p| p.id == id) }

/// One account on this PC and another device, and someone else, from the first sync to signing out.
fn notes_sync_and_are_shared(g: &Rc<Gfx>) -> Done {
    const MINE: &str = "00000000-0000-4000-8000-000000000001";
    const THEIRS: &str = "00000000-0000-4000-8000-000000000002";
    let s = server();
    let folder = std::env::temp_dir().join(format!("goby-checks-sync-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let files = Arc::new(Files::new(folder.join("Notes")));
    let library = NoteLibrary::new(files.clone());
    library.load();
    library.save(checks_kit::full(MINE, json!({ "text": "from the PC", "createdAt": "2026-01-01T00:00:00Z", "modifiedAt": "2026-01-01T00:00:00Z" })).to_string());
    let home = Home::hidden(library.clone(), g.clone(), Some(false), (980.0, 640.0))?;
    sync::know(files, library.clone(), HWND::default());

    // The form finds the server.
    let none = HWND::default();
    sync_form::act("address", Value::Text(get(&s, "base").into()), none, g);
    sync_form::act("connect", Value::Pressed, none, g);
    until(home, "the server's found", || has(&sync_form::rows(), "sync sign in"))?;
    sync_form::closed();
    yes!(!has(&sync_form::rows(), "sync sign in"), "closing Settings forgets it");

    let found = wait(goby_core::ffi::look_up(get(&s, "base").into()))?;
    yes!(sync::sign_in(&found.address, &found.info, "piper", "wrong password", None).is_err(), "a wrong password");
    let pending = sync::sign_in(&found.address, &found.info, "piper", get(&s, "password"), None)?;
    same!((pending.plan.upload, pending.plan.server_is_empty), (1, true), "the plan");
    let backup = sync::begin(&pending, false)?;
    let copied = NoteLibrary::new(Arc::new(Files::new(backup)));
    copied.load();
    same!(text(&copied, MINE), "from the PC", "in the backup");
    until(home, "connected", || sync::with(|s| s.status == SyncStatus::Connected && s.role(MINE) == Some("owner")))?;
    yes!(places::text("Account").is_some_and(|a| a.contains("piper") && !a.contains("token")), "the account's kept, and not its token");
    // The device's own token is what's kept, in Credential Manager: never the password.
    let kept = credential(get(&s, "base")).ok_or("nothing in Credential Manager")?;
    yes!(!kept.is_empty() && !kept.contains(get(&s, "password")) && !places::text("Account").unwrap_or_default().contains(get(&s, "password")), "what's kept");
    // Started again, Goby goes on with it, and nobody's asked for the password.
    let first = sync::number();
    sync::resume();
    yes!(sync::number() > first, "a session of its own");
    until(home, "connected again", || sync::with(|s| s.status == SyncStatus::Connected && s.role(MINE) == Some("owner")))?;

    // Another device of the same account.
    let other = Other::new("piper", get(&s, "password"))?;
    until(home, "it's on the other device", || other.text(MINE) == "from the PC")?;
    home::open_note(home, MINE.into());
    let w = home.borrow().window_of(MINE).and_then(window::of).ok_or("the note's window")?;
    let shown = || String::from_utf16_lossy(&w.borrow().view.ed.content.text);
    other.write(MINE, |n| n["text"] = "And from the PC".into());
    until(home, "the change is in the open window", || shown() == "And from the PC")?;
    { let mut w = w.borrow_mut(); let end = w.view.ed.content.text.len(); w.view.select(end, end)?; w.view.typed("!")?; }
    until(home, "what's typed after it is on the other", || other.text(MINE) == "And from the PC!")?;
    same!(text(&library, MINE), "And from the PC!", "and here");

    // Cursors, both ways.
    other.client.present(MINE.into(), vec![TextRange { location: 4, length: 3 }]);
    until(home, "the other's selection shows", || w.borrow().view.others.iter().any(|o| o.ranges == [(4, 7)]))?;
    w.borrow().view.select(2, 5)?;
    let handle = w.borrow().handle;
    unsafe { let _ = PostMessageW(Some(handle), WM_KEYUP, WPARAM(0), LPARAM(0)); }
    until(home, "this device's selection is there", || other.memory.peers.lock().unwrap().iter().any(|r| *r == [TextRange { location: 2, length: 3 }]))?;
    let words = sync::with(|s| goby_win32::peers::shown(s, MINE)).ok_or("the indicator")?.words;
    same!(words, "You, on Other", "what the indicator says");

    // Settings, both ways.
    prefs::set("defaultColor", "blue".into());
    until(home, "a setting's on the other", || other.memory.settings.lock().unwrap().iter().any(|s| s["defaultColor"] == "blue"))?;
    wait(other.client.settings_changed(json!({ "defaultFontSize": 21 }).to_string()))?;
    until(home, "a setting's come from the other", || prefs::number("defaultFontSize") == 21.0)?;

    // Someone else's note, only to look at.
    let sam = Other::new(get(&s, "other"), get(&s, "otherPassword"))?;
    sam.write(THEIRS, |n| n["text"] = "Sam's".into());
    until(home, "Sam's note is on the server", || wait(sam.client.notes()).iter().any(|n| n.id.eq_ignore_ascii_case(THEIRS)))?;
    wait(sam.server.share(THEIRS.into(), "piper".into(), "viewer".into()))?;
    until(home, "Sam's note has come", || text(&library, THEIRS) == "Sam's" && home.borrow().item(THEIRS).is_some())?;
    yes!(home.borrow().window_of(THEIRS).is_none(), "it doesn't open by itself");
    until(home, "who shared it", || sync::with(|s| s.shared_by(THEIRS)).is_some())?;
    home::open_note(home, THEIRS.into());
    let v = home.borrow().window_of(THEIRS).and_then(window::of).ok_or("Sam's note's window")?;
    until(home, "it's only to look at", || v.borrow().view.read_only)?;
    v.borrow_mut().view.typed("no")?;
    v.borrow_mut().view.undo()?;
    same!(String::from_utf16_lossy(&v.borrow().view.ed.content.text), "Sam's", "typed in a note to look at");

    // The sharing window, and sharing this one's.
    let form = share::source(MINE.into(), "Mine".into());
    until(home, "the owner's listed", || form.rows(0).iter().any(|r| r.label.ends_with("(you)")))?;
    form.act("query", Value::Text("sam".into()), none);
    until(home, "Sam's found", || has(&form.rows(0), "add sam"))?;
    form.act("add sam", Value::Pressed, none);
    until(home, "Sam has it", || sam.text(MINE) == "And from the PC!" && has(&form.rows(0), "who sam"))?;
    form.act("who sam", Value::At(3), none);
    until(home, "Sam doesn't have it any more", || sam.library.note(MINE.into()).is_none())?;

    // The section, as it is signed in.
    let f = Form::new(settings::source(g)?, g.clone(), HWND::default(), (760.0, 620.0), 1.0, false, Some(false))?;
    let f = RefCell::new(f);
    f.borrow_mut().go(4);
    yes!(f.borrow().place_of(&Spot::Part("sync sign out".into())).is_some(), "Sign Out…");
    if let Ok(dir) = std::env::var("GOBY_SHOTS") {
        let to = |name: &str| format!(r"{dir}\{name}.png");
        let high = f.borrow().high + 40.0;
        let f = Form::new(settings::source(g)?, g.clone(), HWND::default(), (760.0, high), 2.0, false, Some(false)).map(RefCell::new)?;
        f.borrow_mut().go(4);
        save(g, &checks_kit::picture(g, 760.0, high, 2.0, |t| f.borrow().draw(t, true))?.0, &to("sync"))?;
        let shared = Form::new(form.clone(), g.clone(), HWND::default(), (480.0, 420.0), 2.0, false, Some(false)).map(RefCell::new)?;
        save(g, &checks_kit::picture(g, 480.0, 420.0, 2.0, |t| shared.borrow().draw(t, true))?.0, &to("share"))?;
        unsafe { SendMessageW(handle, WM_ACTIVATE, Some(WPARAM(1)), None); }
        let note = w.borrow_mut().picture()?;
        save(g, &note, &to("note"))?;
    }

    // Deleted elsewhere, its window goes and the note isn't written again.
    let gone = w.borrow().handle;
    other.library.delete(MINE.into());
    wait(other.client.note_changed(MINE.into()))?;
    until(home, "the deleted note's window closes", || unsafe { !IsWindow(Some(gone)).as_bool() } && library.note(MINE.into()).is_none())?;

    // Signing out: what others shared goes.
    library.save(checks_kit::full(MINE, json!({ "text": "mine again", "createdAt": "2026-01-01T00:00:00Z", "modifiedAt": "2026-01-01T00:00:00Z" })).to_string());
    sync::sign_out();
    until(home, "Sam's note goes", || library.note(THEIRS.into()).is_none())?;
    same!((text(&library, MINE).as_str(), sync::with(|s| s.account.is_none()), places::text("Account").unwrap_or_default().as_str()), ("mine again", true, ""), "what's left");
    // The username's there for the next time, and nothing else.
    sync_form::act("address", Value::Text(get(&s, "base").into()), none, g);
    sync_form::act("connect", Value::Pressed, none, g);
    until(home, "the server's found again", || has(&sync_form::rows(), "sync sign in"))?;
    let typed = |id: &str| sync_form::rows().into_iter().flat_map(|r| r.parts).find(|p| p.id == id).and_then(|p| match p.control { Control::Text(t) => Some(t.text), _ => None });
    same!((typed("sync username").as_deref(), typed("sync password").as_deref()), (Some("piper"), Some("")), "the form after signing out");
    sync_form::closed();
    yes!(credential(get(&s, "base")).is_none(), "the token's gone");

    // This PC, taken off the list on another device, can't go on with its token.
    let pending = sync::sign_in(&found.address, &found.info, "piper", get(&s, "password"), None)?;
    let device = pending.account.device.clone();
    sync::begin(&pending, false)?;
    until(home, "signed in again", || sync::with(|s| s.status == SyncStatus::Connected))?;
    yes!(wait(other.server.devices())?.iter().any(|d| d.id == device), "it's in Devices");
    wait(other.server.sign_out(device.clone()))?;
    let out = || sync::with(|s| matches!(&s.status, SyncStatus::Failed { message } if message.starts_with("Signed out")));
    until(home, "it's signed out", out)?;
    yes!(!wait(other.server.devices())?.iter().any(|d| d.id == device), "it's not in Devices any more");
    sync::resume();
    until(home, "nor after starting again", out)?;
    sync::sign_out();
    library.ids();
    let _ = std::fs::remove_dir_all(&folder);
    Ok(())
}

fn main() -> Done {
    if get(&server(), "base").is_empty() { println!("Sync isn't checked: GOBY_TEST_SERVER isn't set (apps/windows/CLAUDE.md)."); return Ok(()); }
    let g = window::start()?;
    checks_kit::run(&g, "Goby-checks-sync", &[("notes_sync_and_are_shared", notes_sync_and_are_shared)]);
    Ok(())
}
