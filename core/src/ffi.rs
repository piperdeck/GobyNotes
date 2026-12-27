//! What the apps call through UniFFI: `Server` (the HTTP API, for signing in and the account) and `SyncClient` (a
//! signed-in device's sync), with the app's side as the foreign trait `SyncHost` (engine.rs). Async calls run on a Tokio
//! runtime the core owns, so the apps await them from their own (Swift concurrency, Kotlin coroutines).

use crate::api::{self, Api, ApiError, Device, Info, Me, NoteEntry, Profile, Share, SignedIn};
use crate::engine::{EngineError, SyncHost};
use crate::session::{self, Plan, TextRange, Session, SyncStatus};
use std::sync::{Arc, LazyLock, Mutex};

static RUNTIME: LazyLock<tokio::runtime::Runtime> = LazyLock::new(|| {
    tokio::runtime::Builder::new_multi_thread().worker_threads(2).thread_name("goby-sync").enable_all().build()
        .expect("the core's runtime")
});

/// Runs `f` on the core's runtime; the handle can be awaited from any executor.
async fn run<T: Send + 'static>(f: impl Future<Output = T> + Send + 'static) -> T {
    RUNTIME.spawn(f).await.expect("a sync task panicked")
}

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum SyncFailure {
    /// The server refused (`status`, `code` as in format/SyncFormat.md), or couldn't be reached (`status` 0: `offline`,
    /// `untrusted`). `detail` is in words to show (not `message`, which Kotlin's exceptions already have).
    #[error("{detail}")]
    Server { status: u16, code: String, detail: String },
    #[error("{detail}")]
    Other { detail: String },
}

impl From<ApiError> for SyncFailure {
    fn from(e: ApiError) -> Self { SyncFailure::Server { status: e.status, code: e.code, detail: e.message } }
}

impl From<EngineError> for SyncFailure {
    fn from(e: EngineError) -> Self {
        match e { EngineError::Api(e) => e.into(), e => SyncFailure::Other { detail: e.to_string() } }
    }
}

type Result<T> = std::result::Result<T, SyncFailure>;

/// The server's address as typed, or none when it isn't one (`https://` is assumed).
#[uniffi::export]
pub fn server_address(typed: String) -> Option<String> { api::address(&typed) }

#[derive(Clone, uniffi::Record)]
pub struct FoundServer {
    pub address: String,
    pub info: Info,
}

/// Looks for a server at a typed address (specs/features/sync.md, "Connecting", step 3).
#[uniffi::export]
pub async fn look_up(typed: String) -> Result<FoundServer> {
    run(async move { session::look_up(&typed).await.map(|(address, info)| FoundServer { address, info }).map_err(Into::into) }).await
}

/// Goby Server's HTTP API at an address, signed in or not.
#[derive(uniffi::Object)]
pub struct Server(Mutex<Api>);

impl Server {
    fn api(&self) -> Api { self.0.lock().unwrap().clone() }

    async fn call<T: Send + 'static, F: Future<Output = std::result::Result<T, ApiError>> + Send + 'static>(&self, f: impl FnOnce(Api) -> F + Send + 'static) -> Result<T> {
        let api = self.api();
        run(async move { f(api).await.map_err(Into::into) }).await
    }
}

#[uniffi::export]
impl Server {
    #[uniffi::constructor]
    pub fn new(address: String, token: Option<String>) -> Arc<Self> { Arc::new(Server(Mutex::new(Api::new(&address, token)))) }

    pub fn address(&self) -> String { self.api().base().to_string() }
    pub fn token(&self) -> Option<String> { self.api().token().map(Into::into) }

    pub async fn info(&self) -> Result<Info> { self.call(move |a| async move { a.info().await }).await }

    /// Signs this device in; from then on the server's calls are made as it.
    pub async fn sign_in(&self, username: String, password: String, device_name: String, platform: String, app_version: String) -> Result<SignedIn> {
        let mut api = self.api();
        let (api, signed) = run(async move {
            let r = api.sign_in(&username, &password, &device_name, &platform, &app_version).await;
            (api, r)
        }).await;
        *self.0.lock().unwrap() = api;
        Ok(signed?)
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn accept_invite(&self, code: String, username: String, display_name: String, password: String, device_name: String,
                               platform: String, app_version: String) -> Result<SignedIn> {
        let mut api = self.api();
        let (api, signed) = run(async move {
            let r = api.accept_invite(&code, &username, &display_name, &password, &device_name, &platform, &app_version).await;
            (api, r)
        }).await;
        *self.0.lock().unwrap() = api;
        Ok(signed?)
    }

    /// What the first sync would do with the notes on this device (their IDs).
    pub async fn plan(&self, local: Vec<String>) -> Result<Plan> { self.call(move |a| async move { session::plan(&a, &local).await }).await }

    pub async fn me(&self) -> Result<Me> { self.call(move |a| async move { a.me().await }).await }

    /// Changes the profile: only what's given. `photo` is PNG or JPEG data; `remove_photo` takes it away.
    pub async fn update_profile(&self, display_name: Option<String>, color: Option<String>, photo: Option<Vec<u8>>, remove_photo: bool) -> Result<()> {
        self.call(move |a| async move {
            let photo = if remove_photo { Some(None) } else { photo.as_deref().map(Some) };
            a.update_profile(display_name.as_deref(), color.as_deref(), photo).await
        }).await
    }

    pub async fn users(&self, query: String) -> Result<Vec<Profile>> { self.call(move |a| async move { a.users(&query).await }).await }
    pub async fn change_password(&self, current: String, new: String) -> Result<()> {
        self.call(move |a| async move { a.change_password(&current, &new).await }).await
    }
    pub async fn devices(&self) -> Result<Vec<Device>> { self.call(move |a| async move { a.devices().await }).await }
    pub async fn rename_device(&self, name: String) -> Result<()> { self.call(move |a| async move { a.rename_device(&name).await }).await }
    /// Signs a device out: `current` for this one.
    pub async fn sign_out(&self, device: String) -> Result<()> { self.call(move |a| async move { a.sign_out(&device).await }).await }
    /// Something at a path the server gave (a profile's photo).
    pub async fn data(&self, path: String) -> Result<Vec<u8>> { self.call(move |a| async move { a.data(&path).await }).await }
    pub async fn notes(&self) -> Result<Vec<NoteEntry>> { self.call(move |a| async move { a.notes().await }).await }
    pub async fn shares(&self, note: String) -> Result<Vec<Share>> { self.call(move |a| async move { a.shares(&note).await }).await }
    /// Shares a note, changes someone's role in it (`editor`, `viewer`), or makes them its owner (`owner`).
    pub async fn share(&self, note: String, username: String, role: String) -> Result<Vec<Share>> {
        self.call(move |a| async move { a.share(&note, &username, &role).await }).await
    }
    pub async fn unshare(&self, note: String, username: String) -> Result<()> {
        self.call(move |a| async move { a.unshare(&note, &username).await }).await
    }
}

/// A signed-in device's sync (specs/features/sync.md): its notes kept in step with the server, presence, the synced
/// settings. What changes is told to the app through `SyncHost::event`.
#[derive(uniffi::Object)]
pub struct SyncClient(Session);

/// Starts syncing the `library` as the device `server` is signed in as (its token, the account's `username`, the
/// `device` ID).
#[uniffi::export]
pub async fn start_sync(host: Arc<dyn SyncHost>, library: Arc<crate::library::NoteLibrary>, server: Arc<Server>, username: String,
                        device: String) -> Result<Arc<SyncClient>> {
    let api = server.api();
    let session = run(async move { Session::start(host, library, api, &username, &device).await }).await?;
    Ok(Arc::new(SyncClient(session)))
}

#[uniffi::export]
impl SyncClient {
    pub fn status(&self) -> SyncStatus { self.0.status() }

    /// Catches up with the server now (Sync Now, waking).
    pub async fn sync_now(&self) { let s = self.0.clone(); run(async move { s.sync_now().await }).await }

    /// The app saved a note, or deleted it (it no longer has it).
    pub async fn note_changed(&self, id: String) -> Result<()> {
        let s = self.0.clone();
        Ok(run(async move { s.engine().note_changed(&id).await }).await?)
    }

    /// The note's role for this person, once the server has it: `owner`, `editor` or `viewer`.
    pub async fn role(&self, id: String) -> Option<String> { let s = self.0.clone(); run(async move { s.engine().role(&id).await }).await }

    /// Every note the server has listed for this account, as it last listed it.
    pub async fn notes(&self) -> Vec<NoteEntry> { let s = self.0.clone(); run(async move { s.engine().entries().await }).await }

    /// The notes paused on this device.
    pub async fn paused(&self) -> Vec<String> { let s = self.0.clone(); run(async move { s.engine().paused().await.into_iter().collect() }).await }

    pub async fn set_paused(&self, id: String, paused: bool) -> Result<()> {
        let s = self.0.clone();
        Ok(run(async move { s.set_paused(&id, paused).await }).await?)
    }

    /// This device is in the note, with its cursors and selections here (UTF-16, in the saved text).
    pub fn present(&self, id: String, ranges: Vec<TextRange>) {
        // Done now, not in a task, which could come after a `leave` called next.
        let _runtime = RUNTIME.enter();
        self.0.present(&id, ranges);
    }

    /// This device closed the note.
    pub async fn leave(&self, id: String) { let s = self.0.clone(); run(async move { s.leave(&id).await }).await }

    /// The person changed these synced settings here, as a JSON object (`null` for one back to its default).
    pub async fn settings_changed(&self, changes: String) -> Result<()> {
        let s = self.0.clone();
        Ok(run(async move { s.settings_changed(&changes).await }).await?)
    }

    /// Stops syncing. Saves still go into the documents, and go up after the next `start_sync`.
    pub async fn stop(&self) { let s = self.0.clone(); run(async move { s.stop().await }).await }

    /// Keeps the notes this person owns, removes the ones shared with them, forgets the documents, and signs this
    /// device out. The app then forgets the token.
    pub async fn sign_out(&self) { let s = self.0.clone(); run(async move { s.sign_out().await }).await }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calls_run_on_the_cores_runtime_from_anywhere() {
        // No Tokio runtime here, as in an app: the call still works.
        let server = Server::new("http://127.0.0.1:9".into(), None);
        let e = futures::executor::block_on(server.info()).unwrap_err();
        assert!(matches!(e, SyncFailure::Server { status: 0, ref code, .. } if code == "offline"), "{e:?}");
        assert_eq!(server_address("host:8443".into()).as_deref(), Some("https://host:8443"));
    }
}
