//! The library (specs/old/rust-core.md, step 7.5): every note is its Automerge documents, a shared one and this
//! person's personal one (format/SyncFormat.md), owned by the core and kept through the app's storage. Nothing else on
//! disk holds a note. The core asks it by id for what lists show (`display`).
//!
//! Storage, by key, for each note:
//! - `docs/<UUID>/shared/` and `docs/<UUID>/personal/`: each a `snapshot/<n>` and the `incremental/<n>` chunks written
//!   after it, folded into a new snapshot every `COMPACT_AT` chunks. `n` only ever rises, so a chunk's name is never
//!   used twice. A chunk that won't load is moved under `docs-unreadable/`.
//! - `docs/<UUID>/device`: the keys each device keeps for itself (in neither document), as JSON.
//! - `docs/<UUID>/personal-id`: the server's ID of the personal document, once it's the server's one (`adopt`). Until
//!   then it's this device's own, made with the note.
//! - `docs/<UUID>/read`: a cache of the note as last read from its documents, with the names of the chunks it was read
//!   from. Loading every document's history is slow (milliseconds a note), so at launch a note whose chunks are those
//!   is taken from here, and its documents are loaded when they're needed (`docs`). Never the truth: a cache that
//!   doesn't match its chunks is read again, and one that's missing is made again.
//!
//! Libraries from before step 7.5 are migrated once, at `load`: each note's JSON file becomes its documents (or is
//! written into the documents sync already had for it), is read back to check it's the same note, and is then moved
//! to the app's backup.

use crate::display::{self, Context, LinkTarget};
use crate::engine::Stored;
use crate::note::{self, Note};
use crate::sync;
use automerge::{Automerge, ChangeHash};
use serde_json::Value as Json;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, RwLock};

/// The app's side of the library: storage, how it shows a date stamp, and its note files from before step 7.5.
#[uniffi::export(with_foreign)]
pub trait LibraryHost: Send + Sync {
    /// Storage, by key. Keys are paths of `/`-separated parts. `put` writes atomically.
    fn load(&self, key: String) -> Option<Vec<u8>>;
    /// Every key starting with `prefix`, with its value.
    fn load_prefix(&self, prefix: String) -> Vec<Stored>;
    /// Every key starting with `prefix`, without reading their values.
    fn keys(&self, prefix: String) -> Vec<String>;
    fn put(&self, key: String, data: Vec<u8>);
    fn remove(&self, key: String);
    /// How a date stamp reads, in the app's format and locale: its `date` (ISO 8601) and `kind` (`now` or `today`).
    fn stamp_text(&self, date: String, kind: String) -> String;
    /// The note files from before step 7.5 still in the notes folder (`<id>.json`), by id.
    fn legacy_ids(&self) -> Vec<String>;
    fn read_legacy(&self, id: String) -> Option<String>;
    /// The note file is in the documents now: move it to the backup folder (`json-backup/`), unchanged.
    fn backup_legacy(&self, id: String);
    /// A note changed other than by the app's own save (a change from elsewhere, through sync): the note as it now is,
    /// or none when it's gone from this device.
    fn changed(&self, id: String, note: Option<String>);
    /// These notes' links to another note show something that changed (its title or a linked heading, or it was
    /// trashed, put back or deleted): redraw their chips (specs/features/linked-from.md).
    fn links_changed(&self, ids: Vec<String>);
}

/// A note that links to another (`NoteLibrary::linked_from`): to the note itself (`to_note`), and to each of the
/// headings `anchors` names.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct LinkedFrom {
    pub note: String,
    pub to_note: bool,
    pub anchors: Vec<String>,
}

/// What lists show of a note (`display::Summary`).
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct NoteSummary {
    pub title: String,
    pub custom_title: String,
    pub explicit_title: Option<String>,
    pub lines: Vec<String>,
    pub preview_lines: Vec<String>,
    pub is_blank: bool,
    pub tags: Vec<String>,
}

/// Chunks written after a snapshot before they're folded into a new one.
const COMPACT_AT: u32 = 64;
/// Each device's own keys (`sync::DEVICE`), kept beside the documents.
const DEVICE: [&str; 3] = ["frame", "pinned", "collapsedToBar"];

/// One of a note's documents, as kept: the heads its storage has, the next chunk's number, and how many chunks there
/// are since the snapshot.
struct Doc {
    doc: Automerge,
    saved: Vec<ChangeHash>,
    next: u32,
    since: u32,
}

struct Docs {
    shared: Doc,
    personal: Doc,
}

struct Held {
    /// The note the documents hold.
    note: Note,
    /// None until they're needed: the note came from its cache.
    docs: Option<Docs>,
    device: Note,
}

#[derive(uniffi::Object)]
pub struct NoteLibrary {
    pub(crate) host: Arc<dyn LibraryHost>,
    notes: RwLock<BTreeMap<String, Held>>,
    /// Each change's commit message (format/SyncFormat.md, "Who made a change"); none until the app is signed in.
    message: RwLock<Option<String>>,
    /// Each synced note's role for this person (`owner`, `editor` or `viewer`), as sync last heard; none is the owner.
    roles: RwLock<BTreeMap<String, String>>,
    /// Sync, told of each note an editor changed.
    local_change: RwLock<Option<Box<dyn Fn(&str) + Send + Sync>>>,
    /// Which notes link to which (`links.rs`).
    links: RwLock<crate::links::Links>,
    /// Editors' edits, written on a thread of their own (`enqueue`).
    writer: Writer,
    /// How many library editors each note has open (`open`): while it has any, they own its text.
    editing: Mutex<BTreeMap<String, usize>>,
    /// The content of each note open in an editor as of its last `touch` (or its opening): a touch changes
    /// `modifiedAt` only when the content has changed since.
    touched: Mutex<BTreeMap<String, Note>>,
    me: std::sync::Weak<NoteLibrary>,
}

/// Editors' edits are written into their notes' documents on a thread of their own, in the order they're made, so a
/// keystroke doesn't wait for Automerge (milliseconds in a long note). Whatever reads or writes the notes waits for it
/// to catch up first (`flush`), so a save, a change from elsewhere or catching up never comes between an edit and its
/// writing.
struct Writer {
    jobs: std::sync::mpsc::Sender<Box<dyn FnOnce() + Send>>,
    pending: Arc<(std::sync::Mutex<usize>, std::sync::Condvar)>,
    /// How many jobs it's been handed: the last one's number.
    sent: std::sync::atomic::AtomicU64,
    thread: std::thread::ThreadId,
}

impl Writer {
    fn new() -> Writer {
        let (jobs, inbox) = std::sync::mpsc::channel::<Box<dyn FnOnce() + Send>>();
        let pending: Arc<(std::sync::Mutex<usize>, std::sync::Condvar)> = Arc::default();
        let done = pending.clone();
        let thread = std::thread::Builder::new().name("goby-library-writer".into()).spawn(move || {
            for job in inbox {
                // A job that panics still counts as done, or everything waiting on it would wait forever.
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job));
                let (count, idle) = &*done;
                *count.lock().unwrap() -= 1;
                idle.notify_all();
            }
        }).expect("the library's writer starts").thread().id();
        Writer { jobs, pending, sent: Default::default(), thread }
    }
}

#[uniffi::export]
impl NoteLibrary {
    #[uniffi::constructor]
    pub fn new(host: Arc<dyn LibraryHost>) -> Arc<Self> {
        Arc::new_cyclic(|me| NoteLibrary { me: me.clone(), host, notes: RwLock::default(), message: RwLock::default(), roles: RwLock::default(), local_change: RwLock::default(), links: RwLock::default(),
            writer: Writer::new(), editing: Mutex::default(), touched: Mutex::default() })
    }

    /// Reads every note, migrating the library first if it's from before step 7.5. Returns the ids of the notes that
    /// can't be read, which are left alone, never overwritten.
    pub fn load(&self) -> Vec<String> {
        self.flush();
        let mut notes = BTreeMap::new();
        let mut unreadable = Vec::new();
        for id in self.stored_ids() {
            match self.cached(&id).or_else(|| self.read_stored(&id)) {
                Some(held) => { notes.insert(id, held); }
                None => unreadable.push(id),
            }
        }
        unreadable.extend(self.migrate(&mut notes));
        let roles = self.synced_roles();
        for (id, held) in &mut notes {
            if let Err(e) = self.convert_held(id, held, roles.get(id).map(String::as_str)) { eprintln!("Goby: note {id}'s Done sections not converted: {e}"); }
        }
        let mut links = crate::links::Links::default();
        for (id, held) in &notes { links.set(id, Some(&held.note)); }
        *self.links.write().unwrap() = links;
        *self.notes.write().unwrap() = notes;
        unreadable.sort();
        unreadable.dedup();
        unreadable
    }

    pub fn ids(&self) -> Vec<String> { self.flush(); self.notes.read().unwrap().keys().cloned().collect() }

    /// A note, as formatVersion 2's JSON.
    pub fn note(&self, id: String) -> Option<String> {
        self.flush();
        self.notes.read().unwrap().get(&key(&id)).map(|h| Json::Object(h.note.clone()).to_string())
    }

    /// Saves a note (formatVersion 2's JSON) into its documents, as one change each, unless it's unchanged. False when
    /// it isn't a note, or the documents won't take it.
    pub fn save(&self, note: String) -> bool {
        let Ok(Json::Object(n)) = serde_json::from_str::<Json>(&note) else { return false };
        let Ok(n) = note::load(&note::save(&n)) else { return false };
        // With editors' edits still being written, the save goes after them on the writer thread, rather than the app
        // waiting for them (an open note's window saves its own keys every few hundred milliseconds as it's typed in).
        if *self.writer.pending.0.lock().unwrap() > 0 && let Some(me) = self.me.upgrade() {
            self.enqueue(Box::new(move || { me.save_now(n); }));
            return true;
        }
        self.flush();
        self.save_now(n)
    }


    pub fn delete(&self, id: String) {
        self.flush();
        let id = key(&id);
        let mut notes = self.notes.write().unwrap();
        let before = self.before(&notes, &id);
        notes.remove(&id);
        drop(notes);
        for k in self.host.keys(format!("docs/{id}/")) { self.host.remove(k); }
        self.after_change(&id, before);
    }

    /// The notes that link to this one, or to its headings, and to what in it. Trashed notes aren't among them, and
    /// neither is the note itself (specs/features/linked-from.md).
    pub fn linked_from(&self, id: String) -> Vec<LinkedFrom> {
        self.flush();
        let id = key(&id);
        let notes = self.notes.read().unwrap();
        let links = self.links.read().unwrap();
        links.sources(&id).into_iter()
            .filter(|from| notes.get(from).is_some_and(|h| !h.note.contains_key("trashedAt")))
            .map(|from| { let (to_note, anchors) = links.to(&from, &id); LinkedFrom { note: from, to_note, anchors } })
            .collect()
    }

    /// Sets a note's `modifiedAt` to `modified_at`, if what it holds changed since the last time (or since an editor
    /// opened it), and nothing else: an app's save of the note open in its editor, which writes the text itself as
    /// it's typed. Written on the writer thread after the editors' edits waiting there, so it never waits for them; the
    /// app hears of it as of a change (`LibraryHost::changed`), and sync is told as of an edit.
    pub fn touch(&self, id: String, modified_at: String) {
        let Some(me) = self.me.upgrade() else { return };
        self.enqueue(Box::new(move || me.touch_now(&key(&id), &modified_at)));
    }

    /// The note open for editing: each edit goes into its documents as the change it is (step 7.5).
    pub fn open(self: Arc<Self>, id: String, settings: crate::editor::ffi::EditSettings)
        -> std::result::Result<Arc<crate::editor::ffi::NoteEditor>, crate::CoreError> {
        crate::editor::ffi::NoteEditor::bound(&self, key(&id), settings)
    }

    /// Who makes this device's changes, for their commit messages: the account's username and the device's ID.
    pub fn set_author(&self, user: String, device: String) {
        *self.message.write().unwrap() = Some(serde_json::json!({ "device": device, "user": user }).to_string());
    }

    pub fn summary(&self, id: String) -> Option<NoteSummary> {
        self.flush();
        let notes = self.notes.read().unwrap();
        let s = display::summary(&notes.get(&key(&id))?.note, &self.context(&notes));
        Some(NoteSummary {
            title: s.title, custom_title: s.custom_title, explicit_title: s.explicit_title, lines: s.lines,
            preview_lines: s.preview_lines, is_blank: s.is_blank, tags: s.tags,
        })
    }

    /// The ids of the notes holding every one of `terms` (`display::matches`), out of `among`, or out of all.
    pub fn search(&self, terms: Vec<String>, among: Option<Vec<String>>) -> Vec<String> {
        self.flush();
        let notes = self.notes.read().unwrap();
        let cx = self.context(&notes);
        let ids: Vec<String> = among.map(|a| a.iter().map(|i| key(i)).collect()).unwrap_or_else(|| notes.keys().cloned().collect());
        ids.into_iter().filter(|id| notes.get(id).is_some_and(|h| {
            display::matches(&display::search_text(&h.note, &cx), &display::summary(&h.note, &cx).tags, &terms)
        })).collect()
    }
}

#[derive(Debug, thiserror::Error)]
pub enum LibraryError {
    #[error(transparent)]
    Sync(#[from] sync::SyncError),
    #[error(transparent)]
    Automerge(#[from] automerge::AutomergeError),
    #[error("{0}")]
    Other(String),
}

type Result<T> = std::result::Result<T, LibraryError>;

impl NoteLibrary {
    /// What a note needs from outside itself: the app's stamps, and the other notes, for links to them.
    fn context<'a>(&'a self, notes: &'a BTreeMap<String, Held>) -> Context<'a> {
        Context {
            stamp: Box::new(|date: &str, kind: &str| self.host.stamp_text(date.into(), kind.into())),
            link_target: Box::new(move |t: &LinkTarget| link_target(notes, t)),
        }
    }

    // Storage

    /// The ids of the notes with documents in storage.
    fn stored_ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = self.host.keys("docs/".into()).into_iter()
            .filter_map(|k| { let mut p = k.split('/'); (p.next() == Some("docs")).then(|| p.next().map(key)).flatten() })
            .collect();
        ids.sort();
        ids.dedup();
        ids
    }

    /// A document from its chunks in storage: the latest snapshot, then the chunks after it. A chunk that won't load
    /// is moved aside.
    fn load_doc(&self, prefix: &str) -> Option<Doc> {
        let chunks: Vec<(u32, bool, Stored)> = self.host.load_prefix(format!("{prefix}/")).into_iter().filter_map(|s| {
            let (kind, n) = s.key.strip_prefix(prefix)?.trim_start_matches('/').split_once('/')?;
            Some((n.parse::<u32>().ok()?, kind == "snapshot", s))
        }).collect();
        if chunks.is_empty() { return None; }
        let next = chunks.iter().map(|c| c.0 + 1).max().unwrap_or(0);
        let from = chunks.iter().filter(|c| c.1).map(|c| c.0).max();
        let mut chunks: Vec<_> = chunks.into_iter().filter(|c| from.is_none_or(|f| c.0 > f || (c.0 == f && c.1))).collect();
        chunks.sort_by_key(|c| c.0);
        let mut doc = Automerge::new();
        let mut since = 0;
        for (_, snapshot, s) in chunks {
            // The snapshot is loaded once, whole or not at all; a chunk is checked on its own first, as it's small.
            let loaded = if snapshot { strict(&s.data).map(|d| doc = d).is_ok() } else { loads(&s.data) && doc.load_incremental(&s.data).is_ok() };
            if !snapshot { since += 1; }
            if !loaded {
                eprintln!("Goby: {} won't load; moved to docs-unreadable/", s.key);
                self.host.put(format!("docs-unreadable/{}", s.key.trim_start_matches("docs/")), s.data);
                self.host.remove(s.key);
            }
        }
        Some(Doc { saved: doc.get_heads(), doc, next, since })
    }

    fn load_docs(&self, id: &str) -> Option<Docs> {
        let shared = self.load_doc(&format!("docs/{id}/shared"))?;
        let personal = self.load_doc(&format!("docs/{id}/personal"))
            .unwrap_or_else(|| new_doc(sync::new_personal_document().document().clone()));
        Some(Docs { shared, personal })
    }

    fn device(&self, id: &str) -> Note {
        self.host.load(format!("docs/{id}/device")).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    /// The names of a note's documents' chunks, which say what its cache was read from.
    fn chunk_names(&self, id: &str) -> Vec<String> {
        let mut names: Vec<String> = self.host.keys(format!("docs/{id}/")).into_iter()
            .filter(|k| k.contains("/shared/") || k.contains("/personal/")).collect();
        names.sort();
        names
    }

    /// The note from its cache, if the cache was read from the chunks there are now.
    fn cached(&self, id: &str) -> Option<Held> {
        let cache: Json = serde_json::from_slice(&self.host.load(format!("docs/{id}/read"))?).ok()?;
        let chunks: Vec<String> = serde_json::from_value(cache.get("chunks")?.clone()).ok()?;
        if chunks != self.chunk_names(id) { return None; }
        let Json::Object(mut note) = cache.get("note")?.clone() else { return None };
        let device = self.device(id);
        for k in DEVICE { note.remove(k); }
        note.extend(device.clone());
        Some(Held { note, docs: None, device })
    }

    fn write_cache(&self, id: &str, note: &Note) {
        let cache = serde_json::json!({ "chunks": self.chunk_names(id), "note": note });
        self.host.put(format!("docs/{id}/read"), cache.to_string().into_bytes());
    }

    fn read_stored(&self, id: &str) -> Option<Held> {
        let docs = self.load_docs(id)?;
        let device = self.device(id);
        let note = read(&docs.shared.doc, &docs.personal.doc, &device, id).map_err(|e| eprintln!("Goby: note {id} not read: {e}")).ok()?;
        self.write_cache(id, &note);
        Some(Held { note, docs: Some(docs), device })
    }

    /// Writes what's changed in a document since storage last had it, as a chunk, or as a new snapshot when it's first
    /// stored and every `COMPACT_AT` chunks (written before what it replaces is removed, so nothing's ever missing).
    fn store(&self, prefix: &str, d: &mut Doc) {
        let heads = d.doc.get_heads();
        if heads == d.saved { return; }
        if d.saved.is_empty() || d.since >= COMPACT_AT {
            let snapshot = format!("{prefix}/snapshot/{}", d.next);
            self.host.put(snapshot.clone(), d.doc.save());
            for k in self.host.keys(format!("{prefix}/")) { if k != snapshot { self.host.remove(k); } }
            d.since = 0;
        } else {
            self.host.put(format!("{prefix}/incremental/{}", d.next), d.doc.save_after(&d.saved));
            d.since += 1;
        }
        d.next += 1;
        d.saved = heads;
    }

    /// Stores what's changed in the note's documents and its device's keys, and its cache (unless `cache` is false: a
    /// note open in an editor has its cache written when the editor closes, `closed`).
    fn store_all(&self, id: &str, held: &mut Held, device: &Note) { self.store_some(id, held, device, true) }

    fn store_some(&self, id: &str, held: &mut Held, device: &Note, cache: bool) {
        if let Some(docs) = held.docs.as_mut() {
            self.store(&format!("docs/{id}/shared"), &mut docs.shared);
            self.store(&format!("docs/{id}/personal"), &mut docs.personal);
        }
        if &held.device != device || self.host.load(format!("docs/{id}/device")).is_none() {
            self.host.put(format!("docs/{id}/device"), Json::Object(device.clone()).to_string().into_bytes());
            held.device = device.clone();
        }
        if cache { self.write_cache(id, &held.note); }
    }

    // Saving

    fn create(&self, id: &str, n: &Note, message: Option<&str>) -> Result<Held> {
        let (mut s, mut p) = (sync::new_shared_document(), sync::new_personal_document());
        sync::save(n, &mut s, &mut p, true, message.unwrap_or_default(), crate::engine::now())?;
        let fresh = |doc: Automerge| Doc { doc, saved: vec![], next: 0, since: 0 };
        let docs = Docs { shared: fresh(s.document().clone()), personal: fresh(p.document().clone()) };
        let device = device_keys(n);
        let note = read(&docs.shared.doc, &docs.personal.doc, &device, id)?;
        let mut held = Held { note, docs: Some(docs), device: Note::new() };
        self.store_all(id, &mut held, &device);
        Ok(held)
    }

    /// The note's documents, loaded now if it came from its cache.
    fn docs<'a>(&self, id: &str, held: &'a mut Held) -> Result<&'a mut Docs> {
        if held.docs.is_none() {
            held.docs = Some(self.load_docs(id).ok_or_else(|| LibraryError::Other("its documents are gone".into()))?);
        }
        Ok(held.docs.as_mut().unwrap())
    }

    fn write_into(&self, id: &str, held: &mut Held, n: &Note, message: Option<&str>) -> Result<()> {
        let role = self.roles.read().unwrap().get(id).cloned();
        let text: Vec<u16> = held.note.get("text").and_then(Json::as_str).unwrap_or("").encode_utf16().collect();
        // Only keys beside its content changed (an app's save of the note open in its editor, with a new `modifiedAt`;
        // a color; a star): written as an editor's edit is, without reading a long text back from the documents to
        // compare it, which took a 20,000-character note a quarter of a second.
        let content_same = crate::editor::content::owned_keys().all(|k| n.get(k) == held.note.get(k));
        let docs = self.docs(id, held)?;
        let (message, time) = (message.unwrap_or_default(), crate::engine::now());
        if content_same && role.as_deref() != Some("viewer")
            && sync::save_edit(n, &text, &[], false, &mut docs.shared.doc, &mut docs.personal.doc, role.as_deref() != Some("editor"), message, time).is_ok() {
            let device = device_keys(n);
            let note = note::canonical(n.clone());
            debug_assert_eq!(Some(&note), read(&docs.shared.doc, &docs.personal.doc, &device, id).ok().as_ref(), "the documents read as the note saved");
            held.note = note;
            let editing = self.editing.lock().unwrap().contains_key(id);
            self.store_some(id, held, &device, !editing);
            return Ok(());
        }
        let base = (docs.shared.doc.get_heads(), docs.personal.doc.get_heads());
        if role.as_deref() == Some("viewer") {
            // A viewer's own values only: what it would change in the shared document goes into a fork, thrown away.
            let mut fork = docs.shared.doc.fork();
            let base = (fork.get_heads(), base.1);
            sync::save_at(n, &mut fork, &mut docs.personal.doc, Some(&base), true, message, time)?;
        } else {
            sync::save_at(n, &mut docs.shared.doc, &mut docs.personal.doc, Some(&base), role.as_deref() != Some("editor"), message, time)?;
        }
        let device = device_keys(n);
        held.note = read(&docs.shared.doc, &docs.personal.doc, &device, id)?;
        self.store_all(id, held, &device);
        Ok(())
    }

    fn touch_now(&self, id: &str, modified_at: &str) {
        let mut notes = self.notes.write().unwrap();
        let before = self.before(&notes, id);
        let Some(held) = notes.get_mut(id) else { return };
        let content = owned(&held.note);
        let mut touched = self.touched.lock().unwrap();
        if touched.get(id) == Some(&content) { return; }
        let mut n = held.note.clone();
        n.insert("modifiedAt".into(), Json::String(modified_at.into()));
        let message = self.message.read().unwrap().clone();
        if let Err(e) = self.write_into(id, held, &n, message.as_deref()) { eprintln!("Goby: note {id} not touched: {e}"); return; }
        touched.insert(id.into(), content);
        let json = Json::Object(held.note.clone()).to_string();
        drop(touched);
        drop(notes);
        self.after_change(id, before);
        self.host.changed(id.into(), Some(json));
        if let Some(f) = self.local_change.read().unwrap().as_ref() { f(id); }
    }

    fn save_now(&self, n: Note) -> bool {
        let id = key(n["id"].as_str().unwrap_or_default());
        let mut notes = self.notes.write().unwrap();
        // A note open in a library editor: its text is the editor's, written as it's edited, and the app's copy of it may
        // not have caught up with a change from elsewhere yet, which writing it would undo.
        let mut n = n;
        if self.editing.lock().unwrap().contains_key(&id) && let Some(h) = notes.get(&id) {
            for k in crate::editor::content::owned_keys() {
                match h.note.get(k) { Some(v) => { n.insert(k.into(), v.clone()); } None => { n.remove(k); } }
            }
        }
        if notes.get(&id).is_some_and(|h| h.note == n) { return true; }
        let before = self.before(&notes, &id);
        let message = self.message.read().unwrap().clone();
        let result = match notes.get_mut(&id) {
            Some(held) => self.write_into(&id, held, &n, message.as_deref()),
            None => self.create(&id, &n, message.as_deref()).map(|h| { notes.insert(id.clone(), h); }),
        };
        drop(notes);
        match result {
            Ok(()) => { self.after_change(&id, before); self.convert(&id); true }
            Err(e) => { eprintln!("Goby: note {id} not saved: {e}"); false }
        }
    }

    /// Makes a note's Done sections, from before checklist widgets, widgets (`editor::converted`). Not for a viewer, who
    /// can't change the note. Whether it had any.
    fn convert_held(&self, id: &str, held: &mut Held, role: Option<&str>) -> Result<bool> {
        if role == Some("viewer") { return Ok(false); }
        let Some(to) = crate::editor::converted(&held.note) else { return Ok(false) };
        let splices: Vec<sync::Splice> = to.changes.iter().map(|c| sync::Splice { at: c.at, removed: c.removed, text: &c.text }).collect();
        let device = held.device.clone();
        let docs = self.docs(id, held)?;
        sync::convert(&to.note, &splices, &to.headers, &mut docs.shared.doc, &mut docs.personal.doc, role != Some("editor"))?;
        held.note = read(&docs.shared.doc, &docs.personal.doc, &device, id)?;
        self.store_all(id, held, &device);
        Ok(true)
    }

    /// `convert_held` for a note that's just arrived, telling the app. Whether it changed.
    pub(crate) fn convert(&self, id: &str) -> bool {
        self.flush();
        let id = key(id);
        let mut notes = self.notes.write().unwrap();
        let before = self.before(&notes, &id);
        let role = self.roles.read().unwrap().get(&id).cloned();
        let Some(held) = notes.get_mut(&id) else { return false };
        match self.convert_held(&id, held, role.as_deref()) {
            Ok(true) => {}
            Ok(false) => return false,
            Err(e) => { eprintln!("Goby: note {id}'s Done sections not converted: {e}"); return false; }
        }
        let json = Json::Object(held.note.clone()).to_string();
        drop(notes);
        self.after_change(&id, before);
        self.host.changed(id, Some(json));
        true
    }

    // The links table

    /// The note as it is before a change, if other notes link to it: what they show of it may change.
    fn before(&self, notes: &BTreeMap<String, Held>, id: &str) -> Option<Note> {
        if self.links.read().unwrap().showing(id).is_empty() { return None; }
        notes.get(id).map(|h| h.note.clone())
    }

    /// After a note changed (or went): the table has what it links to now, and the notes linking to it are told if what
    /// their links show of it changed. Not while the notes are locked, since it calls the app.
    fn after_change(&self, id: &str, before: Option<Note>) {
        let notes = self.notes.read().unwrap();
        let now = notes.get(id).map(|h| &h.note);
        let mut links = self.links.write().unwrap();
        links.set(id, now);
        let sources = links.showing(id);
        drop(links);
        let redraw = !sources.is_empty() && before.as_ref().map(crate::links::shown) != now.map(crate::links::shown);
        drop(notes);
        if redraw { self.host.links_changed(sources.into_iter().collect()); }
    }

    // For editors (`NoteEditor`)

    /// Writes what an editor did into its note's documents: its text changes as themselves (`sync::save_edit_at`), and
    /// the rest of what it owns of the note (`editor::content::owned_keys`), with the note's other keys as they are
    /// here. `before` is the editor's text the changes were made from, and `base` where that text is in the documents.
    /// Returns where the editor's text is now.
    pub(crate) fn write_edit(&self, id: &str, before: &[u16], base: &sync::Heads, journal: &crate::editor::Journal, edited: Note)
        -> Option<sync::Heads> {
        let mut notes = self.notes.write().unwrap();
        let was = self.before(&notes, id);
        let held = notes.get_mut(id)?;
        let mut after = held.note.clone();
        for k in crate::editor::content::owned_keys() {
            match edited.get(k) { Some(v) => { after.insert(k.into(), v.clone()); } None => { after.remove(k); } }
        }
        // As every app reads a note.
        let after = note::canonical(after);
        debug_assert_eq!(Some(&after), note::load(&note::save(&after)).ok().as_ref(), "normalised as a note file reads");
        let folds = after.get("collapsed") != held.note.get("collapsed");
        let role = self.roles.read().unwrap().get(id).cloned();
        let owner = role.as_deref() != Some("editor");
        let message = self.message.read().unwrap().clone().unwrap_or_default();
        let device = held.device.clone();
        let docs = self.docs(id, held).map_err(|e| eprintln!("Goby: note {id}'s edit not written: {e}")).ok()?;
        // The personal document was replaced since the editor read it (`adopt`, at a first sync), with this device's
        // values written in: the editor goes on from there.
        let adopted;
        let base = if base.1.iter().all(|h| docs.personal.doc.get_change_meta_by_hash(h).is_some()) { base } else {
            adopted = (base.0.clone(), docs.personal.doc.get_heads());
            &adopted
        };
        let moved = (docs.shared.doc.get_heads(), docs.personal.doc.get_heads()) != *base;
        let time = crate::engine::now();
        let splices: Vec<sync::Splice> = journal.changes.iter().map(|c| sync::Splice { at: c.at, removed: c.removed, text: &c.text }).collect();
        let spliced = if journal.whole || role.as_deref() == Some("viewer") { None } else {
            sync::save_edit_at(&after, before, &splices, folds, &mut docs.shared.doc, &mut docs.personal.doc, base, owner, &message, time)
                .map_err(|e| eprintln!("Goby: note {id}'s edit written as a difference: {e}")).ok()
        };
        // Otherwise the note as the editor has it, as a difference from where its text was: never lost, and nothing
        // from elsewhere undone.
        let heads = match spliced {
            Some(h) => h,
            None if role.as_deref() == Some("viewer") => {
                let mut fork = docs.shared.doc.fork();
                let b = (fork.get_heads(), base.1.clone());
                sync::save_at(&after, &mut fork, &mut docs.personal.doc, Some(&b), true, &message, time).ok()?
            }
            None => sync::save_at(&after, &mut docs.shared.doc, &mut docs.personal.doc, Some(base), owner, &message, time)
                .map_err(|e| eprintln!("Goby: note {id}'s edit not written: {e}")).ok()?,
        };
        // The note is what the edit made it (the documents read as it: `save_edit` and the editor tests check that), or,
        // merged with a change from elsewhere, what the documents now read as.
        let note = if moved { read(&docs.shared.doc, &docs.personal.doc, &device, id).unwrap_or_else(|_| after.clone()) } else { after.clone() };
        // Merged with changes that left the editor's keys as it has them (the app's own save, say): the editor is where
        // the documents are, so the next edit needn't be merged too, and the app needn't hear of it.
        let owned_same = moved && crate::editor::content::owned_keys().all(|k| note.get(k) == after.get(k));
        let heads = if owned_same { (docs.shared.doc.get_heads(), docs.personal.doc.get_heads()) } else { heads };
        // Its chunks, but not its cache, which is written when the editor closes: not on every keystroke.
        self.store(&format!("docs/{id}/shared"), &mut docs.shared);
        self.store(&format!("docs/{id}/personal"), &mut docs.personal);
        let changed = (moved && note != after).then(|| Json::Object(note.clone()).to_string());
        held.note = note;
        drop(notes);
        if let Some(json) = changed { self.host.changed(id.into(), Some(json)); }
        self.after_change(id, was);
        if let Some(f) = self.local_change.read().unwrap().as_ref() { f(id); }
        Some(heads)
    }

    /// What an editor whose text is the documents' at `base` needs to catch up: the note as it is, the heads it's at,
    /// and what happened to its text since (`sync::text_edits`), all as one.
    pub(crate) fn since(&self, id: &str, base: &sync::Heads) -> Option<(Note, sync::Heads, Option<Vec<(usize, usize, usize)>>)> {
        self.flush();
        let mut notes = self.notes.write().unwrap();
        let held = notes.get_mut(id)?;
        let note = held.note.clone();
        let docs = self.docs(id, held).ok()?;
        let heads = (docs.shared.doc.get_heads(), docs.personal.doc.get_heads());
        let edits = if heads.0 == base.0 { Some(vec![]) } else { sync::text_edits(&docs.shared.doc, &base.0, &heads.0) };
        Some((note, heads, edits))
    }

    /// Hands an editor's writing to the writer thread, after what it has already. Returns the job's number.
    pub(crate) fn enqueue(&self, job: Box<dyn FnOnce() + Send>) -> u64 {
        // Counted and sent as one, so jobs are numbered in the order they're done.
        let mut pending = self.writer.pending.0.lock().unwrap();
        if self.writer.jobs.send(job).is_ok() { *pending += 1; }
        self.writer.sent.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1
    }

    /// The number of the last job handed to the writer thread.
    pub(crate) fn last_job(&self) -> u64 { self.writer.sent.load(std::sync::atomic::Ordering::SeqCst) }

    /// Waits until the writer thread has written every edit handed to it (not on that thread itself).
    pub(crate) fn flush(&self) {
        if std::thread::current().id() == self.writer.thread { return; }
        let (count, idle) = &*self.writer.pending;
        let mut n = count.lock().unwrap();
        while *n > 0 { n = idle.wait(n).unwrap(); }
    }

    /// An editor closed: its note's cache is brought up to date.
    /// A library editor of the note opened (`NoteEditor::bound`).
    pub(crate) fn opened(&self, id: &str) {
        *self.editing.lock().unwrap().entry(key(id)).or_default() += 1;
        if let Some(h) = self.notes.read().unwrap().get(&key(id)) { self.touched.lock().unwrap().entry(key(id)).or_insert_with(|| owned(&h.note)); }
    }

    pub(crate) fn closed(&self, id: &str) {
        let mut editing = self.editing.lock().unwrap();
        if let Some(n) = editing.get_mut(&key(id)) { *n -= 1; if *n == 0 { editing.remove(&key(id)); self.touched.lock().unwrap().remove(&key(id)); } }
        drop(editing);
        self.flush();
        let notes = self.notes.read().unwrap();
        if let Some(h) = notes.get(id) { self.write_cache(id, &h.note); }
    }

    /// Told of each note an editor changed, for sync to send (`Engine::start`).
    pub(crate) fn on_local_change(&self, f: Box<dyn Fn(&str) + Send + Sync>) { *self.local_change.write().unwrap() = Some(f); }

    // For sync (`engine`)

    pub(crate) fn set_role(&self, id: &str, role: Option<&str>) {
        let mut roles = self.roles.write().unwrap();
        match role { Some(r) => { roles.insert(key(id), r.into()); } None => { roles.remove(&key(id)); } }
    }

    pub(crate) fn note_value(&self, id: &str) -> Option<Note> {
        self.flush();
        self.notes.read().unwrap().get(&key(id)).map(|h| h.note.clone())
    }

    /// The server's ID of the note's personal document, once it's the server's one.
    pub(crate) fn personal_id(&self, id: &str) -> Option<String> {
        self.host.load(format!("docs/{}/personal-id", key(id))).and_then(|b| String::from_utf8(b).ok())
    }

    /// Something to do with a note's documents, loaded if they aren't. None when the note has none.
    pub(crate) fn with_docs<R>(&self, id: &str, f: impl FnOnce(&mut Automerge, &mut Automerge) -> R) -> Option<R> {
        self.flush();
        let id = key(id);
        let mut notes = self.notes.write().unwrap();
        let held = notes.get_mut(&id)?;
        let docs = self.docs(&id, held).ok()?;
        Some(f(&mut docs.shared.doc, &mut docs.personal.doc))
    }

    /// The documents' heads: shared, then personal.
    pub(crate) fn heads(&self, id: &str) -> Option<sync::Heads> { self.with_docs(id, |s, p| (s.get_heads(), p.get_heads())) }

    /// The changes in the note's documents since `seen` (heads both sides have), and the heads they reach.
    pub(crate) fn changes_since(&self, id: &str, seen: &sync::Heads) -> Option<(Vec<automerge::Change>, Vec<automerge::Change>, sync::Heads)> {
        self.with_docs(id, |s, p| (s.get_changes(&seen.0), p.get_changes(&seen.1), (s.get_heads(), p.get_heads())))
    }

    /// Takes in changes made elsewhere: into the note's documents, made from them if it has none yet (a note arriving,
    /// whose personal document is the server's `personal_id`). The note is read again, stored and told to the app.
    /// `arrives` gives a note shared with this person, arriving with no personal values yet, this person's own.
    /// Returns the note as it now is.
    pub(crate) fn take_in(&self, id: &str, shared: Vec<automerge::Change>, personal: Vec<automerge::Change>, personal_id: &str,
                          arrives: impl FnOnce(Note) -> Note) -> Result<Note> {
        self.flush();
        let before = self.before(&self.notes.read().unwrap(), &key(id));
        let note = self.take_in_now(id, shared, personal, personal_id, arrives);
        self.after_change(&key(id), before);
        note
    }

    fn take_in_now(&self, id: &str, shared: Vec<automerge::Change>, personal: Vec<automerge::Change>, personal_id: &str,
                   arrives: impl FnOnce(Note) -> Note) -> Result<Note> {
        let id = key(id);
        let mut notes = self.notes.write().unwrap();
        let before = notes.get(&id).map(|h| h.note.clone());
        if before.is_none() {
            let (mut s, mut p) = (Automerge::new(), Automerge::new());
            s.apply_changes(shared)?;
            p.apply_changes(personal)?;
            let personal_empty = {
                use automerge::ReadDoc;
                p.get(automerge::ROOT, "props").ok().flatten().is_none_or(|(_, props)| p.length(&props) == 0)
            };
            let fresh = |doc: Automerge| Doc { doc, saved: vec![], next: 0, since: 0 };
            let mut note = read(&s, &p, &Note::new(), &id)?;
            let mut held = Held { note: note.clone(), docs: Some(Docs { shared: fresh(s), personal: fresh(p) }), device: Note::new() };
            self.host.put(format!("docs/{id}/personal-id"), personal_id.as_bytes().to_vec());
            let role = self.roles.read().unwrap().get(&id).cloned();
            if role.as_deref() != Some("owner") && personal_empty {
                note = arrives(note);
                let message = self.message.read().unwrap().clone();
                self.write_into(&id, &mut held, &note, message.as_deref())?;
            } else {
                self.store_all(&id, &mut held, &Note::new());
            }
            let note = held.note.clone();
            notes.insert(id.clone(), held);
            drop(notes);
            self.host.changed(id, Some(Json::Object(note.clone()).to_string()));
            return Ok(note);
        }
        let held = notes.get_mut(&id).unwrap();
        let device = held.device.clone();
        let docs = self.docs(&id, held)?;
        docs.shared.doc.apply_changes(shared)?;
        docs.personal.doc.apply_changes(personal)?;
        match read(&docs.shared.doc, &docs.personal.doc, &device, &id) {
            Ok(n) => {
                held.note = n;
                self.store_all(&id, held, &device);
            }
            // Still in mapping 1 (format/SyncFormat.md, "Documents"): this device has the note, so it writes it in again.
            Err(_) => {
                let (note, message) = (held.note.clone(), self.message.read().unwrap().clone());
                self.write_into(&id, held, &note, message.as_deref())?;
            }
        }
        let note = held.note.clone();
        drop(notes);
        if before.as_ref() != Some(&note) { self.host.changed(id, Some(Json::Object(note.clone()).to_string())); }
        Ok(note)
    }

    /// The server's personal document becomes the note's, with this device's personal values written into it, in
    /// place of the one made with the note (format/SyncFormat.md: the server makes each person's).
    pub(crate) fn adopt(&self, id: &str, personal: Automerge, personal_id: &str) {
        self.flush();
        let id = key(id);
        let mut notes = self.notes.write().unwrap();
        let Some(held) = notes.get_mut(&id) else { return };
        let Ok(docs) = self.docs(&id, held) else { return };
        for k in self.host.keys(format!("docs/{id}/personal/")) { self.host.remove(k); }
        docs.personal = Doc { doc: personal, saved: vec![], next: 0, since: 0 };
        self.host.put(format!("docs/{id}/personal-id"), personal_id.as_bytes().to_vec());
        let device = held.device.clone();
        self.store_all(&id, held, &device);
    }

    /// The note was deleted for everyone, or this person was taken off it.
    pub(crate) fn remove(&self, id: &str) {
        self.flush();
        let had = self.notes.read().unwrap().contains_key(&key(id));
        self.delete(id.into());
        if had { self.host.changed(key(id), None); }
    }

    // Migrating a library from before step 7.5

    /// Each note file becomes the note's documents: those sync already had for it, with the file written into them, or
    /// new ones. Returns the ids of the files that aren't notes, or that wouldn't read back as they were: they stay.
    fn migrate(&self, notes: &mut BTreeMap<String, Held>) -> Vec<String> {
        let synced = self.synced_documents();
        let mut kept = Vec::new();
        for file_id in self.host.legacy_ids() {
            let Some(Ok(n)) = self.host.read_legacy(file_id.clone()).map(|f| note::load(&f)) else { kept.push(file_id); continue };
            let id = key(n["id"].as_str().unwrap_or(&file_id));
            if notes.contains_key(&id) {
                // The documents win (a file left from a migration that stopped part way).
                self.host.backup_legacy(file_id);
                continue;
            }
            let synced_docs = synced.get(&id).and_then(|(s, p)| {
                Some((load_samod(&*self.host, &format!("sync/docs/{s}"))?, load_samod(&*self.host, &format!("sync/docs/{p}")), p.clone()))
            });
            let made = match synced_docs {
                Some((mut shared, personal, personal_id)) => {
                    let mut personal = personal.unwrap_or_else(|| new_doc(sync::new_personal_document().document().clone()));
                    // A paused note's edits were in forks of its documents: they're merged in, and the note file has them too.
                    for (part, d) in [("shared", &mut shared), ("personal", &mut personal)] {
                        if let Some(mut fork) = self.host.load(format!("sync/paused/{id}/{part}")).and_then(|b| Automerge::load(&b).ok()) {
                            let _ = d.doc.merge(&mut fork);
                        }
                    }
                    self.host.put(format!("docs/{id}/personal-id"), personal_id.into_bytes());
                    // Not yet in this library's storage: every chunk is written afresh.
                    let docs = Docs { shared: unsaved(shared), personal: unsaved(personal) };
                    let mut held = Held { note: Note::new(), docs: Some(docs), device: Note::new() };
                    self.write_into(&id, &mut held, &n, None).map(|()| held)
                }
                None => self.create(&id, &n, None),
            };
            match made {
                Ok(held) if note::save(&held.note) == note::save(&n) => {
                    notes.insert(id.clone(), held);
                    self.host.backup_legacy(file_id);
                    // Sync's own copies are the library's now.
                    if let Some((s, p)) = synced.get(&id) {
                        for prefix in [format!("sync/docs/{s}/"), format!("sync/docs/{p}/"), format!("sync/paused/{id}/")] {
                            for k in self.host.keys(prefix) { self.host.remove(k); }
                        }
                    }
                }
                other => {
                    match other {
                        Err(e) => eprintln!("Goby: note {id} not migrated: {e}"),
                        Ok(_) => eprintln!("Goby: note {id} not migrated: it doesn't read back as it was"),
                    }
                    for k in self.host.keys(format!("docs/{id}/")) { self.host.remove(k); }
                    kept.push(file_id);
                }
            }
        }
        kept
    }

    /// Each synced note's role for this person, from sync's state: loading is before sync says (`set_role`).
    fn synced_roles(&self) -> BTreeMap<String, String> {
        let state = self.host.load("sync/state.json".into()).and_then(|b| serde_json::from_slice::<Json>(&b).ok()).unwrap_or_default();
        state.get("entries").and_then(Json::as_object).into_iter().flatten()
            .filter_map(|(id, e)| Some((key(id), e.get("role")?.as_str()?.to_string()))).collect()
    }

    /// Each synced note's documents' IDs, shared and personal, from sync's state: before step 7.5 they were kept under
    /// `sync/docs/<document ID>`.
    fn synced_documents(&self) -> BTreeMap<String, (String, String)> {
        let Some(state) = self.host.load("sync/state.json".into()).and_then(|b| serde_json::from_slice::<Json>(&b).ok()) else {
            return BTreeMap::new();
        };
        state.get("entries").and_then(Json::as_object).into_iter().flatten().filter_map(|(id, e)| {
            let doc = |k: &str| Some(e.get(k)?.as_str()?.to_string());
            Some((key(id), (doc("document")?, doc("personalDocument")?)))
        }).collect()
    }
}

/// Whether a chunk is whole Automerge data: `load_incremental` skips what it can't read rather than failing.
fn loads(data: &[u8]) -> bool {
    use automerge::{LoadOptions, OnPartialLoad, VerificationMode};
    // An incremental chunk's changes depend on ones in earlier chunks, so missing those is fine.
    let options = LoadOptions::new().on_partial_load(OnPartialLoad::Error).verification_mode(VerificationMode::DontCheck);
    matches!(Automerge::load_with_options(data, options), Ok(_) | Err(automerge::AutomergeError::MissingDeps))
}

fn strict(data: &[u8]) -> std::result::Result<Automerge, automerge::AutomergeError> {
    use automerge::{LoadOptions, OnPartialLoad};
    Automerge::load_with_options(data, LoadOptions::new().on_partial_load(OnPartialLoad::Error))
}

/// A document as `samod` kept it before step 7.5 (`sync/docs/<document ID>/…`): every chunk, in any order.
fn load_samod(host: &dyn LibraryHost, prefix: &str) -> Option<Doc> {
    let chunks = host.load_prefix(format!("{prefix}/"));
    if chunks.is_empty() { return None; }
    let mut doc = Automerge::new();
    for s in chunks { if loads(&s.data) { let _ = doc.load_incremental(&s.data); } }
    Some(new_doc(doc))
}

fn new_doc(doc: Automerge) -> Doc { Doc { saved: doc.get_heads(), doc, next: 0, since: 0 } }
fn unsaved(d: Doc) -> Doc { Doc { saved: vec![], next: 0, since: 0, doc: d.doc } }

/// The documents' note, with this device's own keys and its id.
fn read(shared: &Automerge, personal: &Automerge, device: &Note, id: &str) -> Result<Note> {
    let mut n = sync::read(shared, Some(personal), Some(device))?;
    // A document still arriving may not have its props yet: the note is still this one.
    n.insert("id".into(), id.into());
    note::load(&note::save(&n)).map_err(|e| LibraryError::Other(e.0))
}

fn device_keys(n: &Note) -> Note {
    n.iter().filter(|(k, _)| DEVICE.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect()
}

/// What a link to a note, or a heading in it, shows: the note's title, or the heading's text.
fn link_target(notes: &BTreeMap<String, Held>, target: &LinkTarget) -> Option<String> {
    let n = &notes.get(&target.note)?.note;
    let plain = Context { stamp: Box::new(|d, _| d.to_string()), link_target: Box::new(|_| None) };
    let Some(anchor) = &target.anchor else { return Some(display::summary(n, &plain).title) };
    let line = n.get("anchors")?.as_array()?.iter()
        .find(|a| a.get("id").and_then(Json::as_str) == Some(anchor))?.get("line")?.as_u64()? as usize;
    display::display_text(n, &plain).split('\n').nth(line).map(|l| l.trim_matches([' ', '\t']).to_string())
}

/// A note's content: the keys its editor owns (`editor::content::owned_keys`).
fn owned(note: &Note) -> Note {
    crate::editor::content::owned_keys().filter_map(|k| note.get(k).map(|v| (k.to_string(), v.clone()))).collect()
}

fn key(id: &str) -> String { id.to_uppercase() }

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Host(Mutex<BTreeMap<String, Vec<u8>>>);
    impl LibraryHost for Host {
        fn load(&self, key: String) -> Option<Vec<u8>> { self.0.lock().unwrap().get(&key).cloned() }
        fn load_prefix(&self, prefix: String) -> Vec<Stored> {
            self.0.lock().unwrap().iter().filter(|(k, _)| k.starts_with(&prefix)).map(|(k, v)| Stored { key: k.clone(), data: v.clone() }).collect()
        }
        fn keys(&self, prefix: String) -> Vec<String> { self.0.lock().unwrap().keys().filter(|k| k.starts_with(&prefix)).cloned().collect() }
        fn put(&self, key: String, data: Vec<u8>) { self.0.lock().unwrap().insert(key, data); }
        fn remove(&self, key: String) { self.0.lock().unwrap().remove(&key); }
        fn stamp_text(&self, date: String, _: String) -> String { date }
        fn legacy_ids(&self) -> Vec<String> { vec![] }
        fn read_legacy(&self, _: String) -> Option<String> { None }
        fn backup_legacy(&self, _: String) {}
        fn changed(&self, _: String, _: Option<String>) {}
        fn links_changed(&self, _: Vec<String>) {}
    }

    /// Typing in an open note that a change from elsewhere reached first, before its editor took that in: both stay.
    #[test]
    fn typing_after_a_change_from_elsewhere_undoes_neither() {
        use crate::editor::ffi::{EditInput, EditSettings};
        use crate::open_note::TextSpan;
        use automerge::transaction::Transactable;
        const A: &str = "0D0B8E1A-6A54-4B5E-9A39-2A1F6D7C9E01";
        let lib = NoteLibrary::new(Arc::new(Host::default()));
        lib.load();
        assert!(lib.save(serde_json::json!({"id": A, "formatVersion": 2, "tags": [], "text": "hello"}).to_string()));
        let settings = EditSettings { auto_pairs: vec![], smart_quotes: None, tab_types_tab: false, numbered_formats: vec![],
            widget_char: String::new(), widget_aliases: vec![], auto_checklist_widgets: false };
        let ed = lib.clone().open(A.into(), settings).unwrap();
        // Someone else's "X" at the end, arriving through sync.
        let theirs = lib.with_docs(A, |s, _| {
            let mut f = s.fork();
            f.set_actor(automerge::ActorId::random());
            let mut tx = f.transaction();
            let (_, text) = automerge::ReadDoc::get(&tx, automerge::ROOT, "text").unwrap().unwrap();
            tx.splice_text(&text, 6, 0, "X").unwrap();
            tx.commit();
            f.get_changes(&s.get_heads())
        }).unwrap();
        lib.take_in(A, theirs, vec![], "", |n| n).unwrap();
        assert!(lib.note(A.into()).unwrap().contains("helloX"));
        // Typed at the start, in the editor's text, which doesn't have the X yet.
        ed.input(EditInput::Type { text: "!".into(), kinds: None }, vec![TextSpan { location: 0, length: 0 }]);
        let n = lib.note(A.into()).unwrap();
        assert!(n.contains("\"text\":\"!helloX\""), "{n}");
        // Once the editor takes the note in, its next edits are made from there.
        ed.receive(lib.note(A.into()).unwrap(), vec![], None, vec![]).unwrap();
        ed.input(EditInput::Type { text: "?".into(), kinds: None }, vec![TextSpan { location: 7, length: 0 }]);
        assert!(lib.note(A.into()).unwrap().contains("\"text\":\"!helloX?\""), "{}", lib.note(A.into()).unwrap());
    }

    /// Typing while the app saves its own keys between the keys (`modifiedAt` changing each time, as the Mac's window
    /// save does): every character is where it was typed, and the edits after a save aren't each merged in from where
    /// the editor was before it (which told the app of a change on every key, and lost characters on the Mac).
    #[test]
    fn typing_between_saves_keeps_every_character() {
        use crate::editor::ffi::EditInput;
        use crate::open_note::TextSpan;
        const A: &str = "0D0B8E1A-6A54-4B5E-9A39-2A1F6D7C9E06";
        let lib = NoteLibrary::new(Arc::new(Host::default()));
        lib.load();
        let app = |text: &str, n: usize| serde_json::json!({"id": A, "formatVersion": 2, "tags": [], "text": text,
            "modifiedAt": format!("2026-12-22T22:{:02}:00Z", n)}).to_string();
        lib.save(app("Start", 0));
        let ed = lib.clone().open(A.into(), settings()).unwrap();
        let mut caret = 5;
        let typed = " the quick brown fox";
        for (i, ch) in typed.chars().enumerate() {
            let e = ed.input(EditInput::Type { text: ch.to_string(), kinds: None }, vec![TextSpan { location: caret, length: 0 }]);
            caret = e.selection[0].location;
            // The window's save: its own copy of the text (possibly behind), and a new modifiedAt.
            if i % 5 == 4 { lib.save(app("Start", i + 1)); }
        }
        let want = format!("Start{typed}");
        assert_eq!(serde_json::from_str::<Json>(&ed.file()).unwrap()["text"], want.as_str(), "the editor");
        assert_eq!(text_of(&lib, A), want, "the library");
        assert_eq!(caret as usize, want.len());
        // Each edit after a save is written where the documents are, not merged in from where the editor last was.
        let writers = lib.with_docs(A, |s, _| s.get_changes(&[]).iter().map(|c| c.actor_id().clone()).collect::<std::collections::BTreeSet<_>>().len()).unwrap();
        // (The editor's, and one merged edit after each of the four saves.)
        assert!(writers <= 5, "{writers} writers");
    }

    /// Touching the note open in an editor sets its `modifiedAt` after the edits before it, keeping what was typed,
    /// and only when something was edited since the last touch (or since it opened).
    #[test]
    fn touching_sets_modified_at_only_after_edits() {
        use crate::editor::ffi::EditInput;
        use crate::open_note::TextSpan;
        const A: &str = "0D0B8E1A-6A54-4B5E-9A39-2A1F6D7C9E08";
        let lib = NoteLibrary::new(Arc::new(Host::default()));
        lib.load();
        lib.save(serde_json::json!({"id": A, "formatVersion": 2, "tags": [], "text": "Start", "modifiedAt": "2026-12-22T10:00:00Z"}).to_string());
        let modified = |lib: &NoteLibrary| serde_json::from_str::<Json>(&lib.note(A.into()).unwrap()).unwrap()["modifiedAt"].as_str().unwrap().to_string();
        let ed = lib.clone().open(A.into(), settings()).unwrap();
        lib.touch(A.into(), "2026-12-22T11:00:00Z".into());
        assert_eq!(modified(&lib), "2026-12-22T10:00:00Z", "nothing edited yet");
        ed.input(EditInput::Type { text: "!".into(), kinds: None }, vec![TextSpan { location: 5, length: 0 }]);
        lib.touch(A.into(), "2026-12-22T12:00:00Z".into());
        assert_eq!((modified(&lib), text_of(&lib, A)), ("2026-12-22T12:00:00Z".to_string(), "Start!".to_string()));
        lib.touch(A.into(), "2026-12-22T13:00:00Z".into());
        assert_eq!(modified(&lib), "2026-12-22T12:00:00Z", "nothing edited since");
        ed.input(EditInput::Type { text: "?".into(), kinds: None }, vec![TextSpan { location: 6, length: 0 }]);
        lib.touch(A.into(), "2026-12-22T14:00:00Z".into());
        assert_eq!((modified(&lib), text_of(&lib, A)), ("2026-12-22T14:00:00Z".to_string(), "Start!?".to_string()));
    }

    /// A save that changes only keys beside the note's content (written without comparing its text, `write_into`) keeps
    /// the content, and its keys are in the documents, as a library loading them again reads them.
    #[test]
    fn saving_only_other_keys_keeps_the_content() {
        const A: &str = "0D0B8E1A-6A54-4B5E-9A39-2A1F6D7C9E07";
        let host = Arc::new(Host::default());
        let lib = NoteLibrary::new(host.clone());
        lib.load();
        let note = serde_json::json!({"id": A, "formatVersion": 2, "tags": [], "text": "Title\nsome *text*", "bold": [[6, 4]],
            "styles": [{"line": 0, "style": "heading", "level": 1}], "modifiedAt": "2026-12-22T10:00:00Z"});
        assert!(lib.save(note.to_string()));
        let mut changed = note.clone();
        changed["modifiedAt"] = "2026-12-22T11:00:00Z".into();
        changed["color"] = "mint".into();
        changed["someFutureKey"] = serde_json::json!({"kept": true});
        assert!(lib.save(changed.to_string()));
        for lib in [lib, { let again = NoteLibrary::new(host.clone()); again.load(); again }] {
            let n: Json = serde_json::from_str(&lib.note(A.into()).unwrap()).unwrap();
            assert_eq!(n["text"], "Title\nsome *text*");
            assert_eq!(n["bold"], serde_json::json!([[6, 4]]));
            assert_eq!(n["styles"], serde_json::json!([{"line": 0, "style": "heading", "level": 1}]));
            assert_eq!((n["modifiedAt"].as_str(), n["color"].as_str()), (Some("2026-12-22T11:00:00Z"), Some("mint")));
            assert_eq!(n["someFutureKey"], serde_json::json!({"kept": true}));
        }
    }

    fn settings() -> crate::editor::ffi::EditSettings {
        crate::editor::ffi::EditSettings { auto_pairs: vec![], smart_quotes: None, tab_types_tab: false, numbered_formats: vec![],
            widget_char: String::new(), widget_aliases: vec![], auto_checklist_widgets: false }
    }

    /// Someone else's change to the note's text: `removed` characters at `at` replaced by `text`, made from the
    /// documents as they are, and taken in as sync takes changes in.
    fn elsewhere(lib: &NoteLibrary, id: &str, at: usize, removed: usize, text: &str) {
        use automerge::transaction::Transactable;
        let changes = lib.with_docs(id, |s, _| {
            let mut f = s.fork();
            f.set_actor(automerge::ActorId::random());
            let mut before: Vec<u16> = sync::document_text(&f).unwrap().encode_utf16().collect();
            let mut tx = f.transaction();
            let t: Vec<u16> = text.encode_utf16().collect();
            sync::splice(&mut tx, &mut before, sync::Splice { at, removed, text: &t }).unwrap();
            tx.commit();
            f.get_changes(&s.get_heads())
        }).unwrap();
        lib.take_in(id, changes, vec![], "", |n| n).unwrap();
    }

    fn text_of(lib: &NoteLibrary, id: &str) -> String {
        serde_json::from_str::<Json>(&lib.note(id.into()).unwrap()).unwrap()["text"].as_str().unwrap().to_string()
    }

    /// A character typed elsewhere among others like it goes where it was typed: a caret beside it stays on its side.
    #[test]
    fn changes_from_elsewhere_go_where_they_were_made() {
        use crate::open_note::TextSpan;
        const A: &str = "0D0B8E1A-6A54-4B5E-9A39-2A1F6D7C9E02";
        let lib = NoteLibrary::new(Arc::new(Host::default()));
        lib.load();
        lib.save(serde_json::json!({"id": A, "formatVersion": 2, "tags": [], "text": "aaaa"}).to_string());
        let ed = lib.clone().open(A.into(), settings()).unwrap();
        elsewhere(&lib, A, 0, 0, "a");
        // Comparing "aaaa" with "aaaaa" can't tell where the a went in; the patch can.
        let caret = vec![TextSpan { location: 2, length: 0 }];
        let guessed = crate::editor::ffi::NoteEditor::new(serde_json::json!({"id": A, "formatVersion": 2, "text": "aaaa"}).to_string(), settings()).unwrap()
            .receive(lib.note(A.into()).unwrap(), caret.clone(), None, vec![]).unwrap();
        let placed = ed.catch_up(caret, None, vec![]).unwrap();
        assert_eq!(placed.selection, vec![TextSpan { location: 3, length: 0 }], "the caret stays after the two a's it followed");
        assert_ne!(guessed.selection, placed.selection, "(comparing the texts guesses otherwise)");
        assert_eq!(ed.file(), crate::note::save(&serde_json::from_str::<Note>(&lib.note(A.into()).unwrap()).unwrap()));
    }

    /// The app saving its copy of an open note (its color, say) before its window has caught up with a change from
    /// elsewhere doesn't undo the change: the editor owns the text. Once it's closed, a save writes the text again.
    #[test]
    fn saving_an_open_note_keeps_its_editors_text() {
        const A: &str = "0D0B8E1A-6A54-4B5E-9A39-2A1F6D7C9E05";
        let lib = NoteLibrary::new(Arc::new(Host::default()));
        lib.load();
        let app = |text: &str, color: &str| serde_json::json!({"id": A, "formatVersion": 2, "tags": [], "text": text, "color": color}).to_string();
        lib.save(app("one", "mint"));
        let ed = lib.clone().open(A.into(), settings()).unwrap();
        elsewhere(&lib, A, 3, 0, " two");
        lib.save(app("one", "yellow"));
        assert_eq!(text_of(&lib, A), "one two", "the change from elsewhere stays");
        assert_eq!(serde_json::from_str::<Json>(&lib.note(A.into()).unwrap()).unwrap()["color"], "yellow", "the rest is saved");
        drop(ed);
        lib.save(app("three", "yellow"));
        assert_eq!(text_of(&lib, A), "three");
    }

    /// Random changes from elsewhere, lines included, between typing here: each catching up leaves the editor's note the
    /// library's, the text edits make the new text from the old, and they leave what comparing the notes leaves.
    #[test]
    fn catching_up_from_patches_matches_comparing() {
        use crate::editor::ffi::EditInput;
        use crate::open_note::TextSpan;
        const A: &str = "0D0B8E1A-6A54-4B5E-9A39-2A1F6D7C9E03";
        let mut seed = 11u64;
        let mut next = |n: usize| { seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); ((seed >> 33) as usize) % n.max(1) };
        for round in 0..40 {
            let lib = NoteLibrary::new(Arc::new(Host::default()));
            lib.load();
            lib.save(serde_json::json!({"id": A, "formatVersion": 2, "tags": [], "text": "one two\nthree\n\nfour"}).to_string());
            let ed = lib.clone().open(A.into(), settings()).unwrap();
            for _ in 0..6 {
                for _ in 0..next(3) + 1 {
                    let len = text_of(&lib, A).encode_utf16().count();
                    let at = next(len + 1);
                    let removed = next((len - at).min(3) + 1);
                    elsewhere(&lib, A, at, removed, ["x", "\n", "yz", "", "a\nb"][next(5)]);
                }
                let before: Vec<u16> = serde_json::from_str::<Json>(&ed.file()).unwrap()["text"].as_str().unwrap().encode_utf16().collect();
                let base = ed.base().unwrap();
                let (note, _, edits) = lib.since(A, &base).unwrap();
                let edits = edits.expect("the patches say what happened to the text");
                // The edits, made in order, give the new text.
                let mut text = before.clone();
                for &(at, removed, added) in &edits {
                    let new: Vec<u16> = note["text"].as_str().unwrap().encode_utf16().collect();
                    text.splice(at..at + removed, new[at..at + added].iter().copied());
                }
                assert_eq!(String::from_utf16_lossy(&text), note["text"].as_str().unwrap(), "round {round}: {edits:?}");
                let compared = crate::editor::ffi::NoteEditor::new(ed.file(), settings()).unwrap();
                compared.receive(Json::Object(note.clone()).to_string(), vec![], None, vec![]).unwrap();
                ed.catch_up(vec![], None, vec![]).unwrap();
                assert_eq!(ed.file(), compared.file(), "round {round}");
                assert_eq!(ed.file(), crate::note::save(&serde_json::from_str::<Note>(&lib.note(A.into()).unwrap()).unwrap()));
                // And some typing here, which goes into the documents from there.
                let len = text_of(&lib, A).encode_utf16().count();
                ed.input(EditInput::Type { text: "q".into(), kinds: None }, vec![TextSpan { location: next(len + 1) as u32, length: 0 }]);
                assert_eq!(serde_json::from_str::<Json>(&ed.file()).unwrap()["text"], text_of(&lib, A));
            }
        }
    }


    /// Data a note holds that this version doesn't know stays in it when its editor types: the styles fixture's.
    #[test]
    fn typing_keeps_unknown_data() {
        use crate::editor::ffi::EditInput;
        use crate::open_note::TextSpan;
        let file = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../format/fixtures/notes/styles.json")).unwrap();
        let n = note::load(&file).unwrap();
        let id = key(n["id"].as_str().unwrap());
        let lib = NoteLibrary::new(Arc::new(Host::default()));
        lib.load();
        assert!(lib.save(Json::Object(n.clone()).to_string()));
        let before = lib.note_value(&id).unwrap();
        let ed = lib.clone().open(id.clone(), settings()).unwrap();
        ed.input(EditInput::Type { text: "Elsewhere ".into(), kinds: None }, vec![TextSpan { location: 0, length: 0 }]);
        let after = lib.note_value(&id).unwrap();
        assert_eq!(before["styles"], after["styles"], "the styles, unknown keys and all");
        // A front end recording an edit on a line, with only the style keys it knows: the others stay.
        let line3 = ed.file();
        let at = serde_json::from_str::<Json>(&line3).unwrap()["text"].as_str().unwrap().split('\n').take(3).map(|l| l.encode_utf16().count() + 1).sum::<usize>() as u32;
        ed.record(at, 0, serde_json::json!({"text": "x"}).to_string(),
            vec![crate::editor::ffi::LineInfo { style: Some(r#"{"style":"checklist","checked":false}"#.into()), anchor: None, folded: false }],
            vec![], vec![], crate::editor::ffi::RecordedEdit::Step, vec![], vec![]);
        let styles = lib.note_value(&id).unwrap()["styles"].clone();
        assert!(styles.as_array().unwrap().iter().any(|s| s["line"] == 3 && s["priority"] == 1), "{styles}");
    }


    /// A library holding a note from before checklist widgets, as storage has it: `shared` and `personal` as they were
    /// on each device.
    fn holding(id: &str, shared: &Automerge, personal: &Automerge, role: &str) -> Arc<NoteLibrary> {
        let host = Host::default();
        host.put(format!("docs/{id}/shared/snapshot/0"), shared.save());
        host.put(format!("docs/{id}/personal/snapshot/0"), personal.save());
        host.put("sync/state.json".into(), serde_json::json!({"entries": {id: {"role": role}}}).to_string().into_bytes());
        let lib = NoteLibrary::new(Arc::new(host));
        lib.load();
        lib
    }

    fn widget(lib: &NoteLibrary, id: &str) -> Json {
        let n: Json = serde_json::from_str(&lib.note(id.into()).unwrap()).unwrap();
        assert_eq!(n["text"], "top\n\u{FFFC}\nend");
        assert_eq!((&n["checklist"], &n["collapsed"]), (&Json::Null, &serde_json::json!([1])));
        assert_eq!(n["widgets"].as_array().unwrap().len(), 1);
        n["widgets"][0]["content"].clone()
    }

    /// Two devices with an old note, each making its Done section a widget before hearing from the other: they make the
    /// same change, so nothing's there twice, and what each does next merges.
    #[test]
    fn devices_convert_a_note_alike() {
        use crate::editor::ffi::EditInput;
        use crate::open_note::TextSpan;
        const A: &str = "0D0B8E1A-6A54-4B5E-9A39-2A1F6D7C9E09";
        let note = serde_json::json!({"id": A, "formatVersion": 2, "createdAt": "2026-12-22T10:00:00Z", "tags": [{"location": 5, "name": "x"}], "text": "top\na\u{FFFC}\n\u{FFFC}\nb\nend",
            "styles": [{"line": 1, "style": "checklist", "checked": false}, {"line": 3, "style": "checklist", "checked": true}],
            "checklist": [{"location": 7, "kind": "done"}], "collapsed": [2], "smartChecklists": true});
        let (mut s, mut p) = (sync::new_shared_document(), sync::new_personal_document());
        sync::save(note.as_object().unwrap(), &mut s, &mut p, true, "", 5).unwrap();
        let (shared, personal) = (s.document().clone(), p.document().clone());
        let (one, two) = (holding(A, &shared, &personal, "owner"), holding(A, &shared, &personal, "owner"));
        let list = widget(&one, A);
        assert_eq!((list["text"].as_str(), &list["tags"]), (Some("a\u{FFFC}\nb"), &serde_json::json!([{"location": 1, "name": "x"}])));
        assert_eq!(one.heads(A), two.heads(A), "the same change");
        // A viewer can't change the note.
        assert!(holding(A, &shared, &personal, "viewer").note(A.into()).unwrap().contains("checklist"));

        // Each checks or types something, then hears of the other's.
        let base = one.heads(A).unwrap();
        let caret = |at| vec![TextSpan { location: at, length: 0 }];
        one.clone().open(A.into(), settings()).unwrap().input(EditInput::ToggleChecklistItem { at: 4, line: 1 }, caret(0));
        let ed = two.clone().open(A.into(), settings()).unwrap();
        ed.input_at_checklist(ed.checklist_editor(4).unwrap(), EditInput::Type { text: "!".into(), kinds: None }, caret(2));
        let (from_one, from_two) = (one.changes_since(A, &base).unwrap(), two.changes_since(A, &base).unwrap());
        one.take_in(A, from_two.0, from_two.1, "", |n| n).unwrap();
        two.take_in(A, from_one.0, from_one.1, "", |n| n).unwrap();
        let list = widget(&one, A);
        assert_eq!(list, widget(&two, A));
        assert_eq!((list["text"].as_str(), &list["styles"][1]["checked"]), (Some("a\u{FFFC}!\nb"), &serde_json::json!(false)));
    }

    /// Converted from documents that differ, the note still has one widget, and none of the old lines.
    #[test]
    fn a_note_converted_from_two_places_has_one_widget() {
        const A: &str = "0D0B8E1A-6A54-4B5E-9A39-2A1F6D7C9E0A";
        let note = |item: &str| serde_json::json!({"id": A, "formatVersion": 2, "tags": [], "text": format!("top\n{item}\n\u{FFFC}\nb\nend"),
            "styles": [{"line": 1, "style": "checklist", "checked": false}, {"line": 3, "style": "checklist", "checked": true}],
            "checklist": [{"location": 5 + item.len(), "kind": "done"}], "collapsed": [2]}).as_object().unwrap().clone();
        let (mut s, mut p) = (sync::new_shared_document(), sync::new_personal_document());
        sync::save(&note("a"), &mut s, &mut p, true, "", 5).unwrap();
        let (shared, personal) = (s.document().clone(), p.document().clone());
        let mut edited = shared.fork();
        let mut same = personal.clone();
        sync::save_at(&note("apple"), &mut edited, &mut same, None, true, "", 6).unwrap();
        let (one, two) = (holding(A, &shared, &personal, "owner"), holding(A, &edited, &same, "owner"));
        let all = vec![];
        let (from_one, from_two) = (one.changes_since(A, &(all.clone(), all.clone())).unwrap(), two.changes_since(A, &(all.clone(), all)).unwrap());
        one.take_in(A, from_two.0, from_two.1, "", |n| n).unwrap();
        two.take_in(A, from_one.0, from_one.1, "", |n| n).unwrap();
        assert_eq!(widget(&one, A), widget(&two, A));
        assert!(["a\nb", "apple\nb"].contains(&widget(&one, A)["text"].as_str().unwrap()));
    }
}
