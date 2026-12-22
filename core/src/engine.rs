//! Keeps an app's notes in sync with Goby Server (specs/features/sync.md, "When changes go up and come down";
//! ported from the Mac's `SyncEngine`), on `samod`, the Rust automerge-repo.
//!
//! Each note on the server has its shared document and this person's personal document, kept in the app's storage
//! (`SyncHost`) by `samod`. Each save of a note is written into them as one change with a message saying who made it,
//! which `samod` sends up; changes that come down are read back into a note and handed to the app. On each connection,
//! `catch_up` matches the device's notes with the server's.
//!
//! The notes are the library's (`library.rs`, rust-core step 7.5): each note's documents, which `samod`'s are replicas
//! of in memory, with the library's the one copy on disk (`LibraryStorage`). The two are kept in step by exchanging
//! changes (`exchange`): the app tells the engine when it saved a note (`note_changed`), and changes from elsewhere go
//! into the library, which tells the app (`LibraryHost::changed`).

use crate::api::{Api, ApiError, NoteEntry};
use crate::library::NoteLibrary;
use crate::sync::{self, Heads, Note, SyncError};
use automerge::{Automerge, ChangeHash};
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

/// What the app supplies besides its library: its images, and storage for sync's state and settings (`sync/…`).
/// Called from the engine's threads; each call should return quickly.
#[uniffi::export(with_foreign)]
pub trait SyncHost: Send + Sync {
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
    #[error(transparent)]
    Library(#[from] crate::library::LibraryError),
    #[error("{0}")]
    Other(String),
}

type Result<T> = std::result::Result<T, EngineError>;

const STATE_KEY: &str = "sync/state.json";
/// Documents that aren't a note's yet (being fetched), as `samod` keeps them.
const DOCS: &str = "sync/docs";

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
    /// Notes whose changes from elsewhere are held back on this device: they wait in its handles, and reach the
    /// library when this direction is resumed.
    #[serde(default)]
    paused_incoming: BTreeSet<String>,
    /// Notes whose changes made here are held back: they wait in the library, and go up when this direction is resumed.
    #[serde(default)]
    paused_outgoing: BTreeSet<String>,
    /// From before the two directions: paused both ways (read only, into the two above).
    #[serde(default, skip_serializing)]
    paused: BTreeSet<String>,
}

impl State {
    fn incoming(&self, id: &str) -> bool { self.paused_incoming.contains(id) }
    fn outgoing(&self, id: &str) -> bool { self.paused_outgoing.contains(id) }
    fn both(&self, id: &str) -> bool { self.incoming(id) && self.outgoing(id) }
}

struct Live {
    state: State,
    docs: HashMap<String, (DocHandle, DocHandle)>,
    /// The heads each note's handles and the library's documents both have: what's after them on either side is
    /// still to exchange. None for a note the library doesn't have yet.
    seen: HashMap<String, Heads>,
    connected: bool,
}

struct Inner {
    host: Arc<dyn SyncHost>,
    library: Arc<NoteLibrary>,
    /// Which note each document ID is, for `LibraryStorage`.
    documents: Arc<std::sync::Mutex<HashMap<String, (String, Part)>>>,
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
    pub async fn start(host: Arc<dyn SyncHost>, library: Arc<NoteLibrary>, api: Api, user: &str, device: &str) -> Result<Engine> {
        let documents: Arc<std::sync::Mutex<HashMap<String, (String, Part)>>> = Arc::default();
        let storage = LibraryStorage { host: host.clone(), library: library.clone(), documents: documents.clone() };
        let repo = Repo::build_tokio().with_storage(storage).load().await;
        let mut state: State = host.load(STATE_KEY.into()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        for id in std::mem::take(&mut state.paused) {
            state.paused_incoming.insert(id.clone());
            state.paused_outgoing.insert(id);
        }
        let message = serde_json::json!({ "device": device, "user": user }).to_string();
        library.set_author(user.into(), device.into());
        let engine = Engine(Arc::new(Inner {
            host, library, documents, api, repo, message,
            live: Mutex::new(Live { state, docs: HashMap::new(), seen: HashMap::new(), connected: false }),
            stopped: Default::default(),
            rendered: tokio::sync::broadcast::channel(64).0,
        }));
        // Each edit an editor writes into the library goes up straight away.
        let (weak, runtime) = (Arc::downgrade(&engine.0), tokio::runtime::Handle::current());
        engine.0.library.on_local_change(Box::new(move |id: &str| {
            let (weak, id) = (weak.clone(), id.to_string());
            runtime.spawn(async move {
                if let Some(inner) = weak.upgrade() && let Err(e) = Engine(inner).edited(&id).await { eprintln!("Goby: note {id}'s edit not sent: {e}"); }
            });
        }));
        let mut live = engine.0.live.lock().await;
        for (id, entry) in live.state.entries.clone() {
            engine.map(&id, &entry);
            // From storage only: one that isn't there is fetched on the next catch-up.
            if let (Some(s), Some(p)) = (engine.local(&entry.document).await, engine.local(&entry.personal_document).await) {
                engine.hold(&mut live, &id, s, p);
            }
        }
        drop(live);
        Ok(engine)
    }

    pub fn library(&self) -> &Arc<NoteLibrary> { &self.0.library }

    /// Tells `LibraryStorage` which note an entry's documents are, and the library the note's role. A personal document
    /// is the library's only once it's adopted it; until then samod keeps the server's on its own.
    fn map(&self, id: &str, entry: &NoteEntry) {
        let mut documents = self.0.documents.lock().unwrap();
        documents.insert(entry.document.clone(), (id.to_string(), Part::Shared));
        if self.0.library.personal_id(id).as_deref() == Some(&entry.personal_document) {
            documents.insert(entry.personal_document.clone(), (id.to_string(), Part::Personal));
        }
        drop(documents);
        self.0.library.set_role(id, Some(&entry.role));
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

    /// The engine's state and the documents it kept of its own removed from storage (signing out). The library's
    /// documents stay: they're the notes.
    pub async fn forget(&self) {
        self.stop().await;
        let mut live = self.0.live.lock().await;
        for s in self.0.host.load_prefix("sync/".into()) { self.0.host.remove(s.key); }
        for id in live.state.entries.keys() { self.0.library.set_role(id, None); }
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

    /// The notes paused both ways on this device (specs/features/sync.md, "The sync indicator in a note").
    pub async fn paused(&self) -> BTreeSet<String> {
        let live = self.0.live.lock().await;
        live.state.paused_incoming.intersection(&live.state.paused_outgoing).cloned().collect()
    }

    /// Whether the note's changes from elsewhere, and its changes made here, are held back on this device.
    pub async fn paused_directions(&self, id: &str) -> (bool, bool) {
        let live = self.0.live.lock().await;
        (live.state.incoming(&key(id)), live.state.outgoing(&key(id)))
    }

    /// Stops the note's changes going up and coming down on this device. It stays paused across launches.
    pub async fn pause(&self, id: &str) -> Result<()> { self.set_paused(id, true, true).await }

    /// Exchanges both ways, as after being offline: the edits made while paused go up, others' come down.
    pub async fn resume(&self, id: &str) -> Result<()> { self.set_paused(id, false, false).await }

    /// Holds back, or lets through, each direction on its own: `incoming` (changes from elsewhere coming into the
    /// note here) and `outgoing` (changes made here going to everyone else). What a direction held back is exchanged
    /// as soon as it's let through, so the note merges both ways. Kept across launches.
    pub async fn set_paused(&self, id: &str, incoming: bool, outgoing: bool) -> Result<()> {
        let id = key(id);
        let mut live = self.0.live.lock().await;
        let was = (live.state.incoming(&id), live.state.outgoing(&id));
        if was == (incoming, outgoing) { return Ok(()); }
        let state = &mut live.state;
        for (set, on) in [(&mut state.paused_incoming, incoming), (&mut state.paused_outgoing, outgoing)] {
            if on { set.insert(id.clone()); } else { set.remove(&id); }
        }
        self.save_state(&live);
        if !outgoing && !live.docs.contains_key(&id) && live.connected && !live.state.entries.contains_key(&id) {
            self.upload(&mut live, &id).await?;
        }
        self.render(&mut live, &id)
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
            self.map(id, entry);
            if !live.docs.contains_key(id) {
                // A note another device has only just registered may not have its documents up yet: the next catch-up has
                // it. A note this device has is found in the library, so the server gets it even if it has nothing.
                let shared = self.fetch(&entry.document).await;
                let personal = self.fetch(&entry.personal_document).await;
                let (shared, personal) = match (shared, personal) {
                    (Ok(s), Ok(p)) => (s, p),
                    (Err(e), _) | (_, Err(e)) => { eprintln!("Goby: note {id} not fetched yet: {e}"); continue; }
                };
                self.hold(&mut live, id, shared, personal);
            }
            // One note that can't be read (still in mapping 1, with no device yet to rewrite it) holds up no others.
            if let Err(e) = self.render(&mut live, id) { eprintln!("Goby: note {id} not read: {e}"); }
        }
        let ids: Vec<String> = self.0.library.ids();
        for id in ids {
            if remote.contains_key(&id) || live.state.outgoing(&id) { continue; }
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
                eprintln!("Goby: note {id} belongs to another account on the server; not syncing it");
                return Ok(());
            }
            Err(e) => return Err(e.into()),
        };
        live.state.entries.insert(id.to_string(), entry.clone());
        // The library's shared document goes up as it is, its history with it: `LibraryStorage` gives it to samod.
        self.map(id, &entry);
        let shared = self.local(&entry.document).await.ok_or_else(|| EngineError::Other("new document not found".into()))?;
        // The server made the personal document, so no two devices make one at once; `hold` adopts it.
        let personal = self.fetch(&entry.personal_document).await?;
        self.hold(live, id, shared, personal);
        self.exchange(live, id)?;
        self.save_state(live);
        Ok(())
    }

    /// A document from storage, or from the server.
    async fn fetch(&self, id: &str) -> Result<DocHandle> {
        self.0.repo.find(doc_id(id)?).await.map_err(|_| EngineError::Other("stopped".into()))?
            .ok_or_else(|| EngineError::Other(format!("the server doesn't have document {id}")))
    }

    /// A document from storage only: the library's, or one samod kept.
    async fn local(&self, id: &str) -> Option<DocHandle> {
        let in_library = self.0.documents.lock().unwrap().get(id).cloned()
            .is_some_and(|(note, _)| self.0.library.heads(&note).is_some());
        let id = doc_id(id).ok()?;
        if !in_library && self.0.host.load_prefix(format!("{DOCS}/{id}/").into()).is_empty() { return None; }
        self.0.repo.find(id).await.ok().flatten()
    }

    /// Takes a note off this device: it was deleted for everyone, or this person was taken off it.
    fn remove(&self, live: &mut Live, id: &str) {
        if let Some(entry) = live.state.entries.remove(id) { self.drop_docs(live, id, &entry); }
        self.0.library.remove(id);
        self.save_state(live);
    }

    fn drop_docs(&self, live: &mut Live, id: &str, entry: &NoteEntry) {
        live.docs.remove(id);
        live.seen.remove(id);
        live.state.paused_incoming.remove(id);
        live.state.paused_outgoing.remove(id);
        self.0.library.set_role(id, None);
        for doc in [&entry.document, &entry.personal_document] {
            self.0.documents.lock().unwrap().remove(doc);
            let Ok(d) = doc_id(doc) else { continue };
            for s in self.0.host.load_prefix(format!("{DOCS}/{d}/").into()) { self.0.host.remove(s.key); }
        }
    }

    // Changes going up

    /// An editor changed a note in the library: what it did goes up, after any image it brought in that the server
    /// doesn't have yet.
    async fn edited(&self, id: &str) -> Result<()> {
        let id = key(id);
        let mut live = self.0.live.lock().await;
        if !live.docs.contains_key(&id) { drop(live); return self.note_changed(&id).await; }
        let new_image = self.note(&id).is_some_and(|n| images(&n).iter().any(|i| !live.state.uploaded.contains(i)));
        if new_image && live.connected { self.sync_images(&mut live).await; }
        self.exchange(&mut live, &id)
    }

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
            self.exchange(&mut live, &id)?;
        } else if live.connected && !live.state.entries.contains_key(&id) && !live.state.outgoing(&id) {
            self.upload(&mut live, &id).await?;
        }
        Ok(())
    }

    /// Exchanges what's new between a note's handles and the library's documents: the library's own changes go to
    /// the handles (and so up), unless outgoing is paused, and others' to the library (which tells the app), unless
    /// incoming is. The first time both are let through, the server's personal document is adopted, with this device's
    /// personal values written into it.
    fn exchange(&self, live: &mut Live, id: &str) -> Result<()> {
        let (hold_in, hold_out) = (live.state.incoming(id), live.state.outgoing(id));
        if hold_in && hold_out { return Ok(()); }
        let Some((shared, personal)) = live.docs.get(id) else { return Ok(()) };
        let Some(entry) = live.state.entries.get(id).cloned() else { return Ok(()) };
        let lib = &self.0.library;
        let Some(seen) = live.seen.get(id).cloned().filter(|_| lib.heads(id).is_some()) else {
            // Deleted here, with sync still to hear of it (`note_changed`): not to be made again from its documents.
            if live.seen.contains_key(id) { return Ok(()); }
            // A note this device doesn't have yet: made from its documents, which is incoming.
            if hold_in { return Ok(()); }
            let s = shared.with_document(|d: &mut Automerge| d.get_changes(&[]));
            let p = personal.with_document(|d: &mut Automerge| d.get_changes(&[]));
            if s.is_empty() { return Ok(()); } // Still arriving.
            let host = self.0.host.clone();
            lib.take_in(id, s, p, &entry.personal_document, |n| {
                let json = host.shared_note_arrives(serde_json::Value::Object(n.clone()).to_string());
                serde_json::from_str(&json).unwrap_or(n)
            })?;
            self.0.documents.lock().unwrap().insert(entry.personal_document.clone(), (id.to_string(), Part::Personal));
            live.seen.insert(id.to_string(), lib.heads(id).unwrap_or_default());
            return Ok(());
        };
        let mut seen = seen;
        // Until it's adopted, the two personal documents have separate histories, and aren't exchanged.
        let adopted = lib.personal_id(id).as_deref() == Some(&entry.personal_document);
        if !adopted && !hold_in && !hold_out {
            // The server's personal document becomes the library's, with this device's values in it.
            let note = lib.note_value(id).unwrap_or_default();
            let owner = entry.role != "editor";
            let (message, time) = (self.0.message.clone(), now());
            let doc = personal.with_document(|p: &mut Automerge| -> Result<Automerge> {
                let mut throwaway = shared.with_document(|s: &mut Automerge| s.fork());
                let base = (throwaway.get_heads(), p.get_heads());
                sync::save_at(&note, &mut throwaway, p, Some(&base), owner, &message, time)?;
                Ok(p.clone())
            })?;
            lib.adopt(id, doc, &entry.personal_document);
            self.0.documents.lock().unwrap().insert(entry.personal_document.clone(), (id.to_string(), Part::Personal));
            seen.1 = personal.with_document(|p: &mut Automerge| p.get_heads());
        }
        let personal_too = lib.personal_id(id).as_deref() == Some(&entry.personal_document);
        // The library's own changes up (a viewer's shared document has none).
        let mut sent = std::collections::HashSet::new();
        // The library's heads as its changes were taken: an editor may write more while this runs, which go next time.
        let mut sent_up_to = seen.clone();
        if !hold_out && let Some((s, p, heads)) = lib.changes_since(id, &seen) {
            sent_up_to = heads;
                sent.extend(s.iter().chain(&p).map(|c| c.hash()));
            if !s.is_empty() && entry.role != "viewer" { shared.with_document(|d: &mut Automerge| d.apply_changes(s))?; }
            if !p.is_empty() && personal_too { personal.with_document(|d: &mut Automerge| d.apply_changes(p))?; }
        }
        // Others' down: what the handles have after `seen` that the library didn't just send.
        if !hold_in {
            let theirs = |c: Vec<automerge::Change>| c.into_iter().filter(|c| !sent.contains(&c.hash())).collect::<Vec<_>>();
            let s = theirs(shared.with_document(|d: &mut Automerge| d.get_changes(&seen.0)));
            let p = if personal_too { theirs(personal.with_document(|d: &mut Automerge| d.get_changes(&seen.1))) } else { vec![] };
                if !s.is_empty() || !p.is_empty() { lib.take_in(id, s, p, &entry.personal_document, |n| n)?; }
        }
        // What both sides have now. With incoming let through, the library has all the handles have, so it's the
        // handles' heads; with it held back, the handles have all the library had when its changes were sent.
        let handle_heads = heads(shared, personal);
        let now = if hold_in { (sent_up_to.0, if personal_too { sent_up_to.1 } else { seen.1 }) }
            else { (handle_heads.0, if personal_too { handle_heads.1 } else { seen.1 }) };
        live.seen.insert(id.to_string(), now);
        Ok(())
    }

    // Changes coming down

    /// Keeps a note's documents, and renders them whenever someone else's changes arrive.
    fn hold(&self, live: &mut Live, id: &str, shared: DocHandle, personal: DocHandle) {
        // The library's documents and the handles start out with what they share: for a note the library gave samod,
        // its heads; for one fetched, nothing yet.
        let handles = heads(&shared, &personal);
        match self.0.library.heads(id) {
            Some(l) if l.0 == handles.0 => { live.seen.insert(id.to_string(), (l.0, if l.1 == handles.1 { l.1 } else { vec![] })); }
            Some(l) => {
                // Fetched from the server while the library has the note: what both have is what they share.
                let common = |h: &[ChangeHash], l: &[ChangeHash]| l.iter().filter(|x| h.contains(x)).cloned().collect::<Vec<_>>();
                live.seen.insert(id.to_string(), (common(&handles.0, &l.0), vec![]));
            }
            None => { live.seen.remove(id); }
        }
        let changes = futures::stream::select(shared.changes(), personal.changes());
        live.docs.insert(id.to_string(), (shared, personal));
        let (weak, id) = (Arc::downgrade(&self.0), id.to_string());
        tokio::spawn(watch(weak, id, changes));
    }

    /// Takes others' changes into the library, the window's waiting edits saved first so they merge.
    fn render(&self, live: &mut Live, id: &str) -> Result<()> {
        if live.state.both(id) || !live.docs.contains_key(id) { return Ok(()); }
        self.0.host.flush_edits(id.into());
        self.exchange(live, id)?;
        let _ = self.0.rendered.send(id.to_string());
        Ok(())
    }

    // Cursors (format/SyncFormat.md, "`/api/live`")

    /// Told the ID of each note after a change from elsewhere was handed to the app.
    pub fn rendered(&self) -> tokio::sync::broadcast::Receiver<String> { self.0.rendered.subscribe() }

    /// The version of the note the app has, which its cursors are measured in: the library's shared document's
    /// heads, in hex.
    pub async fn version(&self, id: &str) -> Option<Vec<String>> {
        let live = self.0.live.lock().await;
        live.docs.get(&key(id))?;
        self.0.library.heads(id).map(|(s, _)| s.iter().map(|h| h.to_string()).collect())
    }

    /// Moves `offsets` (UTF-16, in the note's text as at `version`, another device's) to the text as the app's copy has
    /// it. A caret stays after the character it followed. None until this device has every change in `version`.
    pub async fn place(&self, id: &str, version: &[String], offsets: &[u32]) -> Option<Vec<u32>> {
        let version: Vec<ChangeHash> = version.iter().map(|h| h.parse().ok()).collect::<Option<_>>()?;
        let live = self.0.live.lock().await;
        let (shared, _) = live.docs.get(&key(id))?;
        let seen = self.0.library.heads(id)?.0;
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
                    Err(e) => eprintln!("Goby: image {name} not uploaded: {e}"),
                }
            } else if let Ok(data) = self.0.api.image(&name).await {
                self.0.host.write_image(name.clone(), data);
                live.state.uploaded.insert(name);
            }
        }
        self.save_state(live);
    }

    // Helpers

    fn note(&self, id: &str) -> Option<Note> { self.0.library.note_value(id) }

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
        if let Err(e) = engine.render(&mut live, &id) { eprintln!("Goby: couldn't read note {id} from its documents: {e}"); }
        // The images a change from elsewhere brought in.
        if live.connected { engine.sync_images(&mut live).await; }
    }
}

/// The images a note uses, its tables' cells' included.
fn images(n: &Note) -> Vec<String> {
    let files = |v: Option<&serde_json::Value>| v.and_then(|v| v.as_array()).into_iter().flatten()
        .filter_map(|i| i.get("file")?.as_str().map(String::from)).collect::<Vec<_>>();
    let mut out = files(n.get("images"));
    for t in n.get("tables").and_then(|t| t.as_array()).into_iter().flatten() { out.extend(files(t.get("images"))); }
    out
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

#[derive(Clone, Copy, Debug)]
enum Part { Shared, Personal }

/// samod's storage. A document that's a note's is the library's, given whole as one snapshot; what samod writes for it
/// is already in the library (`exchange` puts it there), so it's dropped. Other documents (ones being fetched) are kept
/// in the app's storage under `sync/docs/`, as samod lays them out.
#[derive(Clone)]
struct LibraryStorage {
    host: Arc<dyn SyncHost>,
    library: Arc<NoteLibrary>,
    documents: Arc<std::sync::Mutex<HashMap<String, (String, Part)>>>,
}

impl LibraryStorage {
    fn path(key: &StorageKey) -> String {
        std::iter::once(DOCS.to_string()).chain(key.into_iter().map(|p| p.to_string())).collect::<Vec<_>>().join("/")
    }
    fn key(path: &str) -> Option<StorageKey> {
        StorageKey::from_parts(path.strip_prefix(DOCS)?.trim_start_matches('/').split('/')).ok()
    }
    /// The note a key's document is, if it's one.
    fn note(&self, key: &StorageKey) -> Option<(String, String, Part)> {
        let doc = key.into_iter().next()?.to_string();
        let (note, part) = self.documents.lock().unwrap().get(&doc).cloned()?;
        Some((doc, note, part))
    }
    fn bytes(&self, note: &str, part: Part) -> Option<Vec<u8>> {
        self.library.with_docs(note, |s, p| match part { Part::Shared => s.save(), Part::Personal => p.save() })
    }
}

impl Storage for LibraryStorage {
    fn load(&self, key: StorageKey) -> impl Future<Output = Option<Vec<u8>>> + Send {
        let v = match self.note(&key) {
            Some((_, note, part)) => {
                let parts: Vec<String> = key.into_iter().map(|p| p.to_string()).collect();
                (parts.len() == 3 && parts[1] == "snapshot" && parts[2] == "library").then(|| self.bytes(&note, part)).flatten()
            }
            None => self.host.load(Self::path(&key)),
        };
        async move { v }
    }
    fn load_range(&self, prefix: StorageKey) -> impl Future<Output = HashMap<StorageKey, Vec<u8>>> + Send {
        let found = match self.note(&prefix) {
            Some((doc, note, part)) => self.bytes(&note, part).into_iter()
                .filter_map(|b| Some((StorageKey::from_parts([doc.as_str(), "snapshot", "library"]).ok()?, b))).collect(),
            None => self.host.load_prefix(Self::path(&prefix)).into_iter()
                .filter_map(|s| Some((Self::key(&s.key)?, s.data)))
                .filter(|(k, _)| prefix.is_prefix_of(k))
                .collect(),
        };
        async move { found }
    }
    fn put(&self, key: StorageKey, data: Vec<u8>) -> impl Future<Output = ()> + Send {
        if self.note(&key).is_none() { self.host.put(Self::path(&key), data); }
        async {}
    }
    fn delete(&self, key: StorageKey) -> impl Future<Output = ()> + Send {
        if self.note(&key).is_none() { self.host.remove(Self::path(&key)); }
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
