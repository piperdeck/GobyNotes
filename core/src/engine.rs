//! Keeps an app's notes in sync with Stickler Server (specs/features/sync.md, "When changes go up and come down";
//! ported from the Mac's `SyncEngine`), on `samod`, the Rust automerge-repo.
//!
//! Each note on the server has its shared document and this person's personal document, kept in the app's storage
//! (`SyncHost`) by `samod`. Each save of a note is written into them as one change with a message saying who made it,
//! which `samod` sends up; changes that come down are read back into a note and handed to the app. On each connection,
//! `catch_up` matches the device's notes with the server's.
//!
//! The app keeps its notes (until the core owns them, rust-core step 4). It tells the engine when it saved one
//! (`note_changed`), and the engine hands it notes that changed elsewhere (`SyncHost::save_note`). Handing a note back to
//! the engine that came from it changes nothing, so the app needn't tell the two apart.

use crate::api::{Api, ApiError, NoteEntry};
use crate::sync::{self, Note, SyncError};
use automerge::{Automerge, ChangeHash, ReadDoc};
use futures::{FutureExt, SinkExt, StreamExt, TryStreamExt, future::BoxFuture};
use samod::storage::{Storage, StorageKey};
use samod::{BackoffConfig, DialError, DialerEvent, DocHandle, DocumentId, Repo, Transport, Url};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::str::FromStr;
use std::sync::{Arc, Weak};
use std::time::Duration;
use tokio::sync::Mutex;
use tokio_tungstenite::tungstenite::Message;

/// A value in the app's storage, with its key.
#[derive(Debug, Clone, uniffi::Record)]
pub struct Stored {
    pub key: String,
    pub data: Vec<u8>,
}

/// What the app supplies: its notes, its images, and storage for the documents and the engine's state.
/// Called from the engine's threads; each call should return quickly.
#[uniffi::export(with_foreign)]
pub trait SyncHost: Send + Sync {
    /// The IDs of every note the app has.
    fn note_ids(&self) -> Vec<String>;
    /// A note's JSON, as its file holds it.
    fn note(&self, id: String) -> Option<String>;
    /// A note changed elsewhere: save it, and show it if it's open.
    fn save_note(&self, json: String);
    /// The note was deleted for everyone, or this person was taken off it.
    fn delete_note(&self, id: String);
    /// Write any edits waiting in the note's window to the app's copy now, before the note changes.
    fn flush_edits(&self, id: String);
    /// A note shared with this person, arriving for the first time with no personal values yet: give it this
    /// person's own, as for a new note (specs/features/sharing.md).
    fn shared_note_arrives(&self, json: String) -> String;
    /// The names of the images the app's notes use.
    fn image_names(&self) -> Vec<String>;
    fn read_image(&self, name: String) -> Option<Vec<u8>>;
    fn write_image(&self, name: String, data: Vec<u8>);
    /// Storage, by key. Keys are paths of `/`-separated parts.
    fn load(&self, key: String) -> Option<Vec<u8>>;
    /// Every key starting with `prefix`, with its value.
    fn load_prefix(&self, prefix: String) -> Vec<Stored>;
    fn put(&self, key: String, data: Vec<u8>);
    fn remove(&self, key: String);
    /// Something the app shows changed: the connection, who's in a note, the account (`Session`).
    fn event(&self, event: crate::session::SyncEvent);
    /// The device's own values of the synced settings (format/Settings.md), as one JSON object, for an account that
    /// has none yet.
    fn settings(&self) -> String;
    /// The account's synced settings, read on connecting and whenever another device changes them: a key that's missing
    /// is back to its default.
    fn apply_settings(&self, json: String);
}

#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    #[error(transparent)]
    Api(#[from] ApiError),
    #[error(transparent)]
    Sync(#[from] SyncError),
    #[error(transparent)]
    Automerge(#[from] automerge::AutomergeError),
    #[error("{0}")]
    Other(String),
}

type Result<T> = std::result::Result<T, EngineError>;

const STATE_KEY: &str = "sync/state.json";
const DOCS: &str = "sync/docs";
const PAUSED: &str = "sync/paused";

/// What the engine remembers between launches.
#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct State {
    /// The server's entry for every note it has given this device.
    entries: BTreeMap<String, NoteEntry>,
    /// Notes deleted here while offline, to delete on the server when it's back.
    pending_deletes: BTreeSet<String>,
    /// Images the server has.
    uploaded: BTreeSet<String>,
    /// Notes whose syncing is paused on this device (specs/features/sync.md, "The sync indicator in a note").
    #[serde(default)]
    paused: BTreeSet<String>,
}

struct Live {
    state: State,
    docs: HashMap<String, (DocHandle, DocHandle)>,
    /// Each note's documents' heads when the engine last wrote or read them, to tell others' changes from its own.
    seen: HashMap<String, (Vec<ChangeHash>, Vec<ChangeHash>)>,
    /// A paused note's edits go into forks of its documents, which nothing syncs, until it's resumed.
    forks: HashMap<String, (Automerge, Automerge)>,
    connected: bool,
}

struct Inner {
    host: Arc<dyn SyncHost>,
    api: Api,
    repo: Repo,
    /// Each change's commit message (format/SyncFormat.md, "Who made a change").
    message: String,
    /// Everything the engine does happens under this lock, one thing at a time.
    live: Mutex<Live>,
    stopped: std::sync::atomic::AtomicBool,
    /// Each note handed to the app (`save_note`), so others' cursors in it can be placed again ([`Engine::place`]).
    rendered: tokio::sync::broadcast::Sender<String>,
}

#[derive(Clone)]
pub struct Engine(Arc<Inner>);

impl Engine {
    /// Loads the documents from storage. Works offline: saves queue in the documents until `connect`.
    pub async fn start(host: Arc<dyn SyncHost>, api: Api, user: &str, device: &str) -> Result<Engine> {
        let repo = Repo::build_tokio().with_storage(HostStorage(host.clone())).load().await;
        let state: State = host.load(STATE_KEY.into()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let message = serde_json::json!({ "device": device, "user": user }).to_string();
        let engine = Engine(Arc::new(Inner {
            host, api, repo, message,
            live: Mutex::new(Live { state, docs: HashMap::new(), seen: HashMap::new(), forks: HashMap::new(), connected: false }),
            stopped: Default::default(),
            rendered: tokio::sync::broadcast::channel(64).0,
        }));
        let mut live = engine.0.live.lock().await;
        for (id, entry) in live.state.entries.clone() {
            // From storage only: one that isn't there is fetched on the next catch-up.
            if let (Some(s), Some(p)) = (engine.local(&entry.document).await, engine.local(&entry.personal_document).await) {
                engine.hold(&mut live, &id, s, p);
            }
        }
        for id in live.state.paused.clone() {
            let load = |part| engine.0.host.load(format!("{PAUSED}/{id}/{part}").into()).and_then(|b| Automerge::load(&b).ok());
            if let (Some(s), Some(p)) = (load("shared"), load("personal")) { live.forks.insert(id, (s, p)); }
        }
        drop(live);
        Ok(engine)
    }

    /// Connects to `/api/ws`, reconnecting when the connection drops. The stream says each time it connects (true),
    /// when the caller should `catch_up`, and each time it drops (false).
    pub fn connect(&self) -> Result<futures::stream::BoxStream<'static, bool>> {
        let url = Url::parse(&self.0.api.websocket_url("api/ws")).map_err(|e| EngineError::Other(e.to_string()))?;
        let dialer = self.0.repo.dial(BackoffConfig::default(), Arc::new(WsDialer(url))).map_err(|_| EngineError::Other("stopped".into()))?;
        let weak = Arc::downgrade(&self.0);
        let (tx, rx) = futures::channel::mpsc::unbounded();
        tokio::spawn(async move {
            let mut events = dialer.events();
            while let Some(event) = events.next().await {
                let up = match event {
                    DialerEvent::Connected { .. } => true,
                    DialerEvent::Disconnected { .. } => false,
                    _ => continue,
                };
                let Some(inner) = weak.upgrade() else { return };
                if !up { inner.live.lock().await.connected = false; }
                if tx.unbounded_send(up).is_err() { return; }
            }
        });
        Ok(rx.boxed())
    }

    pub async fn stop(&self) {
        // samod's stop never returns a second time.
        if self.0.stopped.swap(true, std::sync::atomic::Ordering::SeqCst) { return; }
        self.0.repo.stop().await;
    }

    /// Every note's documents, and the engine's state, removed from storage (signing out).
    pub async fn forget(&self) {
        self.stop().await;
        let mut live = self.0.live.lock().await;
        for s in self.0.host.load_prefix("sync/".into()) { self.0.host.remove(s.key); }
        live.docs.clear();
        live.seen.clear();
        live.state = State::default();
    }

    /// The note's role for this person, once the server has it: `owner`, `editor` or `viewer`.
    pub async fn role(&self, id: &str) -> Option<String> {
        self.0.live.lock().await.state.entries.get(&key(id)).map(|e| e.role.clone())
    }

    /// Every note the server has listed for this account, as it last listed it.
    pub async fn entries(&self) -> Vec<NoteEntry> {
        self.0.live.lock().await.state.entries.values().cloned().collect()
    }

    pub fn api(&self) -> &Api { &self.0.api }

    // Pausing

    pub async fn paused(&self) -> BTreeSet<String> { self.0.live.lock().await.state.paused.clone() }

    /// Stops the note's changes going up or coming down on this device: its edits go into forks of its documents,
    /// which nothing syncs. It stays paused across launches.
    pub async fn pause(&self, id: &str) {
        let id = key(id);
        let mut live = self.0.live.lock().await;
        if !live.state.paused.insert(id.clone()) { return; }
        if let Some((s, p)) = live.docs.get(&id) {
            let forks = (s.with_document(|d| d.fork()), p.with_document(|d| d.fork()));
            live.forks.insert(id.clone(), forks);
            self.save_forks(&mut live, &id);
        }
        self.save_state(&live);
    }

    /// Merges both ways, as after being offline: the edits made while paused go up, others' come down.
    pub async fn resume(&self, id: &str) -> Result<()> {
        let id = key(id);
        let mut live = self.0.live.lock().await;
        if !live.state.paused.remove(&id) { return Ok(()); }
        self.save_state(&live);
        for s in self.0.host.load_prefix(format!("{PAUSED}/{id}/").into()) { self.0.host.remove(s.key); }
        if let (Some((mut fs, mut fp)), Some((s, p))) = (live.forks.remove(&id), live.docs.get(&id)) {
            s.with_document(|d| d.merge(&mut fs))?;
            p.with_document(|d| d.merge(&mut fp))?;
            // `seen` stays at the forks' heads, so what others changed while paused is rendered.
        } else if live.connected && !live.state.entries.contains_key(&id) {
            self.upload(&mut live, &id).await?;
        }
        self.render(&mut live, &id)
    }

    fn save_forks(&self, live: &mut Live, id: &str) {
        if let Some((s, p)) = live.forks.get_mut(id) {
            self.0.host.put(format!("{PAUSED}/{id}/shared").into(), s.save());
            self.0.host.put(format!("{PAUSED}/{id}/personal").into(), p.save());
        }
    }

    /// The note was deleted for everyone, or this person was taken off it (a notice said so).
    pub async fn removed(&self, id: &str) {
        let mut live = self.0.live.lock().await;
        self.remove(&mut live, &key(id));
    }

    // Catching up

    /// Matches this device's notes with the server's: uploads the ones the server doesn't have, downloads the ones
    /// this device doesn't, and merges the ones both have.
    pub async fn catch_up(&self) -> Result<()> {
        let mut live = self.0.live.lock().await;
        live.connected = true;
        for id in live.state.pending_deletes.clone() {
            self.0.api.delete(&id).await?;
            live.state.pending_deletes.remove(&id);
        }
        let remote: BTreeMap<String, NoteEntry> = self.0.api.notes().await?.into_iter().map(|e| (key(&e.id), e)).collect();

        // Gone from the server while this device wasn't listening.
        for (id, entry) in live.state.entries.clone() {
            if remote.contains_key(&id) { continue; }
            let live_note = self.note(&id).is_some_and(|n| !n.contains_key("trashedAt"));
            if entry.role == "owner" && live_note {
                // Never lose an owner's live note to a server that forgot it: upload it again.
                live.state.entries.remove(&id);
                self.drop_docs(&mut live, &id, &entry);
            } else {
                self.remove(&mut live, &id);
            }
        }
        for (id, entry) in &remote {
            live.state.entries.insert(id.clone(), entry.clone());
            if !live.docs.contains_key(id) {
                // A note another device has only just registered may not have its documents up yet: the next catch-up has it.
                // The server has nothing for a document of a note this device has (an older server emptied small
                // ones, or an upload stopped after registering): it's made again from the note, to be held and go up
                // from the next start (samod won't look in storage again for one it found nowhere).
                let made = |personal: bool| -> Option<Vec<u8>> {
                    let note = self.note(id)?;
                    if !personal && entry.role == "viewer" { return None; }
                    let (mut s, mut p) = (sync::new_shared_document(), sync::new_personal_document());
                    sync::save(&note, &mut s, &mut p, entry.role != "editor", &self.0.message, now()).ok()?;
                    Some(if personal { p.save() } else { s.save() })
                };
                let shared = self.fetch_or_make(&entry.document, || made(false)).await;
                let personal = self.fetch_or_make(&entry.personal_document, || made(true)).await;
                let (shared, personal) = match (shared, personal) {
                    (Ok(s), Ok(p)) => (s, p),
                    (Err(e), _) | (_, Err(e)) => { eprintln!("Stickler: note {id} not fetched yet: {e}"); continue; }
                };
                self.hold(&mut live, id, shared, personal);
                if self.note(id).is_some() { self.write(&mut live, id)?; } else { live.seen.remove(id); }
            }
            // One note that can't be read (still in mapping 1, with no device yet to rewrite it) holds up no others.
            if let Err(e) = self.render(&mut live, id) { eprintln!("Stickler: note {id} not read: {e}"); }
        }
        let ids: Vec<String> = self.0.host.note_ids().iter().map(|i| key(i)).collect();
        for id in ids {
            if remote.contains_key(&id) || live.state.paused.contains(&id) { continue; }
            self.upload(&mut live, &id).await?;
        }
        self.save_state(&live);
        self.sync_images(&mut live).await;
        Ok(())
    }

    /// The server has no entry for this note yet: registers it and sends its documents.
    async fn upload(&self, live: &mut Live, id: &str) -> Result<()> {
        let entry = match self.0.api.register(id).await {
            Ok(e) => e,
            Err(e) if e.code == "note_taken" => {
                eprintln!("Stickler: note {id} belongs to another account on the server; not syncing it");
                return Ok(());
            }
            Err(e) => return Err(e.into()),
        };
        live.state.entries.insert(id.to_string(), entry.clone());
        // samod has no import: the new document goes into its storage under the note's ID, then it's found there.
        let doc_id = doc_id(&entry.document)?;
        let parts = [DOCS.to_string(), doc_id.to_string(), "snapshot".into(), "new".into()];
        // Made with the note in it, as one change, so no device ever fetches it half made. (Its personal values go into
        // the server's personal document below.)
        let mut shared = sync::new_shared_document();
        if let Some(note) = self.note(id) {
            sync::save(&note, &mut shared, &mut sync::new_personal_document(), true, &self.0.message, now())?;
        }
        self.0.host.put(parts.join("/").into(), shared.save());
        let shared = self.local(&entry.document).await.ok_or_else(|| EngineError::Other("new document not found".into()))?;
        // The server made the personal document, so no two devices make one at once.
        let personal = self.fetch(&entry.personal_document).await?;
        self.hold(live, id, shared, personal);
        self.write(live, id)?;
        self.save_state(live);
        Ok(())
    }

    /// A document from storage, or from the server.
    async fn fetch(&self, id: &str) -> Result<DocHandle> {
        self.0.repo.find(doc_id(id)?).await.map_err(|_| EngineError::Other("stopped".into()))?
            .ok_or_else(|| EngineError::Other(format!("the server doesn't have document {id}")))
    }

    /// A document from storage or the server. One the server has nothing for is put in storage as `made` gives it, if it
    /// gives one, for the next start.
    async fn fetch_or_make(&self, id: &str, made: impl FnOnce() -> Option<Vec<u8>>) -> Result<DocHandle> {
        let found = self.fetch(id).await;
        if let Err(EngineError::Other(e)) = &found && e.starts_with("the server doesn't have")
            && self.0.host.load_prefix(format!("{DOCS}/{}/", doc_id(id)?).into()).is_empty() && let Some(bytes) = made() {
            eprintln!("Stickler: the server has nothing for document {id}; made again from the note, held from the next start");
            self.0.host.put(format!("{DOCS}/{}/snapshot/new", doc_id(id)?).into(), bytes);
        }
        found
    }

    /// A document from storage only.
    async fn local(&self, id: &str) -> Option<DocHandle> {
        let id = doc_id(id).ok()?;
        let prefix = format!("{DOCS}/{id}/");
        if self.0.host.load_prefix(prefix.into()).is_empty() { return None; }
        self.0.repo.find(id).await.ok().flatten()
    }

    /// Takes a note off this device: it was deleted for everyone, or this person was taken off it.
    fn remove(&self, live: &mut Live, id: &str) {
        if let Some(entry) = live.state.entries.remove(id) { self.drop_docs(live, id, &entry); }
        self.0.host.delete_note(id.into());
        self.save_state(live);
    }

    fn drop_docs(&self, live: &mut Live, id: &str, entry: &NoteEntry) {
        live.docs.remove(id);
        live.seen.remove(id);
        live.forks.remove(id);
        live.state.paused.remove(id);
        for s in self.0.host.load_prefix(format!("{PAUSED}/{id}/").into()) { self.0.host.remove(s.key); }
        for doc in [&entry.document, &entry.personal_document] {
            let Ok(d) = doc_id(doc) else { continue };
            for s in self.0.host.load_prefix(format!("{DOCS}/{d}/").into()) { self.0.host.remove(s.key); }
        }
    }

    // Changes going up

    /// The app saved a note (or deleted it, when it no longer has it).
    pub async fn note_changed(&self, id: &str) -> Result<()> {
        let id = key(id);
        let mut live = self.0.live.lock().await;
        if self.note(&id).is_none() {
            // Left the trash: deleted for everyone if it's this person's, left otherwise.
            let Some(entry) = live.state.entries.remove(&id) else { return Ok(()) };
            self.drop_docs(&mut live, &id, &entry);
            if self.0.api.delete(&id).await.is_err() { live.state.pending_deletes.insert(id); }
            self.save_state(&live);
            return Ok(());
        }
        if live.docs.contains_key(&id) {
            // Images go up first, so the server has them by the time others get the change that uses them.
            if live.connected { self.sync_images(&mut live).await; }
            self.write(&mut live, &id)?;
        } else if live.connected && !live.state.entries.contains_key(&id) && !live.state.paused.contains(&id) {
            self.upload(&mut live, &id).await?;
        }
        Ok(())
    }

    /// Writes the app's copy of the note into its documents, as one change each made by this device. It's written as a
    /// change from what the app's copy was last read from or written into (`seen`), so changes from elsewhere that
    /// haven't reached the app yet are merged with it, not undone.
    fn write(&self, live: &mut Live, id: &str) -> Result<()> {
        let role = live.state.entries.get(id).map(|e| e.role.clone());
        let Some(note) = self.note(id) else { return Ok(()) };
        if role.as_deref() == Some("viewer") { return Ok(()); }
        let owner = role.as_deref() != Some("editor");
        let (message, time) = (self.0.message.clone(), now());
        if let Some((s, p)) = live.forks.get_mut(id) {
            // Nothing else writes into a paused note's forks.
            let seen = sync::save_at(&note, s, p, None, owner, &message, time)?;
            live.seen.insert(id.to_string(), seen);
            self.save_forks(live, id);
            return Ok(());
        }
        let Some((shared, personal)) = live.docs.get(id) else { return Ok(()) };
        let base = live.seen.get(id).cloned();
        // Changes from elsewhere that the app hasn't read stay unseen, to render next.
        let seen = shared.with_document(|s| personal.with_document(|p| sync::save_at(&note, s, p, base.as_ref(), owner, &message, time)))?;
        live.seen.insert(id.to_string(), seen);
        Ok(())
    }

    // Changes coming down

    /// Keeps a note's documents, and renders them whenever someone else's changes arrive.
    fn hold(&self, live: &mut Live, id: &str, shared: DocHandle, personal: DocHandle) {
        live.seen.insert(id.to_string(), heads(&shared, &personal));
        let changes = futures::stream::select(shared.changes(), personal.changes());
        live.docs.insert(id.to_string(), (shared, personal));
        let (weak, id) = (Arc::downgrade(&self.0), id.to_string());
        tokio::spawn(watch(weak, id, changes));
    }

    /// Reads the note back from its documents into the app, if someone else changed them.
    fn render(&self, live: &mut Live, id: &str) -> Result<()> {
        if live.state.paused.contains(id) { return Ok(()); }
        let Some((shared, personal)) = live.docs.get(id) else { return Ok(()) };
        // A note still in mapping 1 is rewritten in mapping 2 (by `write`) by a device that has it, changed or not.
        let old = shared.with_document(|s| sync::is_mapping_2(s).is_ok_and(|v| !v));
        if !old && live.seen.get(id) == Some(&heads(shared, personal)) { return Ok(()); }
        // The window's waiting edits are saved and written in first, so they merge rather than being overwritten.
        self.0.host.flush_edits(id.into());
        if self.note(id).is_some() { self.write(live, id)?; }
        let Some((shared, personal)) = live.docs.get(id) else { return Ok(()) };
        let device = self.note(id);
        // Read under the same locks as the heads: a change arriving between the two would be in the note but not in
        // `seen`, and the next `write` would put it in again as this device's (typing doubled on the other device).
        let (now, note) = shared.with_document(|s| personal.with_document(|p| {
            ((s.get_heads(), p.get_heads()), sync::read(s, Some(p), device.as_ref()))
        }));
        let mut note = note?;
        // A document still arriving may not have its props yet: the note is still this one.
        note.insert("id".into(), id.into());
        let role = live.state.entries.get(id).map(|e| e.role.as_str());
        let personal_empty = personal.with_document(|p| {
            p.get(automerge::ROOT, "props").ok().flatten().is_none_or(|(_, props)| p.length(&props) == 0)
        });
        if device.is_none() && role != Some("owner") && personal_empty {
            let json = self.0.host.shared_note_arrives(serde_json::Value::Object(note).to_string());
            note = serde_json::from_str(&json).map_err(|e| EngineError::Other(e.to_string()))?;
        }
        live.seen.insert(id.to_string(), now);
        if device.as_ref() != Some(&note) { self.0.host.save_note(serde_json::Value::Object(note).to_string()); }
        let _ = self.0.rendered.send(id.to_string());
        Ok(())
    }

    // Cursors (format/SyncFormat.md, "`/api/live`")

    /// Told the ID of each note after a change from elsewhere was handed to the app.
    pub fn rendered(&self) -> tokio::sync::broadcast::Receiver<String> { self.0.rendered.subscribe() }

    /// The version of the note the app's copy was last written from or read into, which its cursors are measured in:
    /// the shared document's heads, in hex.
    pub async fn version(&self, id: &str) -> Option<Vec<String>> {
        self.0.live.lock().await.seen.get(&key(id)).map(|(s, _)| s.iter().map(|h| h.to_string()).collect())
    }

    /// Moves `offsets` (UTF-16, in the note's text as at `version`, another device's) to the text as the app's copy has
    /// it. A caret stays after the character it followed. None until this device has every change in `version`.
    pub async fn place(&self, id: &str, version: &[String], offsets: &[u32]) -> Option<Vec<u32>> {
        let version: Vec<ChangeHash> = version.iter().map(|h| h.parse().ok()).collect::<Option<_>>()?;
        let live = self.0.live.lock().await;
        let (shared, _) = live.docs.get(&key(id))?;
        let seen = live.seen.get(&key(id))?.0.clone();
        shared.with_document(|d: &mut Automerge| sync::place(d, &version, &seen, offsets))
    }

    // Images

    /// Uploads the images the app's notes use that the server doesn't have, and downloads the ones it's missing.
    /// An image the server refuses (too large, storage full) stays here.
    async fn sync_images(&self, live: &mut Live) {
        for name in self.0.host.image_names() {
            if live.state.uploaded.contains(&name) { continue; }
            if let Some(data) = self.0.host.read_image(name.clone()) {
                match self.0.api.upload_image(&name, data).await {
                    Ok(()) => { live.state.uploaded.insert(name); }
                    Err(e) => eprintln!("Stickler: image {name} not uploaded: {e}"),
                }
            } else if let Ok(data) = self.0.api.image(&name).await {
                self.0.host.write_image(name.clone(), data);
                live.state.uploaded.insert(name);
            }
        }
        self.save_state(live);
    }

    // Helpers

    fn note(&self, id: &str) -> Option<Note> {
        self.0.host.note(id.into()).and_then(|j| serde_json::from_str(&j).ok())
    }

    fn save_state(&self, live: &Live) {
        self.0.host.put(STATE_KEY.into(), serde_json::to_vec(&live.state).unwrap_or_default());
    }
}

/// Renders a note whenever its documents change, a moment after the last change of a burst.
async fn watch(weak: Weak<Inner>, id: String, mut changes: impl futures::Stream + Unpin) {
    while changes.next().await.is_some() {
        tokio::time::sleep(Duration::from_millis(50)).await;
        while changes.next().now_or_never().flatten().is_some() {}
        let Some(inner) = weak.upgrade() else { return };
        let engine = Engine(inner);
        let mut live = engine.0.live.lock().await;
        if let Err(e) = engine.render(&mut live, &id) { eprintln!("Stickler: couldn't read note {id} from its documents: {e}"); }
        // The images a change from elsewhere brought in.
        if live.connected { engine.sync_images(&mut live).await; }
    }
}

/// Seconds since 1970, for each change's time.
pub(crate) fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

fn heads(shared: &DocHandle, personal: &DocHandle) -> (Vec<ChangeHash>, Vec<ChangeHash>) {
    (shared.with_document(|d: &mut Automerge| d.get_heads()), personal.with_document(|d: &mut Automerge| d.get_heads()))
}

/// Notes' IDs as the format writes them: upper case.
fn key(id: &str) -> String { id.to_uppercase() }

fn doc_id(id: &str) -> Result<DocumentId> {
    DocumentId::from_str(id).map_err(|_| EngineError::Other(format!("bad document ID {id}")))
}

/// The app's storage, as `samod`'s: keys under `sync/docs/`.
#[derive(Clone)]
struct HostStorage(Arc<dyn SyncHost>);

impl HostStorage {
    fn path(key: &StorageKey) -> String {
        std::iter::once(DOCS.to_string()).chain(key.into_iter().map(|p| p.to_string())).collect::<Vec<_>>().join("/")
    }
    fn key(path: &str) -> Option<StorageKey> {
        StorageKey::from_parts(path.strip_prefix(DOCS)?.trim_start_matches('/').split('/')).ok()
    }
}

impl Storage for HostStorage {
    fn load(&self, key: StorageKey) -> impl Future<Output = Option<Vec<u8>>> + Send {
        let v = self.0.load(Self::path(&key));
        async move { v }
    }
    fn load_range(&self, prefix: StorageKey) -> impl Future<Output = HashMap<StorageKey, Vec<u8>>> + Send {
        let found = self.0.load_prefix(Self::path(&prefix)).into_iter()
            .filter_map(|s| Some((Self::key(&s.key)?, s.data)))
            .filter(|(k, _)| prefix.is_prefix_of(k))
            .collect();
        async move { found }
    }
    fn put(&self, key: StorageKey, data: Vec<u8>) -> impl Future<Output = ()> + Send {
        self.0.put(Self::path(&key), data);
        async {}
    }
    fn delete(&self, key: StorageKey) -> impl Future<Output = ()> + Send {
        self.0.remove(Self::path(&key));
        async {}
    }
}

/// `/api/ws` over `tokio-tungstenite` with rustls and the device's own trust (`api::tls`). (samod's own dialer uses
/// native-tls, which is OpenSSL on Android.)
struct WsDialer(Url);

impl samod::Dialer for WsDialer {
    type Error = tokio_tungstenite::tungstenite::Error;

    fn url(&self) -> Url { self.0.clone() }

    fn connect(&self) -> BoxFuture<'static, std::result::Result<Transport, DialError<Self::Error>>> {
        let url = self.0.clone();
        async move {
            let (ws, _) = crate::live::connect(url.as_str()).await.map_err(DialError::transient)?;
            let (sink, stream) = ws.split();
            let stream = stream.try_filter_map(|m| async move { Ok(match m { Message::Binary(b) => Some(b.to_vec()), _ => None }) });
            let sink = sink.with(|b: Vec<u8>| async move { Ok::<_, Self::Error>(Message::Binary(b.into())) });
            Ok(Transport::new(Box::pin(stream), Box::pin(sink)))
        }.boxed()
    }
}
