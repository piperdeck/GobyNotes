//! The library (specs/initiatives/rust-core.md, step 7.5): every note is its Automerge documents, a shared one and this
//! person's personal one (format/SyncFormat.md), owned by the core and kept through the app's storage. Nothing else on
//! disk holds a note. The core asks it by id for what lists show (`display`).
//!
//! Storage, by key: `docs/<UUID>/shared/` and `docs/<UUID>/personal/`, each a `snapshot` and the `incremental/<n>`
//! chunks written after it, folded into a new snapshot every `COMPACT_AT` chunks; and `docs/<UUID>/device`, the keys each
//! device keeps for itself (in neither document), as JSON. A chunk that won't load is moved under `docs-unreadable/`.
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
use std::sync::{Arc, RwLock};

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

/// One of a note's documents, as kept: the heads its storage has, and the next chunk's number.
struct Doc {
    doc: Automerge,
    saved: Vec<ChangeHash>,
    next: u32,
}

struct Held {
    /// The note the documents hold.
    note: Note,
    shared: Doc,
    personal: Doc,
    device: Note,
}

#[derive(uniffi::Object)]
pub struct NoteLibrary {
    host: Arc<dyn LibraryHost>,
    notes: RwLock<BTreeMap<String, Held>>,
    /// Each change's commit message (format/SyncFormat.md, "Who made a change"); none until the app is signed in.
    message: RwLock<Option<String>>,
}

#[uniffi::export]
impl NoteLibrary {
    #[uniffi::constructor]
    pub fn new(host: Arc<dyn LibraryHost>) -> Arc<Self> {
        Arc::new(NoteLibrary { host, notes: RwLock::default(), message: RwLock::default() })
    }

    /// Reads every note, migrating the library first if it's from before step 7.5. Returns the ids of the notes that
    /// can't be read, which are left alone, never overwritten.
    pub fn load(&self) -> Vec<String> {
        let mut notes = BTreeMap::new();
        let mut unreadable = Vec::new();
        for id in self.stored_ids() {
            match self.read_stored(&id) {
                Some(held) => { notes.insert(id, held); }
                None => unreadable.push(id),
            }
        }
        unreadable.extend(self.migrate(&mut notes));
        *self.notes.write().unwrap() = notes;
        unreadable.sort();
        unreadable.dedup();
        unreadable
    }

    pub fn ids(&self) -> Vec<String> { self.notes.read().unwrap().keys().cloned().collect() }

    /// A note, as formatVersion 2's JSON.
    pub fn note(&self, id: String) -> Option<String> {
        self.notes.read().unwrap().get(&key(&id)).map(|h| Json::Object(h.note.clone()).to_string())
    }

    /// Saves a note (formatVersion 2's JSON) into its documents, as one change each, unless it's unchanged. False when
    /// it isn't a note, or the documents won't take it.
    pub fn save(&self, note: String) -> bool {
        let Ok(Json::Object(n)) = serde_json::from_str::<Json>(&note) else { return false };
        let Ok(n) = note::load(&note::save(&n)) else { return false };
        let id = key(n["id"].as_str().unwrap_or_default());
        let mut notes = self.notes.write().unwrap();
        if notes.get(&id).is_some_and(|h| h.note == n) { return true; }
        let message = self.message.read().unwrap().clone();
        let result = match notes.get_mut(&id) {
            Some(held) => self.write_into(&id, held, &n, message.as_deref()),
            None => self.create(&id, &n, message.as_deref()).map(|h| { notes.insert(id.clone(), h); }),
        };
        match result {
            Ok(()) => true,
            Err(e) => { eprintln!("Goby: note {id} not saved: {e}"); false }
        }
    }

    pub fn delete(&self, id: String) {
        let id = key(&id);
        self.notes.write().unwrap().remove(&id);
        for s in self.host.load_prefix(format!("docs/{id}/")) { self.host.remove(s.key); }
    }

    /// Who makes this device's changes, for their commit messages: the account's username and the device's ID.
    pub fn set_author(&self, user: String, device: String) {
        *self.message.write().unwrap() = Some(serde_json::json!({ "device": device, "user": user }).to_string());
    }

    pub fn summary(&self, id: String) -> Option<NoteSummary> {
        let notes = self.notes.read().unwrap();
        let s = display::summary(&notes.get(&key(&id))?.note, &self.context(&notes));
        Some(NoteSummary {
            title: s.title, custom_title: s.custom_title, explicit_title: s.explicit_title, lines: s.lines,
            preview_lines: s.preview_lines, is_blank: s.is_blank, tags: s.tags,
        })
    }

    /// The ids of the notes holding every one of `terms` (`display::matches`), out of `among`, or out of all.
    pub fn search(&self, terms: Vec<String>, among: Option<Vec<String>>) -> Vec<String> {
        let notes = self.notes.read().unwrap();
        let cx = self.context(&notes);
        let ids: Vec<String> = among.map(|a| a.iter().map(|i| key(i)).collect()).unwrap_or_else(|| notes.keys().cloned().collect());
        ids.into_iter().filter(|id| notes.get(id).is_some_and(|h| {
            display::matches(&display::search_text(&h.note, &cx), &display::summary(&h.note, &cx).tags, &terms)
        })).collect()
    }
}

#[derive(Debug, thiserror::Error)]
enum LibraryError {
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

    /// A document from its chunks in storage, the snapshot first. A chunk that won't load is moved aside.
    fn load_doc(&self, prefix: &str) -> Option<Doc> {
        let mut chunks: Vec<(u32, Stored)> = self.host.load_prefix(format!("{prefix}/"))
            .into_iter().filter_map(|s| {
                let rest = s.key.strip_prefix(prefix)?.trim_start_matches('/');
                let n = if rest == "snapshot" { 0 } else { rest.strip_prefix("incremental/")?.parse::<u32>().ok()? + 1 };
                Some((n, s))
            }).collect();
        if chunks.is_empty() { return None; }
        chunks.sort_by_key(|c| c.0);
        let mut doc = Automerge::new();
        let mut next = 0;
        for (n, s) in chunks {
            if n > 0 { next = n; }
            // The snapshot is loaded once, whole or not at all; a chunk is checked on its own first, as it's small.
            let loaded = if n == 0 { strict(&s.data).map(|d| doc = d).is_ok() } else { loads(&s.data) && doc.load_incremental(&s.data).is_ok() };
            if !loaded {
                eprintln!("Goby: {} won't load; moved to docs-unreadable/", s.key);
                self.host.put(format!("docs-unreadable/{}", s.key.trim_start_matches("docs/")), s.data);
                self.host.remove(s.key);
            }
        }
        Some(Doc { saved: doc.get_heads(), doc, next })
    }

    fn read_stored(&self, id: &str) -> Option<Held> {
        let shared = self.load_doc(&format!("docs/{id}/shared"))?;
        let personal = self.load_doc(&format!("docs/{id}/personal"))
            .unwrap_or_else(|| new_doc(sync::new_personal_document().document().clone()));
        let device = self.host.load(format!("docs/{id}/device")).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let note = read(&shared.doc, &personal.doc, &device, id).map_err(|e| eprintln!("Goby: note {id} not read: {e}")).ok()?;
        Some(Held { note, shared, personal, device })
    }

    /// Writes what's changed in a document since storage last had it, as a chunk, or as a new snapshot every
    /// `COMPACT_AT` chunks and when it's first stored (written before the chunks it replaces are removed, so nothing's ever missing).
    fn store(&self, prefix: &str, d: &mut Doc) {
        let heads = d.doc.get_heads();
        if heads == d.saved { return; }
        if d.saved.is_empty() || d.next >= COMPACT_AT {
            self.host.put(format!("{prefix}/snapshot"), d.doc.save());
            for s in self.host.load_prefix(format!("{prefix}/incremental/")) { self.host.remove(s.key); }
            d.next = 0;
        } else {
            self.host.put(format!("{prefix}/incremental/{}", d.next), d.doc.save_after(&d.saved));
            d.next += 1;
        }
        d.saved = heads;
    }

    fn store_all(&self, id: &str, held: &mut Held, device: &Note) {
        self.store(&format!("docs/{id}/shared"), &mut held.shared);
        self.store(&format!("docs/{id}/personal"), &mut held.personal);
        if &held.device != device || self.host.load(format!("docs/{id}/device")).is_none() {
            self.host.put(format!("docs/{id}/device"), Json::Object(device.clone()).to_string().into_bytes());
            held.device = device.clone();
        }
    }

    // Saving

    fn create(&self, id: &str, n: &Note, message: Option<&str>) -> Result<Held> {
        let (mut s, mut p) = (sync::new_shared_document(), sync::new_personal_document());
        sync::save(n, &mut s, &mut p, true, message.unwrap_or_default(), crate::engine::now())?;
        let fresh = |doc: Automerge| Doc { doc, saved: vec![], next: 0 };
        let mut held = Held { note: Note::new(), shared: fresh(s.document().clone()), personal: fresh(p.document().clone()), device: Note::new() };
        let device = device_keys(n);
        held.note = read(&held.shared.doc, &held.personal.doc, &device, id)?;
        self.store_all(id, &mut held, &device);
        Ok(held)
    }

    fn write_into(&self, id: &str, held: &mut Held, n: &Note, message: Option<&str>) -> Result<()> {
        let base = (held.shared.doc.get_heads(), held.personal.doc.get_heads());
        sync::save_at(n, &mut held.shared.doc, &mut held.personal.doc, Some(&base), true, message.unwrap_or_default(), crate::engine::now())?;
        let device = device_keys(n);
        held.note = read(&held.shared.doc, &held.personal.doc, &device, id)?;
        self.store_all(id, held, &device);
        Ok(())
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
            let made = match synced.get(&id).and_then(|(s, p)| Some((load_samod(&*self.host, s)?, load_samod(&*self.host, p)))) {
                Some((shared, personal)) => {
                    let personal = personal.unwrap_or_else(|| new_doc(sync::new_personal_document().document().clone()));
                    // Not yet in this library's storage: every chunk is written afresh.
                    let mut held = Held { note: Note::new(), shared: unsaved(shared), personal: unsaved(personal), device: Note::new() };
                    self.write_into(&id, &mut held, &n, None).map(|()| held)
                }
                None => self.create(&id, &n, None),
            };
            match made {
                Ok(held) if note::save(&held.note) == note::save(&n) => {
                    notes.insert(id, held);
                    self.host.backup_legacy(file_id);
                }
                other => {
                    match other {
                        Err(e) => eprintln!("Goby: note {id} not migrated: {e}"),
                        Ok(_) => eprintln!("Goby: note {id} not migrated: it doesn't read back as it was"),
                    }
                    for s in self.host.load_prefix(format!("docs/{id}/")) { self.host.remove(s.key); }
                    kept.push(file_id);
                }
            }
        }
        kept
    }

    /// Where sync kept each note's documents before step 7.5 (`sync/docs/<document ID>`), from its state.
    fn synced_documents(&self) -> BTreeMap<String, (String, String)> {
        let Some(state) = self.host.load("sync/state.json".into()).and_then(|b| serde_json::from_slice::<Json>(&b).ok()) else {
            return BTreeMap::new();
        };
        state.get("entries").and_then(Json::as_object).into_iter().flatten().filter_map(|(id, e)| {
            let doc = |k: &str| Some(format!("sync/docs/{}", e.get(k)?.as_str()?));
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

fn new_doc(doc: Automerge) -> Doc { Doc { saved: doc.get_heads(), doc, next: 0 } }
fn unsaved(d: Doc) -> Doc { Doc { saved: vec![], next: 0, doc: d.doc } }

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

fn key(id: &str) -> String { id.to_uppercase() }
