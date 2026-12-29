//! Keeps an app's notes in sync with Goby Server (specs/features/sync.md, "When changes go up and come down";
//! ported from the Mac's `SyncEngine`), over protocol 3 (`connection.rs`, `protocol.rs`).
//!
//! Each note on the server has its shared document and this person's personal document. Each save of a note is written
//! into them as one change with a message saying who made it, which goes up; changes that come down are read back into
//! a note and handed to the app. On each connection, `catch_up` matches the device's notes with the server's.
//!
//! The notes are the library's (`library.rs`, rust-core step 7.5): each note's documents, which the connection's are
//! replicas of in memory, with the library's the one copy on disk. The two are kept in step by exchanging
//! changes (`exchange`): the app tells the engine when it saved a note (`note_changed`), and changes from elsewhere go
//! into the library, which tells the app (`LibraryHost::changed`).

use crate::api::{Api, ApiError, NoteEntry};
use crate::library::NoteLibrary;
use crate::sync::{self, Heads, Note, SyncError};
use automerge::{Automerge, ChangeHash};
use crate::connection::{Connection, DocHandle};
use futures::{FutureExt, StreamExt};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Weak};
use std::time::Duration;
use tokio::sync::Mutex;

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
/// Where `samod` kept documents being fetched, before protocol 3: copies of the server's, removed at start.
const DOCS: &str = "sync/docs/";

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
    /// Whether the server's been asked, since connecting, which images it doesn't have any more.
    images_checked: bool,
}

struct Inner {
    host: Arc<dyn SyncHost>,
    library: Arc<NoteLibrary>,
    /// Which note each document ID is, so its replica can start as the library's (`local`).
    documents: Arc<std::sync::Mutex<HashMap<String, (String, Part)>>>,
    api: Api,
    connection: Connection,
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
        for s in host.load_prefix(DOCS.into()) { host.remove(s.key); }
        let mut state: State = host.load(STATE_KEY.into()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        for id in std::mem::take(&mut state.paused) {
            state.paused_incoming.insert(id.clone());
            state.paused_outgoing.insert(id);
        }
        let message = serde_json::json!({ "device": device, "user": user }).to_string();
        library.set_author(user.into(), device.into());
        let engine = Engine(Arc::new(Inner {
            host, library, documents, api, connection: Connection::default(), message,
            live: Mutex::new(Live { state, docs: HashMap::new(), seen: HashMap::new(), connected: false, images_checked: false }),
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

    /// Notes which note an entry's documents are, and tells the library the note's role. A personal document is the
    /// library's only once it's adopted it; until then the connection keeps the server's on its own.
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
        let (tx, mut events) = futures::channel::mpsc::unbounded();
        self.0.connection.run(self.0.api.websocket_url("api/ws"), tx);
        let weak = Arc::downgrade(&self.0);
        let (out, rx) = futures::channel::mpsc::unbounded();
        tokio::spawn(async move {
            while let Some(up) = events.next().await {
                let Some(inner) = weak.upgrade() else { return };
                if !up { let mut live = inner.live.lock().await; live.connected = false; live.images_checked = false; }
                if out.unbounded_send(up).is_err() { return; }
            }
        });
        Ok(rx.boxed())
    }

    pub async fn stop(&self) {
        if self.0.stopped.swap(true, std::sync::atomic::Ordering::SeqCst) { return; }
        self.0.connection.stop();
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
        self.0.connection.clear();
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
        self.check_images(&mut live).await;
        let remote: BTreeMap<String, NoteEntry> = self.0.api.notes().await?.into_iter().map(|e| (key(&e.id), e)).collect();

        // Gone from the server while this device wasn't listening: deleted, or this person was taken off it, or the
        // server was restored from a backup and never heard of it. Only the first two take it off this device.
        let missing = live.state.entries.keys().any(|id| !remote.contains_key(id));
        let removed = if missing { self.0.api.removed_notes().await? } else { None };
        for (id, entry) in live.state.entries.clone() {
            if remote.contains_key(&id) { continue; }
            let live_note = self.note(&id).is_some_and(|n| !n.contains_key("trashedAt"));
            // A server too old to say means it, as far as anyone can tell.
            let gone = removed.as_ref().is_none_or(|r| r.contains(&id));
            if entry.role == "owner" && (live_note || !gone) {
                // Never lose an owner's note to a server that forgot it: upload it again.
                live.state.entries.remove(&id);
                self.drop_docs(&mut live, &id, &entry);
            } else if gone {
                self.remove(&mut live, &id);
            } else {
                // Only its owner can put it back. Until they have, and shared it again, it stays as it is here, its entry
                // with it, so it isn't registered as this person's own.
                self.close(&mut live, &id, &entry);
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
            if live.state.entries.contains_key(&id) || live.state.outgoing(&id) { continue; }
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
        // Its images first: other devices hear of it when its document's there. As it is by now, since an image can be put
        // in while it's registered. Only its own, so one the server refuses isn't tried again for every note.
        let names = self.note(id).map(|n| images(&n)).unwrap_or_default();
        self.exchange_images(live, names).await;
        // The library's shared document goes up as it is, its history with it.
        self.map(id, &entry);
        let shared = self.local(&entry.document).await.ok_or_else(|| EngineError::Other("new document not found".into()))?;
        // The server made the personal document, so no two devices make one at once; `hold` adopts it.
        let personal = self.fetch(&entry.personal_document).await?;
        self.hold(live, id, shared, personal);
        self.exchange(live, id)?;
        self.save_state(live);
        Ok(())
    }

    /// A document this device has (`local`), or from the server.
    async fn fetch(&self, id: &str) -> Result<DocHandle> {
        if let Some(h) = self.local(id).await { return Ok(h); }
        self.0.connection.fetch(id).await.ok_or_else(|| EngineError::Other(format!("the server doesn't have document {id}")))
    }

    /// A document this device has: its replica, or one made from the library's.
    async fn local(&self, id: &str) -> Option<DocHandle> {
        if let Some(h) = self.0.connection.get(id) { return Some(h); }
        let (note, part) = self.0.documents.lock().unwrap().get(id).cloned()?;
        let mut d = self.0.library.with_docs(&note, |s, p| match part { Part::Shared => s.clone(), Part::Personal => p.clone() })?;
        // Its own writer, so it never makes a change under the library's.
        d.set_actor(automerge::ActorId::random());
        Some(self.0.connection.hold(id, d))
    }

    /// Takes a note off this device: it was deleted for everyone, or this person was taken off it.
    fn remove(&self, live: &mut Live, id: &str) {
        if let Some(entry) = live.state.entries.remove(id) { self.drop_docs(live, id, &entry); }
        self.0.library.remove(id);
        self.save_state(live);
    }

    fn drop_docs(&self, live: &mut Live, id: &str, entry: &NoteEntry) {
        self.close(live, id, entry);
        live.state.paused_incoming.remove(id);
        live.state.paused_outgoing.remove(id);
        self.0.library.set_role(id, None);
    }

    /// Stops syncing a note's documents.
    fn close(&self, live: &mut Live, id: &str, entry: &NoteEntry) {
        live.docs.remove(id);
        live.seen.remove(id);
        for doc in [&entry.document, &entry.personal_document] {
            self.0.documents.lock().unwrap().remove(doc);
            self.0.connection.remove(doc);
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
            let (s, shared_heads) = shared.with_document(|d: &mut Automerge| (d.get_changes(&[]), d.get_heads()));
            let (p, personal_heads) = personal.with_document(|d: &mut Automerge| (d.get_changes(&[]), d.get_heads()));
            if s.is_empty() { return Ok(()); } // Still arriving.
            let host = self.0.host.clone();
            lib.take_in(id, s, p, &entry.personal_document, |n| {
                let json = host.shared_note_arrives(serde_json::Value::Object(n.clone()).to_string());
                serde_json::from_str(&json).unwrap_or(n)
            })?;
            self.0.documents.lock().unwrap().insert(entry.personal_document.clone(), (id.to_string(), Part::Personal));
            // What the handles had, not the library's heads: `take_in` tells the app, whose edit may be in the library by
            // now. That goes up next, with this person's own values if `take_in` wrote them.
            live.seen.insert(id.to_string(), (shared_heads, personal_heads));
            return self.exchange(live, id);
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
            seen.1 = doc.get_heads();
            lib.adopt(id, doc, &entry.personal_document);
            self.0.documents.lock().unwrap().insert(entry.personal_document.clone(), (id.to_string(), Part::Personal));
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
        // Others' down: what the handles have after `seen` that the library didn't just send. Each handle's changes and
        // heads are read at once: changes arriving in between (the connection takes them in on its own task) would be
        // counted as the library's without its having them, and every later change would wait on them.
        let now = if hold_in { (sent_up_to.0, if personal_too { sent_up_to.1 } else { seen.1 }) } else {
            let theirs = |c: Vec<automerge::Change>| c.into_iter().filter(|c| !sent.contains(&c.hash())).collect::<Vec<_>>();
            let (s, shared_heads) = shared.with_document(|d: &mut Automerge| (d.get_changes(&seen.0), d.get_heads()));
            let (p, personal_heads) = if personal_too {
                personal.with_document(|d: &mut Automerge| (d.get_changes(&seen.1), d.get_heads()))
            } else { (vec![], seen.1.clone()) };
            let (s, p) = (theirs(s), theirs(p));
            if !s.is_empty() || !p.is_empty() { lib.take_in(id, s, p, &entry.personal_document, |n| n)?; }
            // The library has all the handles had: what both sides have now.
            (shared_heads, personal_heads)
        };
        live.seen.insert(id.to_string(), now);
        if lib.convert(id) { self.exchange(live, id) } else { Ok(()) }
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

    /// Forgets that the server has an image it doesn't any more (it was restored from a backup), and sends those again,
    /// before the notes that use them. Asked once for each connection, since a restored server is a new one.
    async fn check_images(&self, live: &mut Live) {
        if live.images_checked || live.state.uploaded.is_empty() { return; }
        match self.0.api.missing_images(&live.state.uploaded).await {
            Ok(missing) => {
                live.images_checked = true;
                let missing = missing.unwrap_or_default();
                if missing.is_empty() { return; }
                for name in missing { live.state.uploaded.remove(&name); }
                self.sync_images(live).await;
            }
            Err(e) => eprintln!("Goby: images not checked: {e}"),
        }
    }

    /// Exchanges the images all the app's notes use.
    async fn sync_images(&self, live: &mut Live) {
        self.exchange_images(live, self.0.host.image_names()).await;
        self.save_state(live);
    }

    /// Uploads the images of these that the server doesn't have, and downloads the ones the app is missing.
    /// An image the server refuses (too large, storage full) stays here.
    async fn exchange_images(&self, live: &mut Live, names: Vec<String>) {
        for name in names {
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

/// The images a note uses, its tables' cells' and checklist widgets' included.
pub fn images(n: &Note) -> Vec<String> {
    let files = |v: Option<&serde_json::Value>| v.and_then(|v| v.as_array()).into_iter().flatten()
        .filter_map(|i| i.get("file")?.as_str().map(String::from)).collect::<Vec<_>>();
    let mut out = files(n.get("images"));
    for t in n.get("tables").and_then(|t| t.as_array()).into_iter().flatten() { out.extend(files(t.get("images"))); }
    for w in n.get("widgets").and_then(|w| w.as_array()).into_iter().flatten() { out.extend(files(w.get("content").and_then(|c| c.get("images")))); }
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

#[derive(Clone, Copy, Debug)]
enum Part { Shared, Personal }
