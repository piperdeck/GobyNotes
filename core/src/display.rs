//! What a note shows as its title, preview and search text: a port of the Mac's `Note+Display.swift`
//! (apps/macos/Sources/GobyKit). Step 5 of the core (specs/old/rust-core.md).
//!
//! Two things come from outside the note: how a date stamp reads (the app's format and locale) and what another note,
//! or a heading in it, is called, for links with no title of their own. `Context` brings them.

use crate::editor::opened_note;
use crate::note::Note;
use crate::parse::{Span, tag_parser};
use serde_json::Value as Json;
use unicode_normalization::UnicodeNormalization;

/// What a note needs from outside itself to be shown.
pub struct Context<'a> {
    /// How a stamp reads: its `date` (ISO 8601) and `kind` (`now` or `today`).
    pub stamp: Box<dyn Fn(&str, &str) -> String + 'a>,
    /// What a link to a note, or to a heading in it, shows when it has no title of its own: nil when it isn't there.
    pub link_target: Box<dyn Fn(&LinkTarget) -> Option<String> + 'a>,
}

/// `goby://note/<UUID>`, or a heading in it: `goby://note/<UUID>#<anchor id>`. Links from before the rename,
/// `stickler://note/…`, are read the same way, forever.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkTarget {
    pub note: String,
    pub anchor: Option<String>,
}

impl LinkTarget {
    pub fn parse(url: &str) -> Option<LinkTarget> {
        let rest = url.strip_prefix("goby://note/").or_else(|| url.strip_prefix("stickler://note/"))?;
        let (note, anchor) = match rest.split_once('#') { Some((n, a)) => (n, Some(a.to_string())), None => (rest, None) };
        if note.is_empty() { return None; }
        Some(LinkTarget { note: note.to_uppercase(), anchor: anchor.filter(|a| !a.is_empty()) })
    }
}

/// What a link chip shows: its title, else what it links to as that is now, else its site, else its address.
pub fn link_title(title: &str, url: &str, cx: &Context) -> String {
    let trimmed = title.trim();
    if !trimmed.is_empty() { return trimmed.to_string(); }
    if let Some(target) = LinkTarget::parse(url) {
        if let Some(found) = (cx.link_target)(&target).filter(|t| !t.is_empty()) { return found; }
        return if target.anchor.is_some() { "Missing Heading" } else { "Missing Note" }.into();
    }
    if let Some(host) = host(url).filter(|h| !h.is_empty()) { return host.strip_prefix("www.").unwrap_or(host).to_string(); }
    if url.is_empty() { "New Link".into() } else { url.to_string() }
}

/// A URL's host: what's between `scheme://` (and any `user@`) and the next `/`, `?`, `#` or `:port`.
fn host(url: &str) -> Option<&str> {
    let (scheme, rest) = url.split_once("://")?;
    if scheme.is_empty() || !scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c)) { return None; }
    let authority = rest.split(['/', '?', '#']).next()?;
    let authority = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    if authority.starts_with('[') { return authority.split_once(']').map(|(h, _)| &h[1..]); }
    Some(authority.split(':').next().unwrap_or(authority))
}

/// The text with each link chip as its title, each date stamp as it reads, each tag as `#name` and each Done header or
/// copy as its text; images, widgets and tables are left out, but for a checklist widget's items, which are lines. For titles, previews and search.
pub fn display_text(note: &Note, cx: &Context) -> String {
    let opened = opened_note(note);
    let note = opened.as_ref().unwrap_or(note);
    let text: Vec<u16> = note.get("text").and_then(Json::as_str).unwrap_or("").encode_utf16().collect();
    let mut replacements: Vec<(usize, String)> = Vec::new();
    let mut add = |key: &str, f: &dyn Fn(&serde_json::Map<String, Json>) -> Option<String>| {
        for o in objects(note, key) {
            let Some(at) = o.get("location").and_then(Json::as_u64) else { continue };
            if let Some(s) = f(o) { replacements.push((at as usize, s)); }
        }
    };
    let s = |o: &serde_json::Map<String, Json>, k: &str| o.get(k).and_then(Json::as_str).unwrap_or("").to_string();
    add("links", &|o| Some(link_title(&s(o, "title"), &s(o, "url"), cx)));
    add("images", &|_| Some(String::new()));
    add("widgets", &|_| Some(String::new()));
    add("tables", &|_| Some(String::new()));
    add("stamps", &|o| Some((cx.stamp)(&s(o, "date"), &s(o, "kind"))));
    add("tags", &|o| Some(format!("#{}", s(o, "name"))));
    add("checklist", &|o| match o.get("kind").and_then(Json::as_str) {
        Some("item") => None,
        Some("done") => Some("Done".into()),
        _ => Some(s(o, "text")),
    });
    if replacements.is_empty() { return String::from_utf16_lossy(&text); }
    replacements.sort_by_key(|r| r.0);
    let mut out = String::new();
    let mut at = 0;
    for (location, replacement) in replacements {
        if location < at || location >= text.len() || text[location] != 0xFFFC { continue; }
        out.push_str(&String::from_utf16_lossy(&text[at..location]));
        out.push_str(&replacement);
        at = location + 1;
    }
    out.push_str(&String::from_utf16_lossy(&text[at..]));
    out
}

/// What lists and titles show of a note.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Summary {
    /// Its title set by hand if it has one, else its first line that isn't empty or only tags, else its first line
    /// that isn't empty.
    pub title: String,
    /// Its title set by hand (trimmed), or empty.
    pub custom_title: String,
    /// A title it really has: one set by hand, or a heading on its first line. None when that line is just the start of
    /// its text.
    pub explicit_title: Option<String>,
    /// Its lines that aren't empty, trimmed.
    pub lines: Vec<String>,
    /// What a preview shows: its lines that aren't empty or only tags, after an explicit title.
    pub preview_lines: Vec<String>,
    /// Nothing in it but empty lines.
    pub is_blank: bool,
    /// Its tags' names, each spelling once, in the order they're in the text.
    pub tags: Vec<String>,
}

pub fn summary(note: &Note, cx: &Context) -> Summary {
    let empty = |k: &str| note.get(k).and_then(Json::as_array).is_none_or(Vec::is_empty);
    let has_objects = !["images", "widgets", "tables", "stamps"].iter().all(|k| empty(k));
    let opened = opened_note(note);
    let note = opened.as_ref().unwrap_or(note);
    let text = display_text(note, cx);
    let headings: std::collections::HashMap<i64, i64> = objects(note, "styles")
        .filter(|s| s.get("style").and_then(Json::as_str) == Some("heading"))
        .filter_map(|s| Some((s.get("line")?.as_i64()?, s.get("level").and_then(Json::as_i64).unwrap_or(1)))).collect();
    let all: Vec<(String, bool)> = text.split('\n').enumerate()
        .map(|(k, l)| (l.trim_matches([' ', '\t']).to_string(), headings.contains_key(&(k as i64)))).collect();
    let display: Vec<&(String, bool)> = all.iter().filter(|(l, _)| !l.is_empty() && !is_only_tags(l)).collect();
    let custom_title = note.get("customTitle").and_then(Json::as_str).unwrap_or("").trim().to_string();
    let explicit_title = if !custom_title.is_empty() { Some(custom_title.clone()) }
        else { display.first().filter(|(_, heading)| *heading).map(|(l, _)| l.clone()) };
    let title = if !custom_title.is_empty() { custom_title.clone() } else {
        display.first().map(|(l, _)| l.clone()).or_else(|| all.iter().find(|(l, _)| !l.is_empty()).map(|(l, _)| l.clone())).unwrap_or_default()
    };
    let skip = usize::from(custom_title.is_empty() && explicit_title.is_some());
    let mut tags: Vec<String> = Vec::new();
    for t in objects(note, "tags") {
        let Some(name) = t.get("name").and_then(Json::as_str) else { continue };
        if !tags.iter().any(|n| n == name) { tags.push(name.to_string()); }
    }
    Summary {
        is_blank: !has_objects && all.iter().all(|(l, _)| l.is_empty()),
        lines: all.iter().filter(|(l, _)| !l.is_empty()).map(|(l, _)| l.clone()).collect(),
        preview_lines: display.iter().skip(skip).map(|(l, _)| l.clone()).collect(),
        title, custom_title, explicit_title, tags,
    }
}

/// A line of nothing but tags (and spaces), as tags often sit on a line of their own at the top.
fn is_only_tags(line: &str) -> bool {
    let s: Vec<u16> = line.encode_utf16().collect();
    let spans = tag_parser::spans(&s, Span::new(0, s.len()), &[]);
    if spans.is_empty() { return false; }
    let mut rest = s.clone();
    for span in spans.iter().rev() { rest.drain(span.location..span.end()); }
    String::from_utf16_lossy(&rest).trim_matches([' ', '\t']).is_empty()
}

/// What search looks through: the note's text as it shows, links' addresses, tables' cells (links as their titles and
/// addresses) and stamps' dates, folded (`fold`).
/// shortcut: widgets and stamps in table cells are left out, where the Mac spells them as they're written for other apps.
pub fn search_text(note: &Note, cx: &Context) -> String {
    let opened = opened_note(note);
    let note = opened.as_ref().unwrap_or(note);
    let mut parts = vec![display_text(note, cx)];
    parts.extend(objects(note, "links").filter_map(|l| l.get("url")?.as_str().map(str::to_string)));
    for table in objects(note, "tables") {
        let links: Vec<_> = table.get("links").and_then(Json::as_array).into_iter().flatten().filter_map(Json::as_object).collect();
        for (r, row) in table.get("cells").and_then(Json::as_array).into_iter().flatten().enumerate() {
            for (c, cell) in row.as_array().into_iter().flatten().enumerate() {
                let text: Vec<u16> = cell.as_str().unwrap_or("").encode_utf16().collect();
                let mut spelled: Vec<(usize, String)> = links.iter()
                    .filter(|l| l.get("row").and_then(Json::as_u64) == Some(r as u64) && l.get("column").and_then(Json::as_u64) == Some(c as u64))
                    .filter_map(|l| {
                        let (t, u) = (l.get("title").and_then(Json::as_str).unwrap_or(""), l.get("url").and_then(Json::as_str).unwrap_or(""));
                        Some((l.get("location")?.as_u64()? as usize, format!("{} {u}", link_title(t, u, cx))))
                    }).collect();
                spelled.sort_by(|a, b| b.0.cmp(&a.0));
                let mut out = text.clone();
                for (at, s) in spelled {
                    if at < out.len() && out[at] == 0xFFFC { out.splice(at..at + 1, s.encode_utf16()); }
                }
                parts.push(String::from_utf16_lossy(&out));
            }
        }
    }
    // Stamps read as the app shows them in the text above; and as their dates, so `2026-11-19` finds one however it reads.
    parts.extend(objects(note, "stamps").filter_map(|s| s.get("date")?.as_str().map(str::to_string)));
    fold(&parts.join("\n"))
}

/// Whether every one of `terms` is in the note: in `search_text` (`folded`), ignoring case and accents; or, for a term
/// like `#name`, among its tags, as one starting with `name`.
pub fn matches(folded: &str, tags: &[String], terms: &[String]) -> bool {
    terms.iter().all(|term| match term.strip_prefix('#').filter(|name| !name.is_empty()) {
        Some(name) => { let name = name.to_lowercase(); tags.iter().any(|t| t.to_lowercase().starts_with(&name)) }
        None => folded.contains(&fold(term)),
    })
}

/// Text with its accents taken off and in lower case, for comparing as search does.
pub fn fold(s: &str) -> String {
    s.nfd().filter(|c| !unicode_normalization::char::is_combining_mark(*c)).collect::<String>().to_lowercase()
}

fn objects<'a>(note: &'a Note, key: &str) -> impl Iterator<Item = &'a serde_json::Map<String, Json>> {
    note.get(key).and_then(Json::as_array).into_iter().flatten().filter_map(Json::as_object)
}
