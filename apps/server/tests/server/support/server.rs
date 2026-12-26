use super::Browser;
use serde_json::{Value as Json, json};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU32, Ordering};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::OnceCell;

/// A running server, on a data folder of its own that goes when the test ends.
pub struct Server {
    pub base: String,
    pub data: DataFolder,
    /// The one-time link it printed, if it has no accounts.
    pub setup_link: Option<String>,
    process: Child,
    http: reqwest::Client,
    admin: OnceCell<Browser>,
}

/// Someone signed in on a device.
#[derive(Clone, Debug)]
pub struct Account {
    pub username: String,
    pub password: String,
    pub token: String,
    pub device: String,
}

pub struct Reply {
    pub status: u16,
    pub json: Json,
    pub headers: reqwest::header::HeaderMap,
    pub bytes: Vec<u8>,
}

impl Reply {
    /// The code of the error it is, or "".
    pub fn error(&self) -> &str { self.json["error"].as_str().unwrap_or("") }
    pub fn header(&self, name: &str) -> &str { self.headers.get(name).map_or("", |v| v.to_str().unwrap()) }

    pub async fn read(response: reqwest::Response) -> Reply {
        let (status, headers) = (response.status().as_u16(), response.headers().clone());
        let bytes = response.bytes().await.unwrap().to_vec();
        Reply { status, headers, json: serde_json::from_slice(&bytes).unwrap_or(Json::Null), bytes }
    }
}

/// A temporary folder, removed when dropped.
pub struct DataFolder(PathBuf);

impl DataFolder {
    pub fn new() -> DataFolder {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!("goby-server-test-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(&dir).unwrap();
        DataFolder(dir)
    }
    pub fn path(&self) -> &Path { &self.0 }
    /// The server's database, to look at what it stored.
    pub fn database(&self) -> rusqlite::Connection { rusqlite::Connection::open(self.0.join("goby.db")).unwrap() }
}

impl Drop for DataFolder {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}

/// The server's command, with nothing of this shell's settings.
pub fn command(data: &Path) -> Command {
    let line = std::env::var("GOBY_SERVER").unwrap_or_else(|_| env!("CARGO_BIN_EXE_goby-server").to_string());
    let mut words = line.split_whitespace();
    let mut command = Command::new(words.next().expect("GOBY_SERVER is a command"));
    command.args(words);
    for (name, _) in std::env::vars().filter(|(n, _)| n.starts_with("GOBY_") || n.starts_with("STICKLER_")) { command.env_remove(name); }
    command.env("GOBY_DATA", data).env("PORT", "0").env("GOBY_ADVERTISE", "false");
    command
}

impl Server {
    /// One that accepts plain HTTP, as every test but `transport`'s needs.
    pub async fn start() -> Server { Server::with(&[("GOBY_ALLOW_HTTP", "true"), ("GOBY_SERVER_NAME", "Test server")]).await }

    pub async fn with(settings: &[(&str, &str)]) -> Server { Server::on(DataFolder::new(), settings).await }

    /// One on a data folder that may have something in it already.
    pub async fn on(data: DataFolder, settings: &[(&str, &str)]) -> Server {
        let mut process = command(data.path()).arg("serve").envs(settings.iter().copied())
            .stdout(Stdio::piped()).kill_on_drop(true).spawn().expect("the server starts");
        let mut lines = BufReader::new(process.stdout.take().unwrap()).lines();
        let (mut setup_link, mut port) = (None, None);
        while port.is_none() {
            let line = lines.next_line().await.unwrap().expect("the server says it's listening");
            if let Some(at) = line.find("/admin/setup/") { setup_link = Some(line[at..].trim().to_string()); }
            port = line.split_once("listening on port ").map(|(_, p)| p.trim().to_string());
        }
        // What it prints later is read, so it never waits for someone to.
        tokio::spawn(async move { while let Ok(Some(_)) = lines.next_line().await {} });
        let http = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
        Server { base: format!("http://localhost:{}", port.unwrap()), data, setup_link, process, http, admin: OnceCell::new() }
    }

    /// Stopped as Docker stops it, leaving its data folder.
    pub async fn stop(self) -> DataFolder {
        let Server { data, mut process, .. } = self;
        let id = process.id().expect("the server is running").to_string();
        assert!(Command::new("kill").args(["-TERM", &id]).status().await.unwrap().success());
        let ended = tokio::time::timeout(std::time::Duration::from_secs(10), process.wait()).await.expect("the server stops when asked").unwrap();
        assert!(ended.success(), "the server ended with {ended}");
        data
    }

    pub fn is_running(&mut self) -> bool { self.process.try_wait().unwrap().is_none() }

    pub fn socket_url(&self, path: &str) -> String { format!("{}{path}", self.base.replace("http://", "ws://")) }

    pub fn request(&self, method: &str, path: &str) -> reqwest::RequestBuilder {
        self.http.request(method.parse().unwrap(), format!("{}{path}", self.base))
    }

    /// An API call, with a token (or "" for none) and a JSON body (or null for none).
    pub async fn call(&self, method: &str, path: &str, token: &str, body: Json) -> Reply {
        let mut request = self.request(method, path);
        if !token.is_empty() { request = request.bearer_auth(token); }
        if !body.is_null() { request = request.json(&body); }
        Reply::read(request.send().await.unwrap()).await
    }

    pub async fn get(&self, path: &str, token: &str) -> Reply { self.call("GET", path, token, Json::Null).await }

    /// The admin panel, signed in as this server's first account, `root`.
    pub async fn admin(&self) -> &Browser { self.admin.get_or_init(|| Browser::set_up(self)).await }

    /// Someone new, joined with an invite.
    pub async fn account(&self, username: &str) -> Account {
        let code = self.admin().await.invite().await;
        let password = format!("{username}-password");
        let joined = self.call("POST", &format!("/api/invites/{code}/accept"), "", json!({
            "username": username, "displayName": username.to_uppercase(), "password": password,
            "deviceName": format!("{username}'s Mac"), "platform": "macOS", "appVersion": "0.9", "protocol": 4 })).await;
        assert_eq!(joined.status, 201, "{}", joined.json);
        Account::from(&joined.json, password)
    }

    pub async fn try_sign_in(&self, username: &str, password: &str) -> Reply {
        self.call("POST", "/api/sessions", "", json!({ "username": username, "password": password, "deviceName": format!("{username}'s Pixel"), "platform": "Android" })).await
    }

    /// Another device of an account's.
    pub async fn second_device(&self, account: &Account) -> Account {
        let reply = self.try_sign_in(&account.username, &account.password).await;
        assert_eq!(reply.status, 201, "{}", reply.json);
        Account::from(&reply.json, account.password.clone())
    }

    /// A note registered by `owner`: its entry.
    pub async fn register(&self, owner: &Account, id: &str) -> Json {
        let reply = self.call("POST", "/api/notes", &owner.token, json!({ "id": id })).await;
        assert_eq!(reply.status, 201, "{}", reply.json);
        reply.json
    }

    pub async fn share(&self, owner: &Account, id: &str, with: &str, role: &str) -> Reply {
        self.call("PUT", &format!("/api/notes/{id}/shares"), &owner.token, json!({ "username": with, "role": role })).await
    }

    /// The notes someone can see: `[id, role]`.
    pub async fn notes(&self, account: &Account) -> Vec<(String, String)> {
        let list = self.get("/api/notes", &account.token).await.json;
        list.as_array().unwrap().iter().map(|n| (n["id"].as_str().unwrap().into(), n["role"].as_str().unwrap().into())).collect()
    }

    /// Who has a note, as someone who can see it is told: `[username, role]`.
    pub async fn shares(&self, account: &Account, id: &str) -> Vec<(String, String)> {
        let list = self.get(&format!("/api/notes/{id}/shares"), &account.token).await.json;
        list.as_array().unwrap().iter().map(|s| (s["user"]["username"].as_str().unwrap().into(), s["role"].as_str().unwrap().into())).collect()
    }
}

impl Account {
    fn from(signed_in: &Json, password: String) -> Account {
        let s = |v: &Json| v.as_str().unwrap().to_string();
        Account { username: s(&signed_in["user"]["username"]), password, token: s(&signed_in["token"]), device: s(&signed_in["device"]["id"]) }
    }
}

/// `[("ann", "owner")]` as `shares` and `notes` give it.
pub fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> { list.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect() }
