//! A note's file (format/NoteFormat.md): reading one, in any format version, as the note formatVersion 2 describes,
//! and writing one byte for byte as every Stickler app writes it. Step 4 of the core (specs/initiatives/rust-core.md).
//!
//! A note is its file's JSON object, kept whole, so keys this version doesn't know are written back as they were
//! ("Unknown data"). What the Mac's `Note` decoder and encoder do to a file (apps/macos/Sources/SticklerCore: `Note`,
//! `FormatV2`, `NumberedList`, `NoteImage`, `NoteWidget`, `Tags`) is done here to its JSON.
//!
//! shortcut: tables, links, stamps, tags and checklist marks are kept as they are, not normalised as the Mac's
//! decoder does (rectangular cells, objects in cells that don't exist dropped); files Stickler writes are already so.
//! Port `NoteTable`'s decoding when a file needs it.

use crate::parse::{self, Marker, Span, code_parser, heading_parser, line_parser, tag_parser};
use serde_json::{Map, Value as Json, json};

pub type Note = Map<String, Json>;

/// The format version this core writes.
pub const FORMAT_VERSION: i64 = 2;
pub const DEFAULT_FONT_SIZE: f64 = 14.0;
pub const NOTE_COLORS: [&str; 11] = ["yellow", "coral", "peach", "mint", "sage", "fog", "storm", "dusk", "blossom", "clay", "chalk"];
pub const FONTS: [&str; 3] = ["sans", "serif", "mono"];
pub const HIGHLIGHT_COLORS: [&str; 5] = ["yellow", "green", "blue", "pink", "purple"];
const WIDGET_KINDS: [&str; 8] = ["sum", "count", "math", "end", "hr", "paste", "numlist", "toc"];
const NUMLIST_STARTS: [&str; 3] = ["auto", "resume", "restart"];
const NUMLIST_STYLES: [&str; 5] = ["numbers", "upperRoman", "lowerRoman", "upperLetters", "lowerLetters"];
const NUMLIST_PUNCTUATION: [&str; 7] = ["period", "parenthesis", "parentheses", "dash", "none", "circle", "square"];
/// The lists of objects that sit on a U+FFFC in the text, each at its `location`.
const LOCATED: [&str; 7] = ["links", "images", "widgets", "tables", "stamps", "checklist", "tags"];
/// The keys written only when they hold something.
const WRITTEN_WHEN_SET: [&str; 11] =
    ["strikethrough", "highlights", "links", "images", "widgets", "tables", "stamps", "styles", "collapsed", "anchors", "checklist"];

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
#[error("not a note: {0}")]
pub struct NotANote(pub String);

// MARK: Reading and writing

/// Reads a note file, of any format version, as formatVersion 2's note with its defaults filled in. Fails where the
/// Mac's decoder fails: when the file isn't a JSON object with a UUID `id`.
pub fn load(file: &str) -> Result<Note, NotANote> {
    let Ok(Json::Object(note)) = serde_json::from_str::<Json>(file) else { return Err(NotANote("not a JSON object".into())) };
    let Some(id) = note.get("id").and_then(Json::as_str) else { return Err(NotANote("no id".into())) };
    if !is_uuid(id) { return Err(NotANote(format!("id {id} isn't a UUID"))); }
    let version = note.get("formatVersion").and_then(Json::as_i64).unwrap_or(1);
    // Written before tags were objects, its `#tag` text is its tags.
    let tags_as_text = !note.contains_key("tags");
    let mut note = normalize(note);
    if version < FORMAT_VERSION { note = from_version_1(note) } else { tidy_lines(&mut note) }
    if tags_as_text { tags_from_text(&mut note) }
    Ok(finish(note))
}

/// A note, formatVersion 2's, as its file: normalised, then written as Apple's `JSONEncoder` writes it.
pub fn save(note: &Note) -> String {
    let mut note = normalize(note.clone());
    tidy_lines(&mut note);
    write(&Json::Object(finish(note)))
}

/// What the Mac's decoder and encoder do to any note's keys, in either format version: defaults filled in, old keys
/// renamed, values it doesn't know replaced by the defaults, and keys written only when set dropped when they aren't.
/// Everything else, unknown keys included, is left as it was. Whole lines' data (`styles`, `collapsed`, `anchors`) is
/// left in place, since formatVersion 1 counts it in characters.
pub fn normalize(mut o: Note) -> Note {
    if let Some(id) = o.get("id").and_then(Json::as_str) { let id = id.to_uppercase(); o.insert("id".into(), id.into()); }
    if !o.get("text").is_some_and(Json::is_string) { o.insert("text".into(), "".into()); }
    for key in ["bold", "italic"] {
        let spans = spans(o.get(key)).unwrap_or_default();
        o.insert(key.into(), Json::Array(spans));
    }
    let strikethrough = spans(o.get("strikethrough"));
    set_non_empty(&mut o, "strikethrough", strikethrough);
    let highlights = o.get("highlights").and_then(Json::as_array).map(|list| list.iter().map(|h| match h.as_array() {
        Some(a) if a.len() >= 2 => {
            // A color this version doesn't know is shown, and saved, as yellow.
            let color = a.get(2).and_then(Json::as_str).filter(|c| HIGHLIGHT_COLORS.contains(c)).unwrap_or("yellow");
            json!([a[0], a[1], color])
        }
        _ => h.clone(),
    }).collect());
    set_non_empty(&mut o, "highlights", highlights);
    let images = o.get("images").and_then(Json::as_array).map(|l| l.iter().map(|i| map_object(i, normalize_image)).collect());
    set_non_empty(&mut o, "images", images);
    let widgets = o.get("widgets").and_then(Json::as_array).map(|l| l.iter().map(|w| map_object(w, normalize_widget)).collect());
    set_non_empty(&mut o, "widgets", widgets);
    for key in ["links", "tables", "stamps", "collapsed", "anchors", "checklist"] {
        let list = o.get(key).and_then(Json::as_array).cloned();
        set_non_empty(&mut o, key, list);
    }
    if !o.get("fontSize").is_some_and(Json::is_number) { o.insert("fontSize".into(), json!(DEFAULT_FONT_SIZE)); }
    // Pinning used to be called floating.
    if !o.get("pinned").is_some_and(Json::is_boolean) {
        let pinned = o.get("floating").and_then(Json::as_bool).unwrap_or(false);
        o.insert("pinned".into(), pinned.into());
    }
    o.remove("floating");
    if o.get("collapsedToBar").and_then(Json::as_bool) != Some(true) { o.remove("collapsedToBar"); }
    if !o.get("color").and_then(Json::as_str).is_some_and(|c| NOTE_COLORS.contains(&c)) { o.insert("color".into(), "yellow".into()); }
    if !o.get("font").and_then(Json::as_str).is_some_and(|f| FONTS.contains(&f)) { o.insert("font".into(), "sans".into()); }
    if o.get("customTitle").and_then(Json::as_str).is_none_or(str::is_empty) { o.remove("customTitle"); }
    if !o.get("createdAt").is_some_and(Json::is_string) { o.insert("createdAt".into(), iso_date_now().into()); }
    if !o.get("modifiedAt").is_some_and(Json::is_string) { let c = o["createdAt"].clone(); o.insert("modifiedAt".into(), c); }
    let active = !o.contains_key("archivedAt") && !o.contains_key("trashedAt");
    // Only an active note is closed (listed without a window) or starred.
    for key in ["closed", "starred"] {
        if !active || o.get(key).and_then(Json::as_bool) != Some(true) { o.remove(key); }
    }
    if o.get("smartChecklists").is_some_and(|v| !v.is_boolean()) { o.remove("smartChecklists"); }
    o
}

/// formatVersion 2's keys as a file has them: its version, `tags` always, and lists only when they hold something.
fn finish(mut note: Note) -> Note {
    note.insert("formatVersion".into(), FORMAT_VERSION.into());
    if !note.get("tags").is_some_and(Json::is_array) { note.insert("tags".into(), json!([])); }
    for key in WRITTEN_WHEN_SET {
        if note.get(key).and_then(Json::as_array).is_some_and(Vec::is_empty) { note.remove(key); }
    }
    note
}

// MARK: Whole lines

/// `styles`, `collapsed` and `anchors` as the Mac writes them back, having counted them in characters while the note was
/// open: lines past the last one gone (styles) or on the last one (folds and anchors), in order, one style per line.
fn tidy_lines(note: &mut Note) {
    let lines = parse::line_starts(&utf16(note)).len() as i64;
    let clamp = |k: i64| k.clamp(0, lines - 1);
    if let Some(styles) = note.get("styles").and_then(Json::as_array) {
        let mut kept: Vec<(i64, Json)> = styles.iter().filter_map(|s| {
            let line = s.get("line")?.as_i64()?;
            s.get("style")?.as_str()?;
            (0..lines).contains(&line).then(|| (line, map_object(s, line_style)))
        }).collect();
        kept.sort_by_key(|(line, _)| *line);
        kept.dedup_by_key(|(line, _)| *line);
        note.insert("styles".into(), Json::Array(kept.into_iter().map(|(_, s)| s).collect()));
    }
    if let Some(collapsed) = note.get("collapsed").and_then(Json::as_array) {
        let mut lines: Vec<i64> = collapsed.iter().filter_map(Json::as_i64).map(clamp).collect();
        lines.sort();
        lines.dedup();
        note.insert("collapsed".into(), json!(lines));
    }
    if let Some(anchors) = note.get("anchors").and_then(Json::as_array) {
        let mut kept: Vec<Note> = anchors.iter().filter_map(|a| {
            let mut a = a.as_object()?.clone();
            let line = clamp(a.get("line")?.as_i64()?);
            a.get("id")?.as_str()?;
            a.insert("line".into(), line.into());
            Some(a)
        }).collect();
        kept.sort_by_key(|a| a["line"].as_i64());
        note.insert("anchors".into(), Json::Array(kept.into_iter().map(Json::Object).collect()));
    }
}

/// A line's `styles` entry as the Mac's `LineStyle` reads it. A numbered line keeps its options only when its `start` is
/// one this version knows.
fn line_style(style: &Note) -> Note {
    let mut s = style.clone();
    if style.get("style").and_then(Json::as_str) != Some("numbered") { return s; }
    match style.get("start").and_then(Json::as_str) {
        Some(start) if NUMLIST_STARTS.contains(&start) => {
            if let Some(format) = style.get("format") {
                match format.as_object() {
                    Some(f) => { s.insert("format".into(), Json::Object(numlist_format(f))); }
                    None => { s.remove("format"); }
                }
            }
        }
        _ => { s.remove("start"); s.remove("format"); }
    }
    s
}

// MARK: Objects

fn normalize_image(image: &Note) -> Note {
    let mut out = image.clone();
    if !image.get("alignment").and_then(Json::as_str).is_some_and(|a| ["left", "center", "right"].contains(&a)) {
        out.insert("alignment".into(), "left".into());
    }
    if let Some(crop) = image.get("crop").and_then(Json::as_object) {
        match normalize_crop(crop) {
            Some(c) => { out.insert("crop".into(), Json::Object(c)); }
            None => { out.remove("crop"); }
        }
    }
    out
}

/// A crop kept inside the unit square, or none when it's empty or shows (all but a hair of) the whole image.
pub fn normalize_crop(crop: &Note) -> Option<Note> {
    let get = |k: &str| crop.get(k).and_then(Json::as_f64);
    let (Some(x), Some(y), Some(w), Some(h)) = (get("x"), get("y"), get("width"), get("height")) else { return Some(crop.clone()) };
    if [x, y, w, h].iter().any(|v| !v.is_finite()) { return None; }
    let inside = x >= 0.0 && y >= 0.0 && x + w <= 1.0 && y + h <= 1.0;
    let r = if inside { [x, y, x + w, y + h] } else { [x.max(0.0), y.max(0.0), (x + w).min(1.0), (y + h).min(1.0)] };
    if r[2] - r[0] <= 0.0 || r[3] - r[1] <= 0.0 { return None; }
    let whole = 0.0005;
    if r[0] < whole && r[1] < whole && r[2] > 1.0 - whole && r[3] > 1.0 - whole { return None; }
    if inside { return Some(crop.clone()); }
    let mut out = crop.clone();
    for (k, v) in [("x", r[0]), ("y", r[1]), ("width", r[2] - r[0]), ("height", r[3] - r[1])] { out.insert(k.into(), json!(v)); }
    Some(out)
}

/// A widget as the Mac saves it. One of a kind this version doesn't know is kept exactly as it was.
fn normalize_widget(widget: &Note) -> Note {
    let kind = match widget.get("kind").and_then(Json::as_str) { Some("wc") => "count", Some(k) => k, None => return widget.clone() };
    if !WIDGET_KINDS.contains(&kind) { return widget.clone(); }
    let mut out = widget.clone();
    out.insert("kind".into(), kind.into());
    let with = |o: &Note, defaults: &[(&str, Json)]| {
        let mut o = o.clone();
        for (k, v) in defaults {
            let keep = match v { Json::Bool(_) => o.get(*k).is_some_and(Json::is_boolean), _ => o.get(*k).is_some_and(Json::is_string) };
            if !keep { o.insert(k.to_string(), v.clone()); }
        }
        o
    };
    if let Some(c) = widget.get("count").and_then(Json::as_object) {
        let mode = c.get("mode").and_then(Json::as_str).map(str::to_string)
            .unwrap_or(if c.get("characters").and_then(Json::as_bool) == Some(true) { "characters".into() } else { "words".into() });
        let mut c = with(c, &[("whitespace", json!(true)), ("punctuation", json!(true)), ("blankLines", json!(false)),
            ("pattern", json!("")), ("ignoreCase", json!(false)), ("ignoreHeadings", json!(false)), ("ignoreCode", json!(false)),
            ("ignoreCollapsed", json!(false)), ("ignoreTables", json!(false))]);
        c.insert("mode".into(), mode.into());
        c.remove("characters");
        c.remove("widgets");
        out.insert("count".into(), Json::Object(c));
    }
    if let Some(s) = widget.get("sum").and_then(Json::as_object) {
        out.insert("sum".into(), Json::Object(with(s, &[("endOfLine", json!(false)), ("ignoreTables", json!(true)),
            ("ignoreCode", json!(true)), ("ignoreQuotes", json!(true)), ("ignoreHeadings", json!(false)), ("ignoreCollapsed", json!(false))])));
    }
    if let Some(m) = widget.get("math").and_then(Json::as_object) {
        out.insert("math".into(), Json::Object(with(m, &[("fractions", json!(false)), ("improper", json!(false)), ("ignoreHeadings", json!(true))])));
    }
    if let Some(n) = widget.get("numlist").and_then(Json::as_object) {
        let mut n = n.clone();
        let start = n.get("start").and_then(Json::as_str).filter(|s| NUMLIST_STARTS.contains(s)).unwrap_or("auto").to_string();
        n.insert("start".into(), start.into());
        if let Some(f) = n.get("format").cloned() {
            match f.as_object() {
                Some(f) => { n.insert("format".into(), Json::Object(numlist_format(f))); }
                None => { n.remove("format"); }
            }
        }
        out.insert("numlist".into(), Json::Object(n));
    }
    out
}

/// A numbered list's `format` as the Mac's `NumlistFormat` reads it: values it doesn't know become the defaults.
fn numlist_format(f: &Note) -> Note {
    let mut f = f.clone();
    let style = f.get("style").and_then(Json::as_str).filter(|s| NUMLIST_STYLES.contains(s)).unwrap_or("numbers").to_string();
    let punctuation = f.get("punctuation").and_then(Json::as_str).filter(|p| NUMLIST_PUNCTUATION.contains(p)).unwrap_or("period").to_string();
    let background = f.get("background").and_then(Json::as_bool).unwrap_or(true);
    f.insert("style".into(), style.into());
    f.insert("punctuation".into(), punctuation.into());
    f.insert("background".into(), background.into());
    if f.get("backgroundColor").is_some_and(|c| c.as_i64().is_none()) { f.remove("backgroundColor"); }
    f
}

// MARK: formatVersion 1

/// A formatVersion 1 note (markers and heading marks in its text, whole lines' data at character offsets) as
/// formatVersion 2's (format/NoteFormat.md, "Reading formatVersion 1").
fn from_version_1(mut note: Note) -> Note {
    let text = utf16(&note);
    let starts = parse::line_starts(&text);
    let code = code_parser::fenced_blocks(&text);
    let mut deletions: Vec<Span> = Vec::new();
    let mut styles: std::collections::BTreeMap<usize, Note> = Default::default();
    let widgets = objects(&note, "widgets");
    let mut numlists: std::collections::HashMap<i64, Note> = widgets.iter()
        .filter(|w| w.get("kind").and_then(Json::as_str) == Some("numlist")).map(|w| (location(w), w.clone())).rev().collect();
    for (k, &start) in starts.iter().enumerate() {
        let end = starts.get(k + 1).copied().unwrap_or(text.len());
        if code.iter().any(|c| c.contains(start)) { continue; }
        let p = line_parser::parse(&text, Span::new(start, end - start));
        let mut entry = Note::new();
        entry.insert("line".into(), k.into());
        match p.marker {
            Some(Marker::Bullet) => { entry.insert("style".into(), "bullet".into()); }
            Some(m @ (Marker::Unchecked | Marker::Checked)) => {
                entry.insert("style".into(), "checklist".into());
                entry.insert("checked".into(), (m == Marker::Checked).into());
            }
            Some(Marker::Quote) => { entry.insert("style".into(), "quote".into()); }
            Some(Marker::Numbered) => {
                entry.insert("style".into(), "numbered".into());
                // The widget's options and any keys it has that this version doesn't know, all in the entry.
                if let Some(w) = numlists.remove(&(p.marker_location() as i64)) {
                    if let Some(options) = w.get("numlist").and_then(Json::as_object) {
                        for (key, v) in options { entry.insert(key.clone(), v.clone()); }
                    }
                    for (key, v) in w {
                        if !["location", "kind", "direction", "numlist"].contains(&key.as_str()) { entry.entry(key).or_insert(v); }
                    }
                }
            }
            None => {
                let level = heading_parser::level(&text, &p);
                if level == 0 { continue; }
                entry.insert("style".into(), "heading".into());
                entry.insert("level".into(), level.into());
                deletions.push(Span::new(p.content_start(), level + 1));
                styles.insert(k, entry);
                continue;
            }
        }
        deletions.extend(p.marker_range());
        styles.insert(k, entry);
    }
    // A smart checklist item's id, and the keys this version doesn't know, go into its line's entry.
    for mark in objects(&note, "checklist").iter().filter(|m| m.get("kind").and_then(Json::as_str) == Some("item")) {
        let k = parse::line_of(location(mark).max(0) as usize, &starts);
        // shortcut: an item mark on a line that's no longer a checklist item is dropped, as the tidy would drop it.
        let Some(entry) = styles.get_mut(&k).filter(|e| e.get("style").and_then(Json::as_str) == Some("checklist")) else { continue };
        for (key, v) in mark { if key != "location" && key != "kind" { entry.entry(key.clone()).or_insert(v.clone()); } }
    }
    note.insert("checklist".into(), Json::Array(objects(&note, "checklist").into_iter()
        .filter(|m| m.get("kind").and_then(Json::as_str) != Some("item")).map(Json::Object).collect()));
    note.insert("widgets".into(), Json::Array(widgets.into_iter()
        .filter(|w| w.get("kind").and_then(Json::as_str) != Some("numlist")).map(Json::Object).collect()));
    let collapsed: Vec<i64> = note.get("collapsed").and_then(Json::as_array).map(|c| {
        let mut lines: Vec<i64> = c.iter().filter_map(Json::as_i64).map(|o| parse::line_of(o.max(0) as usize, &starts) as i64).collect();
        lines.sort();
        lines.dedup();
        lines
    }).unwrap_or_default();
    note.insert("collapsed".into(), json!(collapsed));
    let mut anchors: Vec<Note> = objects(&note, "anchors").into_iter().map(|mut a| {
        let line = parse::line_of(location(&a).max(0) as usize, &starts);
        a.remove("location");
        a.insert("line".into(), line.into());
        a
    }).collect();
    anchors.sort_by_key(|a| a["line"].as_i64());
    note.insert("anchors".into(), Json::Array(anchors.into_iter().map(Json::Object).collect()));
    note.insert("styles".into(), Json::Array(styles.into_values().map(Json::Object).collect()));
    cut(&mut note, &text, &deletions, |_| None);
    note
}

// MARK: Tags written as text

/// A note saved before tags were objects: each `#tag` in its text becomes a tag, its `#` a U+FFFC and its name gone
/// from the text (format/NoteFormat.md, "Reading files without `tags`").
fn tags_from_text(note: &mut Note) {
    let text = utf16(note);
    let spans = tag_parser::all_spans(&text);
    if spans.is_empty() { return; }
    let mut tags = objects(note, "tags");
    for s in &spans {
        let name = String::from_utf16_lossy(&text[s.location + 1..s.end()]);
        tags.push(serde_json::from_value(json!({ "location": s.location, "name": name })).unwrap());
    }
    note.insert("tags".into(), Json::Array(tags.into_iter().map(Json::Object).collect()));
    let cuts: Vec<Span> = spans.iter().map(|s| Span::new(s.location + 1, s.length - 1)).collect();
    cut(note, &text, &cuts, |at| spans.iter().any(|s| s.location == at).then_some(0xFFFC));
    if let Some(tags) = note.get_mut("tags").and_then(Json::as_array_mut) { tags.sort_by_key(|t| t.get("location").and_then(Json::as_i64)); }
}

/// Takes `cuts` out of the note's `text` (putting `replace`'s character in place of any it gives one for), moving every
/// range and object after them back to match. A range left empty goes.
fn cut(note: &mut Note, text: &[u16], cuts: &[Span], replace: impl Fn(usize) -> Option<u16>) {
    let moved = |o: i64| o - cuts.iter().map(|c| (o.min(c.end() as i64) - c.location as i64).max(0)).sum::<i64>();
    let mut kept: Vec<u16> = Vec::with_capacity(text.len());
    for (i, &c) in text.iter().enumerate() {
        if cuts.iter().any(|s| s.contains(i)) { continue; }
        kept.push(replace(i).unwrap_or(c));
    }
    note.insert("text".into(), String::from_utf16_lossy(&kept).into());
    for key in ["bold", "italic", "strikethrough", "highlights"] {
        let Some(list) = note.get(key).and_then(Json::as_array) else { continue };
        let ranges = list.iter().filter_map(|r| {
            let a = r.as_array()?;
            let (at, len) = (a.first()?.as_i64()?, a.get(1)?.as_i64()?);
            let (s, e) = (moved(at), moved(at + len));
            (e > s).then(|| Json::Array([json!(s), json!(e - s)].into_iter().chain(a.iter().skip(2).cloned()).collect()))
        }).collect();
        note.insert(key.into(), Json::Array(ranges));
    }
    for key in LOCATED {
        let Some(list) = note.get_mut(key).and_then(Json::as_array_mut) else { continue };
        for item in list.iter_mut() {
            if let Some(o) = item.as_object_mut() { let at = moved(location(o)); o.insert("location".into(), at.into()); }
        }
    }
}

// MARK: JSON as Apple writes it

/// JSON exactly as Apple's `JSONEncoder` writes it with `[.prettyPrinted, .sortedKeys]` (format/NoteFormat.md, "JSON"),
/// so a note saved unchanged is byte-identical on every platform.
pub fn write(value: &Json) -> String {
    let mut out = String::new();
    write_value(value, "", &mut out);
    out
}

fn write_value(value: &Json, indent: &str, out: &mut String) {
    let inner = format!("{indent}  ");
    match value {
        Json::Null => out.push_str("null"),
        Json::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Json::Number(n) => out.push_str(&number(n)),
        Json::String(s) => string(s, out),
        Json::Array(a) => {
            out.push_str("[\n");
            if a.is_empty() { out.push('\n'); }
            for (i, v) in a.iter().enumerate() {
                out.push_str(&inner);
                write_value(v, &inner, out);
                out.push_str(if i + 1 < a.len() { ",\n" } else { "\n" });
            }
            out.push_str(indent);
            out.push(']');
        }
        Json::Object(o) => {
            out.push_str("{\n");
            if o.is_empty() { out.push('\n'); }
            // By UTF-8 bytes, which is how Rust compares strings.
            let mut keys: Vec<&String> = o.keys().collect();
            keys.sort();
            for (i, k) in keys.iter().enumerate() {
                out.push_str(&inner);
                string(k, out);
                out.push_str(" : ");
                write_value(&o[*k], &inner, out);
                out.push_str(if i + 1 < keys.len() { ",\n" } else { "\n" });
            }
            out.push_str(indent);
            out.push('}');
        }
    }
}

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
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

/// A number as Swift writes it: whole numbers without a point, others in their shortest round-trip form.
/// shortcut: exponent forms (Swift's `1e-05`) aren't matched; notes don't hold such numbers.
fn number(n: &serde_json::Number) -> String {
    if n.is_i64() || n.is_u64() { return n.to_string(); }
    let d = n.as_f64().unwrap_or(0.0);
    if d == d.trunc() && d.abs() < 1e15 { format!("{}", d as i64) } else { format!("{d}") }
}

// MARK: Helpers

fn utf16(note: &Note) -> Vec<u16> { note.get("text").and_then(Json::as_str).unwrap_or("").encode_utf16().collect() }

fn location(o: &Note) -> i64 { o.get("location").and_then(Json::as_i64).unwrap_or(0) }

fn objects(note: &Note, key: &str) -> Vec<Note> {
    note.get(key).and_then(Json::as_array).map(|l| l.iter().filter_map(|o| o.as_object().cloned()).collect()).unwrap_or_default()
}

fn map_object(value: &Json, f: impl Fn(&Note) -> Note) -> Json {
    value.as_object().map(|o| Json::Object(f(o))).unwrap_or_else(|| value.clone())
}

fn set_non_empty(o: &mut Note, key: &str, list: Option<Vec<Json>>) {
    match list { Some(l) if !l.is_empty() => { o.insert(key.into(), Json::Array(l)); } _ => { o.remove(key); } }
}

/// `[[location, length], …]`, each cut to its first two numbers, as the Mac reads them.
fn spans(value: Option<&Json>) -> Option<Vec<Json>> {
    value.and_then(Json::as_array).map(|list| list.iter().map(|s| match s.as_array() {
        Some(a) if a.len() >= 2 => Json::Array(a[..2].to_vec()),
        _ => s.clone(),
    }).collect())
}

fn is_uuid(s: &str) -> bool {
    let parts: Vec<&str> = s.split('-').collect();
    parts.iter().map(|p| p.len()).eq([8, 4, 4, 4, 12]) && parts.iter().all(|p| p.chars().all(|c| c.is_ascii_hexdigit()))
}

/// Now, as notes store dates: ISO 8601 in UTC with no fractional seconds.
pub fn iso_date_now() -> String {
    #[cfg(not(target_arch = "wasm32"))]
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    // WebAssembly has no clock of its own (`SystemTime::now` panics there): JavaScript's.
    #[cfg(target_arch = "wasm32")]
    let secs = (crate::wasm::now() / 1000.0) as i64;
    iso_date(secs)
}

/// `secs` since 1970 as `2026-11-22T16:49:16Z` (Howard Hinnant's days-to-civil).
pub fn iso_date(secs: i64) -> String {
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z", rem / 3600, rem % 3600 / 60, rem % 60)
}
