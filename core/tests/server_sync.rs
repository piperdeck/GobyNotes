//! Devices syncing through a real Goby Server (apps/server/scripts/test-server.sh), each with its own session: two of one
//! account, and one of another it shares with:
//! `cargo test --test server_sync -- --ignored` (scripts/check-all.sh runs it).

use serde_json::{Value as Json, json};
use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use goby_core::api::Api;
use goby_core::engine::{SyncHost, Stored};
use goby_core::library::{LibraryHost, NoteLibrary};
use goby_core::session::{SyncEvent, TextRange, Session, SyncStatus};

/// An app's storage in memory, which its library and its sync both keep things in, as an app's folder.
#[derive(Default)]
struct Disk {
    storage: Mutex<BTreeMap<String, Vec<u8>>>,
    /// Each note the library told the app changed underneath it.
    notices: Mutex<Vec<String>>,
    /// What the app does, once, as it's told of the next change.
    on_change: Mutex<Option<Box<dyn FnOnce(String) + Send>>>,
}

impl LibraryHost for Disk {
    fn load(&self, key: String) -> Option<Vec<u8>> { self.storage.lock().unwrap().get(&key).cloned() }
    fn load_prefix(&self, prefix: String) -> Vec<Stored> {
        self.storage.lock().unwrap().range(prefix.clone()..).take_while(|(k, _)| k.starts_with(&prefix))
            .map(|(k, v)| Stored { key: k.clone(), data: v.clone() }).collect()
    }
    fn keys(&self, prefix: String) -> Vec<String> {
        self.storage.lock().unwrap().range(prefix.clone()..).take_while(|(k, _)| k.starts_with(&prefix)).map(|(k, _)| k.clone()).collect()
    }
    fn put(&self, key: String, data: Vec<u8>) { self.storage.lock().unwrap().insert(key, data); }
    fn remove(&self, key: String) { self.storage.lock().unwrap().remove(&key); }
    fn stamp_text(&self, date: String, _: String) -> String { date }
    fn legacy_ids(&self) -> Vec<String> { vec![] }
    fn read_legacy(&self, _: String) -> Option<String> { None }
    fn backup_legacy(&self, _: String) {}
    /// An app takes a moment to show a change (the Mac redraws the window): changes from elsewhere keep arriving meanwhile.
    fn changed(&self, id: String, note: Option<String>) {
        self.notices.lock().unwrap().push(id);
        let act = self.on_change.lock().unwrap().take();
        if let (Some(act), Some(note)) = (act, note) { act(note); }
        std::thread::sleep(Duration::from_millis(3));
    }
    fn links_changed(&self, _: Vec<String>) {}
}

/// An app in memory: its library, images, storage, synced settings, and what the session told it.
struct App {
    disk: Arc<Disk>,
    library: Arc<NoteLibrary>,
    images: Mutex<HashMap<String, Vec<u8>>>,
    settings: Mutex<String>,
    applied: Mutex<Vec<Json>>,
    events: Mutex<Vec<SyncEvent>>,
    /// Typing waiting in an open note's editor, saved when the engine asks (`flush_edits`).
    typing: Mutex<Option<String>>,
    /// Held by a test to stop the app's sync storing anything, so its engine stays busy.
    storing: Mutex<()>,
}

impl Default for App {
    fn default() -> Self {
        let disk = Arc::new(Disk::default());
        let library = NoteLibrary::new(disk.clone());
        library.load();
        App { disk, library, images: Mutex::default(), settings: Mutex::default(), applied: Mutex::default(), events: Mutex::default(), typing: Mutex::default(), storing: Mutex::default() }
    }
}

impl SyncHost for App {
    fn flush_edits(&self, _: String) {
        if let Some(json) = self.typing.lock().unwrap().take() { self.save_note(json); }
    }
    fn shared_note_arrives(&self, json: String) -> String { json }
    /// As the apps do: the images the notes use, theirs and their tables' cells'.
    fn image_names(&self) -> Vec<String> {
        let notes: Vec<String> = self.library.ids().into_iter().filter_map(|id| self.library.note(id)).collect();
        let mut names: Vec<String> = notes.iter().flat_map(|j| {
            let n: Json = serde_json::from_str(j).unwrap();
            let cells = n["tables"].as_array().cloned().unwrap_or_default().into_iter().flat_map(|t| t["images"].as_array().cloned().unwrap_or_default());
            n["images"].as_array().cloned().unwrap_or_default().into_iter().chain(cells)
                .filter_map(|i| i["file"].as_str().map(String::from)).collect::<Vec<_>>()
        }).collect();
        names.sort();
        names.dedup();
        names
    }
    fn read_image(&self, name: String) -> Option<Vec<u8>> { self.images.lock().unwrap().get(&name).cloned() }
    fn write_image(&self, name: String, data: Vec<u8>) { self.images.lock().unwrap().insert(name, data); }
    fn load(&self, key: String) -> Option<Vec<u8>> { self.disk.load(key) }
    fn load_prefix(&self, prefix: String) -> Vec<Stored> { self.disk.load_prefix(prefix) }
    fn put(&self, key: String, data: Vec<u8>) { let _storing = self.storing.lock().unwrap(); self.disk.put(key, data) }
    fn remove(&self, key: String) { self.disk.remove(key) }
    fn event(&self, event: SyncEvent) { self.events.lock().unwrap().push(event); }
    fn settings(&self) -> String { self.settings.lock().unwrap().clone() }
    fn apply_settings(&self, json: String) { self.applied.lock().unwrap().push(serde_json::from_str(&json).unwrap()); }
}

impl App {
    fn note(&self, id: String) -> Option<String> { self.library.note(id) }
    fn save_note(&self, json: String) { assert!(self.library.save(json)); }
    fn delete_note(&self, id: String) { self.library.delete(id); }
    /// Every change in a note's shared document, as this app's library keeps it.
    fn shared_changes(&self, id: &str) -> Vec<automerge::ChangeHash> {
        let mut doc = automerge::Automerge::new();
        for s in self.disk.load_prefix(format!("docs/{}/shared/", id.to_uppercase())) { doc.load_incremental(&s.data).unwrap(); }
        doc.get_changes(&[]).iter().map(|c| c.hash()).collect()
    }
    fn text(&self, id: &str) -> String {
        self.note(id.into()).map(|j| serde_json::from_str::<Json>(&j).unwrap()["text"].as_str().unwrap().to_string()).unwrap_or_default()
    }
    fn saw(&self, check: impl Fn(&SyncEvent) -> bool) -> bool { self.events.lock().unwrap().iter().any(check) }
    fn last_settings(&self) -> Option<Json> { self.applied.lock().unwrap().last().cloned() }
}

async fn until(what: &str, mut check: impl AsyncFnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(15);
    while !check().await {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

async fn device(base: &str, username: &str, password: &str, name: &str, settings: Json) -> (Arc<App>, Session) {
    let mut api = Api::new(base, None);
    let signed = api.sign_in(username, password, name, "Test", "0.6").await.unwrap();
    let app = Arc::new(App::default());
    *app.settings.lock().unwrap() = settings.to_string();
    let session = Session::start(app.clone(), app.library.clone(), api, &signed.user.profile.username, &signed.device.id).await.unwrap();
    (app, session)
}

/// Saves a note's new text on a device, as its app does.
async fn edit(app: &App, session: &Session, id: &str, text: String) {
    let mut note: Json = serde_json::from_str(&app.note(id.into()).unwrap()).unwrap();
    note["text"] = text.into();
    app.save_note(note.to_string());
    session.engine().note_changed(id).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn devices_sync_through_the_server() {
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../apps/server/scripts/test-server.sh");
    let mut server = Command::new("bash").arg(script).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().expect("bash");
    let mut line = String::new();
    BufReader::new(server.stdout.take().unwrap()).read_line(&mut line).unwrap();
    let info: Json = serde_json::from_str(&line).expect("the server's details");
    let s = |k: &str| info[k].as_str().unwrap().to_string();
    let (base, user, password) = (s("base"), s("username"), s("password"));

    // The Mac connects first, to an account with no settings: its own go up.
    let (mac, mac_session) = device(&base, &user, &password, "Mac", json!({ "defaultColor": "blue" })).await;
    until("the Mac to connect", async || mac_session.status() == SyncStatus::Connected).await;
    assert!(mac.saw(|e| matches!(e, SyncEvent::Profile { profile: p } if p.username == "piper")), "hello gives the profile");
    assert_eq!(mac.last_settings(), None);
    let (phone, phone_session) = device(&base, &user, &password, "Pixel", json!({ "defaultColor": "green" })).await;
    until("the phone to take the account's settings", async || phone.last_settings() == Some(json!({ "defaultColor": "blue" }))).await;
    let mac_engine = mac_session.engine();

    // A note made on the Mac goes up, and comes down on the phone by itself (the server's `created` notice).
    let fixture = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../format/fixtures/notes/styles.json")).unwrap();
    let id = serde_json::from_str::<Json>(&fixture).unwrap()["id"].as_str().unwrap().to_string();
    mac.save_note(fixture.clone());
    mac_engine.note_changed(&id).await.unwrap();
    until("the note on the server", async || mac_engine.role(&id).await.is_some()).await;
    let mut want: Json = serde_json::from_str(&fixture).unwrap();
    // Each device's own keys stay on it: the phone has the defaults.
    for k in ["frame", "pinned", "collapsedToBar"] { want.as_object_mut().unwrap().remove(k); }
    want["pinned"] = false.into();
    // The shared document goes up as one change, so it arrives whole; the personal one (color, text size) can follow a
    // moment later.
    let parse = |j: String| serde_json::from_str::<Json>(&j).unwrap();
    until("the note on the phone, as it went up", async || phone.note(id.clone()).map(parse) == Some(want.clone())).await;

    // An edit on the phone comes down on the Mac, by itself.
    edit(&phone, &phone_session, &id, format!("Edited on the phone. {}", phone.text(&id))).await;
    until("the phone's edit on the Mac", async || mac.text(&id).starts_with("Edited on the phone.")).await;

    // Typing waiting in the phone's editor when the Mac's edit arrives: it's saved first, and the two merge.
    let mut typed: Json = serde_json::from_str(&phone.note(id.clone()).unwrap()).unwrap();
    typed["text"] = format!("{} Typed on the phone.", phone.text(&id)).into();
    *phone.typing.lock().unwrap() = Some(typed.to_string());
    edit(&mac, &mac_session, &id, format!("Mac first. {}", mac.text(&id))).await;
    let merged = |t: String| t.starts_with("Mac first.") && t.ends_with("Typed on the phone.");
    until("the phone's typing and the Mac's edit, merged on the phone", async || merged(phone.text(&id))).await;
    phone_session.engine().note_changed(&id).await.unwrap();
    until("both on the Mac", async || merged(mac.text(&id))).await;

    // An image put in the note on the Mac goes up, and comes down on the phone with the change that uses it.
    let (image, bytes) = ("61f864d010f4c90c18036fde4a168d6b.png".to_string(), b"Stickler test image bytes".to_vec()); // its name is the hash of these bytes
    mac.images.lock().unwrap().insert(image.clone(), bytes.clone());
    let mut with_image = parse(mac.note(id.clone()).unwrap());
    let location = with_image["text"].as_str().unwrap().encode_utf16().count() + 1;
    with_image["text"] = format!("{}\n\u{FFFC}", with_image["text"].as_str().unwrap()).into();
    with_image["images"] = json!([{ "location": location, "file": image, "alignment": "left" }]);
    mac.save_note(with_image.to_string());
    mac_engine.note_changed(&id).await.unwrap();
    until("the image's note on the phone", async || phone.note(id.clone()).map(parse).is_some_and(|n| n["images"][0]["file"] == image.as_str())).await;
    until("the image on the phone", async || phone.read_image(image.clone()) == Some(bytes.clone())).await;

    // Paused on the phone, edits stay where they're made; resumed, they merge.
    phone_session.set_paused(&id, true).await.unwrap();
    edit(&mac, &mac_session, &id, format!("Mac while paused. {}", mac.text(&id))).await;
    edit(&phone, &phone_session, &id, format!("Phone while paused. {}", phone.text(&id))).await;
    tokio::time::sleep(Duration::from_millis(1000)).await;
    assert!(!phone.text(&id).contains("Mac while paused."), "a paused note takes no changes");
    assert!(!mac.text(&id).contains("Phone while paused."), "a paused note sends no changes");
    phone_session.set_paused(&id, false).await.unwrap();
    let both = |t: String| t.contains("Mac while paused.") && t.contains("Phone while paused.");
    until("the paused edits merged on the phone", async || both(phone.text(&id))).await;
    until("the paused edits merged on the Mac", async || both(mac.text(&id))).await;

    // Shared with another account, it arrives there by itself (a notice), and they see each other in it.
    let (sam, sam_session) = device(&base, &s("other"), &s("otherPassword"), "Sam's Mac", json!({})).await;
    until("Sam to connect", async || sam_session.status() == SyncStatus::Connected).await;
    mac_session.api().share(&id, "sam", "editor").await.unwrap();
    until("the shared note at Sam's", async || both(sam.text(&id))).await;
    assert_eq!(sam_session.engine().role(&id).await.as_deref(), Some("editor"));
    // Another account gets the images of a note shared with it, and images either person puts in it while they're both
    // in it (the server lets someone have an image a note they can see uses).
    until("the note's image at Sam's", async || sam.read_image(image.clone()) == Some(bytes.clone())).await;
    let add_image = |app: &App, name: &str, data: &[u8]| {
        app.images.lock().unwrap().insert(name.to_string(), data.to_vec());
        let mut n = parse(app.note(id.clone()).unwrap());
        let location = n["text"].as_str().unwrap().encode_utf16().count() + 1;
        n["text"] = format!("{}\n\u{FFFC}", n["text"].as_str().unwrap()).into();
        n["images"].as_array_mut().unwrap().push(json!({ "location": location, "file": name, "alignment": "left" }));
        app.save_note(n.to_string());
    };
    let (sams, sams_bytes) = ("44f1d288ea6c06c98da4e606fcd99cee.png", b"Second test image bytes");
    add_image(&sam, sams, sams_bytes);
    sam_session.engine().note_changed(&id).await.unwrap();
    until("Sam's image on the Mac", async || mac.read_image(sams.into()).as_deref() == Some(&sams_bytes[..])).await;
    let (macs, macs_bytes) = ("edc395ced0736c9028bfa1910ccbaf98.png", b"Third test image bytes");
    add_image(&mac, macs, macs_bytes);
    mac_engine.note_changed(&id).await.unwrap();
    until("the Mac's new image at Sam's", async || sam.read_image(macs.into()).as_deref() == Some(&macs_bytes[..])).await;
    until("Sam in the note, on the Mac", async || {
        sam_session.present(&id, vec![TextRange { location: 5, length: 0 }]);
        mac_session.present(&id, vec![TextRange { location: 0, length: 3 }]);
        mac.saw(|e| matches!(e, SyncEvent::Peers { peers, .. }
            if peers.iter().any(|p| p.user.username == "sam" && !p.is_mine && p.ranges == [TextRange { location: 5, length: 0 }])))
    }).await;
    sam_session.leave(&id).await;
    let alone = || mac.events.lock().unwrap().iter().rev().find_map(|e| match e { SyncEvent::Peers { peers, .. } => Some(peers.is_empty()), _ => None }) == Some(true);
    until("Sam to leave the note, on the Mac", async || alone()).await;
    // Closed, or paused, while a cursor is still on its way out (the engine's busy): nothing says Sam's there after that.
    for pausing in [false, true] {
        let storing = sam.storing.lock().unwrap();
        let engine = sam_session.engine().clone();
        let busy = tokio::spawn(async move { let _ = engine.set_paused("ANOTHER", !pausing, false).await; });
        tokio::time::sleep(Duration::from_millis(50)).await;
        sam_session.present(&id, vec![TextRange { location: 5, length: 0 }]);
        tokio::time::sleep(Duration::from_millis(150)).await;
        let (session, note) = (sam_session.clone(), id.clone());
        let going = tokio::spawn(async move { if pausing { session.set_paused(&note, true).await.unwrap() } else { session.leave(&note).await } });
        tokio::time::sleep(Duration::from_millis(50)).await;
        drop(storing);
        busy.await.unwrap();
        going.await.unwrap();
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert!(alone(), "Sam's still in the note, on the Mac (pausing: {pausing})");
    }
    sam_session.leave(&id).await;
    sam_session.set_paused(&id, false).await.unwrap();

    // A synced setting changed on the phone reaches the Mac; one set back to its default goes.
    phone_session.settings_changed(r#"{"defaultColor": null, "autoPairs": false}"#).await.unwrap();
    until("the phone's settings on the Mac", async || mac.last_settings() == Some(json!({ "autoPairs": false }))).await;

    // Taken off the note, Sam no longer has it.
    mac_session.api().unshare(&id, "sam").await.unwrap();
    until("the note to go from Sam's", async || sam.note(id.clone()).is_none()).await;

    // Trashed on the Mac (its owner), it's trashed on the phone; deleted for good there, it's gone from the phone at
    // the next catch-up. (A note deleted without going through the trash is put back by an owner's device that still
    // has it live: a server that forgets a note never loses it.)
    let mut trashed: Json = serde_json::from_str(&mac.note(id.clone()).unwrap()).unwrap();
    trashed["trashedAt"] = "2026-12-13T12:00:00Z".into();
    mac.save_note(trashed.to_string());
    mac_engine.note_changed(&id).await.unwrap();
    until("the trash on the phone", async || phone.note(id.clone()).unwrap().contains("trashedAt")).await;
    mac.delete_note(id.clone());
    mac_engine.note_changed(&id).await.unwrap();
    until("the note to go from the phone", async || {
        phone_session.sync_now().await;
        phone.note(id.clone()).is_none()
    }).await;

    // Signed out from elsewhere, the phone stops.
    let phone_device = mac_session.api().devices().await.unwrap().into_iter().find(|d| d.name == "Pixel").unwrap().id;
    mac_session.api().sign_out(&phone_device).await.unwrap();
    until("the phone to stop", async || matches!(phone_session.status(), SyncStatus::Failed { .. })).await;
    // Started again with the token it still has, it hears that it's signed out, rather than trying forever.
    let again = Session::start(phone.clone(), phone.library.clone(), phone_session.api().clone(), &user, &phone_device).await.unwrap();
    until("the phone to stop again", async || matches!(again.status(), SyncStatus::Failed { .. })).await;

    for session in [mac_session, phone_session, sam_session] { session.stop().await; }
    drop(server.stdin.take().map(|mut s| s.flush()));
    let _ = server.wait();
}

/// A note whose documents the server has nothing for (an older server emptied small ones; or its upload stopped after
/// registering it) is made again from the device's copy, and reaches the account's other devices.
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn documents_the_server_lost_are_made_again() {
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../apps/server/scripts/test-server.sh");
    let mut server = Command::new("bash").arg(script).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().expect("bash");
    let mut line = String::new();
    BufReader::new(server.stdout.take().unwrap()).read_line(&mut line).unwrap();
    let info: Json = serde_json::from_str(&line).expect("the server's details");
    let s = |k: &str| info[k].as_str().unwrap().to_string();
    let (base, user, password) = (s("base"), s("username"), s("password"));

    let fixture = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../format/fixtures/notes/styles.json")).unwrap();
    let note: Json = serde_json::from_str(&fixture).unwrap();
    let id = note["id"].as_str().unwrap().to_string();
    let mut api = Api::new(&base, None);
    let signed = api.sign_in(&user, &password, "Mac", "Test", "0.6").await.unwrap();
    api.register(&id).await.unwrap();

    let mac = Arc::new(App::default());
    *mac.settings.lock().unwrap() = "{}".into();
    mac.save_note(fixture.clone());
    let first = Session::start(mac.clone(), mac.library.clone(), api.clone(), &user, &signed.device.id).await.unwrap();
    until("the Mac to connect", async || first.status() == SyncStatus::Connected).await;
    first.stop().await;
    // From the next start, the document it made goes up.
    let mac_session = Session::start(mac.clone(), mac.library.clone(), api, &user, &signed.device.id).await.unwrap();
    let (phone, phone_session) = device(&base, &user, &password, "Pixel", json!({})).await;
    until("the note on the phone", async || {
        phone_session.sync_now().await;
        phone.text(&id) == note["text"].as_str().unwrap()
    }).await;
    for s in [mac_session, phone_session] { s.stop().await; }
    drop(server.stdin.take());
    server.wait().unwrap();
}

/// A note made while signed out, then synced: its shared document goes up with its history, and its personal values
/// (its color) reach the account's other devices, written into the personal document the server made.
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn a_note_made_signed_out_keeps_its_history() {
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../apps/server/scripts/test-server.sh");
    let mut server = Command::new("bash").arg(script).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().expect("bash");
    let mut line = String::new();
    BufReader::new(server.stdout.take().unwrap()).read_line(&mut line).unwrap();
    let info: Json = serde_json::from_str(&line).expect("the server's details");
    let s = |k: &str| info[k].as_str().unwrap().to_string();
    let (base, user, password) = (s("base"), s("username"), s("password"));

    let fixture = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../format/fixtures/notes/styles.json")).unwrap();
    let mut note: Json = serde_json::from_str(&fixture).unwrap();
    let id = note["id"].as_str().unwrap().to_string();
    note["color"] = "mint".into();
    let mac = Arc::new(App::default());
    *mac.settings.lock().unwrap() = "{}".into();
    // Signed out: saved twice, so its history has two changes of its own.
    mac.save_note(note.to_string());
    note["text"] = format!("{} More.", note["text"].as_str().unwrap()).into();
    mac.save_note(note.to_string());
    let history = mac.shared_changes(&id);
    assert!(history.len() >= 2);

    let mut api = Api::new(&base, None);
    let signed = api.sign_in(&user, &password, "Mac", "Test", "0.6").await.unwrap();
    let mac_session = Session::start(mac.clone(), mac.library.clone(), api, &user, &signed.device.id).await.unwrap();
    until("the note on the server", async || mac_session.engine().role(&id).await.is_some()).await;
    let (phone, phone_session) = device(&base, &user, &password, "Pixel", json!({})).await;
    let parse = |j: String| serde_json::from_str::<Json>(&j).unwrap();
    until("the note on the phone, with its color", async || {
        phone.note(id.clone()).map(parse).is_some_and(|n| n["text"] == note["text"] && n["color"] == "mint")
    }).await;
    let theirs = phone.shared_changes(&id);
    assert!(history.iter().all(|h| theirs.contains(h)), "the shared document's history went up with it");
    // An edit on the phone reaches the Mac, into the same documents.
    edit(&phone, &phone_session, &id, "From the phone.".into()).await;
    until("the phone's edit on the Mac", async || mac.text(&id) == "From the phone.").await;
    for s in [mac_session, phone_session] { s.stop().await; }
    drop(server.stdin.take());
    server.wait().unwrap();
}

/// An edit saved the moment a note first arrives, while the engine is still handing it to the app, goes up like any
/// other. (No `sync_now` here: catching up again sends what an exchange missed, and would hide it.)
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn an_edit_made_as_a_note_arrives_goes_up() {
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../apps/server/scripts/test-server.sh");
    let mut server = Command::new("bash").arg(script).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().expect("bash");
    let mut line = String::new();
    BufReader::new(server.stdout.take().unwrap()).read_line(&mut line).unwrap();
    let info: Json = serde_json::from_str(&line).expect("the server's details");
    let s = |k: &str| info[k].as_str().unwrap().to_string();
    let (base, user, password) = (s("base"), s("username"), s("password"));

    let (mac, mac_session) = device(&base, &user, &password, "Mac", json!({})).await;
    let (phone, phone_session) = device(&base, &user, &password, "Pixel", json!({})).await;
    for s in [&mac_session, &phone_session] { until("both to connect", async || s.status() == SyncStatus::Connected).await; }
    let library = phone.library.clone();
    *phone.disk.on_change.lock().unwrap() = Some(Box::new(move |note| {
        let mut note: Json = serde_json::from_str(&note).unwrap();
        note["text"] = "Edited as it arrived.".into();
        assert!(library.save(note.to_string()));
    }));
    let fixture = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../format/fixtures/notes/styles.json")).unwrap();
    let id = serde_json::from_str::<Json>(&fixture).unwrap()["id"].as_str().unwrap().to_string();
    mac.save_note(fixture);
    mac_session.engine().note_changed(&id).await.unwrap();
    until("the note on the phone, edited", async || phone.text(&id) == "Edited as it arrived.").await;
    phone_session.engine().note_changed(&id).await.unwrap();
    until("the phone's edit on the Mac", async || mac.text(&id) == "Edited as it arrived.").await;
    for s in [mac_session, phone_session] { s.stop().await; }
    drop(server.stdin.take());
    server.wait().unwrap();
}

/// Each direction of a note's sync held back on its own, then let through: what was held back is exchanged, and both
/// devices end with every edit.
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn each_direction_pauses_on_its_own() {
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../apps/server/scripts/test-server.sh");
    let mut server = Command::new("bash").arg(script).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().expect("bash");
    let mut line = String::new();
    BufReader::new(server.stdout.take().unwrap()).read_line(&mut line).unwrap();
    let info: Json = serde_json::from_str(&line).expect("the server's details");
    let s = |k: &str| info[k].as_str().unwrap().to_string();
    let (base, user, password) = (s("base"), s("username"), s("password"));

    let (mac, mac_session) = device(&base, &user, &password, "Mac", json!({})).await;
    let (phone, phone_session) = device(&base, &user, &password, "Pixel", json!({})).await;
    let fixture = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../format/fixtures/notes/styles.json")).unwrap();
    let id = serde_json::from_str::<Json>(&fixture).unwrap()["id"].as_str().unwrap().to_string();
    mac.save_note(fixture);
    mac_session.engine().note_changed(&id).await.unwrap();
    until("the note on the phone", async || { phone_session.sync_now().await; phone.note(id.clone()).is_some() }).await;
    let phone_engine = phone_session.engine();
    let quiet = || tokio::time::sleep(Duration::from_millis(1500));

    // The phone holds back what it types: the Mac's typing still reaches it.
    phone_engine.set_paused(&id, false, true).await.unwrap();
    edit(&phone, &phone_session, &id, format!("Phone. {}", phone.text(&id))).await;
    edit(&mac, &mac_session, &id, format!("{} Mac.", mac.text(&id))).await;
    until("the Mac's edit on the phone", async || phone.text(&id).ends_with(" Mac.")).await;
    quiet().await;
    assert!(!mac.text(&id).starts_with("Phone."), "the phone's edit was held back");
    phone_engine.set_paused(&id, false, false).await.unwrap();
    until("the phone's held-back edit on the Mac", async || mac.text(&id).starts_with("Phone.")).await;

    // The phone holds back what comes in: its own typing still reaches the Mac.
    phone_engine.set_paused(&id, true, false).await.unwrap();
    edit(&mac, &mac_session, &id, format!("{} Again.", mac.text(&id))).await;
    edit(&phone, &phone_session, &id, format!("Phone again. {}", phone.text(&id))).await;
    until("the phone's edit on the Mac", async || mac.text(&id).starts_with("Phone again.")).await;
    quiet().await;
    assert!(!phone.text(&id).ends_with(" Again."), "the Mac's edit was held back");
    phone_engine.set_paused(&id, false, false).await.unwrap();
    until("the Mac's held-back edit on the phone", async || phone.text(&id).ends_with(" Again.")).await;
    until("the two the same", async || phone.text(&id) == mac.text(&id)).await;
    assert!(mac.text(&id).starts_with("Phone again. Phone.") && mac.text(&id).ends_with("Mac. Again."), "{}", mac.text(&id));

    for s in [mac_session, phone_session] { s.stop().await; }
    drop(server.stdin.take());
    server.wait().unwrap();
}

/// Typing in an editor the library opened reaches another device by itself: each input goes into the documents, and
/// up, with nothing else to tell sync.
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn typing_goes_up_as_it_happens() {
    use goby_core::editor::ffi::{EditInput, EditSettings};
    use goby_core::open_note::TextSpan;
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../apps/server/scripts/test-server.sh");
    let mut server = Command::new("bash").arg(script).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().expect("bash");
    let mut line = String::new();
    BufReader::new(server.stdout.take().unwrap()).read_line(&mut line).unwrap();
    let info: Json = serde_json::from_str(&line).expect("the server's details");
    let s = |k: &str| info[k].as_str().unwrap().to_string();
    let (base, user, password) = (s("base"), s("username"), s("password"));

    let (mac, mac_session) = device(&base, &user, &password, "Mac", json!({})).await;
    let (phone, phone_session) = device(&base, &user, &password, "Pixel", json!({})).await;
    let fixture = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../format/fixtures/notes/styles.json")).unwrap();
    let id = serde_json::from_str::<Json>(&fixture).unwrap()["id"].as_str().unwrap().to_string();
    mac.save_note(fixture);
    mac_session.engine().note_changed(&id).await.unwrap();
    until("the note on the phone", async || { phone_session.sync_now().await; phone.note(id.clone()).is_some() }).await;

    let settings = EditSettings { auto_pairs: vec![], smart_quotes: None, tab_types_tab: false, numbered_formats: vec![],
        widget_char: String::new(), widget_aliases: vec![], auto_checklist_widgets: false };
    let editor = mac.library.clone().open(id.clone(), settings).unwrap();
    for (i, c) in "Typed".chars().enumerate() {
        editor.input(EditInput::Type { text: c.to_string(), kinds: None }, vec![TextSpan { location: i as u32, length: 0 }]);
    }
    until("the typing on the phone", async || phone.text(&id).starts_with("Typed")).await;
    assert_eq!(phone.text(&id), mac.text(&id));
    drop(editor);
    for s in [mac_session, phone_session] { s.stop().await; }
    drop(server.stdin.take());
    server.wait().unwrap();
}

/// A note's window open when it first syncs: the server's personal document takes the place of the one the note was
/// made with, and typing afterwards is still written and goes up.
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn typing_after_a_first_sync_is_kept() {
    use goby_core::editor::ffi::{EditInput, EditSettings};
    use goby_core::open_note::TextSpan;
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../apps/server/scripts/test-server.sh");
    let mut server = Command::new("bash").arg(script).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().expect("bash");
    let mut line = String::new();
    BufReader::new(server.stdout.take().unwrap()).read_line(&mut line).unwrap();
    let info: Json = serde_json::from_str(&line).expect("the server's details");
    let s = |k: &str| info[k].as_str().unwrap().to_string();
    let (base, user, password) = (s("base"), s("username"), s("password"));

    let fixture = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../format/fixtures/notes/styles.json")).unwrap();
    let id = serde_json::from_str::<Json>(&fixture).unwrap()["id"].as_str().unwrap().to_string();
    let mac = Arc::new(App::default());
    *mac.settings.lock().unwrap() = "{}".into();
    mac.save_note(fixture);
    let settings = EditSettings { auto_pairs: vec![], smart_quotes: None, tab_types_tab: false, numbered_formats: vec![],
        widget_char: String::new(), widget_aliases: vec![], auto_checklist_widgets: false };
    let editor = mac.library.clone().open(id.clone(), settings).unwrap();
    editor.input(EditInput::Type { text: "A".into(), kinds: None }, vec![TextSpan { location: 0, length: 0 }]);

    let mut api = Api::new(&base, None);
    let signed = api.sign_in(&user, &password, "Mac", "Test", "0.6").await.unwrap();
    let mac_session = Session::start(mac.clone(), mac.library.clone(), api, &user, &signed.device.id).await.unwrap();
    let (phone, phone_session) = device(&base, &user, &password, "Pixel", json!({})).await;
    until("the note on the phone", async || { phone_session.sync_now().await; phone.text(&id).starts_with("A") }).await;
    for (i, c) in "fter".chars().enumerate() {
        editor.input(EditInput::Type { text: c.to_string(), kinds: None }, vec![TextSpan { location: i as u32 + 1, length: 0 }]);
    }
    until("the typing on the Mac", async || mac.text(&id).starts_with("After")).await;
    until("the typing on the phone", async || phone.text(&id).starts_with("After")).await;
    // And the other way, into the open note.
    edit(&phone, &phone_session, &id, "From the phone.".into()).await;
    until("the phone's edit on the Mac", async || mac.text(&id) == "From the phone.").await;
    drop(editor);
    for s in [mac_session, phone_session] { s.stop().await; }
    drop(server.stdin.take());
    server.wait().unwrap();
}

/// A device signed in again (its app restarted) with a note open: the other device's edits still reach it.
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn edits_reach_a_device_signed_in_again() {
    use goby_core::editor::ffi::{EditInput, EditSettings};
    use goby_core::open_note::TextSpan;
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../apps/server/scripts/test-server.sh");
    let mut server = Command::new("bash").arg(script).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().expect("bash");
    let mut line = String::new();
    BufReader::new(server.stdout.take().unwrap()).read_line(&mut line).unwrap();
    let info: Json = serde_json::from_str(&line).expect("the server's details");
    let s = |k: &str| info[k].as_str().unwrap().to_string();
    let (base, user, password) = (s("base"), s("username"), s("password"));

    let fixture = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../format/fixtures/notes/styles.json")).unwrap();
    let id = serde_json::from_str::<Json>(&fixture).unwrap()["id"].as_str().unwrap().to_string();
    let mac = Arc::new(App::default());
    *mac.settings.lock().unwrap() = "{}".into();
    mac.save_note(fixture);
    let start = async |app: &Arc<App>| {
        let mut api = Api::new(&base, None);
        let signed = api.sign_in(&user, &password, "Mac", "Test", "0.6").await.unwrap();
        Session::start(app.clone(), app.library.clone(), api, &user, &signed.device.id).await.unwrap()
    };
    let first = start(&mac).await;
    let (phone, phone_session) = device(&base, &user, &password, "Pixel", json!({})).await;
    until("the note on the phone", async || { phone_session.sync_now().await; phone.note(id.clone()).is_some() }).await;
    first.stop().await;

    // Restarted: the same library, signed in again.
    let mac2 = Arc::new(App { disk: mac.disk.clone(), library: NoteLibrary::new(mac.disk.clone()), ..App::default() });
    mac2.library.load();
    *mac2.settings.lock().unwrap() = "{}".into();
    let settings = EditSettings { auto_pairs: vec![], smart_quotes: None, tab_types_tab: false, numbered_formats: vec![],
        widget_char: String::new(), widget_aliases: vec![], auto_checklist_widgets: false };
    let editor = mac2.library.clone().open(id.clone(), settings).unwrap();
    let second = start(&mac2).await;
    editor.input(EditInput::Type { text: "M".into(), kinds: None }, vec![TextSpan { location: 0, length: 0 }]);
    until("the Mac's typing on the phone", async || phone.text(&id).starts_with("M")).await;
    edit(&phone, &phone_session, &id, "From the phone.".into()).await;
    until("the phone's edit on the Mac", async || mac2.text(&id) == "From the phone.").await;
    drop(editor);
    for s in [second, phone_session] { s.stop().await; }
    drop(server.stdin.take());
    server.wait().unwrap();
}

/// Two devices typing into one open note at once: each library ends up with every change, none left waiting on one
/// it never got (changes arrive on the connection's own task while the engine passes earlier ones to the library).
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn typing_on_two_devices_at_once_reaches_both_libraries() {
    use goby_core::editor::ffi::{EditInput, EditSettings};
    use goby_core::open_note::TextSpan;
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../apps/server/scripts/test-server.sh");
    let mut server = Command::new("bash").arg(script).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().expect("bash");
    let mut line = String::new();
    BufReader::new(server.stdout.take().unwrap()).read_line(&mut line).unwrap();
    let info: Json = serde_json::from_str(&line).expect("the server's details");
    let s = |k: &str| info[k].as_str().unwrap().to_string();
    let (base, user, password) = (s("base"), s("username"), s("password"));

    let (mac, mac_session) = device(&base, &user, &password, "Mac", json!({})).await;
    let (other, other_session) = device(&base, &user, &password, "Other Mac", json!({})).await;
    let fixture = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../format/fixtures/notes/styles.json")).unwrap();
    let id = serde_json::from_str::<Json>(&fixture).unwrap()["id"].as_str().unwrap().to_string();
    mac.save_note(fixture);
    mac_session.engine().note_changed(&id).await.unwrap();
    until("the note on the other Mac", async || { other_session.sync_now().await; other.note(id.clone()).is_some() }).await;

    let settings = || EditSettings { auto_pairs: vec![], smart_quotes: None, tab_types_tab: false, numbered_formats: vec![],
        widget_char: String::new(), widget_aliases: vec![], auto_checklist_widgets: false };
    let editors = [mac.library.clone().open(id.clone(), settings()).unwrap(), other.library.clone().open(id.clone(), settings()).unwrap()];
    // Each types at the start of the note, a key every 8 ms, at the same time as the other.
    for i in 0..150u32 {
        for (n, e) in editors.iter().enumerate() {
            e.input(EditInput::Type { text: if n == 0 { "a" } else { "b" }.into(), kinds: None }, vec![TextSpan { location: 0, length: 0 }]);
        }
        tokio::time::sleep(Duration::from_millis(8)).await;
    }
    until("both libraries with every change", async || {
        let (a, b) = (mac.shared_changes(&id), other.shared_changes(&id));
        a.len() == b.len() && mac.text(&id) == other.text(&id)
    }).await;
    let text = mac.text(&id);
    assert_eq!((text.matches('a').count() >= 150, text.matches('b').count() >= 150), (true, true), "every key typed");
    drop(editors);
    for s in [mac_session, other_session] { s.stop().await; }
    drop(server.stdin.take());
    server.wait().unwrap();
}

/// Typing in an open note while signed in, with the window saving its own keys between the keys: the typing device is
/// never told its note changed underneath it (each notice has the window catch up, waiting for the typing being written).
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn typing_and_saving_tells_the_typing_device_nothing() {
    use goby_core::editor::ffi::{EditInput, EditSettings};
    use goby_core::open_note::TextSpan;
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../apps/server/scripts/test-server.sh");
    let mut server = Command::new("bash").arg(script).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().expect("bash");
    let mut line = String::new();
    BufReader::new(server.stdout.take().unwrap()).read_line(&mut line).unwrap();
    let info: Json = serde_json::from_str(&line).expect("the server's details");
    let s = |k: &str| info[k].as_str().unwrap().to_string();
    let (base, user, password) = (s("base"), s("username"), s("password"));

    let (mac, mac_session) = device(&base, &user, &password, "Mac", json!({})).await;
    let (other, other_session) = device(&base, &user, &password, "Other Mac", json!({})).await;
    let fixture = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../format/fixtures/notes/styles.json")).unwrap();
    let id = serde_json::from_str::<Json>(&fixture).unwrap()["id"].as_str().unwrap().to_string();
    mac.save_note(fixture);
    mac_session.engine().note_changed(&id).await.unwrap();
    until("the note on the other Mac", async || { other_session.sync_now().await; other.note(id.clone()).is_some() }).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    mac.disk.notices.lock().unwrap().clear();

    let settings = EditSettings { auto_pairs: vec![], smart_quotes: None, tab_types_tab: false, numbered_formats: vec![],
        widget_char: String::new(), widget_aliases: vec![], auto_checklist_widgets: false };
    let editor = mac.library.clone().open(id.clone(), settings).unwrap();
    for i in 0..60u32 {
        editor.input(EditInput::Type { text: "k".into(), kinds: None }, vec![TextSpan { location: i, length: 0 }]);
        if i % 10 == 9 {
            let mut n: Json = serde_json::from_str(&mac.note(id.clone()).unwrap()).unwrap();
            n["modifiedAt"] = format!("2026-12-01T00:00:{i:02}Z").into();
            n["frame"] = json!({"x": i, "y": 0, "width": 300, "height": 200});
            mac.save_note(n.to_string());
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    until("the typing on the other Mac", async || other.text(&id).starts_with(&"k".repeat(60))).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(*mac.disk.notices.lock().unwrap(), Vec::<String>::new());
    drop(editor);
    for s in [mac_session, other_session] { s.stop().await; }
    drop(server.stdin.take());
    server.wait().unwrap();
}

/// A server that can go back to a backup, and its details.
struct Restorable { process: std::process::Child, lines: BufReader<std::process::ChildStdout>, info: Json }

impl Restorable {
    fn start() -> Restorable {
        let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../apps/server/scripts/test-server.sh");
        let mut process = Command::new("bash").arg(script).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().expect("bash");
        let mut server = Restorable { lines: BufReader::new(process.stdout.take().unwrap()), process, info: Json::Null };
        server.info = serde_json::from_str(&server.line()).expect("the server's details");
        server
    }
    fn line(&mut self) -> String { let mut l = String::new(); self.lines.read_line(&mut l).unwrap(); l }
    /// `backup` or `restore`, waited for.
    fn tell(&mut self, command: &str) {
        writeln!(self.process.stdin.as_mut().unwrap(), "{command}").unwrap();
        assert_eq!(self.line(), "done\n", "{command}");
    }
    fn s(&self, k: &str) -> String { self.info[k].as_str().unwrap().to_string() }
    async fn device(&self, user: &str, password: &str, name: &str) -> (Arc<App>, Session) {
        let (app, session) = device(&self.s("base"), &self.s(user), &self.s(password), name, json!({})).await;
        until("the device to connect", async || session.status() == SyncStatus::Connected).await;
        (app, session)
    }
    fn stop(mut self) { drop(self.process.stdin.take()); self.process.wait().unwrap(); }
}

/// The device's app closed, still signed in: what its next session starts with.
async fn leave(session: Session) -> (Api, String) {
    let api = session.api().clone();
    let device = api.devices().await.unwrap().into_iter().find(|d| d.current == Some(true)).unwrap().id;
    session.stop().await;
    (api, device)
}

/// A copy of a note fixture under another ID.
fn numbered(n: u8, extra: Json) -> (String, Json) {
    let fixture = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../format/fixtures/notes/styles.json")).unwrap();
    let mut note: Json = serde_json::from_str(&fixture).unwrap();
    let id = format!("00000000-0000-4000-8000-0000000001{n:02}");
    note["id"] = id.clone().into();
    for (k, v) in extra.as_object().unwrap() { note[k] = v.clone(); }
    (id, note)
}

/// Notes shared since the backup a server's restored from stay with the people they were shared with, and sync again
/// once their owner's device has put them back. One they were really taken off still goes.
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn a_restored_server_takes_no_shared_note_away() {
    let mut server = Restorable::start();
    let (mac, mac_session) = server.device("username", "password", "Mac").await;
    let (sam, sam_session) = server.device("other", "otherPassword", "Sam's Mac").await;
    let share = async |id: &str, note: &Json| {
        mac.save_note(note.to_string());
        mac_session.engine().note_changed(id).await.unwrap();
        mac_session.api().share(id, "sam", "editor").await.unwrap();
        until("the note at Sam's", async || sam.note(id.into()).is_some()).await;
    };
    // Taken off one, and the other deleted, while Sam's away: both go.
    let ((taken, a), (deleted, b)) = (numbered(1, json!({})), numbered(2, json!({})));
    share(&taken, &a).await;
    share(&deleted, &b).await;
    let (away, device) = leave(sam_session).await;
    mac_session.api().unshare(&taken, "sam").await.unwrap();
    mac.delete_note(deleted.clone());
    mac_session.engine().note_changed(&deleted).await.unwrap();
    let sam_session = Session::start(sam.clone(), sam.library.clone(), away, "sam", &device).await.unwrap();
    until("both to go from Sam's", async || sam.note(taken.clone()).is_none() && sam.note(deleted.clone()).is_none()).await;

    server.tell("backup");
    let (id, note) = numbered(3, json!({}));
    let (trashed, in_trash) = numbered(4, json!({ "trashedAt": "2026-12-13T12:00:00Z" }));
    mac.save_note(note.to_string());
    mac.save_note(in_trash.to_string());
    for n in [&id, &trashed] { mac_session.engine().note_changed(n).await.unwrap(); }
    mac_session.api().share(&id, "sam", "editor").await.unwrap();
    until("the note at Sam's", async || sam.note(id.clone()).is_some()).await;
    let (mac_api, mac_device) = leave(mac_session).await;
    server.tell("restore");

    // Sam's back before its owner is, twice over, and can go on writing.
    for _ in 0..2 {
        until("Sam to connect again", async || { sam_session.sync_now().await; sam_session.status() == SyncStatus::Connected }).await;
        assert!(sam.note(id.clone()).is_some(), "the note stays at Sam's");
    }
    assert!(sam_session.api().notes().await.unwrap().iter().all(|n| !n.id.eq_ignore_ascii_case(&id)), "and isn't made Sam's own");
    edit(&sam, &sam_session, &id, format!("Sam, meanwhile. {}", sam.text(&id))).await;

    // The Mac puts back both, the one in the trash too; shared again, it's the same note for both.
    let mac_session = Session::start(mac.clone(), mac.library.clone(), mac_api, "piper", &mac_device).await.unwrap();
    until("the Mac's notes on the server", async || {
        let notes = mac_session.api().notes().await.unwrap_or_default();
        [&id, &trashed].iter().all(|id| notes.iter().any(|n| n.id.eq_ignore_ascii_case(id)))
    }).await;
    assert!(mac.note(trashed.clone()).unwrap().contains("trashedAt"));
    mac_session.api().share(&id, "sam", "editor").await.unwrap();
    until("Sam's edit on the Mac", async || mac.text(&id).starts_with("Sam, meanwhile.")).await;
    edit(&mac, &mac_session, &id, format!("Mac too. {}", mac.text(&id))).await;
    until("the Mac's edit at Sam's", async || sam.text(&id).starts_with("Mac too. Sam, meanwhile.")).await;
    for s in [mac_session, sam_session] { s.stop().await; }
    server.stop();
}

/// Images added since the backup a server's restored from go up again.
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn a_restored_server_gets_its_images_again() {
    let mut server = Restorable::start();
    let (mac, mac_session) = server.device("username", "password", "Mac").await;
    server.tell("backup");
    let (image, bytes) = ("61f864d010f4c90c18036fde4a168d6b.png".to_string(), b"Stickler test image bytes".to_vec());
    mac.images.lock().unwrap().insert(image.clone(), bytes.clone());
    let (id, note) = numbered(1, json!({ "text": "\u{FFFC}", "styles": [], "images": [{ "location": 0, "file": image, "alignment": "left" }] }));
    mac.save_note(note.to_string());
    mac_session.sync_now().await;
    assert_eq!(mac_session.api().image(&image).await.unwrap(), bytes);
    server.tell("restore");
    until("the image on the server again", async || {
        mac_session.sync_now().await;
        mac_session.api().image(&image).await.is_ok_and(|b| b == bytes)
    }).await;
    let (phone, phone_session) = server.device("username", "password", "Pixel").await;
    until("the note and its image on a new phone", async || {
        phone_session.sync_now().await;
        phone.note(id.clone()).is_some() && phone.read_image(image.clone()) == Some(bytes.clone())
    }).await;
    for s in [mac_session, phone_session] { s.stop().await; }
    server.stop();
}

/// A note that goes up for the first time with an image already in it takes the image with it: the other device gets both
/// with nothing else changing.
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn a_new_notes_image_goes_up_with_it() {
    let server = Restorable::start();
    let (mac, mac_session) = server.device("username", "password", "Mac").await;
    let (phone, phone_session) = server.device("username", "password", "Pixel").await;
    let (image, bytes) = ("61f864d010f4c90c18036fde4a168d6b.png".to_string(), b"Stickler test image bytes".to_vec());
    mac.images.lock().unwrap().insert(image.clone(), bytes.clone());
    let (id, note) = numbered(1, json!({ "text": "\u{FFFC}", "styles": [], "images": [{ "location": 0, "file": image, "alignment": "left" }] }));
    mac.save_note(note.to_string());
    mac_session.engine().note_changed(&id).await.unwrap();
    until("the note and its image on the phone", async || phone.note(id.clone()).is_some() && phone.read_image(image.clone()) == Some(bytes.clone())).await;
    for s in [mac_session, phone_session] { s.stop().await; }
    server.stop();
}
