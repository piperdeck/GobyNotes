//! The HTTP API (format/SyncFormat.md, "Protocol").

mod accounts;
mod images;
mod notes;

pub use images::is_image_name;

use crate::config::{PROTOCOLS, version};
use crate::http::{HttpError, bearer, ok};
use crate::server::{Shared, Signed};
use axum::Router;
use axum::extract::{FromRequestParts, State};
use axum::http::StatusCode;
use axum::http::request::Parts;
use axum::routing::get;
use serde_json::json;

pub fn routes() -> Router<Shared> {
    Router::new()
        .route("/api/info", get(async |State(app): State<Shared>| {
            ok(json!({ "name": app.config.name, "version": version(), "protocols": PROTOCOLS, "allowsHttp": app.config.allow_http }))
        }))
        .merge(accounts::routes()).merge(notes::routes()).merge(images::routes())
}

/// The signed-in device a request is from, even while its user has a temporary password to change.
struct AnySignedIn(Signed);

/// The signed-in device a request is from.
struct SignedIn(Signed);

impl FromRequestParts<Shared> for AnySignedIn {
    type Rejection = HttpError;
    async fn from_request_parts(request: &mut Parts, app: &Shared) -> Result<AnySignedIn, HttpError> {
        let token = bearer(&request.headers).unwrap_or("");
        app.server().signed_in(token)?.map(AnySignedIn).ok_or_else(HttpError::signed_out)
    }
}

impl FromRequestParts<Shared> for SignedIn {
    type Rejection = HttpError;
    async fn from_request_parts(request: &mut Parts, app: &Shared) -> Result<SignedIn, HttpError> {
        let AnySignedIn(signed) = AnySignedIn::from_request_parts(request, app).await?;
        if signed.user.must_change_password { return Err(password_change_required()); }
        Ok(SignedIn(signed))
    }
}

pub fn password_change_required() -> HttpError {
    HttpError::new(StatusCode::FORBIDDEN, "password_change_required", "Choose a new password to keep using this account.")
}
