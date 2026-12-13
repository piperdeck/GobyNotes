//! Stickler Server's HTTP API (format/SyncFormat.md, "Protocol"): what the sync engine calls, and signing in.

use serde::Deserialize;
use serde_json::{Value as Json, json};

/// The protocol version the core speaks.
pub const PROTOCOL: u32 = 2;

/// An error the server answered with (`status`, `code`, its message in plain words), or a failure to reach it
/// (`status` 0).
#[derive(Debug, Clone, thiserror::Error)]
#[error("{message}")]
pub struct ApiError {
    pub status: u16,
    pub code: String,
    pub message: String,
}

impl From<reqwest::Error> for ApiError {
    fn from(e: reqwest::Error) -> Self {
        ApiError { status: e.status().map_or(0, |s| s.as_u16()), code: "unreachable".into(), message: e.to_string() }
    }
}

/// A note the server has for this account (`GET /api/notes`).
#[derive(Debug, Clone, PartialEq, Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteEntry {
    /// The note's UUID.
    pub id: String,
    /// Its shared document's automerge-repo ID.
    pub document: String,
    /// `owner`, `editor` or `viewer`.
    pub role: String,
    /// This person's personal document for it.
    pub personal_document: String,
}

/// A signed-in device.
#[derive(Debug, Clone)]
pub struct Session {
    pub token: String,
    pub device: String,
    pub user: String,
}

#[derive(Clone)]
pub struct Api {
    base: String,
    token: Option<String>,
    http: reqwest::Client,
}

impl Api {
    /// `base` is the server's address, such as `https://stickler.example.com`.
    pub fn new(base: &str, token: Option<String>) -> Self {
        Api { base: base.trim_end_matches('/').to_string(), token, http: reqwest::Client::new() }
    }

    pub fn base(&self) -> &str { &self.base }

    /// `/api/ws`'s address, with the token in it (WebSocket clients can't all set headers).
    pub fn websocket_url(&self) -> String {
        let ws = self.base.replacen("https://", "wss://", 1).replacen("http://", "ws://", 1);
        format!("{ws}/api/ws?token={}", self.token.as_deref().unwrap_or(""))
    }

    async fn call(&self, method: reqwest::Method, path: &str, body: Option<Json>) -> Result<reqwest::Response, ApiError> {
        let r = self.http.request(method, format!("{}/{path}", self.base));
        self.send(match body { Some(b) => r.json(&b), None => r }).await
    }

    async fn send(&self, mut r: reqwest::RequestBuilder) -> Result<reqwest::Response, ApiError> {
        if let Some(t) = &self.token { r = r.bearer_auth(t); }
        let res = r.send().await?;
        if res.status().is_success() { return Ok(res); }
        let status = res.status().as_u16();
        let body: Json = res.json().await.unwrap_or(Json::Null);
        Err(ApiError {
            status,
            code: body["error"].as_str().unwrap_or("error").into(),
            message: body["message"].as_str().unwrap_or("The server refused the request.").into(),
        })
    }

    /// Signs a device in (`POST /api/sessions`), speaking this core's protocol.
    pub async fn sign_in(&mut self, username: &str, password: &str, device_name: &str, platform: &str, app_version: &str) -> Result<Session, ApiError> {
        let body = json!({ "username": username, "password": password, "deviceName": device_name, "platform": platform,
                           "appVersion": app_version, "protocol": PROTOCOL });
        let r: Json = self.call(reqwest::Method::POST, "api/sessions", Some(body)).await?.json().await?;
        let session = Session {
            token: r["token"].as_str().unwrap_or_default().into(),
            device: r["device"]["id"].as_str().unwrap_or_default().into(),
            user: r["user"]["username"].as_str().unwrap_or(username).into(),
        };
        self.token = Some(session.token.clone());
        Ok(session)
    }

    pub async fn notes(&self) -> Result<Vec<NoteEntry>, ApiError> {
        Ok(self.call(reqwest::Method::GET, "api/notes", None).await?.json().await?)
    }

    /// Registers a note before its shared document first goes up.
    pub async fn register(&self, id: &str) -> Result<NoteEntry, ApiError> {
        Ok(self.call(reqwest::Method::POST, "api/notes", Some(json!({ "id": id.to_lowercase() }))).await?.json().await?)
    }

    /// Deletes a note for everyone (its owner), or takes this person off it.
    pub async fn delete(&self, id: &str) -> Result<(), ApiError> {
        self.call(reqwest::Method::DELETE, &format!("api/notes/{}", id.to_lowercase()), None).await.map(|_| ())
    }

    pub async fn upload_image(&self, name: &str, data: Vec<u8>) -> Result<(), ApiError> {
        self.send(self.http.put(format!("{}/api/images/{name}", self.base)).body(data)).await.map(|_| ())
    }

    pub async fn image(&self, name: &str) -> Result<Vec<u8>, ApiError> {
        Ok(self.call(reqwest::Method::GET, &format!("api/images/{name}"), None).await?.bytes().await?.to_vec())
    }
}
