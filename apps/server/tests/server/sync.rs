//! `/api/ws`: documents between devices and the server, whatever happens to the connection.

use crate::support::*;
use automerge::{Automerge, ReadDoc, ROOT};
use tokio_tungstenite::tungstenite::Message as Frame;

const NOTE: &str = "00000000-0000-4000-8000-000000000004";

/// A registered note of `owner`'s: its documents' IDs, shared and personal.
async fn registered(server: &Server, owner: &Account, id: &str) -> (String, String) {
    let entry = server.register(owner, id).await;
    (entry["document"].as_str().unwrap().into(), entry["personalDocument"].as_str().unwrap().into())
}

fn heads(d: &Automerge) -> Vec<automerge::ChangeHash> { d.get_heads() }

#[tokio::test]
async fn a_note_goes_up_from_one_device_and_down_to_another() {
    let server = Server::start().await;
    let ann = server.account("ann").await;
    let (doc, personal) = registered(&server, &ann, NOTE).await;
    let mac = Device::open(&server, &ann).await;
    mac.put(&doc, document("objects.shared"));
    let phone = Device::open(&server, &server.second_device(&ann).await).await;
    until("the note on the phone", async || phone.fetch(&doc).await && phone.read(&doc, heads) == mac.read(&doc, heads)).await;

    // The empty personal document, whose one change says the server made it.
    assert!(phone.fetch(&personal).await);
    phone.read(&personal, |d| {
        let mut keys: Vec<_> = d.keys(&ROOT).collect();
        keys.sort();
        assert_eq!(keys, ["collapsed", "props"]);
        let changes = d.get_changes(&[]);
        assert_eq!((changes.len(), changes[0].message()), (1, Some(r#"{"server":true}"#)));
    });
    // Read with it, the note is what the Mac has, with the format's defaults for this person.
    let note = phone.read(&doc, |shared| phone_note(shared));
    let fixture = note_file("objects");
    for key in ["text", "links", "images", "stamps", "tags"] { assert_eq!(note.get(key), fixture.get(key), "{key}"); }

    phone.type_at_start(&doc, "From the phone. ");
    until("the phone's change on the Mac", async || mac.text(&doc).starts_with("From the phone. ")).await;
}

fn phone_note(shared: &Automerge) -> goby_core::note::Note { goby_core::sync::read(shared, None::<&Automerge>, None).unwrap() }

#[tokio::test]
async fn what_isnt_the_protocol_closes_the_connection() {
    let server = Server::start().await;
    let ann = server.account("ann").await;
    for nonsense in [Frame::text("hello"), Frame::binary(vec![1, 2, 3])] {
        let device = Device::open(&server, &ann).await;
        device.send(nonsense);
        assert_eq!(device.closed().await, 4400);
    }
}

#[tokio::test]
async fn a_message_that_doesnt_apply_is_dropped_and_the_rest_goes_on() {
    let server = Server::start().await;
    let ann = server.account("ann").await;
    let (doc, _) = registered(&server, &ann, NOTE).await;
    let device = Device::open(&server, &ann).await;
    let garbled = goby_core::protocol::Message::Sync { doc: doc.clone(), data: vec![9, 9, 9] };
    device.send(Frame::binary(garbled.encode()));
    device.put(&doc, document("text.shared"));
    until("the note on the server", async || on_server(&server, &ann, &doc).await.is_some()).await;
}

#[tokio::test]
async fn a_burst_of_changes_is_kept_and_holds_nothing_up() {
    let server = Server::start().await;
    let ann = server.account("ann").await;
    let (busy, _) = registered(&server, &ann, NOTE).await;
    let (other, _) = registered(&server, &ann, "88888888-8888-4888-8888-888888888888").await;
    let mac = Device::open(&server, &ann).await;
    mac.put(&busy, document("empty.shared"));
    for _ in 0..200 { mac.type_at_end(&busy, "x"); }
    mac.put(&other, document("text.shared"));
    until("the other note", async || on_server(&server, &ann, &other).await.is_some()).await;
    let arrived = async || on_server(&server, &ann, &busy).await.map(|d| heads(&d)) == Some(mac.read(&busy, heads));
    until("all 200 changes", arrived).await;
    // Folded into snapshots as it went, never leaving more than a snapshot and the chunks since.
    let chunks: u32 = server.data.database().query_row("SELECT COUNT(*) FROM documents WHERE doc = ?", [&busy], |r| r.get(0)).unwrap();
    assert!((1..=65).contains(&chunks), "{chunks} chunks");
}

#[tokio::test]
async fn a_device_cut_off_mid_edit_catches_up_both_ways() {
    let server = Server::start().await;
    let (a, b) = (server.account("a").await, server.account("b").await);
    let (doc, _) = registered(&server, &a, NOTE).await;
    let mac = Device::open(&server, &a).await;
    mac.put(&doc, document("text.shared"));
    server.share(&a, NOTE, "b", "editor").await;
    let phone = Device::open(&server, &b).await;
    assert!(phone.fetch(&doc).await);
    for i in 0..30 {
        mac.type_at_start(&doc, "a");
        phone.type_at_end(&doc, "b");
        if i == 10 { phone.cut(); }
        if i == 20 { phone.connect().await; }
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    let whole = |d: &Device| { let t = d.text(&doc); t.starts_with(&"a".repeat(30)) && t.ends_with(&"b".repeat(30)) };
    until("both to have everything", async || whole(&mac) && whole(&phone)).await;
    assert_eq!(mac.read(&doc, heads), phone.read(&doc, heads));
    assert_eq!(on_server(&server, &a, &doc).await.map(|d| heads(&d)), Some(mac.read(&doc, heads)));
}

#[tokio::test]
async fn everything_is_there_after_a_restart() {
    let server = Server::start().await;
    let ann = server.account("ann").await;
    let (doc, personal) = registered(&server, &ann, NOTE).await;
    let mac = Device::open(&server, &ann).await;
    mac.put(&doc, document("text.shared"));
    for _ in 0..70 { mac.type_at_end(&doc, "x"); }
    until("the note on the server", async || on_server(&server, &ann, &doc).await.map(|d| heads(&d)) == Some(mac.read(&doc, heads))).await;

    let data = server.stop().await;
    let server = Server::on(data, &[("GOBY_ALLOW_HTTP", "true")]).await;
    assert!(server.setup_link.is_none(), "it has accounts");
    let again = on_server(&server, &ann, &doc).await.expect("the token and the note still work");
    assert_eq!(heads(&again), mac.read(&doc, heads));
    assert!(on_server(&server, &ann, &personal).await.is_some());
}
