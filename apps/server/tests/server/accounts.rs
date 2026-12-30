//! Signing in, joining, profiles, devices and synced settings.

use crate::support::*;
use base64::prelude::*;
use serde_json::json;

#[tokio::test]
async fn wrong_passwords_are_refused_and_then_limited() {
    let server = Server::start().await;
    let ann = server.account("ann").await;
    for _ in 0..5 { assert_eq!(server.try_sign_in("ann", "wrong-password").await.error(), "wrong_password"); }
    let limited = server.try_sign_in("ANN", &ann.password).await;
    assert_eq!((limited.status, limited.error()), (429, "too_many_attempts"));
    assert!(limited.header("retry-after").parse::<u32>().unwrap() > 0);
    assert!(limited.json["retryAfter"].as_u64().unwrap() > 0);
    // Somebody who isn't there looks like somebody whose password is wrong.
    assert_eq!(server.try_sign_in("nobody", "whatever-it-is").await.error(), "wrong_password");
}

#[tokio::test]
async fn guesses_sent_at_once_or_from_a_signed_in_device_are_limited_too() {
    let server = Server::start().await;
    let ann = server.account("ann").await;
    let guesses = futures::future::join_all((0..20).map(|_| server.try_sign_in("ann", "wrong-password"))).await;
    assert_eq!(guesses.iter().filter(|r| r.error() == "wrong_password").count(), 5);
    let bea = server.account("bea").await;
    let change = |current: String| server.call("POST", "/api/password", &bea.token, json!({ "current": current, "new": "another-password" }));
    for _ in 0..5 { assert_eq!(change("wrong-password".into()).await.error(), "wrong_password"); }
    assert_eq!(change(bea.password.clone()).await.error(), "too_many_attempts");
    assert_eq!(server.get("/api/me", &ann.token).await.status, 200, "devices already signed in go on");
}

#[tokio::test]
async fn signing_in_works_whatever_the_names_case() {
    let server = Server::start().await;
    let ann = server.account("Ann").await;
    let reply = server.try_sign_in("aNN", &ann.password).await;
    assert_eq!((reply.status, &reply.json["user"]["username"]), (201, &json!("Ann")));
    assert_eq!(reply.json["device"]["current"], true);
}

#[tokio::test]
async fn an_app_on_another_protocol_is_told_what_to_update() {
    let server = Server::start().await;
    let ann = server.account("ann").await;
    for (protocol, error) in [(0, "app_too_old"), (3, "app_too_old"), (9, "server_too_old")] {
        let reply = server.call("POST", "/api/sessions", "", json!({ "username": "ann", "password": ann.password, "deviceName": "Old Mac", "platform": "macOS", "protocol": protocol })).await;
        assert_eq!((reply.status, reply.error(), &reply.json["protocols"]), (426, error, &json!([4])));
    }
}

#[tokio::test]
async fn everything_else_needs_a_token() {
    let server = Server::start().await;
    for path in ["/api/me", "/api/notes", "/api/devices", "/api/settings", "/api/users?query=a", "/api/users/root/photo", "/api/notes/x/shares", "/api/images/x.png"] {
        for token in ["", "not-a-token"] { assert_eq!(server.get(path, token).await.error(), "signed_out", "{path}"); }
    }
}

#[tokio::test]
async fn profiles_can_be_changed_and_seen_by_others() {
    let server = Server::start().await;
    let (prof, other) = (server.account("prof").await, server.account("other").await);
    let me = server.get("/api/me", &prof.token).await.json;
    assert_eq!((&me["username"], &me["displayName"], &me["admin"], &me["quota"], &me["photo"], &me["mustChangePassword"]),
        (&json!("prof"), &json!("PROF"), &json!(false), &json!(null), &json!(null), &json!(false)));

    let png = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0x0d]; // the start of one is enough to be one
    let changed = server.call("PATCH", "/api/me", &prof.token, json!({ "displayName": " Pat ", "color": "#12a594", "photo": BASE64_STANDARD.encode(png) })).await.json;
    assert_eq!((&changed["displayName"], &changed["color"]), (&json!("Pat"), &json!("#12A594")));
    let photo = server.get(changed["photo"].as_str().unwrap(), &other.token).await;
    assert_eq!((photo.header("content-type"), &photo.bytes[..]), ("image/png", &png[..]));
    let head = server.call("HEAD", changed["photo"].as_str().unwrap(), &other.token, json!(null)).await;
    assert_eq!((head.status, head.bytes.len()), (200, 0));

    for bad in [json!({ "photo": BASE64_STANDARD.encode("<svg/>") }), json!({ "photo": 7 }), json!({ "color": "red" }), json!({ "displayName": "  " }), json!({ "displayName": "x".repeat(101) })] {
        assert_eq!(server.call("PATCH", "/api/me", &prof.token, bad.clone()).await.error(), "bad_request", "{bad}");
    }
    assert_eq!(server.call("PATCH", "/api/me", &prof.token, json!({ "photo": null })).await.json["photo"], json!(null));
}

#[tokio::test]
async fn people_are_found_by_either_name_and_wildcards_find_nobody() {
    let server = Server::start().await;
    let ann = server.account("ann").await;
    server.call("PATCH", "/api/me", &ann.token, json!({ "displayName": "Zoë" })).await;
    let found = async |query: &str| -> Vec<String> {
        server.get(&format!("/api/users?query={query}"), &ann.token).await.json.as_array().unwrap().iter().map(|u| u["username"].as_str().unwrap().into()).collect()
    };
    assert_eq!(found("AN").await, ["ann"]);
    assert_eq!(found("zo").await, ["ann"]);
    for nobody in ["", "%25", "_", "%5C", "nobody"] { assert!(found(nobody).await.is_empty(), "{nobody}"); }
}

#[tokio::test]
async fn changing_the_password_needs_the_current_one() {
    let server = Server::start().await;
    let ann = server.account("ann").await;
    let change = async |current: &str, new: &str| server.call("POST", "/api/password", &ann.token, json!({ "current": current, "new": new })).await;
    assert_eq!(change("nope", "a-new-password").await.error(), "wrong_password");
    assert_eq!(change(&ann.password, "short").await.error(), "bad_request");
    assert_eq!(change(&ann.password, "a-new-password").await.status, 200);
    assert_eq!(server.try_sign_in("ann", &ann.password).await.status, 401);
    assert_eq!(server.try_sign_in("ann", "a-new-password").await.status, 201);
}

#[tokio::test]
async fn a_temporary_password_has_to_be_changed_first() {
    let server = Server::start().await;
    let made = server.admin().await.send("/admin/users", &[("username", "temp"), ("displayName", "Temp"), ("password", "temporary-pw")]).await;
    assert_eq!(made.status, 303);
    let signed_in = server.try_sign_in("temp", "temporary-pw").await;
    let token = signed_in.json["token"].as_str().unwrap();
    assert_eq!(server.get("/api/me", token).await.json["mustChangePassword"], true);
    assert_eq!(server.get("/api/notes", token).await.error(), "password_change_required");
    assert!(Live::try_open(&server, token).await.is_err());
    assert_eq!(server.call("POST", "/api/password", token, json!({ "current": "temporary-pw", "new": "their-own-password" })).await.status, 200);
    assert_eq!(server.get("/api/notes", token).await.status, 200);
    assert!(Live::try_open(&server, token).await.is_ok());
}

#[tokio::test]
async fn an_invite_works_once() {
    let server = Server::start().await;
    server.account("Taken").await;
    let code = server.admin().await.invite().await;
    let join = async |code: &str, username: &str, password: &str| {
        server.call("POST", &format!("/api/invites/{code}/accept"), "", json!({ "username": username, "displayName": "New", "password": password, "deviceName": "x", "platform": "Android" })).await
    };
    assert_eq!(join(&code, "taken", "long-enough-pw").await.error(), "username_taken");
    assert_eq!(join(&code, "bad name", "long-enough-pw").await.error(), "bad_request");
    assert_eq!(join(&code, "newbie", "short").await.error(), "bad_request");
    let joined = join(&code.to_lowercase(), "newbie", "long-enough-pw").await;
    assert_eq!((joined.status, &joined.json["user"]["username"]), (201, &json!("newbie")));
    for used in [code.as_str(), "NOPE-NOPE"] { assert_eq!(join(used, "another", "long-enough-pw").await.error(), "invite_invalid"); }
}

#[tokio::test]
async fn devices_are_listed_renamed_and_signed_out() {
    let server = Server::start().await;
    let (mac, stranger) = (server.account("dev").await, server.account("stranger").await);
    let phone = server.second_device(&mac).await;
    let list = server.get("/api/devices", &mac.token).await.json;
    let seen: Vec<_> = list.as_array().unwrap().iter().map(|d| (d["name"].as_str().unwrap(), d["current"].as_bool().unwrap(), d["protocol"].as_i64())).collect();
    assert_eq!(seen, [("dev's Mac", true, Some(4)), ("dev's Pixel", false, None)]);
    let renamed = server.call("PATCH", "/api/devices/current", &phone.token, json!({ "name": "Pixel 8 Pro", "appVersion": "1.0", "protocol": 4 })).await.json;
    assert_eq!((&renamed["name"], &renamed["appVersion"], &renamed["protocol"]), (&json!("Pixel 8 Pro"), &json!("1.0"), &json!(4)));

    let sign_out = async |token: &str| server.call("DELETE", &format!("/api/devices/{}", phone.device), token, json!(null)).await.status;
    assert_eq!(sign_out(&stranger.token).await, 404);
    assert_eq!(sign_out(&mac.token).await, 204);
    assert_eq!(server.get("/api/me", &phone.token).await.error(), "signed_out");
}

#[tokio::test]
async fn signing_out_closes_a_devices_sockets() {
    let server = Server::start().await;
    let ann = server.account("ann").await;
    let (live, device) = (Live::open(&server, &ann).await, Device::open(&server, &ann).await);
    assert_eq!(server.call("DELETE", "/api/devices/current", &ann.token, json!(null)).await.status, 204);
    assert_eq!((live.closed().await, device.closed().await), (4001, 4001));
    assert!(live.has(|m| m["kind"] == "signedOut"), "it's told why first");
    assert!(Live::try_open(&server, &ann.token).await.is_err());
}

#[tokio::test]
async fn settings_merge_key_by_key_and_other_devices_hear() {
    let server = Server::start().await;
    let mac = server.account("ann").await;
    let phone = server.second_device(&mac).await;
    let (on_mac, on_phone) = (Live::open(&server, &mac).await, Live::open(&server, &phone).await);
    let first = json!({ "defaultColor": "mint", "spellChecking": true, "defaultFontSize": 14.5 });
    assert_eq!(server.call("PUT", "/api/settings", &mac.token, first.clone()).await.json, first);
    on_phone.notice("settings").await;
    assert!(!on_mac.has(|m| m["kind"] == "settings"), "the device that changed them isn't told");
    let merged = json!({ "defaultColor": "mint", "defaultFontSize": 14.5, "widgetAliases": { "sum": "s" } });
    assert_eq!(server.call("PUT", "/api/settings", &phone.token, json!({ "spellChecking": null, "widgetAliases": { "sum": "s" } })).await.json, merged);
    assert_eq!(server.get("/api/settings", &mac.token).await.json, merged);
}
