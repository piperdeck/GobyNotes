//! Registering, deleting and trashing notes, and what other devices hear of it.

use crate::support::device::object;
use crate::support::server::pairs;
use crate::support::*;
use automerge::ROOT;
use automerge::transaction::Transactable;
use serde_json::json;

const NOTE: &str = "11111111-1111-4111-8111-11111111111A";

#[tokio::test]
async fn registering_a_note_can_be_retried_by_its_owner_only() {
    let server = Server::start().await;
    let (sam, eve) = (server.account("sam").await, server.account("eve").await);
    let register = async |who: &Account, id: &str| server.call("POST", "/api/notes", &who.token, json!({ "id": id })).await;
    let (first, again) = (register(&sam, &NOTE.to_lowercase()).await, register(&sam, NOTE).await);
    assert_eq!((first.status, again.status), (201, 200));
    assert_eq!(first.json, again.json);
    assert_eq!((&first.json["id"], &first.json["role"], &first.json["owner"]["username"]), (&json!(NOTE), &json!("owner"), &json!("sam")));
    assert_eq!(register(&eve, NOTE).await.error(), "note_taken");
    assert_eq!(register(&eve, "not-a-uuid").await.error(), "bad_request");
}

#[tokio::test]
async fn a_notes_document_id_is_its_uuid_in_base58check() {
    let server = Server::start().await;
    let ann = server.account("ann").await;
    // As automerge-repo wrote them: devices have these saved.
    for id in ["00000000-0000-4000-8000-000000000004", "FFFFFFFF-FFFF-4FFF-8FFF-FFFFFFFFFFFF"] {
        assert_eq!(server.register(&ann, id).await["document"], base58check(&id.replace('-', "")));
    }
}

/// Worked out the long way round, to check the server's.
fn base58check(hex: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut bytes: Vec<u8> = (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap()).collect();
    let sum = Sha256::digest(Sha256::digest(&bytes));
    bytes.extend(&sum[..4]);
    let zeros = bytes.iter().take_while(|b| **b == 0).count();
    let mut out = Vec::new();
    while bytes.iter().any(|b| *b != 0) {
        let mut rest = 0u32;
        for b in bytes.iter_mut() { let n = rest * 256 + u32::from(*b); *b = (n / 58) as u8; rest = n % 58; }
        out.push(b"123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"[rest as usize]);
    }
    out.extend(std::iter::repeat_n(b'1', zeros));
    out.reverse();
    String::from_utf8(out).unwrap()
}

#[tokio::test]
async fn a_new_note_is_announced_once_its_document_has_arrived() {
    let server = Server::start().await;
    let mac = server.account("ann").await;
    let phone = server.second_device(&mac).await;
    let (on_mac, on_phone) = (Live::open(&server, &mac).await, Live::open(&server, &phone).await);
    let entry = server.register(&mac, NOTE).await;
    a_moment().await;
    assert!(!on_phone.has(|m| m["kind"] == "created"), "there's nothing to fetch yet");
    let doc = entry["document"].as_str().unwrap();
    let device = Device::open(&server, &mac).await;
    device.put(doc, document("text.shared"));
    assert_eq!(on_phone.notice("created").await["note"], NOTE);
    assert!(on_server(&server, &phone, doc).await.is_some());
    device.type_at_start(doc, "More. ");
    a_moment().await;
    assert!(!on_mac.has(|m| m["kind"] == "created"), "the device that made it isn't told");
}

#[tokio::test]
async fn someone_leaves_a_note_and_its_owner_deletes_it_for_everyone() {
    let server = Server::start().await;
    let (owner, sharee) = (server.account("owner").await, server.account("sharee").await);
    let entry = server.register(&owner, NOTE).await;
    let (doc, personal) = (entry["document"].as_str().unwrap(), entry["personalDocument"].as_str().unwrap());
    let mac = Device::open(&server, &owner).await;
    mac.put(doc, document("checklist.shared"));
    server.share(&owner, NOTE, "sharee", "editor").await;
    let (at_owner, at_sharee) = (Live::open(&server, &owner).await, Live::open(&server, &sharee).await);
    let theirs = server.get("/api/notes", &sharee.token).await.json[0]["personalDocument"].as_str().unwrap().to_string();
    let delete = async |who: &Account| server.call("DELETE", &format!("/api/notes/{}", NOTE.to_lowercase()), &who.token, json!(null)).await.status;
    let stored = |doc: &str| server.data.database().query_row("SELECT COUNT(*) FROM documents WHERE doc = ?", [doc], |r| r.get::<_, u32>(0)).unwrap() > 0;

    assert_eq!(delete(&sharee).await, 204);
    assert_eq!(at_owner.notice("left").await["user"]["username"], "sharee");
    assert_eq!(at_sharee.notice("removed").await["note"], NOTE);
    assert_eq!(server.shares(&owner, NOTE).await, pairs(&[("owner", "owner")]));
    assert!(!stored(&theirs) && stored(doc) && stored(personal), "only their personal document goes");
    assert_eq!(delete(&sharee).await, 204, "a retry works");

    server.share(&owner, NOTE, "sharee", "viewer").await;
    assert_eq!(delete(&owner).await, 204);
    assert_eq!(at_sharee.notice("deleted").await["by"]["username"], "owner");
    assert!(server.notes(&owner).await.is_empty() && server.notes(&sharee).await.is_empty());
    assert!(!stored(doc) && !stored(personal));
    until("the device syncing it to be told", async || !mac.has(doc)).await;
    assert_eq!(delete(&owner).await, 204, "a retry works");
}

#[tokio::test]
async fn everyone_hears_when_the_owner_trashes_or_restores_a_note() {
    let server = Server::start().await;
    let (owner, sharee) = (server.account("owner").await, server.account("sharee").await);
    let entry = server.register(&owner, NOTE).await;
    let doc = entry["document"].as_str().unwrap();
    let mac = Device::open(&server, &owner).await;
    mac.put(doc, document("text.shared"));
    server.share(&owner, NOTE, "sharee", "editor").await;
    let live = Live::open(&server, &sharee).await;
    mac.change(doc, |tx| { let props = object(tx, &ROOT, "props"); tx.put(&props, "trashedAt", "2026-12-03T10:00:00Z").unwrap() });
    let trashed = live.notice("trashed").await;
    assert_eq!((&trashed["note"], &trashed["by"]["username"]), (&json!(NOTE), &json!("owner")));
    assert!(!live.has(|m| m["kind"] == "restored"));
    mac.change(doc, |tx| { let props = object(tx, &ROOT, "props"); tx.delete(&props, "trashedAt").unwrap() });
    live.notice("restored").await;
}
