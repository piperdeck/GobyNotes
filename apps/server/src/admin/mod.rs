//! `/admin`: the admin panel ("The admin panel" in specs/apps/server.md). Plain HTML forms (`pages.rs`), a session
//! cookie (HttpOnly, SameSite=Strict) and a token in every form that only this session's pages have, so no other
//! site's page can send one.

mod pages;

use crate::config::gigabytes;
use crate::http::{HttpError, Origin};
use crate::passwords;
use crate::server::{NotSignedIn, Server, Shared};
use crate::store::{NewUser, Role, User};
use axum::extract::{DefaultBodyLimit, Form, Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Extension, Router};
use serde_json::json;
use std::collections::HashMap;

const COOKIE: &str = "goby_admin";
const SESSION_SECONDS: i64 = 12 * 3600;
/// `locked_until` for someone locked until they're unlocked.
const FOREVER: &str = "9999-12-31T00:00:00Z";

pub fn routes() -> Router<Shared> {
    Router::new()
        .route("/admin", get(dashboard))
        .route("/admin/login", post(log_in))
        .route("/admin/logout", post(log_out))
        .route("/admin/setup/{token}", get(setup).post(make_first_account))
        .route("/admin/users", post(create_user))
        .route("/admin/users/{id}", get(user_page))
        .route("/admin/users/{id}/quota", post(set_quota))
        .route("/admin/users/{id}/reset-password", post(reset_password))
        .route("/admin/users/{id}/admin", post(set_admin))
        .route("/admin/users/{id}/lock", post(lock))
        .route("/admin/users/{id}/unlock", post(unlock))
        .route("/admin/users/{id}/delete", post(delete_user))
        .route("/admin/devices/{id}/sign-out", post(sign_out_device))
        .route("/admin/invites", post(make_invite))
        .route("/admin/invites/{code}/cancel", post(cancel_invite))
        .route("/admin/notes/{id}/assign", post(assign_note))
        .route("/admin/notes/{id}/delete", post(delete_note))
        .layer(DefaultBodyLimit::max(64 * 1024))
}

type Fields = HashMap<String, String>;
type Result<T = Response> = std::result::Result<T, Refusal>;

/// What a form gets instead: an error, as text, or another page.
enum Refusal {
    Error(HttpError),
    SignIn,
}

impl<E: Into<HttpError>> From<E> for Refusal {
    fn from(e: E) -> Refusal { Refusal::Error(e.into()) }
}

impl IntoResponse for Refusal {
    fn into_response(self) -> Response {
        match self {
            Refusal::Error(e) => (e.status, e.message).into_response(),
            Refusal::SignIn => to("/admin"),
        }
    }
}

fn to(page: &str) -> Response { Redirect::to(page).into_response() }
fn to_user(id: i64) -> Response { to(&format!("/admin/users/{id}")) }

// Sessions

/// An admin signed in to the panel.
struct Admin {
    user: User,
    session: String,
    /// What this session's forms carry.
    form_token: String,
}

fn admin(server: &Server, headers: &HeaderMap) -> rusqlite::Result<Option<Admin>> {
    let cookies = headers.get_all(header::COOKIE).iter().filter_map(|v| v.to_str().ok()).flat_map(|v| v.split(';'));
    let Some(session) = cookies.filter_map(|c| c.trim().split_once('=')).find(|(name, _)| *name == COOKIE).map(|(_, value)| value.to_string()) else { return Ok(None) };
    let Some(user) = server.store.admin_with_session(&session)? else { return Ok(None) };
    let form_token = passwords::token_hash(&format!("{}{session}", server.form_key));
    Ok(Some(Admin { user, session, form_token }))
}

/// The admin a form is from: signed in, and sent from one of their own pages.
fn sent_by(server: &Server, headers: &HeaderMap, form: &Fields) -> Result<User> {
    let Some(admin) = admin(server, headers)? else { return Err(Refusal::SignIn) };
    if !passwords::same(field(form, "csrf"), &admin.form_token) {
        return Err(HttpError::new(StatusCode::FORBIDDEN, "csrf", "This form has expired. Go back and reload the page.").into());
    }
    Ok(admin.user)
}

fn field<'a>(form: &'a Fields, name: &str) -> &'a str { form.get(name).map_or("", |v| v.trim()) }

/// Signs an admin in, and shows them the panel.
fn start_session(server: &Server, user: i64, https: bool) -> Result {
    let session = server.store.start_admin_session(user, SESSION_SECONDS)?;
    let secure = if https { "; Secure" } else { "" };
    let cookie = format!("{COOKIE}={session}; Path=/admin; HttpOnly; SameSite=Strict; Max-Age={SESSION_SECONDS}{secure}");
    Ok(([(header::SET_COOKIE, cookie)], to("/admin")).into_response())
}

async fn log_in(State(app): State<Shared>, Extension(origin): Extension<Origin>, Form(form): Form<Fields>) -> Result {
    let again = |status: StatusCode, message| Ok(pages::sign_in(&app.config, status, message));
    // The password as it was typed, spaces and all.
    let password = form.get("password").map_or("", String::as_str);
    match app.check_password(field(&form, "username"), password, &origin.address).await {
        Err(NotSignedIn::Wait(_)) => again(StatusCode::TOO_MANY_REQUESTS, "Too many attempts. Try again in a few minutes."),
        Err(NotSignedIn::Wrong) => again(StatusCode::UNAUTHORIZED, "The username or password is wrong."),
        Err(NotSignedIn::Failed(e)) => Err(e.into()),
        Ok(user) if !user.admin => again(StatusCode::FORBIDDEN, "This account isn't an admin."),
        Ok(user) if user.is_locked() => again(StatusCode::FORBIDDEN, "This account is locked."),
        Ok(user) => start_session(&app.server(), user.id, origin.https),
    }
}

async fn log_out(State(app): State<Shared>, headers: HeaderMap) -> Result {
    let server = app.server();
    if let Some(admin) = admin(&server, &headers)? { server.store.end_admin_session(&admin.session)?; }
    Ok(([(header::SET_COOKIE, format!("{COOKIE}=; Path=/admin; HttpOnly; SameSite=Strict; Max-Age=0"))], to("/admin")).into_response())
}

// The first account

fn check_setup(server: &Server, token: &str) -> Result<()> {
    let valid = server.setup_token.as_ref().is_some_and(|t| passwords::same(t, token));
    if valid && server.store.user_count()? == 0 { Ok(()) } else { Err(HttpError::not_found("This setup link has been used, or isn't valid.").into()) }
}

async fn setup(State(app): State<Shared>, Path(token): Path<String>) -> Result {
    check_setup(&app.server(), &token)?;
    Ok(pages::setup(&app.config, ""))
}

async fn make_first_account(State(app): State<Shared>, Extension(origin): Extension<Origin>, Path(token): Path<String>, Form(form): Form<Fields>) -> Result {
    check_setup(&app.server(), &token)?;
    if let Some(problem) = problem(&form) { return Ok(pages::setup(&app.config, problem)); }
    let password_hash = passwords::hash(&form["password"]).await;
    let mut server = app.server();
    // Nobody else has made it meanwhile.
    check_setup(&server, &token)?;
    let user = server.store.create_user(&NewUser { username: &form["username"], display_name: field(&form, "displayName"), password_hash: &password_hash, admin: true, must_change_password: false })?;
    server.setup_token = None;
    start_session(&server, user, origin.https)
}

/// What's wrong with a new account's fields, if anything. With nothing wrong, they're all there.
fn problem(form: &Fields) -> Option<&'static str> {
    let typed = |name: &str| form.get(name).map_or("", String::as_str);
    passwords::problem(typed("username"), typed("password")).or_else(|| field(form, "displayName").is_empty().then_some("Enter a display name."))
}

// Pages

async fn dashboard(State(app): State<Shared>, headers: HeaderMap, Query(query): Query<Fields>) -> Result {
    let mut server = app.server();
    let Some(admin) = admin(&server, &headers)? else { return Ok(pages::sign_in(&app.config, StatusCode::OK, "")) };
    Ok(pages::dashboard(&app, &mut server, &admin, query.get("invite").map(String::as_str))?)
}

async fn user_page(State(app): State<Shared>, headers: HeaderMap, Path(id): Path<String>, Query(query): Query<Fields>) -> Result {
    let server = app.server();
    let Some(admin) = admin(&server, &headers)? else { return Ok(pages::sign_in(&app.config, StatusCode::OK, "")) };
    Ok(pages::user(&app, &server, &admin, &user(&server, &id)?, query.get("password").map(String::as_str))?)
}

fn user(server: &Server, id: &str) -> Result<User> {
    let user = id.parse().map_or(Ok(None), |id| server.store.user(id))?;
    user.ok_or_else(|| HttpError::not_found("There's no such user.").into())
}

// Users

async fn create_user(State(app): State<Shared>, headers: HeaderMap, Form(form): Form<Fields>) -> Result {
    sent_by(&app.server(), &headers, &form)?;
    if let Some(problem) = problem(&form) { return Err(HttpError::bad_request(problem).into()); }
    let password_hash = passwords::hash(&form["password"]).await;
    let server = app.server();
    if server.store.user_named(&form["username"])?.is_some() { return Err(HttpError::new(StatusCode::CONFLICT, "username_taken", "That username is taken.").into()); }
    let new = NewUser { username: &form["username"], display_name: field(&form, "displayName"), password_hash: &password_hash, admin: false, must_change_password: true };
    Ok(to_user(server.store.create_user(&new)?))
}

async fn set_quota(State(app): State<Shared>, headers: HeaderMap, Path(id): Path<String>, Form(form): Form<Fields>) -> Result {
    let server = app.server();
    sent_by(&server, &headers, &form)?;
    let user = user(&server, &id)?;
    let bytes = match field(&form, "gb") {
        "" => None,
        gb => match gb.parse::<f64>() {
            Ok(gb) if gb.is_finite() && gb >= 0.0 => Some(gigabytes(gb)),
            _ => return Err(HttpError::bad_request("A quota is a number of GB.").into()),
        },
    };
    server.store.set_quota(user.id, bytes)?;
    Ok(to_user(user.id))
}

/// Gives someone a temporary password, which the next page shows, and signs out all their devices.
async fn reset_password(State(app): State<Shared>, headers: HeaderMap, Path(id): Path<String>, Form(form): Form<Fields>) -> Result {
    let user = {
        let server = app.server();
        sent_by(&server, &headers, &form)?;
        user(&server, &id)?.id
    };
    let password: String = passwords::new_token().chars().take(14).collect();
    let hash = passwords::hash(&password).await;
    let mut server = app.server();
    server.store.set_password(user, &hash, true)?;
    server.sign_out_everywhere(user)?;
    Ok(to(&format!("/admin/users/{user}?password={password}")))
}

fn last_admin() -> Refusal { HttpError::new(StatusCode::CONFLICT, "last_admin", "There must always be at least one admin.").into() }

async fn set_admin(State(app): State<Shared>, headers: HeaderMap, Path(id): Path<String>, Form(form): Form<Fields>) -> Result {
    let server = app.server();
    sent_by(&server, &headers, &form)?;
    let (user, admin) = (user(&server, &id)?, field(&form, "admin") == "1");
    if user.admin && !admin && server.store.admin_count()? <= 1 { return Err(last_admin()); }
    server.store.set_admin(user.id, admin)?;
    Ok(to_user(user.id))
}

async fn lock(State(app): State<Shared>, headers: HeaderMap, Path(id): Path<String>, Form(form): Form<Fields>) -> Result {
    let mut server = app.server();
    let by = sent_by(&server, &headers, &form)?;
    let user = user(&server, &id)?;
    if user.id == by.id { return Err(HttpError::bad_request("You can't lock yourself.").into()); }
    let until = match field(&form, "until") {
        "" => FOREVER.to_string(),
        date => match day(date).filter(|until| *until > crate::db::now()) {
            Some(until) => until,
            None => return Err(HttpError::bad_request("Choose a date in the future.").into()),
        },
    };
    server.lock(user.id, &until)?;
    Ok(to_user(user.id))
}

/// When a day (`2027-01-31`, as a date field sends it) starts.
fn day(date: &str) -> Option<String> {
    let parts: Vec<u32> = date.split('-').map(|p| p.parse().ok()).collect::<Option<_>>()?;
    let [year, month @ 1..=12, day @ 1..=31] = parts[..] else { return None };
    (year <= 9999).then(|| format!("{year:04}-{month:02}-{day:02}T00:00:00Z"))
}

async fn unlock(State(app): State<Shared>, headers: HeaderMap, Path(id): Path<String>, Form(form): Form<Fields>) -> Result {
    let server = app.server();
    sent_by(&server, &headers, &form)?;
    let user = user(&server, &id)?;
    server.store.set_locked(user.id, None)?;
    Ok(to_user(user.id))
}

async fn delete_user(State(app): State<Shared>, headers: HeaderMap, Path(id): Path<String>, Form(form): Form<Fields>) -> Result {
    let mut server = app.server();
    sent_by(&server, &headers, &form)?;
    let user = user(&server, &id)?;
    if !field(&form, "confirm").eq_ignore_ascii_case(&user.username) { return Err(HttpError::bad_request("Type their username to confirm.").into()); }
    if user.admin && server.store.admin_count()? <= 1 { return Err(last_admin()); }
    server.delete_user(&user)?;
    Ok(to("/admin"))
}

async fn sign_out_device(State(app): State<Shared>, headers: HeaderMap, Path(id): Path<String>, Form(form): Form<Fields>) -> Result {
    let mut server = app.server();
    sent_by(&server, &headers, &form)?;
    let Some(device) = server.store.device(&id)? else { return Ok(to("/admin")) };
    server.sign_out(&id)?;
    Ok(to_user(device.user_id))
}

// Invites

async fn make_invite(State(app): State<Shared>, headers: HeaderMap, Form(form): Form<Fields>) -> Result {
    let server = app.server();
    sent_by(&server, &headers, &form)?;
    Ok(to(&format!("/admin?invite={}", server.store.create_invite()?)))
}

async fn cancel_invite(State(app): State<Shared>, headers: HeaderMap, Path(code): Path<String>, Form(form): Form<Fields>) -> Result {
    let server = app.server();
    sent_by(&server, &headers, &form)?;
    server.store.delete_invite(&code)?;
    Ok(to("/admin"))
}

// Orphaned notes

async fn assign_note(State(app): State<Shared>, headers: HeaderMap, Path(id): Path<String>, Form(form): Form<Fields>) -> Result {
    let mut server = app.server();
    sent_by(&server, &headers, &form)?;
    if server.store.note(&id)?.is_none() || server.store.owner(&id)?.is_some() { return Err(HttpError::not_found("That note isn't orphaned.").into()); }
    let user = server.store.user_named(field(&form, "username"))?.ok_or_else(|| HttpError::not_found("There's no such user."))?;
    server.share(&id, user.id, Role::Owner)?;
    server.store.set_former_owner(&id, None)?;
    let title = server.title(&id)?;
    server.notify(&[user.id], json!({ "kind": "shared", "note": id, "by": null, "role": "owner", "title": title }))?;
    Ok(to("/admin"))
}

async fn delete_note(State(app): State<Shared>, headers: HeaderMap, Path(id): Path<String>, Form(form): Form<Fields>) -> Result {
    let mut server = app.server();
    sent_by(&server, &headers, &form)?;
    // Only an orphan: the panel deletes nobody's notes.
    if server.store.note(&id)?.is_some() && server.store.owner(&id)?.is_none() {
        let others = server.store.member_ids(&id)?;
        server.delete_note(&id)?;
        server.notify(&others, json!({ "kind": "deleted", "note": id, "by": null }))?;
    }
    Ok(to("/admin"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_date_fields_day_becomes_its_start() {
        assert_eq!(day("2027-01-31").as_deref(), Some("2027-01-31T00:00:00Z"));
        for bad in ["", "tomorrow", "2027-13-01", "2027-01", "2027-01-01-01", "+2027-01-32", "99999-01-01"] { assert_eq!(day(bad), None, "{bad}"); }
    }
}
