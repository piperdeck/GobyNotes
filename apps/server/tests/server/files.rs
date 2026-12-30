//! The data folder: backing up, exporting, and folders from older servers.

use crate::support::server::{DataFolder, command};
use crate::support::*;
use automerge::transaction::Transactable;
use automerge::{AutoCommit, ROOT, ReadDoc};
use rusqlite::params;
use std::process::Output;

const NOTE: &str = "99999999-9999-4999-8999-99999999999A";
const HTTP: &[(&str, &str)] = &[("GOBY_ALLOW_HTTP", "true")];

async fn run(data: &DataFolder, words: &[&str]) -> Output { command(data.path()).args(words).output().await.unwrap() }
fn printed(bytes: &[u8]) -> String { String::from_utf8_lossy(bytes).into_owned() }

/// A server with a note of `ann`'s on it.
async fn with_a_note(fixture: &str) -> (Server, Account, String) {
    let server = Server::start().await;
    let ann = server.account("ann").await;
    let doc = server.register(&ann, NOTE).await["document"].as_str().unwrap().to_string();
    let mac = Device::open(&server, &ann).await;
    mac.put(&doc, document(fixture));
    until("the note on the server", async || on_server(&server, &ann, &doc).await.is_some()).await;
    (server, ann, doc)
}

#[tokio::test]
async fn a_backup_made_while_it_runs_is_a_whole_server() {
    let (server, ann, doc) = with_a_note("text.shared").await;
    let image = "0123456789abcdef0123456789abcdef.png";
    std::fs::write(server.data.path().join("images").join(image), b"an image").unwrap();
    let file = server.data.path().join("backups/goby.tar");
    let made = run(&server.data, &["backup", file.to_str().unwrap()]).await;
    assert!(made.status.success(), "{}", printed(&made.stderr));
    let restored = DataFolder::new();
    assert!(tokio::process::Command::new("tar").arg("-xf").arg(&file).arg("-C").arg(restored.path()).status().await.unwrap().success());
    assert_eq!(std::fs::read(restored.path().join("images").join(image)).unwrap(), b"an image");
    let again = Server::on(restored, HTTP).await;
    assert!(on_server(&again, &ann, &doc).await.is_some(), "with its accounts, devices and notes");
}

#[tokio::test]
async fn a_users_notes_export_as_note_files() {
    let (server, _, _) = with_a_note("objects.shared").await;
    let fixture = note_file("objects");
    let image = fixture["images"][0]["file"].as_str().unwrap();
    std::fs::write(server.data.path().join("images").join(image), b"an image").unwrap();
    let to = DataFolder::new();
    let made = run(&server.data, &["export", "ANN", to.path().to_str().unwrap()]).await;
    assert!(made.status.success(), "{}", printed(&made.stderr));
    assert!(printed(&made.stdout).contains("1 notes and 1 images"));
    let file = std::fs::read_to_string(to.path().join("Notes").join(format!("{NOTE}.json"))).unwrap();
    let note: serde_json::Value = serde_json::from_str(&file).unwrap();
    for key in ["id", "text", "links", "images", "stamps"] { assert_eq!(note[key], fixture[key], "{key}"); }
    assert_eq!(file, goby_core::write_note_file(file.clone()).unwrap(), "as every Goby writes a note's file");
    assert_eq!(std::fs::read(to.path().join("Notes/Images").join(image)).unwrap(), b"an image");

    let nobody = run(&server.data, &["export", "nobody", to.path().to_str().unwrap()]).await;
    assert_eq!(nobody.status.code(), Some(1));
}

#[tokio::test]
async fn the_command_says_how_its_used() {
    let data = DataFolder::new();
    let version = printed(&run(&data, &["version"]).await.stdout);
    assert!(version.trim().starts_with(|c: char| c.is_ascii_digit()) && !version.trim().ends_with(".0"), "{version}");
    for wrong in [&["what"][..], &["backup"], &["export", "ann"]] {
        let said = run(&data, wrong).await;
        assert_eq!(said.status.code(), Some(2));
        assert!(printed(&said.stderr).contains("goby-server export <user> <folder>"));
    }
}

/// A folder as Stickler Server left it (0.5): the database under its old name, and documents as automerge-repo's
/// chunks, by hash, with a sync state among them.
#[tokio::test]
async fn a_folder_from_before_the_rename_and_protocol_3_moves_over() {
    let (server, ann, doc) = with_a_note("text.shared").await;
    let data = server.stop().await;
    let mut later = AutoCommit::load(&document("text.shared").save()).unwrap();
    let (snapshot, before) = (later.save(), later.get_heads());
    let (_, props) = later.get(ROOT, "props").unwrap().unwrap();
    later.put(&props, "color", "mint").unwrap();
    let old = data.database();
    old.execute_batch("DROP TABLE documents; DROP TABLE removals; DROP TRIGGER member_removed; DROP TRIGGER member_added;
        CREATE TABLE chunks (key TEXT PRIMARY KEY, doc TEXT NOT NULL, data BLOB NOT NULL);
        CREATE INDEX chunks_doc ON chunks (doc);
        PRAGMA user_version = 1;").unwrap();
    for (key, of, bytes) in [("incremental/bbbb", &*doc, later.save_after(&before)), ("snapshot/aaaa", &doc, snapshot), ("sync-state/peer", &doc, vec![1, 2, 3]), ("snapshot/cccc", "broken", vec![9, 9, 9])] {
        old.execute("INSERT INTO chunks (key, doc, data) VALUES (?, ?, ?)", params![format!("{of}/{key}"), of, bytes]).unwrap();
    }
    old.close().unwrap();
    for end in ["", "-wal", "-shm"] { let _ = std::fs::rename(data.path().join(format!("goby.db{end}")), data.path().join(format!("stickler.db{end}"))); }

    // Its settings' names are from then, too.
    let server = Server::on(data, &[("STICKLER_ALLOW_HTTP", "true"), ("STICKLER_SERVER_NAME", "Old"), ("GOBY_SERVER_NAME", "New")]).await;
    assert_eq!(server.get("/api/info", "").await.json["name"], "New", "GOBY_* wins");
    assert_eq!(on_server(&server, &ann, &doc).await.unwrap().get_heads(), later.get_heads());
    assert!(!server.data.path().join("stickler.db").exists());
    let db = server.data.database();
    let count = |sql: &str| db.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!(count("SELECT COUNT(*) FROM documents"), 1, "one snapshot");
    assert_eq!(count("SELECT COUNT(*) FROM chunks_automerge_repo"), 4, "the old chunks stay, with the one that wouldn't load");
    assert_eq!(count("PRAGMA user_version"), 3);
    assert_eq!(std::fs::read_dir(server.data.path().join("backups")).unwrap().count(), 1, "backed up first");
}

#[tokio::test]
async fn a_newer_servers_folder_is_left_alone() {
    let data = Server::start().await.stop().await;
    data.database().execute_batch("PRAGMA user_version = 99").unwrap();
    let refused = run(&data, &["serve"]).await;
    assert!(!refused.status.success());
    assert!(printed(&refused.stderr).contains("newer Goby Server"));
}
