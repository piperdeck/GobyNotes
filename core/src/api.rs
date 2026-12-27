//! Goby Server's HTTP API (format/SyncFormat.md, "Protocol"), one call per endpoint the apps use (ported from the
//! Mac's `ServerAPI`).

use base64::Engine as _;
use reqwest::{Method, Url};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value as Json, json};
use std::collections::BTreeSet;
use std::sync::{Arc, OnceLock};

/// The protocol version the core speaks.
pub const PROTOCOL: u32 = 4;

/// An error the server answered with (`status`, `code`, its message in plain words), or a failure to reach it
/// (`status` 0: `offline`, `untrusted`).
#[derive(Debug, Clone, thiserror::Error)]
#[error("{message}")]
pub struct ApiError {
    pub status: u16,
    pub code: String,
    pub message: String,
}

impl ApiError {
    fn new(status: u16, code: &str, message: &str) -> Self { ApiError { status, code: code.into(), message: message.into() } }
}

impl From<reqwest::Error> for ApiError {
    fn from(e: reqwest::Error) -> Self {
        if e.is_decode() { return ApiError::new(200, "not_json", "The server answered with something Goby doesn't understand."); }
        if format!("{e:?}").contains("Certificate") || format!("{e:?}").contains("certificate") {
            return ApiError::new(0, "untrusted", "The server's certificate isn't trusted.");
        }
        ApiError::new(0, "offline", "Can't reach this address.")
    }
}

/// The TLS settings every connection uses: the device's own trust store, so a server whose certificate is trusted only
/// on this device (a self-hosted server's own certificate authority) works as it does in the device's browser.
pub(crate) fn tls() -> Arc<rustls::ClientConfig> {
    static TLS: OnceLock<Arc<rustls::ClientConfig>> = OnceLock::new();
    TLS.get_or_init(|| {
        #[cfg(not(target_os = "android"))]
        use rustls_platform_verifier::BuilderVerifierExt;
        // ring, as reqwest's rustls uses: aws-lc-rs (post-quantum key exchange) needs CMake and more to cross-compile.
        #[allow(deprecated)]
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let builder = rustls::ClientConfig::builder_with_provider(provider.clone()).with_safe_default_protocol_versions();
        #[cfg(target_os = "android")]
        let builder = builder.and_then(|b| Ok(b.dangerous().with_custom_certificate_verifier(Arc::new(
            crate::android::Verifier(rustls_platform_verifier::Verifier::new(provider)?)))));
        #[cfg(not(target_os = "android"))]
        let builder = builder.and_then(|b| b.with_platform_verifier());
        let config = builder.expect("the platform's certificate verifier").with_no_client_auth();
        Arc::new(config)
    }).clone()
}

/// Whether a certificate names an OCSP responder: its DER holds the id-ad-ocsp OID (1.3.6.1.5.5.7.48.1). Seeing it
/// where it isn't one only keeps Android's stricter answer.
#[allow(dead_code)]
pub(crate) fn names_ocsp_responder(der: &[u8]) -> bool {
    der.windows(10).any(|w| w == [0x06, 0x08, 0x2b, 0x06, 0x01, 0x05, 0x05, 0x07, 0x30, 0x01])
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, uniffi::Record)]
#[serde(rename_all = "camelCase")]
pub struct Info {
    pub name: String,
    pub version: String,
    pub protocols: Vec<u32>,
    pub allows_http: bool,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, uniffi::Record)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub username: String,
    pub display_name: String,
    /// `#RRGGBB`.
    pub color: String,
    /// A path to fetch it from (`Api::data`).
    pub photo: Option<String>,
}

/// The account as `GET /api/me` says.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, uniffi::Record)]
#[serde(rename_all = "camelCase")]
pub struct Me {
    #[serde(flatten)]
    pub profile: Profile,
    pub admin: bool,
    pub must_change_password: bool,
    /// Bytes, or none for no limit.
    pub quota: Option<u64>,
    pub used: u64,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, uniffi::Record)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    pub id: String,
    pub name: String,
    pub platform: String,
    pub app_version: Option<String>,
    pub last_seen: Option<String>,
    pub current: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, uniffi::Record)]
pub struct Share {
    pub user: Profile,
    /// `owner`, `editor` or `viewer`.
    pub role: String,
}

/// A note the server has for this account (`GET /api/notes`).
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, uniffi::Record)]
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
    /// None for an orphaned note.
    #[serde(default)]
    pub owner: Option<Profile>,
}

/// A signed-in device.
#[derive(Debug, Clone, uniffi::Record)]
pub struct SignedIn {
    pub token: String,
    pub device: Device,
    pub user: Me,
}

#[derive(Deserialize)]
struct SessionJson { token: String, device: Device, user: Me }

/// The server's address as typed: `notes.example.com`, `host:8443`, `https://host/goby` or an IP address. With no
/// scheme it's `https://`. None when it isn't an address at all.
pub fn address(typed: &str) -> Option<String> {
    let text = typed.trim().trim_end_matches('/');
    if text.is_empty() || text.contains(' ') { return None; }
    let text = if text.contains("://") { text.to_string() } else { format!("https://{text}") };
    let url = Url::parse(&text).ok()?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none_or(str::is_empty) { return None; }
    Some(text)
}

/// Whether plain HTTP may go to this address: only a private one (specs/features/sync.md, "Encrypted and unencrypted
/// connections").
pub fn is_private(address: &str) -> bool {
    let Some(host) = Url::parse(address).ok().and_then(|u| u.host_str().map(str::to_lowercase)) else { return false };
    if host == "localhost" || host.ends_with(".local") || host.ends_with(".ts.net") { return true; }
    let parts: Vec<u32> = host.split('.').filter_map(|p| p.parse().ok()).collect();
    if parts.len() != 4 { return false; }
    parts[0] == 10 || parts[0] == 127 || (parts[0] == 192 && parts[1] == 168)
        || (parts[0] == 172 && (16..=31).contains(&parts[1])) || (parts[0] == 100 && (64..=127).contains(&parts[1]))
}

#[derive(Clone)]
pub struct Api {
    base: String,
    token: Option<String>,
    http: reqwest::Client,
}

impl Api {
    /// `base` is the server's address, such as `https://goby.example.com`.
    pub fn new(base: &str, token: Option<String>) -> Self {
        let http = reqwest::Client::builder().use_preconfigured_tls((*tls()).clone())
            .timeout(std::time::Duration::from_secs(30)).build().expect("an HTTP client");
        Api { base: base.trim_end_matches('/').to_string(), token, http }
    }

    pub fn base(&self) -> &str { &self.base }
    pub fn token(&self) -> Option<&str> { self.token.as_deref() }

    /// A WebSocket's address under the server's (`api/ws`, `api/live`), with the token in it (WebSocket clients can't
    /// all set headers).
    pub fn websocket_url(&self, path: &str) -> String {
        let ws = self.base.replacen("https://", "wss://", 1).replacen("http://", "ws://", 1);
        format!("{ws}/{path}?token={}", self.token.as_deref().unwrap_or(""))
    }

    /// An address under the server's, its path given in parts, each escaped.
    fn url(&self, parts: &[&str]) -> Url {
        let mut url = Url::parse(&format!("{}/", self.base)).expect("the server's address");
        url.path_segments_mut().expect("a base").pop_if_empty().extend(parts);
        url
    }

    async fn send(&self, mut r: reqwest::RequestBuilder) -> Result<reqwest::Response, ApiError> {
        if let Some(t) = &self.token { r = r.bearer_auth(t); }
        let res = r.send().await?;
        if res.status().is_success() { return Ok(res); }
        let status = res.status().as_u16();
        let body: Json = res.json().await.unwrap_or(Json::Null);
        let (code, message) = match status {
            404 => ("not_found".to_string(), "No server at this address.".to_string()),
            _ => (format!("http_{status}"), format!("The server answered with an error ({status}).")),
        };
        Err(ApiError {
            status,
            code: body["error"].as_str().map_or(code, Into::into),
            message: body["message"].as_str().map_or(message, Into::into),
        })
    }

    async fn call(&self, method: Method, parts: &[&str], body: Option<Json>) -> Result<reqwest::Response, ApiError> {
        let r = self.http.request(method, self.url(parts));
        self.send(match body { Some(b) => r.json(&b), None => r }).await
    }

    async fn get<T: DeserializeOwned>(&self, method: Method, parts: &[&str], body: Option<Json>) -> Result<T, ApiError> {
        Ok(self.call(method, parts, body).await?.json().await?)
    }

    // Finding a server and signing in

    /// The server at this address, if it speaks this core's protocol.
    pub async fn info(&self) -> Result<Info, ApiError> {
        let info: Info = self.get(Method::GET, &["api", "info"], None).await.map_err(|e| {
            if e.status == 404 || e.code == "not_json" { ApiError { code: "no_server".into(), ..e } } else { e }
        })?;
        if !info.protocols.contains(&PROTOCOL) {
            // Which side is behind: a server that only speaks older protocols needs updating, not the app.
            return Err(if info.protocols.iter().all(|&p| p < PROTOCOL) {
                ApiError::new(426, "server_too_old", "This Goby Server needs updating to work with this version of Goby.")
            } else {
                ApiError::new(426, "app_too_old", "This is a Goby Server, but it needs a newer version of Goby.")
            });
        }
        Ok(info)
    }

    fn signed_in(&mut self, r: SessionJson) -> SignedIn {
        self.token = Some(r.token.clone());
        SignedIn { token: r.token, device: r.device, user: r.user }
    }

    /// Signs a device in (`POST /api/sessions`), speaking this core's protocol.
    pub async fn sign_in(&mut self, username: &str, password: &str, device_name: &str, platform: &str, app_version: &str) -> Result<SignedIn, ApiError> {
        let body = json!({ "username": username, "password": password, "deviceName": device_name, "platform": platform,
                           "appVersion": app_version, "protocol": PROTOCOL });
        let r = self.get(Method::POST, &["api", "sessions"], Some(body)).await?;
        Ok(self.signed_in(r))
    }

    /// Makes an account with an invite, and signs this device into it.
    #[allow(clippy::too_many_arguments)]
    pub async fn accept_invite(&mut self, code: &str, username: &str, display_name: &str, password: &str, device_name: &str,
                               platform: &str, app_version: &str) -> Result<SignedIn, ApiError> {
        let body = json!({ "username": username, "displayName": display_name, "password": password, "deviceName": device_name,
                           "platform": platform, "appVersion": app_version, "protocol": PROTOCOL });
        let r = self.get(Method::POST, &["api", "invites", code, "accept"], Some(body)).await?;
        Ok(self.signed_in(r))
    }

    // The account

    pub async fn me(&self) -> Result<Me, ApiError> { self.get(Method::GET, &["api", "me"], None).await }

    /// Changes the profile: only what's given. `photo` is PNG or JPEG data, or `Some(None)` to remove it.
    pub async fn update_profile(&self, display_name: Option<&str>, color: Option<&str>, photo: Option<Option<&[u8]>>) -> Result<(), ApiError> {
        let mut body = serde_json::Map::new();
        if let Some(d) = display_name { body.insert("displayName".into(), d.into()); }
        if let Some(c) = color { body.insert("color".into(), c.into()); }
        if let Some(p) = photo { body.insert("photo".into(), p.map_or(Json::Null, |p| base64::engine::general_purpose::STANDARD.encode(p).into())); }
        self.call(Method::PATCH, &["api", "me"], Some(Json::Object(body))).await.map(drop)
    }

    /// Up to 10 profiles whose username or display name contains `query`.
    pub async fn users(&self, query: &str) -> Result<Vec<Profile>, ApiError> {
        let mut url = self.url(&["api", "users"]);
        url.query_pairs_mut().append_pair("query", query);
        Ok(self.send(self.http.get(url)).await?.json().await?)
    }

    pub async fn change_password(&self, current: &str, new: &str) -> Result<(), ApiError> {
        self.call(Method::POST, &["api", "password"], Some(json!({ "current": current, "new": new }))).await.map(drop)
    }

    pub async fn devices(&self) -> Result<Vec<Device>, ApiError> { self.get(Method::GET, &["api", "devices"], None).await }

    pub async fn rename_device(&self, name: &str) -> Result<(), ApiError> {
        self.call(Method::PATCH, &["api", "devices", "current"], Some(json!({ "name": name }))).await.map(drop)
    }

    /// Signs a device out: `current` for this one.
    pub async fn sign_out(&self, device: &str) -> Result<(), ApiError> {
        self.call(Method::DELETE, &["api", "devices", device], None).await.map(drop)
    }

    /// The synced settings (format/Settings.md), one JSON object.
    pub async fn settings(&self) -> Result<serde_json::Map<String, Json>, ApiError> {
        self.get(Method::GET, &["api", "settings"], None).await
    }

    /// Merges `changes` into the synced settings (`null` removes a key), and returns them all.
    pub async fn put_settings(&self, changes: &serde_json::Map<String, Json>) -> Result<serde_json::Map<String, Json>, ApiError> {
        self.get(Method::PUT, &["api", "settings"], Some(Json::Object(changes.clone()))).await
    }

    /// Something at a path the server gave (a profile's `photo`), under the server's address.
    pub async fn data(&self, path: &str) -> Result<Vec<u8>, ApiError> {
        let url = Url::parse(&format!("{}/", self.base)).and_then(|u| u.join(path.trim_start_matches('/')))
            .map_err(|_| ApiError::new(0, "bad_path", "That isn't a path on the server."))?;
        Ok(self.send(self.http.get(url)).await?.bytes().await?.to_vec())
    }

    // Notes

    pub async fn notes(&self) -> Result<Vec<NoteEntry>, ApiError> { self.get(Method::GET, &["api", "notes"], None).await }

    /// The notes this account had and doesn't any more: deleted, or it was taken off them. None from a server too old
    /// to say.
    pub async fn removed_notes(&self) -> Result<Option<Vec<String>>, ApiError> {
        known(self.get(Method::GET, &["api", "notes", "removed"], None).await)
    }

    /// Registers a note before its shared document first goes up.
    pub async fn register(&self, id: &str) -> Result<NoteEntry, ApiError> {
        self.get(Method::POST, &["api", "notes"], Some(json!({ "id": id.to_lowercase() }))).await
    }

    /// Deletes a note for everyone (its owner), or takes this person off it.
    pub async fn delete(&self, id: &str) -> Result<(), ApiError> {
        self.call(Method::DELETE, &["api", "notes", &id.to_lowercase()], None).await.map(drop)
    }

    pub async fn shares(&self, id: &str) -> Result<Vec<Share>, ApiError> {
        self.get(Method::GET, &["api", "notes", &id.to_lowercase(), "shares"], None).await
    }

    /// Shares a note, changes someone's role in it (`editor`, `viewer`), or makes them its owner (`owner`).
    pub async fn share(&self, id: &str, username: &str, role: &str) -> Result<Vec<Share>, ApiError> {
        self.get(Method::PUT, &["api", "notes", &id.to_lowercase(), "shares"], Some(json!({ "username": username, "role": role }))).await
    }

    pub async fn unshare(&self, id: &str, username: &str) -> Result<(), ApiError> {
        self.call(Method::DELETE, &["api", "notes", &id.to_lowercase(), "shares", username], None).await.map(drop)
    }

    // Images

    /// Uploads an image by its note-format name.
    pub async fn upload_image(&self, name: &str, data: Vec<u8>) -> Result<(), ApiError> {
        let r = self.http.put(self.url(&["api", "images", name])).header("content-type", "application/octet-stream").body(data);
        self.send(r).await.map(drop)
    }

    /// Which of these images the server doesn't have. None from a server too old to say.
    pub async fn missing_images(&self, names: &BTreeSet<String>) -> Result<Option<Vec<String>>, ApiError> {
        known(self.get(Method::POST, &["api", "images", "missing"], Some(json!({ "names": names }))).await)
    }

    pub async fn image(&self, name: &str) -> Result<Vec<u8>, ApiError> {
        Ok(self.call(Method::GET, &["api", "images", name], None).await?.bytes().await?.to_vec())
    }
}

/// None where the server doesn't have this call yet.
fn known<T>(answer: Result<T, ApiError>) -> Result<Option<T>, ApiError> {
    match answer { Ok(t) => Ok(Some(t)), Err(e) if e.status == 404 => Ok(None), Err(e) => Err(e) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        assert_eq!(address(" notes.example.com/ ").as_deref(), Some("https://notes.example.com"));
        assert_eq!(address("host:8443").as_deref(), Some("https://host:8443"));
        assert_eq!(address("http://10.0.0.2/goby").as_deref(), Some("http://10.0.0.2/goby"));
        assert_eq!(address("not an address"), None);
        assert_eq!(address("ftp://host"), None);
        assert!(is_private("http://192.168.1.4:8080") && is_private("http://mac.local") && is_private("http://100.64.0.1"));
        assert!(!is_private("http://example.com") && !is_private("http://172.32.0.1"));
    }

    #[test]
    fn paths_are_escaped_under_the_servers() {
        let api = Api::new("https://host/goby/", None);
        assert_eq!(api.url(&["api", "notes", "x", "shares", "a b/c"]).as_str(), "https://host/goby/api/notes/x/shares/a%20b%2Fc");
        assert_eq!(api.websocket_url("api/live"), "wss://host/goby/api/live?token=");
    }

    #[test]
    fn an_ocsp_responder_is_found() {
        // Authority Information Access entries: an OCSP responder's, then only a CA issuer's (as Let's Encrypt's now).
        let ocsp = [0x30, 0x0e, 0x06, 0x08, 0x2b, 0x06, 0x01, 0x05, 0x05, 0x07, 0x30, 0x01, 0x86, 0x02, b'h', b't'];
        let issuer = [0x30, 0x0e, 0x06, 0x08, 0x2b, 0x06, 0x01, 0x05, 0x05, 0x07, 0x30, 0x02, 0x86, 0x02, b'h', b't'];
        assert!(names_ocsp_responder(&ocsp));
        assert!(!names_ocsp_responder(&issuer));
    }
}
