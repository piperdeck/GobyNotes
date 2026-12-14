//! The shared note fixtures (format/fixtures/notes), as every app's conformance tests check them: each `<name>.json`
//! loads and saves back as the same bytes, or as `<name>.saved.json` for old files the format has moved on from.

use stickler_core::note;
use std::path::Path;

#[test]
fn every_fixture_loads_and_saves_back() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../format/fixtures/notes");
    let mut names: Vec<String> = std::fs::read_dir(&dir).unwrap().filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| n.ends_with(".json") && !n.ends_with(".saved.json")).collect();
    names.sort();
    assert!(names.len() >= 5);
    let mut failures = Vec::new();
    for name in &names {
        let file = std::fs::read_to_string(dir.join(name)).unwrap();
        let Ok(loaded) = note::load(&file) else { failures.push(format!("{name} doesn't load")); continue };
        let saved_name = name.replace(".json", ".saved.json");
        let want = std::fs::read_to_string(dir.join(&saved_name)).unwrap_or(file);
        let got = note::save(&loaded);
        if got != want {
            let line = got.lines().zip(want.lines()).position(|(a, b)| a != b).unwrap_or(0);
            failures.push(format!("{name} doesn't save back as expected; first difference at line {}:\n  got  {:?}\n  want {:?}",
                line + 1, got.lines().nth(line), want.lines().nth(line)));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn a_file_without_a_uuid_isnt_a_note() {
    assert!(note::load("[]").is_err());
    assert!(note::load(r#"{"text": "hi"}"#).is_err());
    assert!(note::load(r#"{"id": "nope"}"#).is_err());
    let n = note::load(r#"{"id": "0d0b8e1a-6a54-4b5e-9a39-2a1f6d7c9e01"}"#).unwrap();
    assert_eq!(n["id"], "0D0B8E1A-6A54-4B5E-9A39-2A1F6D7C9E01");
    assert_eq!(n["formatVersion"], 2);
    assert_eq!(n["tags"], serde_json::json!([]));
}

#[test]
fn json_is_written_as_apple_writes_it() {
    let v = serde_json::json!({"b": [], "a": {}, "é": 1, "z": "a/b\n\u{1}", "n": [14.0, 80.5, 0.25, 3]});
    assert_eq!(note::write(&v), "{\n  \"a\" : {\n\n  },\n  \"b\" : [\n\n  ],\n  \"n\" : [\n    14,\n    80.5,\n    0.25,\n    3\n  ],\n  \"z\" : \"a\\/b\\n\\u0001\",\n  \"é\" : 1\n}");
    assert_eq!(note::iso_date(1_795_970_956), "2026-11-29T16:49:16Z");
}

/// What the Mac's decoder does to a file that isn't as Stickler writes it.
#[test]
fn a_file_is_read_as_the_mac_reads_it() {
    let file = serde_json::json!({
        "id": "0d0b8e1a-6a54-4b5e-9a39-2a1f6d7c9e01", "formatVersion": 2, "text": "One\nTwo", "tags": [],
        "floating": true, "color": "ultraviolet", "font": 3, "customTitle": "", "archivedAt": "2026-12-01T00:00:00Z",
        "starred": true, "closed": true, "collapsedToBar": false, "smartChecklists": "yes", "future": {"kept": [1]},
        "strikethrough": [], "highlights": [[0, 3, "ultraviolet"]],
        "styles": [{"line": 1, "style": "numbered", "start": "sideways", "format": {}}, {"line": 0, "style": "bullet"},
                   {"line": 0, "style": "quote"}, {"line": 7, "style": "heading", "level": 1}, {"line": 0, "style": "future", "x": 1}],
        "collapsed": [9, 1, 1], "anchors": [{"line": 5, "id": "b"}, {"line": 0, "id": "a"}],
        "images": [{"location": 0, "file": "x.png", "alignment": "middle", "crop": {"x": -0.5, "y": 0, "width": 1, "height": 0.5}}],
        "widgets": [{"location": 1, "kind": "wc", "direction": "down", "count": {"characters": true}}, {"location": 2, "kind": "graph", "odd": true}],
    });
    let n = note::load(&file.to_string()).unwrap();
    let get = |k: &str| n.get(k).cloned().unwrap_or(serde_json::Value::Null);
    assert_eq!((get("pinned"), get("floating"), get("color"), get("font")), (true.into(), serde_json::Value::Null, "yellow".into(), "sans".into()));
    // Archived: neither starred nor closed. Unknown keys stay; keys written only when set go.
    for gone in ["starred", "closed", "collapsedToBar", "customTitle", "smartChecklists", "strikethrough"] { assert!(!n.contains_key(gone), "{gone}"); }
    assert_eq!(get("future"), serde_json::json!({"kept": [1]}));
    assert_eq!(get("highlights"), serde_json::json!([[0, 3, "yellow"]]));
    // One style per line, in order, none past the end; a numbered line with a start it doesn't know loses its options.
    assert_eq!(get("styles"), serde_json::json!([{"line": 0, "style": "bullet"}, {"line": 1, "style": "numbered"}]));
    assert_eq!(get("collapsed"), serde_json::json!([1]));
    assert_eq!(get("anchors"), serde_json::json!([{"line": 0, "id": "a"}, {"line": 1, "id": "b"}]));
    // A crop past the image's edge is cut to it; an alignment it doesn't know is the default.
    assert_eq!(get("images")[0]["crop"], serde_json::json!({"x": 0.0, "y": 0.0, "width": 0.5, "height": 0.5}));
    assert_eq!(get("images")[0]["alignment"], "left");
    // `wc` is `count`, with every option written; a kind it doesn't know is kept exactly.
    assert_eq!(get("widgets")[0]["kind"], "count");
    assert_eq!(get("widgets")[0]["count"]["mode"], "characters");
    assert_eq!(get("widgets")[0]["count"]["ignoreTables"], false);
    assert_eq!(get("widgets")[1], serde_json::json!({"location": 2, "kind": "graph", "odd": true}));
}

/// Tags written as text become objects, their `#` a U+FFFC and their names gone, with everything after moving back.
#[test]
fn tags_written_as_text_become_objects() {
    let file = serde_json::json!({
        "id": "0D0B8E1A-6A54-4B5E-9A39-2A1F6D7C9E01", "formatVersion": 2, "text": "Hi #one#two `#code` x",
        "bold": [[16, 5]], "links": [{"location": 20, "url": "u", "title": "t"}],
    });
    let n = note::load(&file.to_string()).unwrap();
    assert_eq!(n["text"], "Hi \u{FFFC}\u{FFFC} `#code` x");
    assert_eq!(n["tags"], serde_json::json!([{"location": 3, "name": "one"}, {"location": 4, "name": "two"}]));
    assert_eq!(n["bold"], serde_json::json!([[10, 5]]));
    assert_eq!(n["links"][0]["location"], 14);
}

/// An object the Mac's decoder can't read is dropped on its own, rather than with its whole list as the Mac drops it.
#[test]
fn an_unreadable_object_is_dropped_alone() {
    let file = serde_json::json!({
        "id": "0d0b8e1a-6a54-4b5e-9a39-2a1f6d7c9e03", "formatVersion": 2, "text": "\u{FFFC}\u{FFFC}", "tags": [{"location": 0, "name": "a"}, {"location": 1}],
        "links": [{"location": 0, "url": "https://a.example", "title": "A"}, {"location": 1, "title": "No URL"},
                  {"location": 1, "url": "https://b.example", "title": "B", "icon": "not base64!"}],
        "stamps": [{"location": 0, "kind": "now", "date": "2026-12-14T10:00:00+02:00"}, {"location": 1, "kind": "now", "date": "yesterday"},
                   {"location": 1, "kind": "later", "date": "2026-12-14T10:00:00Z"}],
        "checklist": [{"location": 0, "kind": "done", "id": null}, {"location": 1, "kind": "maybe"}],
    });
    let n = note::load(&file.to_string()).unwrap();
    assert_eq!(n["links"], serde_json::json!([{"location": 0, "url": "https://a.example", "title": "A"}]));
    // Dates are written in UTC.
    assert_eq!(n["stamps"], serde_json::json!([{"location": 0, "kind": "now", "date": "2026-12-14T08:00:00Z"}]));
    assert_eq!(n["tags"], serde_json::json!([{"location": 0, "name": "a"}]));
    assert_eq!(n["checklist"], serde_json::json!([{"location": 0, "kind": "done"}]));
}
