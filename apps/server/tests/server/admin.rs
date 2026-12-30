//! The admin panel, in a browser.

use crate::support::browser::{between, text};
use crate::support::server::pairs;
use crate::support::*;
use serde_json::json;

const NOTE: &str = "55555555-5555-4555-8555-555555555555";

#[tokio::test]
async fn the_setup_link_makes_the_first_account_once() {
    let server = Server::start().await;
    let link = server.setup_link.clone().unwrap();
    let fill = async |path: &str, password: &str| Browser::form(&server, path, "", &[("username", "first"), ("displayName", "First"), ("password", password)]).await;
    assert_eq!(fill("/admin/setup/not-the-token", "long-enough-pw").await.status, 404);
    let too_short = fill(&link, "short").await;
    assert_eq!(too_short.status, 200);
    assert!(text(&too_short).contains("at least 10 characters"));
    let made = fill(&link, "long-enough-pw").await;
    assert_eq!((made.status, made.header("location")), (303, "/admin"));
    let cookie = made.header("set-cookie");
    for part in ["HttpOnly", "SameSite=Strict", "Path=/admin"] { assert!(cookie.contains(part), "{cookie}"); }
    assert!(!cookie.contains("Secure"), "over plain HTTP, the browser wouldn't keep it");
    assert_eq!(fill(&link, "long-enough-pw").await.status, 404);
    assert_eq!(server.request("GET", &link).send().await.unwrap().status(), 404);
    assert_eq!(server.try_sign_in("first", "long-enough-pw").await.json["user"]["admin"], true);
}

#[tokio::test]
async fn only_admins_get_in_and_forms_need_their_token() {
    let server = Server::start().await;
    let ann = server.account("ann").await;
    let root = server.admin().await;
    assert!(root.page("/admin").await.contains("Sign out root"));
    assert_eq!(Browser::sign_in(&server, "ann", &ann.password).await.err().unwrap().status, 403);
    assert_eq!(Browser::sign_in(&server, "root", "wrong-password").await.err().unwrap().status, 401);
    let signed_out = server.request("GET", "/admin").send().await.unwrap();
    let policy = signed_out.headers()["content-security-policy"].to_str().unwrap().to_string();
    assert!(policy.contains("default-src 'none'") && policy.contains("frame-ancestors 'none'"));
    let page = signed_out.text().await.unwrap();
    assert!(page.contains("Sign In") && !page.contains("ann"));

    let user = root.user("ann").await.unwrap();
    let lock = format!("{user}/lock");
    assert_eq!(Browser::form(&server, &lock, &root.cookie, &[]).await.status, 403, "no CSRF token");
    assert_eq!(Browser::form(&server, &lock, &root.cookie, &[("csrf", "made-up")]).await.status, 403);
    assert_eq!(Browser::form(&server, &lock, "", &[]).await.header("location"), "/admin", "not signed in");
    let another = Browser::sign_in(&server, "ROOT", "root-password").await.ok().unwrap();
    let page = another.page("/admin").await;
    let theirs = between(&page, r#"name="csrf" value=""#, "\"").unwrap();
    assert_eq!(Browser::form(&server, &lock, &root.cookie, &[("csrf", theirs)]).await.status, 403, "another session's token");
    assert_eq!(server.get("/api/me", &ann.token).await.status, 200, "nobody was locked");

    another.send("/admin/logout", &[]).await;
    assert!(!another.page("/admin").await.contains("Sign out"));
}

#[tokio::test]
async fn the_panel_escapes_what_people_call_themselves() {
    let server = Server::start().await;
    let ann = server.account("ann").await;
    server.call("PATCH", "/api/me", &ann.token, json!({ "displayName": "<script>'x'&" })).await;
    let page = server.admin().await.page("/admin").await;
    assert!(page.contains("&lt;script&gt;&#39;x&#39;&amp;") && !page.contains("<script>"));
}

#[tokio::test]
async fn a_user_can_be_made_reset_and_have_devices_signed_out() {
    let server = Server::start().await;
    let root = server.admin().await;
    let make = async |name: &str, password: &str| root.send("/admin/users", &[("username", name), ("displayName", "New"), ("password", password)]).await;
    assert_eq!(make("newbie", "temporary-pw").await.status, 303);
    assert_eq!(make("Newbie", "temporary-pw").await.status, 409);
    assert_eq!(make("bad name", "temporary-pw").await.status, 400);
    assert_eq!(make("another", "short").await.status, 400);

    let ann = server.account("ann").await;
    let page = root.page(&root.user("ann").await.unwrap()).await;
    assert!(page.contains("ann&#39;s Mac") && page.contains("macOS"));
    let reset = root.act("ann", "reset-password", &[]).await;
    let password = reset.header("location").split_once("?password=").unwrap().1.to_string();
    assert_eq!(server.get("/api/me", &ann.token).await.error(), "signed_out");
    assert_eq!(server.try_sign_in("ann", &ann.password).await.status, 401);
    let signed_in = server.try_sign_in("ann", &password).await;
    assert_eq!(signed_in.json["user"]["mustChangePassword"], true);

    let device = signed_in.json["device"]["id"].as_str().unwrap();
    root.send(&format!("/admin/devices/{device}/sign-out"), &[]).await;
    assert_eq!(server.get("/api/me", signed_in.json["token"].as_str().unwrap()).await.error(), "signed_out");
}

#[tokio::test]
async fn a_locked_account_is_signed_out_until_its_unlocked() {
    let server = Server::start().await;
    let (ann, bea) = (server.account("ann").await, server.account("bea").await);
    let entry = server.register(&ann, NOTE).await;
    let doc = entry["document"].as_str().unwrap();
    let mac = Device::open(&server, &ann).await;
    mac.put(doc, document("text.shared"));
    server.share(&ann, NOTE, "bea", "editor").await;
    let live = Live::open(&server, &ann).await;
    let root = server.admin().await;

    assert_eq!(root.act("root", "lock", &[]).await.status, 400, "not yourself");
    assert_eq!(root.act("ann", "lock", &[("until", "2001-01-01")]).await.status, 400);
    assert_eq!(root.act("ann", "lock", &[("until", "2999-01-01")]).await.status, 303);
    assert_eq!((live.closed().await, mac.closed().await), (4001, 4001));
    let refused = server.try_sign_in("ann", &ann.password).await;
    assert_eq!((refused.status, refused.error()), (403, "locked"));
    assert!(root.page("/admin").await.contains("Locked until"));
    assert!(on_server(&server, &bea, doc).await.is_some(), "a note they share stays usable");
    root.act("ann", "unlock", &[]).await;
    assert_eq!(server.try_sign_in("ann", &ann.password).await.status, 201);
}

#[tokio::test]
async fn theres_always_an_admin() {
    let server = Server::start().await;
    let ann = server.account("ann").await;
    let root = server.admin().await;
    assert_eq!(root.act("root", "admin", &[("admin", "0")]).await.status, 409);
    assert_eq!(root.act("root", "delete", &[("confirm", "root")]).await.status, 409);
    assert_eq!(root.act("ann", "admin", &[("admin", "1")]).await.status, 303);
    let theirs = Browser::sign_in(&server, "ann", &ann.password).await.ok().unwrap();
    assert_eq!(theirs.act("root", "admin", &[("admin", "0")]).await.status, 303);
    assert!(!root.page("/admin").await.contains("Sign out"), "an admin no more, at once");
}

#[tokio::test]
async fn invites_are_listed_and_cancelled() {
    let server = Server::start().await;
    let root = server.admin().await;
    let code = root.invite().await;
    assert!(root.page("/admin").await.contains(&code));
    root.send(&format!("/admin/invites/{code}/cancel"), &[]).await;
    assert!(!root.page("/admin").await.contains(&code));
    let join = json!({ "username": "late", "displayName": "Late", "password": "long-enough-pw", "deviceName": "x", "platform": "x" });
    assert_eq!(server.call("POST", &format!("/api/invites/{code}/accept"), "", join).await.error(), "invite_invalid");
}

#[tokio::test]
async fn a_deleted_users_notes_go_to_whoever_they_shared_them_with_first() {
    let server = Server::start().await;
    let (gone, first, second) = (server.account("gone").await, server.account("first").await, server.account("second").await);
    let alone = "77777777-7777-4777-8777-777777777777";
    let mac = Device::open(&server, &gone).await;
    for (id, name) in [(NOTE, "text"), (alone, "checklist")] {
        let entry = server.register(&gone, id).await;
        let doc = entry["document"].as_str().unwrap();
        mac.put(doc, document(&format!("{name}.shared")));
        until("the note on the server", async || on_server(&server, &gone, doc).await.is_some()).await;
    }
    server.share(&gone, NOTE, "first", "viewer").await;
    // `shared_at` has seconds, and whoever was first is by that.
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    server.share(&gone, NOTE, "second", "editor").await;
    let (live, root) = (Live::open(&server, &first).await, server.admin().await);
    let heir = Device::open(&server, &first).await;
    let entry = server.get("/api/notes", &first.token).await.json[0].clone();
    let doc = entry["document"].as_str().unwrap();
    assert!(heir.fetch(doc).await);

    assert_eq!(root.act("gone", "delete", &[("confirm", "someone else")]).await.status, 400);
    assert_eq!(root.act("gone", "delete", &[("confirm", "GONE")]).await.status, 303);
    assert_eq!(live.notice("owner").await["owner"]["username"], "first");
    assert_eq!(server.shares(&second, NOTE).await, pairs(&[("first", "owner"), ("second", "editor")]));
    assert_eq!(server.try_sign_in("gone", &gone.password).await.status, 401);
    assert_eq!(server.get("/api/me", &gone.token).await.error(), "signed_out");

    // Only able to look at it before, on a device that's been connected all along.
    heir.type_at_start(doc, "Mine now. ");
    let stored = async || on_server(&server, &second, doc).await.is_some_and(|d| goby_core::sync::document_text(&d).unwrap().starts_with("Mine now. "));
    until("the new owner's change on the server", stored).await;

    // The one nobody else had is an orphan, which an admin gives to someone or deletes.
    let page = root.page("/admin").await;
    let title = note_file("checklist")["text"].as_str().unwrap().lines().next().unwrap().to_string();
    assert!(page.contains(&format!("/admin/notes/{alone}/assign")) && page.contains(&title), "{title} is listed");
    root.send(&format!("/admin/notes/{alone}/assign"), &[("username", "first")]).await;
    let given = live.notice("shared").await;
    assert_eq!((&given["note"], &given["role"], &given["by"]), (&json!(alone), &json!("owner"), &json!(null)));
    assert!(server.notes(&first).await.contains(&(alone.into(), "owner".into())));
    assert_eq!(root.send(&format!("/admin/notes/{alone}/assign"), &[("username", "second")]).await.status, 404, "it isn't one now");
    root.send(&format!("/admin/notes/{NOTE}/delete"), &[]).await;
    assert_eq!(server.notes(&second).await, pairs(&[(NOTE, "editor")]), "nor can it delete what someone owns");
}
