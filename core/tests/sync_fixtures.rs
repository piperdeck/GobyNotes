//! The sync mapping against the shared fixtures (format/SyncFormat.md, "Fixtures"): every note fixture round-trips
//! through its documents, the committed documents in format/fixtures/sync/ read back as their notes, and each merge
//! scenario merges as recorded. `STICKLER_WRITE_SYNC_FIXTURES=1 cargo test --test sync_fixtures` rewrites the documents.

use automerge::AutoCommit;
use serde_json::Value as Json;
use std::path::{Path, PathBuf};
use stickler_core::sync::{self, Note};

const MESSAGE: &str = r#"{"device":"fixtures","user":"stickler"}"#;
const TIME: i64 = 1_765_000_000;

fn fixtures() -> PathBuf { Path::new(env!("CARGO_MANIFEST_DIR")).join("../format/fixtures") }
fn writing() -> bool { std::env::var_os("STICKLER_WRITE_SYNC_FIXTURES").is_some() }

fn load(path: &Path) -> Note {
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// Each note fixture in the form an app saves it: `<name>.saved.json` where there is one (older files).
fn notes() -> Vec<(String, Note)> {
    let dir = fixtures().join("notes");
    let mut out: Vec<_> = std::fs::read_dir(&dir).unwrap().filter_map(|e| {
        let name = e.unwrap().file_name().into_string().unwrap();
        let stem = name.strip_suffix(".json")?;
        if stem.ends_with(".saved") || stem.ends_with(".expected") { return None; }
        let saved = dir.join(format!("{stem}.saved.json"));
        Some((stem.to_string(), load(&if saved.exists() { saved } else { dir.join(&name) })))
    }).collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// Numbers compared as numbers: 14 and 14.0 are the same.
fn normal(v: &Json) -> Json {
    match v {
        Json::Number(n) => Json::from(n.as_f64().unwrap()),
        Json::Array(a) => Json::Array(a.iter().map(normal).collect()),
        Json::Object(m) => Json::Object(m.iter().map(|(k, v)| (k.clone(), normal(v))).collect()),
        other => other.clone(),
    }
}

fn same(name: &str, got: &Note, want: &Note) {
    let (g, w) = (normal(&Json::Object(got.clone())), normal(&Json::Object(want.clone())));
    if g != w {
        let mut diff = vec![];
        for k in g.as_object().unwrap().keys().chain(w.as_object().unwrap().keys()) {
            if g.get(k) != w.get(k) && !diff.contains(k) { diff.push(k.clone()); }
        }
        panic!("{name}: differs in {diff:?}\n got: {}\nwant: {}", serde_json::to_string(&diff.iter().map(|k| g.get(k)).collect::<Vec<_>>()).unwrap(),
               serde_json::to_string(&diff.iter().map(|k| w.get(k)).collect::<Vec<_>>()).unwrap());
    }
}

fn documents(note: &Note) -> (AutoCommit, AutoCommit) {
    let (mut shared, mut personal) = (sync::new_shared_document(), sync::new_personal_document());
    sync::save(note, &mut shared, &mut personal, true, MESSAGE, TIME).unwrap();
    (shared, personal)
}

#[test]
fn every_fixture_round_trips() {
    let notes = notes();
    assert_eq!(notes.len(), 16, "every note fixture");
    for (name, note) in notes {
        let (mut shared, mut personal) = documents(&note);
        same(&name, &sync::read(&shared, Some(&personal), Some(&note)).unwrap(), &note);
        assert_eq!(shared.get_changes(&[]).len(), 1, "{name}: the shared document is one change");
        assert_eq!(personal.get_changes(&[]).len(), 1, "{name}: the personal document is one change");

        let (s, p) = (AutoCommit::load(&shared.save()).unwrap(), AutoCommit::load(&personal.save()).unwrap());
        same(&format!("{name}, saved and loaded"), &sync::read(&s, Some(&p), Some(&note)).unwrap(), &note);

        sync::apply(&note, &mut shared, &mut personal, true).unwrap();
        assert_eq!((shared.commit(), personal.commit()), (None, None), "{name}: applying it again changes nothing");
    }
}

#[test]
fn committed_documents_read_as_their_notes() {
    let dir = fixtures().join("sync");
    for (name, note) in notes() {
        let (shared_path, personal_path) = (dir.join(format!("{name}.shared.automerge")), dir.join(format!("{name}.personal.automerge")));
        if writing() {
            let (mut shared, mut personal) = documents(&note);
            std::fs::write(&shared_path, shared.save()).unwrap();
            std::fs::write(&personal_path, personal.save()).unwrap();
        }
        let shared = AutoCommit::load(&std::fs::read(&shared_path).unwrap_or_else(|_| panic!("{name}: no committed documents"))).unwrap();
        let personal = AutoCommit::load(&std::fs::read(&personal_path).unwrap()).unwrap();
        same(&format!("{name}'s documents"), &sync::read(&shared, Some(&personal), Some(&note)).unwrap(), &note);
    }
}

#[test]
fn merges_merge_as_recorded() {
    let dir = fixtures().join("sync/merges");
    let mut scenarios: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().path()).filter(|p| p.is_dir()).collect();
    scenarios.sort();
    for scenario in scenarios {
        let name = scenario.file_name().unwrap().to_string_lossy().to_string();
        let (base, a, b) = (load(&scenario.join("base.json")), load(&scenario.join("a.json")), load(&scenario.join("b.json")));
        let (mut shared, mut personal) = documents(&base);
        let (mut shared_b, mut personal_b) = (shared.fork(), personal.fork());
        sync::save(&a, &mut shared, &mut personal, true, MESSAGE, TIME).unwrap();
        sync::save(&b, &mut shared_b, &mut personal_b, true, MESSAGE, TIME).unwrap();
        shared.merge(&mut shared_b).unwrap();
        personal.merge(&mut personal_b).unwrap();
        let merged = sync::read(&shared, Some(&personal), Some(&base)).unwrap();
        if writing() { std::fs::write(scenario.join("merged.json"), apple_json(&Json::Object(merged.clone()))).unwrap(); }
        same(&format!("merge {name}"), &merged, &load(&scenario.join("merged.json")));
    }
}

/// A save from a copy of the note read before someone else's change arrived keeps that change: the two merge as the
/// merge scenarios record.
#[test]
fn saves_from_an_older_copy_keep_others_changes() {
    let dir = fixtures().join("sync/merges");
    let mut scenarios: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().path()).filter(|p| p.is_dir()).collect();
    scenarios.sort();
    for scenario in scenarios {
        let name = scenario.file_name().unwrap().to_string_lossy().to_string();
        let (base, a, b) = (load(&scenario.join("base.json")), load(&scenario.join("a.json")), load(&scenario.join("b.json")));
        let (mut s, mut p) = documents(&base);
        let (mut shared, mut personal) = (s.document().clone(), p.document().clone());
        let read = (shared.get_heads(), personal.get_heads());
        // b arrives from elsewhere; this device still has base, and saves a.
        sync::save_at(&b, &mut shared, &mut personal, None, true, MESSAGE, TIME).unwrap();
        let at = sync::save_at(&a, &mut shared, &mut personal, Some(&read), true, MESSAGE, TIME).unwrap();
        assert!(at != read && at != (shared.get_heads(), personal.get_heads()), "{name}: a is a change, and b is still to read");
        let merged = sync::read(&shared, Some(&personal), Some(&base)).unwrap();
        same(&format!("save over {name}"), &merged, &load(&scenario.join("merged.json")));
    }
}

/// JSON as Apple's `JSONEncoder` writes it with `[.prettyPrinted, .sortedKeys]`, as the fixtures are
/// (Android's `AppleJson.kt`). shortcut: test-only until the core writes note files (rust-core step 4), and
/// exponent forms aren't matched to Swift's; notes don't hold such numbers.
fn apple_json(v: &Json) -> String {
    fn string(s: &str, out: &mut String) {
        out.push('"');
        for c in s.chars() {
            match c {
                '"' => out.push_str("\\\""),
                '\\' => out.push_str("\\\\"),
                '/' => out.push_str("\\/"),
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                '\t' => out.push_str("\\t"),
                '\u{8}' => out.push_str("\\b"),
                '\u{c}' => out.push_str("\\f"),
                c if c < ' ' => out.push_str(&format!("\\u{:04x}", c as u32)),
                c => out.push(c),
            }
        }
        out.push('"');
    }
    fn write(v: &Json, indent: &str, out: &mut String) {
        let inner = format!("{indent}  ");
        match v {
            Json::Null => out.push_str("null"),
            Json::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Json::Number(n) => match (n.as_i64(), n.as_f64()) {
                (Some(i), _) => out.push_str(&i.to_string()),
                (None, Some(d)) if d == d.trunc() && d.abs() < 1e15 => out.push_str(&(d as i64).to_string()),
                _ => out.push_str(&n.to_string()),
            },
            Json::String(s) => string(s, out),
            Json::Array(a) => {
                out.push_str("[\n");
                if a.is_empty() { out.push('\n'); }
                for (i, e) in a.iter().enumerate() {
                    out.push_str(&inner);
                    write(e, &inner, out);
                    out.push_str(if i + 1 < a.len() { ",\n" } else { "\n" });
                }
                out.push_str(indent);
                out.push(']');
            }
            Json::Object(m) => {
                out.push_str("{\n");
                if m.is_empty() { out.push('\n'); }
                for (i, (k, e)) in m.iter().enumerate() {
                    out.push_str(&inner);
                    string(k, out);
                    out.push_str(" : ");
                    write(e, &inner, out);
                    out.push_str(if i + 1 < m.len() { ",\n" } else { "\n" });
                }
                out.push_str(indent);
                out.push('}');
            }
        }
    }
    let mut out = String::new();
    write(v, "", &mut out);
    out
}

#[test]
fn apple_json_matches_the_fixtures_byte_for_byte() {
    for (name, _) in notes() {
        let dir = fixtures().join("notes");
        let saved = dir.join(format!("{name}.saved.json"));
        let path = if saved.exists() { saved } else { dir.join(format!("{name}.json")) };
        let bytes = std::fs::read_to_string(&path).unwrap();
        assert_eq!(apple_json(&serde_json::from_str(&bytes).unwrap()), bytes, "{name}");
    }
}

/// Folds whose cursors point into another text object, as an upgraded note's can (they pointed into its mapping 1
/// text, which the upgrade replaced): reading and saving drop them rather than failing. Automerge 0.12 panics on such
/// a cursor instead of returning an error, which aborted the Mac app.
#[test]
fn folds_into_a_replaced_text_are_dropped() {
    use automerge::{ObjType, ROOT, transaction::Transactable};
    let note = load(&fixtures().join("notes/styles.json"));
    assert!(note.get("collapsed").is_some_and(|c| c.as_array().is_some_and(|a| !a.is_empty())), "the fixture has folds");
    let (mut shared, mut personal) = documents(&note);
    // The text replaced by a new one, as the upgrade from mapping 1 does: the personal document's cursors now point
    // into the old one.
    let text = shared.put_object(ROOT, "text", ObjType::Text).unwrap();
    shared.split_block(&text, 0).unwrap();
    shared.commit();
    assert!(sync::read(&shared, Some(&personal), None).is_ok());
    sync::save(&note, &mut shared, &mut personal, true, MESSAGE, TIME).unwrap();
    let back = sync::read(&shared, Some(&personal), None).unwrap();
    assert_eq!(back.get("collapsed"), note.get("collapsed"), "the folds are written again into the new text");
}
