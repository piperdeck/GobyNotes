//! Every formatVersion 2 note file with tags as objects in a folder (`GOBY_NOTES`, a copy of a real library's `Notes`) read and written back by the core
//! comes back byte for byte: files Goby wrote are already as it writes them. Not run by default:
//! `GOBY_NOTES=<folder> cargo test --test real_notes -- --ignored --nocapture`, with `GOBY_WRITE_TO=<folder>` to
//! keep what it writes for every file (formatVersion 1's included), to compare two versions of the core.

use goby_core::note;

#[test]
#[ignore]
fn real_notes_come_back_unchanged() {
    let dir = std::env::var("GOBY_NOTES").expect("GOBY_NOTES");
    let (mut same, mut changed, mut older) = (0, vec![], 0);
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") { continue; }
        let file = std::fs::read_to_string(&path).unwrap();
        let Ok(n) = note::load(&file) else { continue };
        let saved = note::save(&n);
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        // To compare two versions of the core: what it writes for each, there.
        if let Ok(to) = std::env::var("GOBY_WRITE_TO") { std::fs::write(format!("{to}/{name}"), &saved).unwrap(); }
        // formatVersion 1 files are converted, and older 2 ones' tags made objects, so they change.
        if !file.contains("\"formatVersion\" : 2") || !file.contains("\"tags\" :") { older += 1; continue; }
        if saved == file { same += 1 } else { changed.push(name) }
    }
    println!("{same} unchanged, {} changed: {changed:?} ({older} older files skipped)", changed.len());
    assert!(changed.is_empty());
}

/// The folder migrated into a library (step 7.5) in memory, sync's documents included, then read back from the
/// documents alone: every note comes back as its file has it. Prints how long migrating and loading take.
/// `GOBY_NOTES=<folder> cargo test --release --test real_notes -- --ignored --nocapture`.
#[test]
#[ignore]
fn real_notes_migrate_unchanged() {
    use goby_core::engine::Stored;
    use goby_core::library::{LibraryHost, NoteLibrary};
    use std::collections::BTreeMap;
    use std::sync::{Arc, Mutex};

    #[derive(Default)]
    struct Host { store: Mutex<BTreeMap<String, Vec<u8>>>, legacy: Mutex<BTreeMap<String, String>> }
    impl LibraryHost for Host {
        fn load(&self, key: String) -> Option<Vec<u8>> { self.store.lock().unwrap().get(&key).cloned() }
        fn load_prefix(&self, prefix: String) -> Vec<Stored> {
            self.store.lock().unwrap().iter().filter(|(k, _)| k.starts_with(&prefix)).map(|(k, v)| Stored { key: k.clone(), data: v.clone() }).collect()
        }
        fn keys(&self, prefix: String) -> Vec<String> { self.store.lock().unwrap().keys().filter(|k| k.starts_with(&prefix)).cloned().collect() }
    fn put(&self, key: String, data: Vec<u8>) { self.store.lock().unwrap().insert(key, data); }
        fn remove(&self, key: String) { self.store.lock().unwrap().remove(&key); }
        fn stamp_text(&self, date: String, _: String) -> String { date }
        fn legacy_ids(&self) -> Vec<String> { self.legacy.lock().unwrap().keys().cloned().collect() }
        fn read_legacy(&self, id: String) -> Option<String> { self.legacy.lock().unwrap().get(&id).cloned() }
        fn backup_legacy(&self, id: String) { self.legacy.lock().unwrap().remove(&id); }
        fn changed(&self, _: String, _: Option<String>) {}
    fn links_changed(&self, _: Vec<String>) {}
    }

    let dir = std::path::PathBuf::from(std::env::var("GOBY_NOTES").expect("GOBY_NOTES"));
    let host = Arc::new(Host::default());
    let mut files = BTreeMap::new();
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") { continue; }
        let id = path.file_stem().unwrap().to_string_lossy().to_string();
        let file = std::fs::read_to_string(&path).unwrap();
        files.insert(id.clone(), file.clone());
        host.legacy.lock().unwrap().insert(id, file);
    }
    // Sync's documents and state, as the app keeps them under the notes folder.
    fn walk(root: &std::path::Path, at: &std::path::Path, out: &mut Vec<(String, Vec<u8>)>) {
        for e in std::fs::read_dir(at).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() { walk(root, &p, out) } else {
                out.push((p.strip_prefix(root).unwrap().to_string_lossy().to_string(), std::fs::read(&p).unwrap()));
            }
        }
    }
    let mut synced = vec![];
    walk(&dir, &dir.join("sync"), &mut synced);
    let had_sync = !synced.is_empty();
    host.store.lock().unwrap().extend(synced);

    let started = std::time::Instant::now();
    let lib = NoteLibrary::new(host.clone());
    let kept = lib.load();
    let migrating = started.elapsed();
    let not_notes: Vec<&String> = files.iter().filter(|(_, f)| note::load(f).is_err()).map(|(id, _)| id).collect();
    assert_eq!(kept.iter().collect::<Vec<_>>(), not_notes, "notes not migrated");
    for (id, file) in &files {
        let Ok(n) = note::load(file) else { continue };
        let got = lib.note(id.clone()).unwrap_or_else(|| panic!("{id} missing"));
        assert_eq!(note::save(&serde_json::from_str(&got).unwrap()), note::save(&n), "{id}");
    }

    let started = std::time::Instant::now();
    let reloaded = NoteLibrary::new(host.clone());
    reloaded.load();
    let loading = started.elapsed();
    for id in lib.ids() { assert_eq!(reloaded.note(id.clone()), lib.note(id)); }
    let size: usize = host.store.lock().unwrap().iter().filter(|(k, _)| k.starts_with("docs/")).map(|(_, v)| v.len()).sum();
    println!("{} notes (sync's documents: {had_sync}): migrated in {migrating:?}, loaded in {loading:?}, {} KB of documents",
        lib.ids().len(), size / 1024);
}

/// What typing costs with each input written into the note's documents (step 7.5), against the editor alone, in the
/// folder's longest note: `GOBY_NOTES=<folder> cargo test --release --test real_notes typing -- --ignored --nocapture`.
#[test]
#[ignore]
fn typing_into_the_documents() {
    use goby_core::editor::ffi::{EditInput, EditSettings, NoteEditor};
    use goby_core::engine::Stored;
    use goby_core::library::{LibraryHost, NoteLibrary};
    use goby_core::open_note::TextSpan;
    use std::collections::BTreeMap;
    use std::sync::{Arc, Mutex};

    #[derive(Default)]
    struct Host { store: Mutex<BTreeMap<String, Vec<u8>>> }
    impl LibraryHost for Host {
        fn load(&self, key: String) -> Option<Vec<u8>> { self.store.lock().unwrap().get(&key).cloned() }
        fn load_prefix(&self, prefix: String) -> Vec<Stored> {
            self.store.lock().unwrap().iter().filter(|(k, _)| k.starts_with(&prefix)).map(|(k, v)| Stored { key: k.clone(), data: v.clone() }).collect()
        }
        fn keys(&self, prefix: String) -> Vec<String> { self.store.lock().unwrap().keys().filter(|k| k.starts_with(&prefix)).cloned().collect() }
        fn put(&self, key: String, data: Vec<u8>) { self.store.lock().unwrap().insert(key, data); }
        fn remove(&self, key: String) { self.store.lock().unwrap().remove(&key); }
        fn stamp_text(&self, date: String, _: String) -> String { date }
        fn legacy_ids(&self) -> Vec<String> { vec![] }
        fn read_legacy(&self, _: String) -> Option<String> { None }
        fn backup_legacy(&self, _: String) {}
        fn changed(&self, _: String, _: Option<String>) {}
    fn links_changed(&self, _: Vec<String>) {}
    }

    let dir = std::env::var("GOBY_NOTES").expect("GOBY_NOTES");
    let file = std::fs::read_dir(&dir).unwrap().filter_map(|e| {
        let p = e.ok()?.path();
        (p.extension()? == "json").then(|| std::fs::read_to_string(&p).ok()).flatten()
    }).filter(|f| note::load(f).is_ok()).max_by_key(|f| f.len()).unwrap();
    let n = note::load(&file).unwrap();
    let len = n["text"].as_str().unwrap().encode_utf16().count() as u32;
    let settings = || EditSettings { auto_pairs: vec![], smart_quotes: None, tab_types_tab: false, numbered_formats: vec![],
        widget_char: String::new(), widget_aliases: vec![], smart_checklists: false, auto_checklist_widgets: false };
    let time = |ed: &NoteEditor| {
        let start = std::time::Instant::now();
        for i in 0..200u32 { ed.input(EditInput::Type { text: "x".into(), kinds: None }, vec![TextSpan { location: len / 2 + i, length: 0 }]); }
        start.elapsed() / 200
    };
    let alone = time(&NoteEditor::new(file.clone(), settings()).unwrap());
    let lib = NoteLibrary::new(Arc::new(Host::default()));
    lib.load();
    lib.save(serde_json::Value::Object(n.clone()).to_string());
    let ed = lib.clone().open(n["id"].as_str().unwrap().into(), settings()).unwrap();
    let start = std::time::Instant::now();
    let bound = time(&ed);
    // The writing happens on the library's thread: waiting for it gives what each edit costs there.
    lib.ids();
    let written = start.elapsed() / 200;
    println!("A note of {len} characters: each input takes {alone:?} in the editor alone, {bound:?} with an editor of the \
              library's, and {written:?} counting its writing into the documents");
}

/// Every Done section in a copy of a library (`GOBY_LIBRARY`, a copy of `Notes`, with its `docs`) becomes a checklist
/// widget with every item's text and check as they were. Prints counts only.
/// `GOBY_LIBRARY=<folder> cargo test --release --test real_notes convert -- --ignored --nocapture`.
#[test]
#[ignore]
fn real_notes_convert_to_widgets() {
    use goby_core::engine::Stored;
    use goby_core::library::{LibraryHost, NoteLibrary};
    use serde_json::Value;
    use std::collections::BTreeMap;
    use std::sync::{Arc, Mutex};

    #[derive(Default)]
    struct Host { store: Mutex<BTreeMap<String, Vec<u8>>> }
    impl LibraryHost for Host {
        fn load(&self, key: String) -> Option<Vec<u8>> { self.store.lock().unwrap().get(&key).cloned() }
        fn load_prefix(&self, prefix: String) -> Vec<Stored> {
            self.store.lock().unwrap().iter().filter(|(k, _)| k.starts_with(&prefix)).map(|(k, v)| Stored { key: k.clone(), data: v.clone() }).collect()
        }
        fn keys(&self, prefix: String) -> Vec<String> { self.store.lock().unwrap().keys().filter(|k| k.starts_with(&prefix)).cloned().collect() }
        fn put(&self, key: String, data: Vec<u8>) { self.store.lock().unwrap().insert(key, data); }
        fn remove(&self, key: String) { self.store.lock().unwrap().remove(&key); }
        fn stamp_text(&self, date: String, _: String) -> String { date }
        fn legacy_ids(&self) -> Vec<String> { vec![] }
        fn read_legacy(&self, _: String) -> Option<String> { None }
        fn backup_legacy(&self, _: String) {}
        fn changed(&self, _: String, _: Option<String>) {}
        fn links_changed(&self, _: Vec<String>) {}
    }

    /// Each checklist item's text and check, but for copies; and how many characters there are that aren't tabs or line breaks.
    fn items(n: &Value, out: &mut Vec<(String, bool)>, characters: &mut usize) {
        let marks: Vec<(u64, &str)> = n["checklist"].as_array().into_iter().flatten().map(|m| (m["location"].as_u64().unwrap(), m["kind"].as_str().unwrap())).collect();
        let mut at = 0;
        for (k, line) in n["text"].as_str().unwrap().split('\n').enumerate() {
            let next = at + line.encode_utf16().count() as u64 + 1;
            let mark = marks.iter().any(|m| (at..next).contains(&m.0));
            let style = n["styles"].as_array().into_iter().flatten().find(|s| s["line"] == k);
            if !mark {
                *characters += line.trim_start_matches('\t').chars().count();
                if style.is_some_and(|s| s["style"] == "checklist") { out.push((line.trim_start_matches('\t').into(), style.unwrap()["checked"] == true)); }
            }
            at = next;
        }
        for w in n["widgets"].as_array().into_iter().flatten().filter(|w| w["kind"] == "checklist") {
            *characters -= 1;
            items(&w["content"], out, characters);
        }
    }

    let root = std::path::PathBuf::from(std::env::var("GOBY_LIBRARY").expect("GOBY_LIBRARY"));
    let host = Arc::new(Host::default());
    let mut dirs = vec![root.clone()];
    while let Some(d) = dirs.pop() {
        for e in std::fs::read_dir(d).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() { dirs.push(p); continue; }
            host.store.lock().unwrap().insert(p.strip_prefix(&root).unwrap().to_string_lossy().into(), std::fs::read(&p).unwrap());
        }
    }
    let before: BTreeMap<String, Value> = host.store.lock().unwrap().iter().filter_map(|(k, v)| {
        let id = k.strip_prefix("docs/")?.strip_suffix("/read")?;
        Some((id.to_string(), serde_json::from_slice::<Value>(v).ok()?["note"].clone()))
    }).collect();
    let started = std::time::Instant::now();
    let lib = NoteLibrary::new(host.clone());
    let unreadable = lib.load().len();
    let took = started.elapsed();
    let (mut converted, mut widgets, mut left, mut wrong) = (0, 0, 0, 0);
    for (id, old) in &before {
        let Some(new) = lib.note(id.clone()).map(|n| serde_json::from_str::<Value>(&n).unwrap()) else { continue };
        let of = |n: &Value| { let (mut i, mut c) = (vec![], 0); items(n, &mut i, &mut c); i.sort(); (i, c) };
        if old["checklist"].is_array() {
            converted += 1;
            widgets += new["widgets"].as_array().into_iter().flatten().filter(|w| w["kind"] == "checklist").count();
            left += new["checklist"].is_array() as usize;
            if of(old) != of(&new) { wrong += 1; println!("a note differs: {} items before, {} after", of(old).0.len(), of(&new).0.len()); }
        } else if old["text"] != new["text"] { wrong += 1; println!("a note without Done sections changed"); }
    }
    println!("{} notes loaded in {took:?} ({unreadable} unreadable): {converted} had Done sections, now {widgets} widgets; {left} left as they were; {wrong} wrong", before.len());
    assert_eq!((left, wrong), (0, 0));
    // Once is enough.
    let started = std::time::Instant::now();
    let again = NoteLibrary::new(host);
    again.load();
    println!("loaded again in {:?}", started.elapsed());
    for id in before.keys() { assert_eq!(again.note(id.clone()), lib.note(id.clone())); }
}
