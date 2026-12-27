//! The core's library: notes held in memory, saved through the app's storage, and what lists show of them.

use serde_json::json;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use automerge::Automerge;
use goby_core::engine::Stored;
use goby_core::library::{NoteLibrary, LibraryHost};

/// The app's storage, in memory, with note files from before step 7.5 and the backup they're moved to.
#[derive(Default)]
struct Host {
    store: Mutex<BTreeMap<String, Vec<u8>>>,
    legacy: Mutex<BTreeMap<String, String>>,
    backup: Mutex<BTreeMap<String, String>>,
    puts: Mutex<u32>,
    /// Each time the library said which notes' links to redraw.
    redraw: Mutex<Vec<Vec<String>>>,
    /// Each time the library told the app a note changed underneath it.
    notices: Mutex<Vec<String>>,
    /// Held by a test to keep the disk from finishing a write.
    disk: Mutex<()>,
}

impl LibraryHost for Host {
    fn load(&self, key: String) -> Option<Vec<u8>> { self.store.lock().unwrap().get(&key).cloned() }
    fn load_prefix(&self, prefix: String) -> Vec<Stored> {
        self.store.lock().unwrap().iter().filter(|(k, _)| k.starts_with(&prefix)).map(|(k, v)| Stored { key: k.clone(), data: v.clone() }).collect()
    }
    fn keys(&self, prefix: String) -> Vec<String> { self.store.lock().unwrap().keys().filter(|k| k.starts_with(&prefix)).cloned().collect() }
    fn put(&self, key: String, data: Vec<u8>) { drop(self.disk.lock().unwrap()); *self.puts.lock().unwrap() += 1; self.store.lock().unwrap().insert(key, data); }
    fn remove(&self, key: String) { self.store.lock().unwrap().remove(&key); }
    fn stamp_text(&self, date: String, kind: String) -> String { format!("{kind} {}", &date[..10]) }
    fn legacy_ids(&self) -> Vec<String> { self.legacy.lock().unwrap().keys().cloned().collect() }
    fn read_legacy(&self, id: String) -> Option<String> { self.legacy.lock().unwrap().get(&id).cloned() }
    fn changed(&self, id: String, _: Option<String>) { self.notices.lock().unwrap().push(id); }
    fn links_changed(&self, ids: Vec<String>) { self.redraw.lock().unwrap().push(ids); }
    fn backup_legacy(&self, id: String) {
        let f = self.legacy.lock().unwrap().remove(&id).unwrap();
        self.backup.lock().unwrap().insert(id, f);
    }
}

impl Host {
    fn keys(&self, prefix: &str) -> Vec<String> { self.store.lock().unwrap().keys().filter(|k| k.starts_with(prefix)).cloned().collect() }
    /// A document as storage has it, all its chunks loaded.
    fn doc(&self, prefix: &str) -> Automerge {
        let mut d = Automerge::new();
        for s in self.load_prefix(prefix.into()) { d.load_incremental(&s.data).unwrap(); }
        d
    }
}

const A: &str = "0D0B8E1A-6A54-4B5E-9A39-2A1F6D7C9E01";
const B: &str = "0D0B8E1A-6A54-4B5E-9A39-2A1F6D7C9E02";

fn note(id: &str, extra: serde_json::Value) -> String {
    let mut n = json!({"id": id, "formatVersion": 2, "tags": []});
    for (k, v) in extra.as_object().unwrap() { n[k] = v.clone(); }
    n.to_string()
}

fn library() -> (Arc<Host>, Arc<NoteLibrary>) {
    let host = Arc::new(Host::default());
    host.legacy.lock().unwrap().insert("junk".into(), "not a note".into());
    let library = NoteLibrary::new(host.clone());
    assert_eq!(library.load(), vec!["junk".to_string()]);
    (host, library)
}

#[test]
fn titles_and_previews() {
    let (_, lib) = library();
    // Tags on a line of their own at the top don't name it; a heading on its first line is its title.
    lib.save(note(A, json!({"text": "\u{FFFC} \u{FFFC}\n\tShopping\nMilk\n\nEggs ", "tags": [{"location": 0, "name": "home"}, {"location": 2, "name": "Food"}],
        "styles": [{"line": 1, "style": "heading", "level": 2}]})));
    let s = lib.summary(A.into()).unwrap();
    assert_eq!((s.title.as_str(), s.explicit_title.as_deref()), ("Shopping", Some("Shopping")));
    assert_eq!(s.preview_lines, ["Milk", "Eggs"]);
    assert_eq!(s.lines, ["#home #Food", "Shopping", "Milk", "Eggs"]);
    assert_eq!(s.tags, ["home", "Food"]);
    // A title set by hand wins; a first line that isn't a heading isn't a title of its own.
    lib.save(note(B, json!({"text": "plain start\nmore", "customTitle": "  Mine "})));
    let s = lib.summary(B.into()).unwrap();
    assert_eq!((s.title.as_str(), s.custom_title.as_str(), s.explicit_title.as_deref()), ("Mine", "Mine", Some("Mine")));
    assert_eq!(s.preview_lines, ["plain start", "more"]);
    lib.save(note(B, json!({"text": "plain start\nmore"})));
    assert_eq!(lib.summary(B.into()).unwrap().explicit_title, None);
    lib.save(note(B, json!({"text": "\n \n"})));
    assert!(lib.summary(B.into()).unwrap().is_blank);
}

#[test]
fn objects_show_as_they_read() {
    let (_, lib) = library();
    lib.save(note(A, json!({"text": "Groceries\nmore", "anchors": [{"line": 1, "id": "h1"}]})));
    // Links with no title show what they point at; stamps read as the app has them; images and widgets leave nothing.
    lib.save(note(B, json!({"text": "See \u{FFFC} and \u{FFFC} \u{FFFC} on \u{FFFC}\u{FFFC} \u{FFFC}",
        "links": [{"location": 4, "url": format!("stickler://note/{}", A.to_lowercase()), "title": ""},
                  {"location": 10, "url": format!("goby://note/{A}#h1"), "title": " "},
                  {"location": 12, "url": "https://www.example.com/x", "title": ""}],
        "stamps": [{"location": 17, "kind": "today", "date": "2026-11-19T14:30:00Z"}],
        "images": [{"location": 18, "file": "x.png", "alignment": "left"}],
        "widgets": [{"location": 20, "kind": "sum", "direction": "up"}]})));
    assert_eq!(lib.summary(B.into()).unwrap().title, "See Groceries and more example.com on today 2026-11-19");
    lib.delete(A.into());
    assert!(lib.summary(B.into()).unwrap().title.starts_with("See Missing Note and Missing Heading"));
}

#[test]
fn search() {
    let (_, lib) = library();
    lib.save(note(A, json!({"text": "Crème brûlée \u{FFFC}\n\u{FFFC}", "tags": [{"location": 13, "name": "Dessert"}],
        "links": [{"location": 15, "url": "https://recipes.example/brulee", "title": "Recipe"}],
        "stamps": [], "tables": [] })));
    lib.save(note(B, json!({"text": "\u{FFFC}", "tables": [{"location": 0, "cells": [["Sugar", "\u{FFFC}"]],
        "links": [{"row": 0, "column": 1, "location": 0, "url": "https://shop.example", "title": ""}]}],
        "stamps": []})));
    let found = |terms: &[&str]| lib.search(terms.iter().map(|t| t.to_string()).collect(), None);
    assert_eq!(found(&["CREME", "brulee"]), [A]);
    assert_eq!(found(&["#des"]), [A]);
    assert_eq!(found(&["#nope"]), Vec::<String>::new());
    assert_eq!(found(&["recipes.example"]), [A]);
    assert_eq!(found(&["sugar", "shop.example"]), [B]);
    assert_eq!(lib.search(vec!["e".into()], Some(vec![B.to_lowercase()])), [B]);
}

#[test]
fn saving_writes_only_what_changed() {
    let (host, lib) = library();
    assert!(lib.save(note(A, json!({"text": "x", "frame": {"x": 1}}))));
    let puts = *host.puts.lock().unwrap();
    assert!(lib.save(note(A, json!({"text": "x", "frame": {"x": 1}}))));
    assert_eq!(*host.puts.lock().unwrap(), puts);
    assert!(lib.save(note(A, json!({"text": "y", "frame": {"x": 1}}))));
    // One chunk for the shared document, and the cache; the personal one and the device's keys didn't change.
    assert_eq!(*host.puts.lock().unwrap(), puts + 2);
    assert!(!lib.save("[]".into()));
    // The documents are the note: a library reading the same storage has it, the device's own keys included.
    let reloaded = NoteLibrary::new(host.clone());
    assert_eq!(reloaded.load(), vec!["junk".to_string()]);
    assert_eq!(reloaded.note(A.into()), lib.note(A.into()));
    assert!(lib.note(A.into()).unwrap().contains("\"frame\""));
    assert_eq!(host.legacy.lock().unwrap().get("junk").unwrap(), "not a note");
    lib.delete(A.into());
    assert!(host.keys("docs/").is_empty());
}

#[test]
fn chunks_are_folded_into_a_snapshot() {
    let (host, lib) = library();
    for i in 0..70 { lib.save(note(A, json!({"text": format!("line {i}")}))); }
    let chunks = host.keys(&format!("docs/{A}/shared/incremental/")).len();
    assert_eq!(host.keys(&format!("docs/{A}/shared/snapshot/")).len(), 1);
    assert!(chunks < 64, "{chunks} chunks");
    let reloaded = NoteLibrary::new(host.clone());
    reloaded.load();
    assert_eq!(reloaded.note(A.into()), lib.note(A.into()));
}

#[test]
fn a_chunk_that_wont_load_is_moved_aside() {
    let (host, lib) = library();
    lib.save(note(A, json!({"text": "kept"})));
    host.put(format!("docs/{A}/shared/incremental/5"), vec![1, 2, 3]);
    host.remove(format!("docs/{A}/read"));
    let reloaded = NoteLibrary::new(host.clone());
    assert_eq!(reloaded.load(), vec!["junk".to_string()]);
    assert!(reloaded.note(A.into()).unwrap().contains("kept"));
    assert_eq!(host.keys("docs-unreadable/"), [format!("docs-unreadable/{A}/shared/incremental/5")]);
}

#[test]
fn a_library_of_note_files_is_migrated() {
    let host = Arc::new(Host::default());
    let a = note(A, json!({"text": "Alpha\nmore", "styles": [{"line": 0, "style": "heading", "level": 1}], "pinned": true, "color": "mint"}));
    let file_a = goby_core::write_note_file(a).unwrap();
    host.legacy.lock().unwrap().insert(A.into(), file_a.clone());
    host.legacy.lock().unwrap().insert("junk".into(), "not a note".into());
    let lib = NoteLibrary::new(host.clone());
    assert_eq!(lib.load(), vec!["junk".to_string()]);
    // The file is moved to the backup unchanged, and the note reads back byte for byte.
    assert_eq!(host.backup.lock().unwrap().get(A).unwrap(), &file_a);
    assert_eq!(goby_core::write_note_file(lib.note(A.into()).unwrap()).unwrap(), file_a);
    assert_eq!(host.legacy_ids(), ["junk"]);
    let reloaded = NoteLibrary::new(host.clone());
    reloaded.load();
    assert_eq!(reloaded.note(A.into()), lib.note(A.into()));
}

#[test]
fn a_synced_note_keeps_its_documents_history() {
    use goby_core::sync;
    let host = Arc::new(Host::default());
    // Sync's documents from before step 7.5, made from an older version of the note.
    let (mut s, mut p) = (sync::new_shared_document(), sync::new_personal_document());
    let old: serde_json::Map<String, serde_json::Value> = serde_json::from_str(&note(A, json!({"text": "first"}))).unwrap();
    sync::save(&old, &mut s, &mut p, true, "{}", 0).unwrap();
    let synced_heads = s.get_heads();
    host.put("sync/docs/docA/snapshot/h1".into(), s.save());
    host.put("sync/docs/perA/snapshot/h2".into(), p.save());
    host.put("sync/state.json".into(), json!({"entries": {A: {"id": A, "document": "docA", "personalDocument": "perA", "role": "owner"}}}).to_string().into_bytes());
    let file = goby_core::write_note_file(note(A, json!({"text": "first, then more"}))).unwrap();
    host.legacy.lock().unwrap().insert(A.into(), file.clone());

    let lib = NoteLibrary::new(host.clone());
    assert!(lib.load().is_empty());
    assert_eq!(goby_core::write_note_file(lib.note(A.into()).unwrap()).unwrap(), file);
    // The file went into the documents sync had, as a change after theirs.
    let shared = host.doc(&format!("docs/{A}/shared/"));
    let all: Vec<_> = shared.get_changes(&[]).iter().map(|c| c.hash()).collect();
    assert!(synced_heads.iter().all(|h| all.contains(h)));
    assert!(host.backup.lock().unwrap().contains_key(A));
    assert!(host.keys("sync/docs/").is_empty(), "sync's copies went once they were the library's");
}

#[test]
fn launch_reads_the_cache_and_checks_it() {
    let (host, lib) = library();
    lib.save(note(A, json!({"text": "cached", "frame": {"x": 2}})));
    // A cache that matches its chunks is what launch reads: the documents aren't touched.
    let mut cache: serde_json::Value = serde_json::from_slice(&host.load(format!("docs/{A}/read")).unwrap()).unwrap();
    cache["note"]["text"] = "from the cache".into();
    host.put(format!("docs/{A}/read"), cache.to_string().into_bytes());
    let reloaded = NoteLibrary::new(host.clone());
    reloaded.load();
    assert!(reloaded.note(A.into()).unwrap().contains("from the cache"));
    // Once the chunks are others (saved elsewhere, or sync), the cache is read again from them.
    cache["chunks"] = json!(["docs/elsewhere"]);
    host.put(format!("docs/{A}/read"), cache.to_string().into_bytes());
    let reloaded = NoteLibrary::new(host.clone());
    reloaded.load();
    let n = reloaded.note(A.into()).unwrap();
    assert!(n.contains("\"cached\"") && n.contains("\"frame\""));
    // A note from its cache loads its documents to save.
    let reloaded = NoteLibrary::new(host.clone());
    reloaded.load();
    assert!(reloaded.save(note(A, json!({"text": "saved after"}))));
    let again = NoteLibrary::new(host.clone());
    again.load();
    assert!(again.note(A.into()).unwrap().contains("saved after"));
}

#[test]
fn personal_values_survive_saves_and_reloads() {
    let (host, lib) = library();
    lib.save(note(A, json!({"text": "one", "color": "mint"})));
    assert!(lib.note(A.into()).unwrap().contains("\"color\":\"mint\""), "{}", lib.note(A.into()).unwrap());
    lib.save(note(A, json!({"text": "two", "color": "mint"})));
    assert!(lib.note(A.into()).unwrap().contains("\"color\":\"mint\""), "{}", lib.note(A.into()).unwrap());
    let reloaded = NoteLibrary::new(host.clone());
    reloaded.load();
    assert!(reloaded.note(A.into()).unwrap().contains("\"color\":\"mint\""));
    host.remove(format!("docs/{A}/read"));
    let reloaded = NoteLibrary::new(host.clone());
    reloaded.load();
    assert!(reloaded.note(A.into()).unwrap().contains("\"color\":\"mint\""), "from the documents");
}

#[test]
fn a_mapping_1_document_is_rewritten_at_migration() {
    use goby_core::sync;
    use automerge::transaction::Transactable;
    let host = Arc::new(Host::default());
    let (mut s, mut p) = (sync::new_shared_document(), sync::new_personal_document());
    let old: serde_json::Map<String, serde_json::Value> = serde_json::from_str(&note(A, json!({"text": "old"}))).unwrap();
    sync::save(&old, &mut s, &mut p, true, "{}", 0).unwrap();
    s.put(automerge::ROOT, "version", 1).unwrap();
    host.put("sync/docs/docA/snapshot/h1".into(), s.save());
    host.put("sync/docs/perA/snapshot/h2".into(), p.save());
    host.put("sync/state.json".into(), json!({"entries": {A: {"id": A, "document": "docA", "personalDocument": "perA", "role": "owner"}}}).to_string().into_bytes());
    let file = goby_core::write_note_file(note(A, json!({"text": "the note"}))).unwrap();
    host.legacy.lock().unwrap().insert(A.into(), file.clone());
    let lib = NoteLibrary::new(host.clone());
    assert!(lib.load().is_empty());
    assert_eq!(goby_core::write_note_file(lib.note(A.into()).unwrap()).unwrap(), file);
    assert_eq!(host.load(format!("docs/{A}/personal-id")), Some(b"perA".to_vec()));
}

fn settings() -> goby_core::editor::ffi::EditSettings {
    goby_core::editor::ffi::EditSettings { auto_pairs: vec![], smart_quotes: None, tab_types_tab: false, numbered_formats: vec![],
        widget_char: String::new(), widget_aliases: vec![], auto_checklist_widgets: false }
}

fn typed(ed: &goby_core::editor::ffi::NoteEditor, at: u32, text: &str) {
    use goby_core::editor::ffi::EditInput;
    use goby_core::open_note::TextSpan;
    ed.input(EditInput::Type { text: text.into(), kinds: None }, vec![TextSpan { location: at, length: 0 }]);
}

#[test]
fn an_open_notes_edits_go_into_its_documents_as_themselves() {
    let (host, lib) = library();
    lib.save(note(A, json!({"text": "aa\nbb"})));
    let changes = |h: &Host| h.doc(&format!("docs/{A}/shared/")).get_changes(&[]).len();
    let before = changes(&host);
    let ed = lib.clone().open(A.into(), settings()).unwrap();
    typed(&ed, 1, "X");
    lib.note(A.into());  // waits for it to be written: edits made meanwhile are written together
    typed(&ed, 2, "Y");
    assert!(lib.note(A.into()).unwrap().contains("\"text\":\"aXYa\\nbb\""), "{}", lib.note(A.into()).unwrap());
    // One change per input, in the chunks already.
    assert_eq!(changes(&host), before + 2);
    let reloaded = NoteLibrary::new(host.clone());
    reloaded.load();
    assert_eq!(reloaded.note(A.into()), lib.note(A.into()));

    // Typed as itself: an edit made elsewhere from before the typing merges with it by place.
    let mut doc = host.doc(&format!("docs/{A}/shared/"));
    let untyped: Vec<_> = doc.get_changes(&[])[before - 1..before].iter().map(|c| c.hash()).collect();
    let mut elsewhere = doc.fork_at(&untyped).unwrap();
    {
        use automerge::transaction::Transactable;
        let mut tx = elsewhere.transaction();
        let (_, text) = automerge::ReadDoc::get(&tx, automerge::ROOT, "text").unwrap().unwrap();
        // "aa\nbb" in the document is [block]aa[block]bb: "Z" after the second b.
        tx.splice_text(&text, 6, 0, "Z").unwrap();
        tx.commit();
    }
    doc.merge(&mut elsewhere).unwrap();
    assert_eq!(goby_core::sync::document_text(&doc).unwrap(), "aXYa\nbbZ");
}

#[test]
fn an_open_note_keeps_what_changed_beside_it() {
    let (host, lib) = library();
    lib.save(note(A, json!({"text": "hello"})));
    let ed = lib.clone().open(A.into(), settings()).unwrap();
    // The app changes the note's color while it's open (a menu, or another device): typing doesn't put it back.
    let mut n: serde_json::Value = serde_json::from_str(&lib.note(A.into()).unwrap()).unwrap();
    n["color"] = "mint".into();
    lib.save(n.to_string());
    typed(&ed, 5, "!");
    let now = lib.note(A.into()).unwrap();
    assert!(now.contains("\"color\":\"mint\"") && now.contains("hello!"), "{now}");
    // Closing the editor brings the note's cache up to date, so the next launch reads it from there.
    drop(ed);
    let cache: serde_json::Value = serde_json::from_slice(&host.load(format!("docs/{A}/read")).unwrap()).unwrap();
    assert_eq!(cache["note"]["text"], "hello!");
    let reloaded = NoteLibrary::new(host.clone());
    reloaded.load();
    assert_eq!(reloaded.note(A.into()), lib.note(A.into()));
}

const C: &str = "0D0B8E1A-6A54-4B5E-9A39-2A1F6D7C9E03";

fn linking(id: &str, text: &str, urls: &[String]) -> String {
    let links: Vec<serde_json::Value> = urls.iter().enumerate().map(|(i, u)| json!({"location": i, "url": u, "title": ""})).collect();
    note(id, json!({"text": format!("{}{text}", "\u{FFFC}".repeat(urls.len())), "links": links}))
}

#[test]
fn notes_know_what_links_to_them() {
    use goby_core::library::LinkedFrom;
    let (_, lib) = library();
    lib.save(note(A, json!({"text": "Groceries\nFruit", "anchors": [{"line": 1, "id": "h1"}]})));
    // B: to A, to a heading in A (written before the rename), a web link, and to itself.
    lib.save(linking(B, "see", &[format!("goby://note/{}", A.to_lowercase()), format!("stickler://note/{A}#h1"),
        "https://example.com".into(), format!("goby://note/{B}")]));
    // C: to A, from a table's cell.
    lib.save(note(C, json!({"text": "\u{FFFC}", "tables": [{"location": 0, "cells": [["\u{FFFC}"]],
        "links": [{"row": 0, "column": 0, "location": 0, "url": format!("goby://note/{A}#h1"), "title": ""}]}]})));
    assert_eq!(lib.linked_from(A.into()), vec![
        LinkedFrom { note: B.into(), to_note: true, anchors: vec!["h1".into()] },
        LinkedFrom { note: C.into(), to_note: false, anchors: vec!["h1".into()] },
    ]);
    assert!(lib.linked_from(B.into()).is_empty(), "a note's link to itself doesn't count");
    // A trashed note's links don't count, until it's put back.
    let trashed = |on: bool| {
        let mut n: serde_json::Value = serde_json::from_str(&lib.note(B.into()).unwrap()).unwrap();
        if on { n["trashedAt"] = "2026-12-21T10:00:00Z".into(); } else { n.as_object_mut().unwrap().remove("trashedAt"); }
        lib.save(n.to_string());
    };
    trashed(true);
    assert_eq!(lib.linked_from(A.into()).len(), 1);
    trashed(false);
    assert_eq!(lib.linked_from(A.into()).len(), 2);
}

#[test]
fn notes_linking_to_one_are_told_when_what_it_shows_changes() {
    let (host, lib) = library();
    lib.save(note(A, json!({"text": "Groceries\nFruit\nmore", "anchors": [{"line": 1, "id": "h1"}]})));
    lib.save(linking(B, "", &[format!("goby://note/{A}#h1")]));
    let told = || std::mem::take(&mut *host.redraw.lock().unwrap());
    told();
    let a = |text: &str| note(A, json!({"text": text, "anchors": [{"line": 1, "id": "h1"}]}));
    // Its title, and the linked heading's text.
    lib.save(a("Shopping\nFruit\nmore"));
    assert_eq!(told(), vec![vec![B.to_string()]]);
    lib.save(a("Shopping\nVegetables\nmore"));
    assert_eq!(told(), vec![vec![B.to_string()]]);
    // Not for what links don't show.
    lib.save(a("Shopping\nVegetables\nmore and more"));
    assert!(told().is_empty());
    // Trashed, and deleted.
    let mut n: serde_json::Value = serde_json::from_str(&a("Shopping\nVegetables\nmore and more")).unwrap();
    n["trashedAt"] = "2026-12-21T10:00:00Z".into();
    lib.save(n.to_string());
    assert_eq!(told(), vec![vec![B.to_string()]]);
    lib.delete(A.into());
    assert_eq!(told(), vec![vec![B.to_string()]]);
    // And when it comes back (a note arriving through sync, say).
    lib.save(a("Shopping\nVegetables"));
    assert_eq!(told(), vec![vec![B.to_string()]]);
    // Reloaded, the table is built again from the notes.
    let reloaded = NoteLibrary::new(host.clone());
    reloaded.load();
    assert_eq!(reloaded.linked_from(A.into()).len(), 1);
}

/// The table is built from the notes at every launch rather than kept: for 2,000 notes with links between them, that
/// takes milliseconds (printed).
#[test]
fn the_links_table_is_quick_to_build() {
    let host = Arc::new(Host::default());
    let lib = NoteLibrary::new(host.clone());
    lib.load();
    let id = |i: usize| format!("0D0B8E1A-6A54-4B5E-9A39-{i:012X}");
    for i in 0..2000 { lib.save(linking(&id(i), " a note with some text in it", &[format!("goby://note/{}", id((i * 7 + 1) % 2000)), format!("goby://note/{}#h", id((i * 13 + 5) % 2000))])); }
    let reloaded = NoteLibrary::new(host.clone());
    let started = std::time::Instant::now();
    reloaded.load();
    println!("2,000 notes loaded, links table and all, in {:?}", started.elapsed());
    let notes: Vec<(String, serde_json::Map<String, serde_json::Value>)> = reloaded.ids().into_iter()
        .map(|i| (i.clone(), serde_json::from_str(&reloaded.note(i).unwrap()).unwrap())).collect();
    let started = std::time::Instant::now();
    let mut table = goby_core::links::Links::default();
    for (i, n) in &notes { table.set(i, Some(n)); }
    println!("the links table alone: {:?}", started.elapsed());
    assert!(!reloaded.linked_from(id(1)).is_empty());
}

/// An open note's window saving its own keys as it's typed in (its frame, its `modifiedAt`), with keys typed between
/// the saves: the app isn't told of a change underneath it, which would have its window catch up, and wait for the
/// typing still being written, once a save.
#[test]
fn typing_between_an_open_notes_saves_tells_the_app_nothing() {
    let (host, lib) = library();
    lib.save(note(A, json!({"text": "hello", "modifiedAt": "2026-12-01T00:00:00Z"})));
    let ed = lib.clone().open(A.into(), settings()).unwrap();
    for i in 0..6u32 {
        typed(&ed, 5 + i, "x");
        let mut n: serde_json::Value = serde_json::from_str(&lib.note(A.into()).unwrap()).unwrap();
        n["modifiedAt"] = format!("2026-12-01T00:00:0{i}Z").into();
        n["frame"] = json!({"x": i, "y": 0, "width": 300, "height": 200});
        lib.save(n.to_string());
    }
    typed(&ed, 11, "!");
    let now = lib.note(A.into()).unwrap();
    assert!(now.contains("helloxxxxxx!"), "{now}");
    assert_eq!(*host.notices.lock().unwrap(), Vec::<String>::new());
}

/// As above, with whole notes as the apps have them.
#[test]
fn typing_between_saves_of_whole_notes_tells_the_app_nothing() {
    for name in ["text", "checklist", "styles", "window", "objects", "table", "unknown"] {
        let (host, lib) = library();
        let file = std::fs::read_to_string(format!("{}/../format/fixtures/notes/{name}.json", env!("CARGO_MANIFEST_DIR"))).unwrap();
        let mut n: serde_json::Value = serde_json::from_str(&file).unwrap();
        n.as_object_mut().unwrap().remove("trashedAt");
        n.as_object_mut().unwrap().remove("archivedAt");
        let id = n["id"].as_str().unwrap().to_string();
        lib.save(n.to_string());
        // (The old checklist becomes a widget as it's saved, which the app is told of.)
        host.notices.lock().unwrap().clear();
        let ed = lib.clone().open(id.clone(), settings()).unwrap();
        for i in 0..4u32 {
            typed(&ed, i, "x");
            let mut n: serde_json::Value = serde_json::from_str(&lib.note(id.clone()).unwrap()).unwrap();
            n["modifiedAt"] = format!("2026-12-01T00:00:0{i}Z").into();
            lib.save(n.to_string());
        }
        typed(&ed, 4, "!");
        lib.note(id.clone());
        assert_eq!(*host.notices.lock().unwrap(), Vec::<String>::new(), "{name}");
    }
}

/// A link shows what its note and heading are called now, and a note that links to its own headings is told of them too.
#[test]
fn links_show_what_they_go_to() {
    let (host, lib) = library();
    let a = |title: &str, more: serde_json::Value| {
        let mut n = json!({"text": format!("{title}\nFruit\n\u{FFFC}"), "anchors": [{"line": 1, "id": "h1"}], "styles": [{"line": 0, "style": "heading", "level": 1}, {"line": 1, "style": "heading", "level": 2}],
            "links": [{"location": title.encode_utf16().count() + 7, "url": format!("goby://note/{A}#h1"), "title": ""}]});
        for (k, v) in more.as_object().unwrap() { n[k] = v.clone(); }
        note(A, n)
    };
    lib.save(a("Groceries", json!({})));
    let text = |url: String| lib.link_shown(&url).map(|s| s.text());
    assert_eq!(text(format!("goby://note/{A}")).as_deref(), Some("Groceries"));
    assert_eq!(text(format!("stickler://note/{A}#h1")).as_deref(), Some("Groceries # Fruit"));
    assert_eq!(text(format!("goby://note/{A}#groceries")).as_deref(), Some("Groceries"));
    assert_eq!((text(format!("goby://note/{A}#gone")), text(format!("goby://note/{B}")), text("https://a.example".into())), (None, None, None));
    host.redraw.lock().unwrap().clear();
    lib.save(a("Shopping", json!({})));
    assert_eq!(std::mem::take(&mut *host.redraw.lock().unwrap()), vec![vec![A.to_string()]]);
    // What a link can go to: this note first, then the others by title, then archived ones. None in the trash, and no empty ones.
    lib.save(note(B, json!({"text": "Beans"})));
    lib.save(note(C, json!({"text": "Apples", "archivedAt": "2026-12-21T10:00:00Z"})));
    let all = |here: &str| lib.link_choices(here).iter().map(|c| c.shown().text()).collect::<Vec<_>>();
    assert_eq!(all(""), ["Beans", "Shopping", "Shopping", "Shopping # Fruit", "Apples"]);
    assert_eq!(all(A)[0], "Shopping");
    lib.save(a("Shopping", json!({"trashedAt": "2026-12-21T10:00:00Z"})));
    assert_eq!((all(""), text(format!("goby://note/{A}"))), (vec!["Beans".to_string(), "Apples".to_string()], None));
}

/// What the writer thread spends on each letter typed in a long checklist widget, beside another in the same note.
/// Opening any note waits for it, so falling behind the typing hangs the app (run with --release --ignored --nocapture).
#[test]
#[ignore]
fn writing_letters_typed_in_a_long_checklist_widget() {
    use goby_core::editor::ffi::EditInput;
    use goby_core::open_note::TextSpan;
    for items in [50, 200] {
        let (_, lib) = library();
        let list = |name: &str| json!({
            "text": (0..items).map(|k| format!("{name} item number {k}")).collect::<Vec<_>>().join("\n"),
            "styles": (0..items).map(|k| json!({"line": k, "style": "checklist", "checked": false})).collect::<Vec<_>>()});
        lib.save(note(A, json!({"text": "\u{FFFC}\nbetween\n\u{FFFC}", "widgets": [
            {"location": 0, "kind": "checklist", "direction": "down", "content": list("one")},
            {"location": 10, "kind": "checklist", "direction": "down", "content": list("two")}]})));
        let ed = lib.clone().open(A.into(), settings()).unwrap();
        let w = ed.checklist_editor(0).unwrap();
        let start = std::time::Instant::now();
        for i in 0..20 { ed.input_at_checklist(w.clone(), EditInput::Type { text: "x".into(), kinds: None }, vec![TextSpan { location: i, length: 0 }]); }
        assert!(lib.note(A.into()).unwrap().contains("xxxxxxxxxxxxxxxxxxxxone item number 0"));
        println!("two lists of {items}: {:.1} ms a letter", start.elapsed().as_secs_f64() * 50.0);
    }
}

/// Typing faster than it can be written: what's waiting is written together, so the writer can't fall behind (it's
/// what's lost if the app is killed), and the note's documents hold all of it, saves between the edits included.
#[test]
fn typing_faster_than_its_written_is_written_together() {
    use goby_core::editor::ffi::EditInput;
    use goby_core::open_note::TextSpan;
    let (host, lib) = library();
    lib.save(note(A, json!({"text": "start\n\u{FFFC}", "widgets": [{"location": 6, "kind": "checklist", "direction": "down",
        "content": {"text": "milk\neggs", "styles": [{"line": 0, "style": "checklist", "checked": false}, {"line": 1, "style": "checklist", "checked": false}]}}]})));
    let changes = |h: &Host| h.doc(&format!("docs/{A}/shared/")).get_changes(&[]).len();
    let before = changes(&host);
    let ed = lib.clone().open(A.into(), settings()).unwrap();
    let at = |location| vec![TextSpan { location, length: 0 }];
    let disk = host.disk.lock().unwrap();
    for i in 0..100 { typed(&ed, i, if i % 10 == 9 { "\n" } else { "x" }); }
    ed.input(EditInput::Backspace, at(100));
    lib.touch(A.into(), "2026-12-27T00:00:00Z".into());
    for i in 0..100 { typed(&ed, i, if i % 7 == 6 { "\n" } else { "y" }); }
    let w = ed.checklist_editor(ed.checklists()[0]).unwrap();
    for i in 0..50 { ed.input_at_checklist(w.clone(), EditInput::Type { text: "z".into(), kinds: None }, at(i)); }
    drop(disk);
    let now = lib.note(A.into()).unwrap();
    let written = changes(&host) - before;
    assert!(written <= 4, "251 edits and a touch in {written} changes");
    let n: serde_json::Value = serde_json::from_str(&now).unwrap();
    assert_eq!(n["widgets"][0]["content"]["text"], format!("{}milk\neggs", "z".repeat(50)));
    let (x, y) = ("xxxxxxxxx\n".repeat(10), format!("{}yy", "yyyyyy\n".repeat(14)));
    assert_eq!(n["text"], format!("{y}{}start\n\u{FFFC}", &x[..99]));
    let reloaded = NoteLibrary::new(host.clone());
    reloaded.load();
    assert_eq!(reloaded.note(A.into()), Some(now));
    // And the next edit goes on from there.
    typed(&ed, 0, "!");
    assert!(lib.note(A.into()).unwrap().contains("\"text\":\"!yyyyyy"));
}
