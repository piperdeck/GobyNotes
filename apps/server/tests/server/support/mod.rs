//! What the tests drive a server with: the server itself (`server`), the admin panel in a browser (`browser`), and a
//! device's sockets (`device`, `live`).

pub mod browser;
pub mod device;
pub mod live;
pub mod server;

pub use browser::Browser;
pub use device::{Device, on_server};
pub use live::Live;
pub use server::{Account, Reply, Server};

use std::path::PathBuf;
use std::time::{Duration, Instant};

/// Waits until `check` holds, for up to 10 seconds.
pub async fn until(what: &str, mut check: impl AsyncFnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while !check().await {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// Long enough for something that mustn't happen to have happened.
pub async fn a_moment() {
    tokio::time::sleep(Duration::from_millis(400)).await;
}

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../format/fixtures")
}

/// A note's documents as the core writes them: `format/fixtures/sync/<name>.<shared|personal>.automerge`.
pub fn document(name: &str) -> automerge::Automerge {
    automerge::Automerge::load(&std::fs::read(fixtures().join(format!("sync/{name}.automerge"))).unwrap()).unwrap()
}

/// A note's file: `format/fixtures/notes/<name>.json`.
pub fn note_file(name: &str) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(fixtures().join(format!("notes/{name}.json"))).unwrap()).unwrap()
}
