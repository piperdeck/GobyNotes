//! Presence on `/api/live`: who's in a note, with their cursors. (Notices are tested with what they tell of.)

use crate::support::*;
use serde_json::{Value as Json, json};

const NOTE: &str = "66666666-6666-4666-8666-66666666666A";

fn presence_of(name: &str) -> impl Fn(&Json) -> bool { move |m| m["type"] == "presence" && m["user"]["username"] == name }

#[tokio::test]
async fn presence_reaches_the_others_in_the_note_and_only_them() {
    let server = Server::start().await;
    let (a, b, outsider) = (server.account("a").await, server.account("b").await, server.account("x").await);
    server.register(&a, NOTE).await;
    server.share(&a, NOTE, "b", "viewer").await;
    let (at_a, at_b, at_x) = (Live::open(&server, &a).await, Live::open(&server, &b).await, Live::open(&server, &outsider).await);
    at_a.say(json!({ "type": "presence", "note": NOTE, "ranges": [[3, 0]] }));
    at_x.say(json!({ "type": "presence", "note": NOTE, "ranges": [[1, 0]] }));
    a_moment().await;
    assert!(!at_b.has(|m| m["type"] == "presence"), "b isn't in the note yet");

    let hash = "ab".repeat(32);
    at_b.say(json!({ "type": "presence", "note": NOTE.to_lowercase(), "ranges": [[5, 2], [-1, 0], "no", [1.5, 0], [7, 0, 9]], "version": [hash, "not a hash"], "extra": 1 }));
    until("b's presence at a", async || at_a.has(presence_of("b"))).await;
    let seen = at_a.find(presence_of("b")).unwrap();
    assert_eq!((&seen["note"], &seen["ranges"], &seen["version"]), (&json!(NOTE), &json!([[5, 2], [7, 0]]), &json!([hash])), "only what makes sense goes on");
    assert_eq!((&seen["device"]["name"], &seen["device"]["platform"], &seen["extra"]), (&json!("b's Mac"), &json!("macOS"), &Json::Null));
    until("b to see a, who was there first", async || at_b.find(presence_of("a")).is_some_and(|m| m["ranges"] == json!([[3, 0]]))).await;
    assert!(!at_a.has(presence_of("x")) && !at_x.has(|m| m["type"] == "presence"), "the outsider is ignored");

    at_b.say(json!({ "type": "leave", "note": NOTE }));
    until("b to leave", async || at_a.has(|m| m["type"] == "left" && m["note"] == NOTE && m["device"] == b.device.as_str())).await;
}

#[tokio::test]
async fn a_device_leaves_when_its_socket_closes_or_its_share_goes() {
    let server = Server::start().await;
    let (a, b, c) = (server.account("a").await, server.account("b").await, server.account("c").await);
    server.register(&a, NOTE).await;
    for name in ["b", "c"] { server.share(&a, NOTE, name, "viewer").await; }
    let (at_a, at_b, at_c) = (Live::open(&server, &a).await, Live::open(&server, &b).await, Live::open(&server, &c).await);
    for live in [&at_a, &at_b, &at_c] { live.say(json!({ "type": "presence", "note": NOTE, "ranges": [] })); }
    until("both at a", async || at_a.has(presence_of("b")) && at_a.has(presence_of("c"))).await;
    let left = |device: &str| { let device = device.to_string(); at_a.has(move |m| m["type"] == "left" && m["device"] == device.as_str()) };
    at_b.close();
    until("b to leave", async || left(&b.device)).await;
    server.call("DELETE", &format!("/api/notes/{NOTE}/shares/c"), &a.token, json!(null)).await;
    until("c to leave", async || left(&c.device)).await;
}

#[tokio::test]
async fn nonsense_is_ignored() {
    let server = Server::start().await;
    let ann = server.account("ann").await;
    let live = Live::open(&server, &ann).await;
    for nonsense in [json!(null), json!([1]), json!({ "type": "presence" }), json!({ "type": "presence", "note": 7 }), json!({ "type": "leave" }), json!({ "type": "what" })] { live.say(nonsense); }
    server.call("PUT", "/api/settings", &server.second_device(&ann).await.token, json!({ "a": 1 })).await;
    live.notice("settings").await;
}
