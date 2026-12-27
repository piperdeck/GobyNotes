//! Registering and deleting notes, and sharing them. (What's in them goes through `/api/ws`.)

use super::SignedIn;
use crate::docid;
use crate::http::{HttpError, JSON_LIMIT, done, json_body, ok, reply, text};
use crate::server::{Server, Shared};
use crate::store::{Member, Role};
use axum::Router;
use axum::extract::{Path, Request, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::{delete, get};
use serde_json::{Value as Json, json};

type Result<T = Response> = std::result::Result<T, HttpError>;

pub fn routes() -> Router<Shared> {
    Router::new()
        .route("/api/notes", get(list).post(register))
        .route("/api/notes/removed", get(removed))
        .route("/api/notes/{id}", delete(delete_or_leave))
        .route("/api/notes/{id}/shares", get(shares).put(share))
        .route("/api/notes/{id}/shares/{username}", delete(unshare))
}

/// A note as someone in it is told of it.
fn note_json(server: &Server, m: &Member) -> Result<Json> {
    let owner = server.store.owner(&m.note)?.map_or(Ok(Json::Null), |o| server.profile_of(o.user_id))?;
    Ok(json!({ "id": m.note, "document": docid::of_note(&m.note), "role": m.role.name(), "personalDocument": m.personal, "sharedAt": m.shared_at, "owner": owner }))
}

/// Someone's place in a note, which has to be one they can see.
fn member(server: &Server, note: &str, user: i64) -> Result<Member> {
    server.store.member(&note.to_uppercase(), user)?.ok_or_else(|| HttpError::not_found("There's no such note."))
}

async fn list(State(app): State<Shared>, SignedIn(signed): SignedIn) -> Result {
    let server = app.server();
    Ok(ok(server.store.memberships(signed.user.id)?.iter().map(|m| note_json(&server, m)).collect::<Result<_>>()?))
}

async fn removed(State(app): State<Shared>, SignedIn(signed): SignedIn) -> Result { Ok(ok(json!(app.server().store.removed_notes(signed.user.id)?))) }

async fn register(State(app): State<Shared>, SignedIn(signed): SignedIn, request: Request) -> Result {
    let body = json_body(request, JSON_LIMIT).await?;
    let id = text(&body, "id", 36)?.to_uppercase();
    if docid::of_note(&id).is_none() { return Err(HttpError::bad_request("A note's ID is a UUID.")); }
    let mut server = app.server();
    // A retry.
    if let Some(m) = server.store.member(&id, signed.user.id)? { return Ok(ok(note_json(&server, &m)?)); }
    if server.store.note(&id)?.is_some() { return Err(HttpError::new(StatusCode::CONFLICT, "note_taken", "Another account has a note with this ID.")); }
    server.create_note(&id, &signed)?;
    Ok(reply(StatusCode::CREATED, note_json(&server, &member(&server, &id, signed.user.id)?)?))
}

/// Its owner deletes a note for everyone; anyone else leaves it.
async fn delete_or_leave(State(app): State<Shared>, SignedIn(signed): SignedIn, Path(id): Path<String>) -> Result {
    let (mut server, id, user) = (app.server(), id.to_uppercase(), &signed.user);
    // Already gone (or never theirs): it worked, so a queued call can be retried.
    let Some(m) = server.store.member(&id, user.id)? else { return Ok(done()) };
    if m.role == Role::Owner {
        let everyone = server.store.member_ids(&id)?;
        server.delete_note(&id)?;
        server.notify(&everyone, json!({ "kind": "deleted", "note": id, "by": server.profile(user) }))?;
    } else {
        server.remove_member(&id, user.id)?;
        if let Some(owner) = server.store.owner(&id)? { server.notify(&[owner.user_id], json!({ "kind": "left", "note": id, "user": server.profile(user) }))?; }
        server.notify(&[user.id], json!({ "kind": "removed", "note": id }))?;
    }
    Ok(done())
}

// Sharing

/// Who has a note.
fn shares_json(server: &Server, note: &str) -> Result {
    let share = |m: &Member| Ok(json!({ "user": server.profile_of(m.user_id)?, "role": m.role.name(), "sharedAt": m.shared_at }));
    Ok(ok(server.store.members(note)?.iter().map(share).collect::<Result<_>>()?))
}

async fn shares(State(app): State<Shared>, SignedIn(signed): SignedIn, Path(id): Path<String>) -> Result {
    let server = app.server();
    shares_json(&server, &member(&server, &id, signed.user.id)?.note)
}

async fn share(State(app): State<Shared>, SignedIn(signed): SignedIn, Path(id): Path<String>, request: Request) -> Result {
    let body = json_body(request, JSON_LIMIT).await?;
    let (mut server, user) = (app.server(), &signed.user);
    let m = member(&server, &id, user.id)?;
    if m.role != Role::Owner { return Err(HttpError::new(StatusCode::FORBIDDEN, "not_owner", "Only the note's owner can share it.")); }
    let role = body.get("role").and_then(Json::as_str).and_then(Role::named).ok_or_else(|| HttpError::bad_request("A role is “editor”, “viewer” or “owner”."))?;
    let other = server.store.user_named(text(&body, "username", 40)?)?
        .ok_or_else(|| HttpError::new(StatusCode::NOT_FOUND, "no_such_user", "There's nobody with that username on this server."))?;
    if other.id == user.id { return Err(HttpError::bad_request("That's you.")); }
    if role == Role::Owner {
        if server.store.member(&m.note, other.id)?.is_none() { return Err(HttpError::bad_request("Share the note with them first.")); }
        server.make_owner(&m.note, user.id, other.id)?;
        server.notify(&server.store.member_ids(&m.note)?, json!({ "kind": "owner", "note": m.note, "owner": server.profile(&other) }))?;
    } else if server.share(&m.note, other.id, role)? {
        let title = server.title(&m.note)?;
        server.notify(&[other.id], json!({ "kind": "shared", "note": m.note, "by": server.profile(user), "role": role.name(), "title": title }))?;
    } else {
        server.notify(&[other.id], json!({ "kind": "role", "note": m.note, "role": role.name() }))?;
    }
    shares_json(&server, &m.note)
}

async fn unshare(State(app): State<Shared>, SignedIn(signed): SignedIn, Path((id, username)): Path<(String, String)>) -> Result {
    let mut server = app.server();
    let m = member(&server, &id, signed.user.id)?;
    if m.role != Role::Owner { return Err(HttpError::new(StatusCode::FORBIDDEN, "not_owner", "Only the note's owner can change who it's shared with.")); }
    // The owner stays, and someone who isn't in it is off it already.
    if let Some(other) = server.store.user_named(&username)?.filter(|u| u.id != signed.user.id) && server.store.member(&m.note, other.id)?.is_some() {
        server.remove_member(&m.note, other.id)?;
        server.notify(&[other.id], json!({ "kind": "removed", "note": m.note }))?;
    }
    shares_json(&server, &m.note)
}
