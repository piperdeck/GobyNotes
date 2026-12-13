//! The open notes, held by the core: loaded and saved through the app's storage (`NoteFiles`), and asked by id for
//! what lists show (`display`). Apps hand it a note when it's saved, not on each keystroke (specs/initiatives/rust-core.md,
//! "API rules"). The files on disk are as they've always been (`note`).

use crate::display::{self, Context, LinkTarget};
use crate::note::{self, Note};
use serde_json::Value as Json;
use std::collections::BTreeMap;
use std::sync::{Arc, RwLock};

/// The app's side of the library: its note files, and how it shows a date stamp.
#[uniffi::export(with_foreign)]
pub trait NoteFiles: Send + Sync {
    /// The ids of the note files there are.
    fn ids(&self) -> Vec<String>;
    fn read(&self, id: String) -> Option<String>;
    /// Writes a note's file, atomically (format/NoteFormat.md, "Files").
    fn write(&self, id: String, file: String);
    fn remove(&self, id: String);
    /// How a date stamp reads, in the app's format and locale: its `date` (ISO 8601) and `kind` (`now` or `today`).
    fn stamp_text(&self, date: String, kind: String) -> String;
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

#[derive(uniffi::Object)]
pub struct NoteLibrary {
    files: Arc<dyn NoteFiles>,
    notes: RwLock<BTreeMap<String, Note>>,
}

#[uniffi::export]
impl NoteLibrary {
    #[uniffi::constructor]
    pub fn new(files: Arc<dyn NoteFiles>) -> Arc<Self> { Arc::new(NoteLibrary { files, notes: RwLock::default() }) }

    /// Reads every note file. Returns the ids of those that aren't notes, which are left alone, never overwritten.
    pub fn load(&self) -> Vec<String> {
        let mut notes = BTreeMap::new();
        let mut unreadable = Vec::new();
        for id in self.files.ids() {
            match self.files.read(id.clone()).map(|f| note::load(&f)) {
                Some(Ok(n)) => { notes.insert(key(n["id"].as_str().unwrap_or(&id)), n); }
                _ => unreadable.push(id),
            }
        }
        *self.notes.write().unwrap() = notes;
        unreadable
    }

    pub fn ids(&self) -> Vec<String> { self.notes.read().unwrap().keys().cloned().collect() }

    /// A note, as formatVersion 2's JSON.
    pub fn note(&self, id: String) -> Option<String> {
        self.notes.read().unwrap().get(&key(&id)).map(|n| Json::Object(n.clone()).to_string())
    }

    /// Saves a note (formatVersion 2's JSON): written to its file unless it's unchanged. False when it isn't a note.
    pub fn save(&self, note: String) -> bool {
        let Ok(Json::Object(n)) = serde_json::from_str::<Json>(&note) else { return false };
        let Ok(n) = note::load(&note::save(&n)) else { return false };
        let id = key(n["id"].as_str().unwrap_or_default());
        let mut notes = self.notes.write().unwrap();
        if notes.get(&id) == Some(&n) { return true; }
        self.files.write(id.clone(), note::save(&n));
        notes.insert(id, n);
        true
    }

    pub fn delete(&self, id: String) {
        let id = key(&id);
        self.notes.write().unwrap().remove(&id);
        self.files.remove(id);
    }

    pub fn summary(&self, id: String) -> Option<NoteSummary> {
        let notes = self.notes.read().unwrap();
        let s = display::summary(notes.get(&key(&id))?, &self.context(&notes));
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
        ids.into_iter().filter(|id| notes.get(id).is_some_and(|n| {
            display::matches(&display::search_text(n, &cx), &display::summary(n, &cx).tags, &terms)
        })).collect()
    }
}

impl NoteLibrary {
    /// What a note needs from outside itself: the app's stamps, and the other notes, for links to them.
    fn context<'a>(&'a self, notes: &'a BTreeMap<String, Note>) -> Context<'a> {
        Context {
            stamp: Box::new(|date: &str, kind: &str| self.files.stamp_text(date.into(), kind.into())),
            link_target: Box::new(move |t: &LinkTarget| link_target(notes, t)),
        }
    }
}

/// What a link to a note, or a heading in it, shows: the note's title, or the heading's text.
fn link_target(notes: &BTreeMap<String, Note>, target: &LinkTarget) -> Option<String> {
    let n = notes.get(&target.note)?;
    let plain = Context { stamp: Box::new(|d, _| d.to_string()), link_target: Box::new(|_| None) };
    let Some(anchor) = &target.anchor else { return Some(display::summary(n, &plain).title) };
    let line = n.get("anchors")?.as_array()?.iter()
        .find(|a| a.get("id").and_then(Json::as_str) == Some(anchor))?.get("line")?.as_u64()? as usize;
    display::display_text(n, &plain).split('\n').nth(line).map(|l| l.trim_matches([' ', '\t']).to_string())
}

fn key(id: &str) -> String { id.to_uppercase() }
