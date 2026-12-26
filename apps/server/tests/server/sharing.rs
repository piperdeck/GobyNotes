//! Who can see and change a shared note.

use crate::support::server::pairs;
use crate::support::*;
use serde_json::json;

const NOTE: &str = "22222222-2222-4222-8222-222222222222";

/// A note (`text.json`) of `owner`'s, on the server and on their device: its documents' IDs, shared and personal.
async fn shared_note(server: &Server, owner: &Account) -> (Device, String, String) {
    let entry = server.register(owner, NOTE).await;
    let id = |k: &str| entry[k].as_str().unwrap().to_string();
    let (doc, personal) = (id("document"), id("personalDocument"));
    let device = Device::open(server, owner).await;
    device.put(&doc, document("text.shared"));
    until("the note on the server", async || on_server(server, owner, &doc).await.is_some()).await;
    (device, doc, personal)
}

#[tokio::test]
async fn an_editors_changes_merge_and_a_viewers_are_dropped() {
    let server = Server::start().await;
    let (olive, ed, vi) = (server.account("olive").await, server.account("ed").await, server.account("vi").await);
    let (mac, doc, _) = shared_note(&server, &olive).await;
    let at_ed = Live::open(&server, &ed).await;
    assert_eq!(server.share(&olive, NOTE, "ed", "editor").await.status, 200);
    assert_eq!(server.share(&olive, NOTE, "vi", "viewer").await.status, 200);
    let notice = at_ed.notice("shared").await;
    assert_eq!((&notice["note"], &notice["by"]["username"], &notice["role"], &notice["title"]), (&json!(NOTE), &json!("olive"), &json!("editor"), &json!("Groceries 🛒")));

    let (editor, viewer) = (Device::open(&server, &ed).await, Device::open(&server, &vi).await);
    assert!(editor.fetch(&doc).await && viewer.fetch(&doc).await);
    editor.type_at_start(&doc, "Edited. ");
    until("the editor's change everywhere", async || [&mac, &viewer].iter().all(|d| d.text(&doc).starts_with("Edited. "))).await;

    viewer.type_at_start(&doc, "Viewer! ");
    a_moment().await;
    assert!(!mac.text(&doc).contains("Viewer!") && !editor.text(&doc).contains("Viewer!"));
    mac.type_at_end(&doc, " Fin.");
    until("the owner's later change at the viewer", async || viewer.text(&doc).ends_with(" Fin.")).await;
    let stored = on_server(&server, &olive, &doc).await.unwrap();
    assert!(!goby_core::sync::document_text(&stored).unwrap().contains("Viewer!"));
}

#[tokio::test]
async fn nobody_else_can_have_a_note_or_anothers_personal_document() {
    let server = Server::start().await;
    let (olive, ed, stan) = (server.account("olive").await, server.account("ed").await, server.account("stan").await);
    let (_mac, doc, personal) = shared_note(&server, &olive).await;
    server.share(&olive, NOTE, "ed", "editor").await;
    let (editor, stranger) = (Device::open(&server, &ed).await, Device::open(&server, &stan).await);
    assert!(!stranger.fetch(&doc).await);
    assert!(!stranger.fetch(&personal).await);
    assert!(!stranger.fetch("no-such-document").await);
    assert!(editor.fetch(&doc).await);
    assert!(!editor.fetch(&personal).await, "the owner's own, even with the note shared");
    // Nor write one.
    stranger.put(&doc, document("checklist.shared"));
    until("the stranger to be refused", async || !stranger.has(&doc)).await;
    assert_eq!(server.get(&format!("/api/notes/{NOTE}/shares"), &stan.token).await.status, 404);
}

#[tokio::test]
async fn only_the_owner_shares() {
    let server = Server::start().await;
    let (olive, ed) = (server.account("olive").await, server.account("ed").await);
    server.account("stan").await;
    server.register(&olive, NOTE).await;
    server.share(&olive, NOTE, "ed", "editor").await;
    assert_eq!(server.share(&ed, NOTE, "stan", "viewer").await.error(), "not_owner");
    let remove = async |who: &Account, name: &str| server.call("DELETE", &format!("/api/notes/{NOTE}/shares/{name}"), &who.token, json!(null)).await;
    assert_eq!(remove(&ed, "olive").await.error(), "not_owner");
    assert_eq!(server.share(&olive, NOTE, "nobody", "viewer").await.error(), "no_such_user");
    assert_eq!(server.share(&olive, NOTE, "olive", "viewer").await.error(), "bad_request");
    assert_eq!(server.share(&olive, NOTE, "stan", "admin").await.error(), "bad_request");
    assert_eq!(remove(&olive, "olive").await.status, 200);
    assert_eq!(server.shares(&ed, NOTE).await, pairs(&[("olive", "owner"), ("ed", "editor")]), "an owner can't be taken off");
}

#[tokio::test]
async fn a_changed_role_counts_at_once() {
    let server = Server::start().await;
    let (olive, ed) = (server.account("olive").await, server.account("ed").await);
    let (mac, doc, _) = shared_note(&server, &olive).await;
    server.share(&olive, NOTE, "ed", "editor").await;
    let live = Live::open(&server, &ed).await;
    let device = Device::open(&server, &ed).await;
    assert!(device.fetch(&doc).await);

    server.share(&olive, NOTE, "ed", "viewer").await;
    assert_eq!(live.notice("role").await["role"], "viewer");
    a_moment().await;
    device.type_at_start(&doc, "Late. ");
    a_moment().await;
    assert!(!mac.text(&doc).contains("Late."));
    // An editor again, what they typed meanwhile goes up.
    server.share(&olive, NOTE, "ed", "editor").await;
    until("the editor's change at the owner", async || mac.text(&doc).starts_with("Late. ")).await;
}

#[tokio::test]
async fn someone_taken_off_a_note_stops_syncing_it() {
    let server = Server::start().await;
    let (olive, vi) = (server.account("olive").await, server.account("vi").await);
    let (mac, doc, _) = shared_note(&server, &olive).await;
    server.share(&olive, NOTE, "vi", "editor").await;
    let live = Live::open(&server, &vi).await;
    let device = Device::open(&server, &vi).await;
    assert!(device.fetch(&doc).await);
    assert_eq!(server.call("DELETE", &format!("/api/notes/{NOTE}/shares/VI"), &olive.token, json!(null)).await.status, 200);
    assert_eq!(live.notice("removed").await["note"], NOTE);
    until("the device to be told", async || !device.has(&doc)).await;
    mac.type_at_start(&doc, "Secret. ");
    a_moment().await;
    assert!(server.notes(&vi).await.is_empty() && !device.has(&doc));
    // What it still has can't come back.
    device.put(&doc, document("text.shared"));
    until("the device to be refused", async || !device.has(&doc)).await;
}

#[tokio::test]
async fn make_owner_turns_the_old_owner_into_an_editor() {
    let server = Server::start().await;
    let (a, b) = (server.account("a").await, server.account("b").await);
    server.register(&a, NOTE).await;
    assert_eq!(server.share(&a, NOTE, "b", "owner").await.error(), "bad_request", "only someone who has it");
    server.share(&a, NOTE, "b", "viewer").await;
    let live = Live::open(&server, &b).await;
    assert_eq!(server.share(&a, NOTE, "b", "owner").await.status, 200);
    assert_eq!(live.notice("owner").await["owner"]["username"], "b");
    assert_eq!(server.shares(&b, NOTE).await, pairs(&[("a", "editor"), ("b", "owner")]));
    assert_eq!(server.share(&a, NOTE, "b", "viewer").await.error(), "not_owner");
}
