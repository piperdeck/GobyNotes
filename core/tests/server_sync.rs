//! Two devices of one account syncing a note through a real Stickler Server (tests/server.mjs starts it), each on its
//! own engine. Needs Node and the server's `npm install`: `cargo test --test server_sync -- --ignored`
//! (scripts/check-all.sh runs it).

use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use stickler_core::api::Api;
use stickler_core::engine::{Engine, Host};

/// An app in memory: its notes, images and storage.
#[derive(Default)]
struct App {
    notes: Mutex<BTreeMap<String, String>>,
    images: Mutex<HashMap<String, Vec<u8>>>,
    storage: Mutex<BTreeMap<String, Vec<u8>>>,
}

impl Host for App {
    fn note_ids(&self) -> Vec<String> { self.notes.lock().unwrap().keys().cloned().collect() }
    fn note(&self, id: &str) -> Option<String> { self.notes.lock().unwrap().get(id).cloned() }
    fn save_note(&self, json: String) {
        let id = serde_json::from_str::<serde_json::Value>(&json).unwrap()["id"].as_str().unwrap().to_string();
        self.notes.lock().unwrap().insert(id, json);
    }
    fn delete_note(&self, id: &str) { self.notes.lock().unwrap().remove(id); }
    fn flush_edits(&self, _: &str) {}
    fn shared_note_arrives(&self, json: String) -> String { json }
    fn image_names(&self) -> Vec<String> { self.images.lock().unwrap().keys().cloned().collect() }
    fn read_image(&self, name: &str) -> Option<Vec<u8>> { self.images.lock().unwrap().get(name).cloned() }
    fn write_image(&self, name: &str, data: Vec<u8>) { self.images.lock().unwrap().insert(name.into(), data); }
    fn load(&self, key: &str) -> Option<Vec<u8>> { self.storage.lock().unwrap().get(key).cloned() }
    fn load_prefix(&self, prefix: &str) -> Vec<(String, Vec<u8>)> {
        self.storage.lock().unwrap().range(prefix.to_string()..).take_while(|(k, _)| k.starts_with(prefix)).map(|(k, v)| (k.clone(), v.clone())).collect()
    }
    fn put(&self, key: &str, data: Vec<u8>) { self.storage.lock().unwrap().insert(key.into(), data); }
    fn remove(&self, key: &str) { self.storage.lock().unwrap().remove(key); }
}

async fn until(what: &str, mut check: impl AsyncFnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(15);
    while !check().await {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

async fn device(base: &str, username: &str, password: &str, name: &str) -> (Arc<App>, Engine) {
    let mut api = Api::new(base, None);
    let session = api.sign_in(username, password, name, "Test", "0.6").await.unwrap();
    let app = Arc::new(App::default());
    let engine = Engine::start(app.clone(), api, &session.user, &session.device).await.unwrap();
    engine.connect().unwrap();
    (app, engine)
}

fn text(json: &str) -> String {
    serde_json::from_str::<serde_json::Value>(json).unwrap()["text"].as_str().unwrap().to_string()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn two_devices_sync_a_note_through_the_server() {
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/server.mjs");
    let mut server = Command::new("node").arg(script).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().expect("node");
    let mut line = String::new();
    BufReader::new(server.stdout.take().unwrap()).read_line(&mut line).unwrap();
    let info: serde_json::Value = serde_json::from_str(&line).expect("the server's details");
    let (base, user, password) = (info["base"].as_str().unwrap(), info["username"].as_str().unwrap(), info["password"].as_str().unwrap());

    let (mac, mac_engine) = device(base, user, password, "Mac").await;
    let (phone, phone_engine) = device(base, user, password, "Pixel").await;

    // A note made on the Mac goes up, and comes down on the phone.
    let fixture = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../format/fixtures/notes/styles.json")).unwrap();
    let id = serde_json::from_str::<serde_json::Value>(&fixture).unwrap()["id"].as_str().unwrap().to_string();
    mac.save_note(fixture.clone());
    until("the Mac to connect", async || mac_engine.role(&id).await.is_some() || mac_engine.note_changed(&id).await.is_ok() && mac_engine.role(&id).await.is_some()).await;
    let mut want: serde_json::Value = serde_json::from_str(&fixture).unwrap();
    // Each device's own keys stay on it: the phone has the defaults.
    for k in ["frame", "pinned", "collapsedToBar"] { want.as_object_mut().unwrap().remove(k); }
    want["pinned"] = false.into();
    // The shared document goes up as one change, so it arrives whole; the personal one (color, text size) can follow a
    // moment later.
    let parse = |j: String| serde_json::from_str::<serde_json::Value>(&j).unwrap();
    until("the note on the phone, as it went up", async || {
        let _ = phone_engine.catch_up().await;
        phone.note(&id).map(parse) == Some(want.clone())
    }).await;
    let theirs = parse(phone.note(&id).unwrap());

    // An edit on the phone comes down on the Mac, by itself.
    let mut edited = theirs.clone();
    edited["text"] = format!("Edited on the phone. {}", text(&phone.note(&id).unwrap())).into();
    phone.save_note(edited.to_string());
    phone_engine.note_changed(&id).await.unwrap();
    until("the phone's edit on the Mac", async || text(&mac.note(&id).unwrap()).starts_with("Edited on the phone.")).await;

    // Trashed on the Mac (its owner), it's trashed on the phone; deleted for good there, it's gone from the phone at
    // the next catch-up. (A note deleted without going through the trash is put back by an owner's device that still
    // has it live: a server that forgets a note never loses it.)
    let mut trashed: serde_json::Value = serde_json::from_str(&mac.note(&id).unwrap()).unwrap();
    trashed["trashedAt"] = "2026-12-13T12:00:00Z".into();
    mac.save_note(trashed.to_string());
    mac_engine.note_changed(&id).await.unwrap();
    until("the trash on the phone", async || phone.note(&id).unwrap().contains("trashedAt")).await;
    mac.delete_note(&id);
    mac_engine.note_changed(&id).await.unwrap();
    until("the note to go from the phone", async || {
        let _ = phone_engine.catch_up().await;
        phone.note(&id).is_none()
    }).await;

    mac_engine.stop().await;
    phone_engine.stop().await;
    drop(server.stdin.take().map(|mut s| s.flush()));
    let _ = server.wait();
}
