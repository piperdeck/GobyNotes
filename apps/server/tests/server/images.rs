//! Images: what's taken, who can have one, and quotas.

use crate::support::*;
use automerge::{AutoCommit, Automerge};
use serde_json::{Value as Json, json};
use sha2::{Digest, Sha256};

const NOTE: &str = "AAAAAAAA-0000-4000-8000-000000000001";

fn name(data: &[u8], extension: &str) -> String {
    let hash: String = Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect();
    format!("{}.{extension}", &hash[..32])
}

async fn upload(server: &Server, account: &Account, name: &str, data: &[u8]) -> Reply {
    Reply::read(server.request("PUT", &format!("/api/images/{name}")).bearer_auth(&account.token).body(data.to_vec()).send().await.unwrap()).await
}

#[tokio::test]
async fn an_images_name_is_its_hash_and_its_size_is_limited() {
    let server = Server::with(&[("GOBY_ALLOW_HTTP", "1"), ("GOBY_MAX_IMAGE_MB", "1")]).await;
    let ann = server.account("ann").await;
    let data = b"GIF89a, or close enough for a test";
    let gif = name(data, "gif");
    assert_eq!(upload(&server, &ann, &format!("{}.gif", "0".repeat(32)), data).await.error(), "hash_mismatch");
    for bad in [name(data, "exe"), "x.gif".into(), gif.to_uppercase()] { assert_eq!(upload(&server, &ann, &bad, data).await.error(), "bad_name", "{bad}"); }
    assert_eq!(upload(&server, &ann, "..%2F..%2Fetc.gif", data).await.error(), "bad_name");
    assert_eq!(upload(&server, &ann, &gif, data).await.status, 201);
    assert_eq!(upload(&server, &ann, &gif, data).await.status, 204, "it has it already");
    let big = vec![0; 1024 * 1024 + 1];
    assert_eq!(upload(&server, &ann, &name(&big, "png"), &big).await.error(), "too_large");
    // Refused before it's all sent, and still told why.
    let huge = vec![0; 20 * 1024 * 1024];
    assert_eq!(upload(&server, &ann, &name(&huge, "png"), &huge).await.error(), "too_large");
    assert_eq!(upload(&server, &ann, "x.png", &huge).await.error(), "bad_name");
    let largest = &big[1..];
    assert_eq!(upload(&server, &ann, &name(largest, "png"), largest).await.status, 201);

    let got = server.get(&format!("/api/images/{gif}"), &ann.token).await;
    assert_eq!((got.status, got.header("content-type"), &got.bytes[..]), (200, "image/gif", &data[..]));
    assert_eq!((got.header("x-content-type-options"), got.header("content-security-policy")), ("nosniff", "default-src 'none'"));
    let head = server.call("HEAD", &format!("/api/images/{gif}"), &ann.token, json!(null)).await;
    assert_eq!((head.status, head.bytes.len()), (200, 0));
    assert!(!server.data.path().join("images").join(format!("{gif}.part")).exists());
}

#[tokio::test]
async fn whoever_can_see_a_note_can_have_its_images() {
    let server = Server::start().await;
    let (owner, sharee, stranger) = (server.account("owner").await, server.account("sharee").await, server.account("stranger").await);
    let mac = Device::open(&server, &owner).await;
    // Each place an image can be: in the note's text, in a table's cell, and in a checklist widget.
    for (n, fixture) in ["objects", "table", "checklist-widget"].into_iter().enumerate() {
        let data = format!("an image in {fixture}");
        let image = name(data.as_bytes(), "png");
        assert_eq!(upload(&server, &owner, &image, data.as_bytes()).await.status, 201);
        let path = format!("/api/images/{image}");
        let gets = async |who: &Account| server.get(&path, &who.token).await.status == 200;

        let id = format!("AAAAAAAA-0000-4000-8000-00000000000{n}");
        let entry = server.register(&owner, &id).await;
        let doc = entry["document"].as_str().unwrap();
        server.share(&owner, &id, "sharee", "viewer").await;
        let before = document(&format!("{fixture}.shared"));
        mac.put(doc, before.clone());
        until("the note on the server", async || on_server(&server, &sharee, doc).await.is_some()).await;
        assert!(!gets(&sharee).await, "{fixture}: no note uses it yet");

        mac.put(doc, saved(&before, &with_image(&note_file(fixture), &image)));
        until(&format!("the image in {fixture}"), async || gets(&sharee).await).await;
        assert!(!gets(&stranger).await);

        mac.put(doc, saved(&mac.read(doc, |d| d.clone()), &note_file(fixture)));
        until(&format!("the image to go from {fixture}"), async || !gets(&sharee).await).await;
        assert!(gets(&owner).await, "whoever uploaded it still has it");
    }
}

/// A note's JSON with every image in it this one.
fn with_image(note: &Json, image: &str) -> Json {
    match note {
        Json::Object(o) => o.iter().map(|(k, v)| (k.clone(), if k == "file" { image.into() } else { with_image(v, image) })).collect(),
        Json::Array(a) => a.iter().map(|v| with_image(v, image)).collect(),
        other => other.clone(),
    }
}

/// A note's shared document with the note saved into it, as an app does.
fn saved(document: &Automerge, note: &Json) -> Automerge {
    let mut shared = AutoCommit::load(&document.save()).unwrap();
    let mut personal = goby_core::sync::new_personal_document();
    goby_core::sync::save(note.as_object().unwrap(), &mut shared, &mut personal, true, "", 0).unwrap();
    Automerge::load(&shared.save()).unwrap()
}

#[tokio::test]
async fn a_quota_stops_images_and_not_notes() {
    let server = Server::start().await;
    let ann = server.account("ann").await;
    // The smallest the panel can set to: 0.00000001 GB is 11 bytes.
    assert_eq!(server.admin().await.act("ann", "quota", &[("gb", "0.00000001")]).await.status, 303);
    let data = b"more than eleven bytes of image";
    assert_eq!(upload(&server, &ann, &name(data, "png"), data).await.error(), "storage_full");
    assert_eq!(server.get("/api/me", &ann.token).await.json["quota"], 11);
    let entry = server.register(&ann, NOTE).await;
    let mac = Device::open(&server, &ann).await;
    let doc = entry["document"].as_str().unwrap();
    mac.put(doc, document("text.shared"));
    until("the note to be stored anyway", async || on_server(&server, &ann, doc).await.is_some()).await;
    assert!(server.get("/api/me", &ann.token).await.json["used"].as_u64().unwrap() > 11);
}

#[tokio::test]
async fn a_device_is_told_which_images_the_server_does_not_have() {
    let server = Server::start().await;
    let ann = server.account("ann").await;
    let (here, other) = (name(b"image", "png"), format!("{}.png", "0".repeat(32)));
    assert_eq!(upload(&server, &ann, &here, b"image").await.status, 201);
    let ask = async |token: &str, names: Json| server.call("POST", "/api/images/missing", token, json!({ "names": names })).await;
    assert_eq!(ask(&ann.token, json!([here, other])).await.json, json!([other]));
    for bad in [json!(1), json!([here, 1])] { assert_eq!(ask(&ann.token, bad).await.status, 400); }
    assert_eq!(ask("", json!([])).await.status, 401);
}
