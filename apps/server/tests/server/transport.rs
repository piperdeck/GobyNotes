//! What reaches the server at all: plain HTTP, proxies, and requests that make no sense.

use crate::support::*;
use serde_json::{Value as Json, json};

#[tokio::test]
async fn info_needs_no_sign_in() {
    let server = Server::start().await;
    let info = server.get("/api/info", "").await;
    assert_eq!(info.status, 200);
    let mut keys: Vec<_> = info.json.as_object().unwrap().keys().cloned().collect();
    keys.sort();
    assert_eq!(keys, ["allowsHttp", "name", "protocols", "version"]);
    assert_eq!((&info.json["name"], &info.json["protocols"], &info.json["allowsHttp"]), (&json!("Test server"), &json!([4]), &json!(true)));
}

#[tokio::test]
async fn plain_http_is_refused_for_everything_but_info() {
    let server = Server::with(&[]).await;
    assert_eq!(server.get("/api/info", "").await.json["allowsHttp"], false);
    assert_eq!(server.call("POST", "/api/sessions", "", json!({})).await.error(), "https_required");
    assert_eq!(server.get("/admin", "").await.status, 403);
    assert!(Live::try_open(&server, "token").await.is_err());
    // Anybody can claim to be a proxy.
    let claimed = server.request("GET", "/api/me").header("x-forwarded-proto", "https").send().await.unwrap();
    assert_eq!(Reply::read(claimed).await.error(), "https_required");
}

#[tokio::test]
async fn https_through_a_trusted_proxy_is_fine() {
    for trusted in ["127.0.0.1,::1", "10.0.0.0/8, 127.0.0.0/8, ::1/128"] {
        let server = Server::with(&[("GOBY_TRUSTED_PROXIES", trusted)]).await;
        let me = async |proto| Reply::read(server.request("GET", "/api/me").header("x-forwarded-proto", proto).send().await.unwrap()).await;
        assert_eq!(me("https").await.error(), "signed_out", "it got as far as the token");
        assert_eq!(me("http").await.error(), "https_required");
    }
}

#[tokio::test]
async fn failed_sign_ins_count_against_the_address_the_proxy_gives() {
    let server = Server::with(&[("GOBY_TRUSTED_PROXIES", "127.0.0.1,::1")]).await;
    let sign_in = async |address: &str, n: u32| {
        let body = json!({ "username": format!("nobody{n}"), "password": "whatever-it-is", "deviceName": "x", "platform": "x" });
        // Only the last address is the proxy's own word; the ones before it are the client's.
        let request = server.request("POST", "/api/sessions").header("x-forwarded-proto", "https").header("x-forwarded-for", format!("9.9.9.9, {address}"));
        Reply::read(request.json(&body).send().await.unwrap()).await.status
    };
    for n in 0..30 { assert_eq!(sign_in("1.2.3.4", n).await, 401); }
    assert_eq!(sign_in("1.2.3.4", 30).await, 429);
    assert_eq!(sign_in("5.6.7.8", 31).await, 401, "another address isn't held up");
}

#[tokio::test]
async fn requests_that_make_no_sense_say_so() {
    let server = Server::start().await;
    let ann = server.account("ann").await;
    assert_eq!(server.get("/api/nothing", &ann.token).await.error(), "not_found");
    let wrong_method = server.call("PUT", "/api/me", &ann.token, json!({})).await;
    assert_eq!((wrong_method.status, wrong_method.error()), (405, "method_not_allowed"));
    assert_eq!(server.call("PUT", "/api/settings", &ann.token, json!([1])).await.status, 400);
    let not_json = server.request("PUT", "/api/settings").bearer_auth(&ann.token).body("{nonsense").send().await.unwrap();
    assert_eq!(Reply::read(not_json).await.error(), "bad_request");
    assert_eq!(server.call("POST", "/api/notes", &ann.token, Json::Null).await.status, 400);
}
