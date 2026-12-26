//! Signing in, joining with an invite, profiles, devices and synced settings.

use super::{AnySignedIn, SignedIn};
use crate::config::PROTOCOLS;
use crate::http::{HttpError, JSON_LIMIT, Origin, done, json_body, ok, reply, text};
use crate::passwords;
use crate::server::{App, NotSignedIn, Server, Shared, Signed};
use crate::store::{Device, NewDevice, NewUser, User};
use axum::extract::{Path, Query, Request, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post};
use axum::{Extension, Router};
use base64::prelude::*;
use serde_json::{Map, Value as Json, json};
use std::collections::HashMap;

type Result<T = Response> = std::result::Result<T, HttpError>;

pub fn routes() -> Router<Shared> {
    Router::new()
        .route("/api/sessions", post(sign_in))
        .route("/api/invites/{code}/accept", post(accept_invite))
        .route("/api/me", get(me).patch(change_me))
        .route("/api/password", post(change_password))
        .route("/api/users", get(search))
        .route("/api/users/{username}/photo", get(photo))
        .route("/api/devices", get(devices))
        .route("/api/devices/{id}", patch(change_device).delete(sign_out))
        .route("/api/settings", get(settings).put(change_settings))
}

fn me_json(app: &App, server: &Server, user: &User) -> Result<Json> {
    let mut me = server.profile(user);
    me["admin"] = user.admin.into();
    me["mustChangePassword"] = user.must_change_password.into();
    me["quota"] = app.quota(user).into();
    me["used"] = server.store.usage(user.id)?.into();
    Ok(me)
}

fn device_json(d: &Device, current: &Device) -> Json {
    json!({ "id": d.id, "name": d.name, "platform": d.platform, "appVersion": d.app_version, "protocol": d.protocol, "lastSeen": d.last_seen, "current": d.id == current.id })
}

/// What an app says of itself and its device to sign in. One this server can't talk to is told which needs updating.
fn new_device(body: &Map<String, Json>) -> Result<NewDevice> {
    // An app from before protocols were numbered doesn't say.
    let protocol = body.get("protocol").map(|p| p.as_i64().unwrap_or(0));
    if let Some(p) = protocol.filter(|p| !PROTOCOLS.contains(p)) {
        let (code, message) = if p < PROTOCOLS[0] { ("app_too_old", "Update Goby to keep syncing.") } else { ("server_too_old", "The server needs updating.") };
        return Err(HttpError::new(StatusCode::UPGRADE_REQUIRED, code, message).with("protocols", PROTOCOLS.to_vec()));
    }
    Ok(NewDevice {
        name: text(body, "deviceName", 100)?.into(),
        platform: text(body, "platform", 100)?.into(),
        app_version: body.get("appVersion").and_then(Json::as_str).map(app_version),
        protocol,
    })
}

fn app_version(v: &str) -> String { v.chars().take(40).collect() }

/// Signs a user in on a new device: the reply an app needs to start.
fn signed_in(app: &App, server: &Server, user: i64, new: &NewDevice) -> Result<Json> {
    let (token, device) = server.store.create_device(user, new)?;
    let user = server.store.user(user)?.expect("their device was just made");
    Ok(json!({ "token": token, "device": device_json(&device, &device), "user": me_json(app, server, &user)? }))
}

fn too_many_attempts(seconds: u64) -> HttpError {
    HttpError::new(StatusCode::TOO_MANY_REQUESTS, "too_many_attempts", "Too many attempts. Try again in a few minutes.").with("retryAfter", seconds)
}

async fn sign_in(State(app): State<Shared>, Extension(origin): Extension<Origin>, request: Request) -> Result {
    let body = json_body(request, JSON_LIMIT).await?;
    let username = text(&body, "username", 40)?;
    let device = new_device(&body)?;
    let password = body.get("password").and_then(Json::as_str).unwrap_or("");
    let user = app.check_password(username, password, &origin.address).await.map_err(|e| match e {
        NotSignedIn::Wait(seconds) => too_many_attempts(seconds),
        NotSignedIn::Wrong => HttpError::new(StatusCode::UNAUTHORIZED, "wrong_password", "The username or password is wrong."),
        NotSignedIn::Failed(e) => e.into(),
    })?;
    if user.is_locked() { return Err(HttpError::new(StatusCode::FORBIDDEN, "locked", "This account is locked.").with("until", user.locked_until)); }
    Ok(reply(StatusCode::CREATED, signed_in(&app, &app.server(), user.id, &device)?))
}

async fn accept_invite(State(app): State<Shared>, Extension(origin): Extension<Origin>, Path(code): Path<String>, request: Request) -> Result {
    let body = json_body(request, JSON_LIMIT).await?;
    let code = code.trim().to_uppercase();
    let invalid = || HttpError::new(StatusCode::NOT_FOUND, "invite_invalid", "That invite code isn't valid, or has expired.");
    {
        let mut server = app.server();
        let wait = server.failures_by_address.wait(&origin.address);
        if wait > 0 { return Err(too_many_attempts(wait)); }
        if !server.store.is_invite(&code)? {
            server.failures_by_address.fail(&origin.address);
            return Err(invalid());
        }
    }
    let field = |name| body.get(name).and_then(Json::as_str).unwrap_or("");
    let (username, password) = (field("username"), field("password"));
    if let Some(problem) = passwords::problem(username, password) { return Err(HttpError::bad_request(problem)); }
    let device = new_device(&body)?;
    let display_name = text(&body, "displayName", 100)?;
    let password_hash = passwords::hash(password).await;

    let server = app.server();
    let store = &server.store;
    let joined = store.all_or_nothing(|| {
        // As they are now: someone else may have used it, or taken the name, while the password was hashed.
        if !store.is_invite(&code)? { return Err(invalid()); }
        if store.user_named(username)?.is_some() { return Err(HttpError::new(StatusCode::CONFLICT, "username_taken", "That username is taken.")); }
        store.delete_invite(&code)?;
        let user = store.create_user(&NewUser { username, display_name, password_hash: &password_hash, admin: false, must_change_password: false })?;
        signed_in(&app, &server, user, &device)
    })?;
    Ok(reply(StatusCode::CREATED, joined))
}

// The account

async fn me(State(app): State<Shared>, AnySignedIn(signed): AnySignedIn) -> Result { Ok(ok(me_json(&app, &app.server(), &signed.user)?)) }

/// The account as it is after a change.
fn me_now(app: &App, server: &Server, user: i64) -> Result {
    let user = server.store.user(user)?.ok_or_else(HttpError::signed_out)?;
    Ok(ok(me_json(app, server, &user)?))
}

async fn change_me(State(app): State<Shared>, SignedIn(signed): SignedIn, request: Request) -> Result {
    let body = json_body(request, 2 * JSON_LIMIT).await?;
    let user = signed.user.id;
    let name = body.contains_key("displayName").then(|| text(&body, "displayName", 100)).transpose()?;
    let color = body.get("color").map(|c| c.as_str().filter(|c| is_color(c)).ok_or_else(|| HttpError::bad_request("A color is “#RRGGBB”."))).transpose()?;
    let photo = match body.get("photo") {
        None => None,
        Some(Json::Null) => Some(None),
        // A square PNG or JPEG, in base64, up to 1 MB.
        Some(_) => match BASE64_STANDARD.decode(text(&body, "photo", 1_400_000)?) {
            Ok(photo) if image_type(&photo).is_some() => Some(Some(photo)),
            _ => return Err(HttpError::bad_request("A photo is a PNG or JPEG.")),
        },
    };
    let server = app.server();
    server.store.all_or_nothing(|| {
        if let Some(name) = name { server.store.set_display_name(user, name)?; }
        if let Some(color) = color { server.store.set_color(user, &color.to_uppercase())?; }
        if let Some(photo) = &photo { server.store.set_photo(user, photo.as_deref())?; }
        Ok::<_, HttpError>(())
    })?;
    me_now(&app, &server, user)
}

fn is_color(c: &str) -> bool { c.len() == 7 && c.strip_prefix('#').is_some_and(|hex| hex.bytes().all(|b| b.is_ascii_hexdigit())) }

fn image_type(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") { Some("image/png") } else if bytes.starts_with(b"\xff\xd8\xff") { Some("image/jpeg") } else { None }
}

async fn change_password(State(app): State<Shared>, AnySignedIn(Signed { user, .. }): AnySignedIn, request: Request) -> Result {
    let body = json_body(request, JSON_LIMIT).await?;
    let field = |name| body.get(name).and_then(Json::as_str).unwrap_or("");
    if !passwords::verify(field("current"), Some(&user.password)).await {
        app.server().failures_by_username.fail(&user.username.to_lowercase());
        return Err(HttpError::new(StatusCode::UNAUTHORIZED, "wrong_password", "The current password is wrong."));
    }
    if let Some(problem) = passwords::password_problem(field("new")) { return Err(HttpError::bad_request(problem)); }
    let hash = passwords::hash(field("new")).await;
    let server = app.server();
    server.store.set_password(user.id, &hash, false)?;
    me_now(&app, &server, user.id)
}

// Other people

async fn search(State(app): State<Shared>, _: SignedIn, Query(query): Query<HashMap<String, String>>) -> Result {
    let query: String = query.get("query").map_or("", |q| q.trim()).chars().take(100).collect();
    if query.is_empty() { return Ok(ok(json!([]))); }
    let server = app.server();
    Ok(ok(server.store.search_users(&query)?.iter().map(|u| server.profile(u)).collect()))
}

async fn photo(State(app): State<Shared>, _: SignedIn, Path(username): Path<String>) -> Result {
    let photo = app.server().store.user_named(&username)?.and_then(|u| u.photo).ok_or_else(|| HttpError::not_found("No photo."))?;
    let kind = image_type(&photo).unwrap_or("image/jpeg");
    Ok(([(header::CONTENT_TYPE, kind), (header::CACHE_CONTROL, "private, max-age=86400")], photo).into_response())
}

// Devices

async fn devices(State(app): State<Shared>, SignedIn(signed): SignedIn) -> Result {
    Ok(ok(app.server().store.devices(signed.user.id)?.iter().map(|d| device_json(d, &signed.device)).collect()))
}

/// One of the user's own devices, by ID; `current` is the one asking.
fn own_device(server: &Server, signed: &Signed, id: &str) -> Result<Device> {
    let id = if id == "current" { &signed.device.id } else { id };
    server.store.device(id)?.filter(|d| d.user_id == signed.user.id).ok_or_else(|| HttpError::not_found("There's no such device."))
}

async fn change_device(State(app): State<Shared>, SignedIn(signed): SignedIn, Path(id): Path<String>, request: Request) -> Result {
    let body = json_body(request, JSON_LIMIT).await?;
    let server = app.server();
    let device = own_device(&server, &signed, &id)?;
    if body.contains_key("name") { server.store.set_device_name(&device.id, text(&body, "name", 100)?)?; }
    if let Some(v) = body.get("appVersion").and_then(Json::as_str) { server.store.set_app_version(&device.id, &app_version(v))?; }
    if let Some(p) = body.get("protocol") { server.store.set_protocol(&device.id, p.as_i64())?; }
    Ok(ok(device_json(&own_device(&server, &signed, &device.id)?, &signed.device)))
}

async fn sign_out(State(app): State<Shared>, AnySignedIn(signed): AnySignedIn, Path(id): Path<String>) -> Result {
    let mut server = app.server();
    let device = own_device(&server, &signed, &id)?;
    server.sign_out(&device.id)?;
    Ok(done())
}

// Settings: one JSON object per account

async fn settings(State(app): State<Shared>, SignedIn(signed): SignedIn) -> Result { Ok(ok(app.server().store.settings(signed.user.id)?.into())) }

/// Merges keys into them; null removes one.
async fn change_settings(State(app): State<Shared>, SignedIn(signed): SignedIn, request: Request) -> Result {
    let changes = json_body(request, JSON_LIMIT).await?;
    let server = app.server();
    let mut settings = server.store.settings(signed.user.id)?;
    for (key, value) in changes {
        if value.is_null() { settings.remove(&key); } else { settings.insert(key, value); }
    }
    server.store.save_settings(signed.user.id, &settings)?;
    server.notify_except(&signed.device.id, &[signed.user.id], json!({ "kind": "settings" }))?;
    Ok(ok(settings.into()))
}
