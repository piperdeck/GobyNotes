//! One device on samod: `samod-check <ws url with token> <note UUID>`.
//! Imports a new shared document under the note's ID, syncs it up, then waits for a change from another device.
//! Prints `synced` and `saw <text>` for run.mjs.

use automerge::transaction::{CommitOptions, Transactable};
use automerge::{AutoCommit, ObjType, ROOT, ReadDoc};
use futures::StreamExt;
use samod::storage::InMemoryStorage;
use samod::storage::{Storage, StorageKey};
use samod::{BackoffConfig, DocumentId, Repo, Url};
use std::time::Duration;

fn text(doc: &automerge::Automerge) -> String {
    let (_, id) = doc.get(ROOT, "text").unwrap().expect("text");
    doc.text(&id).unwrap()
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (url, uuid) = (Url::parse(&args[1]).unwrap(), &args[2]);
    let bytes: Vec<u8> = (0..32).step_by(2).map(|i| u8::from_str_radix(&uuid.replace('-', "")[i..i + 2], 16).unwrap()).collect();
    let id = DocumentId::try_from(bytes).unwrap();

    // The note's document, made as Stickler makes them: one change with who made it.
    let mut doc = AutoCommit::new();
    let t = doc.put_object(ROOT, "text", ObjType::Text).unwrap();
    doc.splice_text(&t, 0, 0, "hello from samod").unwrap();
    doc.commit_with(CommitOptions::default().with_message(r#"{"user":"piper","device":"samod"}"#));

    // samod has no import: put the document in its storage under the note's ID, then find it there.
    let storage = InMemoryStorage::new();
    storage.put(StorageKey::from_parts([id.to_string(), "snapshot".into(), "import".into()]).unwrap(), doc.save()).await;
    let repo = Repo::build_tokio().with_storage(storage).load().await;
    let dialer = repo.dial_websocket(url, BackoffConfig::default()).unwrap();
    dialer.established().await.expect("connected");
    let handle = repo.find(id).await.unwrap().expect("found in storage");
    let conn = dialer.connection_id().expect("connection");
    tokio::time::timeout(Duration::from_secs(10), handle.they_have_our_changes(conn)).await.expect("server took our changes");
    println!("synced");

    let mut changes = handle.changes();
    let seen = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            changes.next().await;
            let now = handle.with_document(|d| text(d));
            if now != "hello from samod" { return now; }
        }
    }).await.expect("a change from the other device");
    println!("saw {seen}");
    repo.stop().await;
}
