//! The core's library: notes held in memory, saved through the app's storage, and what lists show of them.

use serde_json::json;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use stickler_core::library::{NoteLibrary, NoteFiles};

#[derive(Default)]
struct Files {
    files: Mutex<BTreeMap<String, String>>,
    writes: Mutex<u32>,
}

impl NoteFiles for Files {
    fn ids(&self) -> Vec<String> { self.files.lock().unwrap().keys().cloned().collect() }
    fn read(&self, id: String) -> Option<String> { self.files.lock().unwrap().get(&id).cloned() }
    fn write(&self, id: String, file: String) { *self.writes.lock().unwrap() += 1; self.files.lock().unwrap().insert(id, file); }
    fn remove(&self, id: String) { self.files.lock().unwrap().remove(&id); }
    fn stamp_text(&self, date: String, kind: String) -> String { format!("{kind} {}", &date[..10]) }
}

const A: &str = "0D0B8E1A-6A54-4B5E-9A39-2A1F6D7C9E01";
const B: &str = "0D0B8E1A-6A54-4B5E-9A39-2A1F6D7C9E02";

fn note(id: &str, extra: serde_json::Value) -> String {
    let mut n = json!({"id": id, "formatVersion": 2, "tags": []});
    for (k, v) in extra.as_object().unwrap() { n[k] = v.clone(); }
    n.to_string()
}

fn library() -> (Arc<Files>, Arc<NoteLibrary>) {
    let files = Arc::new(Files::default());
    files.files.lock().unwrap().insert("junk".into(), "not a note".into());
    let library = NoteLibrary::new(files.clone());
    assert_eq!(library.load(), vec!["junk".to_string()]);
    (files, library)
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
                  {"location": 10, "url": format!("stickler://note/{A}#h1"), "title": " "},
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
    let (files, lib) = library();
    assert!(lib.save(note(A, json!({"text": "x"}))));
    assert!(lib.save(note(A, json!({"text": "x"}))));
    assert_eq!(*files.writes.lock().unwrap(), 1);
    assert!(lib.save(note(A, json!({"text": "y"}))));
    assert_eq!(*files.writes.lock().unwrap(), 2);
    assert!(!lib.save("[]".into()));
    // The file is what every app writes, and the library reads it back.
    let reloaded = NoteLibrary::new(files.clone());
    assert_eq!(reloaded.load(), vec!["junk".to_string()]);
    assert_eq!(reloaded.note(A.into()), lib.note(A.into()));
    assert_eq!(files.files.lock().unwrap().get("junk").unwrap(), "not a note");
}
