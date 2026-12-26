//! What every request goes through (`gate`), and the pieces the API and the admin panel are made with.

use crate::config::Config;
use crate::server::Shared;
use crate::{admin, api, sockets};
use axum::body::{Body, Bytes, HttpBody};
use axum::extract::{ConnectInfo, Request, State};
use axum::http::{HeaderMap, StatusCode, Uri, header};
use axum::middleware::{Next, from_fn_with_state};
use axum::response::{IntoResponse, Response};
use axum::Router;
use http_body::{Frame, SizeHint};
use serde_json::{Map, Value as Json, json};
use std::future::poll_fn;
use std::net::SocketAddr;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;

/// Everything the server answers.
pub fn routes(app: Shared) -> Router {
    let routes = Router::new().merge(api::routes()).merge(admin::routes()).merge(sockets::routes())
        .fallback(async |uri: Uri| refusal(uri.path(), HttpError::not_found("There's nothing here.")))
        .method_not_allowed_fallback(async |uri: Uri| {
            refusal(uri.path(), HttpError::new(StatusCode::METHOD_NOT_ALLOWED, "method_not_allowed", "That method isn't allowed here."))
        })
        .with_state(app.clone());
    // Outside the routes, so it can change what they match.
    Router::new().fallback_service(routes).layer(from_fn_with_state(app, gate))
}

/// Where a request really came from.
#[derive(Clone)]
pub struct Origin {
    pub address: String,
    pub https: bool,
}

/// Works out where a request came from, and refuses it if it wasn't encrypted (unless that's allowed).
async fn gate(State(app): State<Shared>, ConnectInfo(remote): ConnectInfo<SocketAddr>, request: Request, next: Next) -> Response {
    let mut request = request.map(|body| Body::new(ReadToTheEnd(body)));
    let origin = origin(&app.config, remote, request.headers());
    let path = request.uri().path();
    if !origin.https && !app.config.allow_http && path != "/api/info" {
        return refusal(path, HttpError::new(StatusCode::FORBIDDEN, "https_required", "This server doesn't accept unencrypted connections."));
    }
    // `/admin/` is `/admin`.
    if path.len() > 1 && path.ends_with('/') {
        let query = request.uri().query().map_or(String::new(), |q| format!("?{q}"));
        if let Ok(uri) = format!("{}{query}", path.trim_end_matches('/')).parse() { *request.uri_mut() = uri; }
    }
    request.extensions_mut().insert(origin);
    next.run(request).await
}

/// A request's body, whose unread rest is read and thrown away. Closing the connection on a device that's still
/// sending would lose it the answer, such as that its image is too large.
struct ReadToTheEnd(Body);

impl HttpBody for ReadToTheEnd {
    type Data = Bytes;
    type Error = axum::Error;
    fn poll_frame(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Result<Frame<Bytes>, axum::Error>>> { Pin::new(&mut self.0).poll_frame(cx) }
    fn is_end_stream(&self) -> bool { self.0.is_end_stream() }
    fn size_hint(&self) -> SizeHint { self.0.size_hint() }
}

impl Drop for ReadToTheEnd {
    fn drop(&mut self) {
        if self.0.is_end_stream() { return; }
        let Ok(runtime) = tokio::runtime::Handle::try_current() else { return };
        let mut rest = std::mem::take(&mut self.0);
        runtime.spawn(tokio::time::timeout(Duration::from_secs(60), async move {
            while let Some(Ok(_)) = poll_fn(|cx| Pin::new(&mut rest).poll_frame(cx)).await {}
        }));
    }
}

/// `X-Forwarded-*` count only from a proxy the settings trust: anybody can send them.
fn origin(config: &Config, remote: SocketAddr, headers: &HeaderMap) -> Origin {
    let address = remote.ip().to_canonical();
    if !config.trusted_proxies.iter().any(|net| net.contains(&address)) { return Origin { address: address.to_string(), https: false }; }
    let all = |name| headers.get_all(name).iter().filter_map(|v| v.to_str().ok()).flat_map(|v| v.split(',')).map(str::trim).filter(|v| !v.is_empty());
    Origin {
        // The proxy adds the address it saw at the end; the ones before it are the client's word.
        address: all("x-forwarded-for").next_back().map_or(address.to_string(), String::from),
        https: all("x-forwarded-proto").next() == Some("https"),
    }
}

/// What's wrong with a request: `code` for apps, `message` for people.
#[derive(Debug)]
pub struct HttpError {
    pub status: StatusCode,
    code: &'static str,
    pub message: String,
    /// More for apps, beside them.
    extra: Json,
}

impl HttpError {
    pub fn new(status: StatusCode, code: &'static str, message: impl Into<String>) -> HttpError { HttpError { status, code, message: message.into(), extra: json!({}) } }
    pub fn with(mut self, key: &str, value: impl Into<Json>) -> HttpError { self.extra[key] = value.into(); self }

    pub fn bad_request(message: impl Into<String>) -> HttpError { HttpError::new(StatusCode::BAD_REQUEST, "bad_request", message) }
    pub fn not_found(message: impl Into<String>) -> HttpError { HttpError::new(StatusCode::NOT_FOUND, "not_found", message) }
    pub fn signed_out() -> HttpError { HttpError::new(StatusCode::UNAUTHORIZED, "signed_out", "This device isn't signed in.") }
    pub fn internal(e: impl std::fmt::Display) -> HttpError {
        eprintln!("A request failed: {e}");
        HttpError::new(StatusCode::INTERNAL_SERVER_ERROR, "internal", "Something went wrong on the server.")
    }
}

impl From<rusqlite::Error> for HttpError {
    fn from(e: rusqlite::Error) -> HttpError { HttpError::internal(e) }
}

impl IntoResponse for HttpError {
    fn into_response(self) -> Response {
        let mut body = json!({ "error": self.code, "message": self.message });
        if let (Json::Object(body), Json::Object(extra)) = (&mut body, &self.extra) { body.extend(extra.clone()); }
        let mut response = reply(self.status, body);
        if let Some(seconds) = self.extra["retryAfter"].as_u64() { response.headers_mut().insert(header::RETRY_AFTER, seconds.into()); }
        response
    }
}

/// An error as the part of the server it's in gives it: JSON for apps, text for the admin panel.
fn refusal(path: &str, e: HttpError) -> Response {
    if path == "/admin" || path.starts_with("/admin/") { (e.status, e.message).into_response() } else { e.into_response() }
}

pub fn reply(status: StatusCode, body: Json) -> Response {
    (status, [(header::CONTENT_TYPE, "application/json; charset=utf-8"), (header::CACHE_CONTROL, "no-store")], body.to_string()).into_response()
}
pub fn ok(body: Json) -> Response { reply(StatusCode::OK, body) }
pub fn done() -> Response { (StatusCode::NO_CONTENT, [(header::CACHE_CONTROL, "no-store")]).into_response() }

/// The token in `Authorization: Bearer <token>`.
pub fn bearer(headers: &HeaderMap) -> Option<&str> { headers.get(header::AUTHORIZATION)?.to_str().ok()?.strip_prefix("Bearer ").map(str::trim) }

/// A request's body, up to `limit` bytes.
pub async fn body(request: Request, limit: usize) -> Result<Bytes, HttpError> {
    let too_large = || HttpError::new(StatusCode::PAYLOAD_TOO_LARGE, "too_large", "That's too large.");
    let declared = request.headers().get(header::CONTENT_LENGTH).and_then(|v| v.to_str().ok()?.parse::<usize>().ok());
    if declared.is_some_and(|n| n > limit) { return Err(too_large()); }
    axum::body::to_bytes(Body::new(request.into_body()), limit).await.map_err(|_| too_large())
}

pub const JSON_LIMIT: usize = 1024 * 1024;

/// A request's JSON object; an empty body is an empty one.
pub async fn json_body(request: Request, limit: usize) -> Result<Map<String, Json>, HttpError> {
    let bytes = body(request, limit).await?;
    if bytes.is_empty() { return Ok(Map::new()); }
    match serde_json::from_slice(&bytes) {
        Ok(Json::Object(object)) => Ok(object),
        _ => Err(HttpError::bad_request("The request body isn't a JSON object.")),
    }
}

/// A field that has to be there, with something in it.
pub fn text<'a>(body: &'a Map<String, Json>, field: &str, max: usize) -> Result<&'a str, HttpError> {
    let value = body.get(field).and_then(Json::as_str).unwrap_or("");
    if value.trim().is_empty() { return Err(HttpError::bad_request(format!("“{field}” is missing."))); }
    if value.chars().count() > max { return Err(HttpError::bad_request(format!("“{field}” is too long."))); }
    Ok(value.trim())
}
