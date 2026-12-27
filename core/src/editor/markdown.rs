//! A note's content as Markdown (specs/features/copy-and-paste.md, export.md; format/NoteFormat.md "Markdown
//! export"): what copying gives other apps, and the Markdown export. A port of the Mac's `NoteDocument.markdown` by way
//! of Android's `Markdown.kt`, checked against every shared fixture's `.expected.md`.

use super::content::{Content, OBJECT, Placed};
use crate::note::Note;
use crate::parse::{Span, code_parser};
use serde_json::Value as Json;
use std::collections::{BTreeMap, HashMap};

/// What the export can't know by itself.
pub struct MarkdownOptions<'a> {
    /// The note's id, so links to its own headings go to them by their Markdown names.
    pub note_id: String,
    /// What starts a widget's name (`:` in the fixtures, `;` by default since 2026-12-16).
    pub widget_char: char,
    /// A stamp's text, brackets included (`[2026-11-19 14:30]`): the format chosen in settings, in the device's zone.
    pub stamp_text: &'a dyn Fn(&Note) -> String,
    /// The title of the note a `goby://note/<id>` link goes to, if there is one.
    pub note_title: &'a dyn Fn(&str) -> Option<String>,
}

/// A stamp in the default ISO format, in UTC (as the conformance tests write them).
pub fn iso_stamp_text(stamp: &Note) -> String { iso_stamp_text_at(stamp, 0) }

/// A stamp in the default ISO format, in a zone `offset_minutes` east of UTC.
pub fn iso_stamp_text_at(stamp: &Note, offset_minutes: i32) -> String {
    let date = stamp.get("date").and_then(Json::as_str).and_then(crate::note::parse_iso_date).unwrap_or(0) + offset_minutes as i64 * 60;
    let iso = crate::note::iso_date(date);
    let text = if stamp.get("kind").and_then(Json::as_str) == Some("today") { iso[..10].to_string() } else { format!("{} {}", &iso[..10], &iso[11..16]) };
    format!("[{text}]")
}

pub const WIDGET_KINDS: [&str; 9] = ["sum", "count", "math", "end", "hr", "paste", "numlist", "toc", "checklist"];

fn s<'a>(o: &'a Note, key: &str) -> &'a str { o.get(key).and_then(Json::as_str).unwrap_or("") }

/// A widget as text: its name (`:sum`), with an arrow when it doesn't look its kind's default way; `---` for a rule.
pub fn widget_text(w: &Note, wc: char) -> String {
    let kind = w.get("kind").and_then(Json::as_str).unwrap_or("?");
    if kind == "hr" { return "---".into(); }
    if !WIDGET_KINDS.contains(&kind) { return format!("{wc}{kind}"); }
    let has_direction = !matches!(kind, "end" | "hr" | "numlist" | "toc" | "checklist");
    let default = if has_direction && kind != "paste" { "both" } else { "down" };
    let direction = w.get("direction").and_then(Json::as_str).unwrap_or(default);
    let arrow = match direction { "up" => "↑", "left" => "←", "right" => "→", "both" => "↕", _ => "↓" };
    if has_direction && direction != default { format!("{wc}{kind} {arrow}") } else { format!("{wc}{kind}") }
}

/// Where a link to a note goes: `goby://note/<id>` (or `stickler://note/<id>`, from before the rename), or a heading in it, `…#<anchor>`.
fn note_link(url: &str) -> Option<(String, Option<String>)> {
    let prefix = ["goby://note/", "stickler://note/"].into_iter()
        .find(|p| url.len() > p.len() && url.is_char_boundary(p.len()) && url[..p.len()].eq_ignore_ascii_case(p))?;
    let mut rest = &url[prefix.len()..];
    let mut fragment = None;
    if let Some(k) = rest.find('#') {
        fragment = Some(percent_decode(&rest[k + 1..])).filter(|f| !f.is_empty());
        rest = &rest[..k];
    }
    let id = rest.trim_end_matches('/');
    (id.len() == 36 && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-')).then(|| (id.to_uppercase(), fragment))
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 3 <= b.len() && let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// What a link chip shows: its title, else for a note link what it links to, else the page's host.
pub fn display_title(link: &Note, note_title: &dyn Fn(&str) -> Option<String>) -> String {
    let title = s(link, "title").trim();
    if !title.is_empty() { return title.to_string(); }
    let url = s(link, "url");
    if let Some((id, fragment)) = note_link(url) {
        if let Some(t) = note_title(&id).filter(|t| !t.is_empty()) { return t; }
        return if fragment.is_some() { "Missing Heading".into() } else { "Missing Note".into() };
    }
    if let Some(k) = url.find("://") {
        let host: String = url[k + 3..].chars().take_while(|c| !"/?#:".contains(*c)).collect();
        let host = host.rsplit('@').next().unwrap_or("").to_string();
        if !host.is_empty() { return host.strip_prefix("www.").unwrap_or(&host).to_string(); }
    }
    if url.is_empty() { "New Link".into() } else { url.into() }
}

struct Heading { text: String, anchor: Option<String>, slug: String }

fn slug(text: &str) -> String {
    text.to_lowercase().chars().filter_map(|c| if c == ' ' { Some('-') } else if c.is_alphanumeric() || c == '-' || c == '_' { Some(c) } else { None }).collect()
}

/// One piece of a line on its way out: its text, and its formatting flags (highlight, bold, italic, strikethrough).
struct Unit { text: String, flags: [bool; 4], space: bool }

const MARKS: [&str; 4] = ["==", "**", "*", "~~"];

/// Where the marks go around a run of units on one line: hugging words (a space takes what both sides share), closed
/// in the reverse of the order they opened, highlights outermost.
fn emphasize(units: &[Unit]) -> Vec<(usize, String)> {
    let none = [false; 4];
    let mut flags: Vec<[bool; 4]> = units.iter().map(|u| u.flags).collect();
    for i in 0..units.len() {
        if !units[i].space { continue; }
        let before = (0..i).rev().find(|&k| !units[k].space).map_or(none, |k| units[k].flags);
        let after = (i + 1..units.len()).find(|&k| !units[k].space).map_or(none, |k| units[k].flags);
        flags[i] = [before[0] && after[0], before[1] && after[1], before[2] && after[2], before[3] && after[3]];
    }
    let mut inserts = Vec::new();
    let mut open: Vec<usize> = Vec::new();
    let mut transition = |at: usize, next: [bool; 4], opening: bool, inserts: &mut Vec<(usize, String)>| {
        let mut text = String::new();
        if let Some(first_wrong) = open.iter().position(|m| !next[*m]) {
            for m in open[first_wrong..].iter().rev() { text.push_str(MARKS[*m]); }
            open.truncate(first_wrong);
        }
        if opening { for m in 0..4 { if next[m] && !open.contains(&m) { text.push_str(MARKS[m]); open.push(m); } } }
        if !text.is_empty() { inserts.push((at, text)); }
    };
    for (k, f) in flags.iter().enumerate() { transition(k, *f, !units[k].space, &mut inserts); }
    transition(units.len(), none, false, &mut inserts);
    inserts
}

fn is_space(c: u16) -> bool { matches!(c, 0x20 | 0x09 | 0xA0 | 0x2028) }

/// The character at `k` as text: a surrogate pair's whole character at its first half, nothing at its second.
fn char_text(text: &[u16], k: usize) -> String {
    let ch = text[k];
    if (0xD800..0xDC00).contains(&ch) && text.get(k + 1).is_some_and(|n| (0xDC00..0xE000).contains(n)) {
        return String::from_utf16_lossy(&text[k..k + 2]);
    }
    if (0xDC00..0xE000).contains(&ch) && k > 0 && (0xD800..0xDC00).contains(&text[k - 1]) { return String::new(); }
    String::from_utf16_lossy(&[ch])
}

/// A table as a Markdown table, its cells' formatting and objects written out.
pub fn table(t: &Note, o: &MarkdownOptions) -> String {
    let rows: Vec<Vec<String>> = t.get("cells").and_then(Json::as_array).map(|rows| rows.iter().map(|r| {
        r.as_array().map(|cs| cs.iter().map(|c| c.as_str().unwrap_or("").to_string()).collect()).unwrap_or_default()
    }).collect()).filter(|r: &Vec<Vec<String>>| !r.is_empty() && !r[0].is_empty()).unwrap_or_else(|| vec![vec![String::new()]]);
    let columns = rows[0].len();
    let in_cell = |key: &str, r: usize, c: usize| -> Vec<Note> {
        t.get(key).and_then(Json::as_array).map(|l| l.iter().filter_map(|x| x.as_object().cloned())
            .filter(|x| x.get("row").and_then(Json::as_u64) == Some(r as u64) && x.get("column").and_then(Json::as_u64) == Some(c as u64)).collect())
            .unwrap_or_default()
    };
    let cell = |r: usize, c: usize| -> String {
        let text: Vec<u16> = rows[r].get(c).map_or(String::new(), Clone::clone).encode_utf16().collect();
        let mut flags = vec![[false; 4]; text.len()];
        if let Some(f) = t.get("formatting").and_then(|f| f.get(r)).and_then(|row| row.get(c)).and_then(Json::as_object) {
            for (kind, spans) in f {
                let m = match kind.as_str() { "bold" => 1, "italic" => 2, "strikethrough" => 3, k if k.starts_with("highlight-") => 0, _ => continue };
                for sp in spans.as_array().into_iter().flatten() {
                    let (a, n) = (sp.get(0).and_then(Json::as_u64).unwrap_or(0) as usize, sp.get(1).and_then(Json::as_u64).unwrap_or(0) as usize);
                    for k in a..(a + n).min(text.len()) { flags[k][m] = true; }
                }
            }
        }
        // Its line's style: a checkbox, or a heading in bold.
        let style = t.get("styles").and_then(|s| s.get(r)?.get(c)?.as_object());
        let style_name = style.map_or("", |x| s(x, "style"));
        if style_name == "heading" { for f in &mut flags { f[1] = true; } }
        // Code is never highlighted or struck through.
        for span in code_parser::inline_spans(&text, Span::new(0, text.len())) {
            for k in span.location..span.end() { flags[k][0] = false; flags[k][3] = false; }
        }
        let mut spelled: BTreeMap<usize, String> = BTreeMap::new();
        let mut claim = |key: &str, keep: &dyn Fn(&Note) -> bool, write: &dyn Fn(&Note) -> String| {
            let mut objs = in_cell(key, r, c);
            objs.retain(|x| keep(x));
            objs.sort_by_key(|x| x.get("location").and_then(Json::as_u64));
            for x in objs {
                let Some(at) = x.get("location").and_then(Json::as_u64).map(|l| l as usize) else { continue };
                if text.get(at) == Some(&OBJECT) && !spelled.contains_key(&at) { spelled.insert(at, write(&x)); }
            }
        };
        claim("links", &|_| true, &|x| format!("[{}]({})", display_title(x, o.note_title), s(x, "url")));
        claim("widgets", &|x| s(x, "kind") == "paste" || !WIDGET_KINDS.contains(&s(x, "kind")), &|x| widget_text(x, o.widget_char));
        claim("stamps", &|_| true, &|x| (o.stamp_text)(x));
        let units: Vec<Unit> = text.iter().enumerate().map(|(k, ch)| Unit {
            text: spelled.get(&k).cloned().unwrap_or_else(|| char_text(&text, k)), flags: flags[k], space: is_space(*ch),
        }).collect();
        let mut out = String::new();
        if style_name == "checklist" {
            out.push_str(if style.unwrap().get("checked").and_then(Json::as_bool) == Some(true) { "[x] " } else { "[ ] " });
        }
        let inserts = emphasize(&units);
        let mut ins = inserts.iter().peekable();
        for (k, u) in units.iter().enumerate() {
            while let Some((at, m)) = ins.peek() { if *at == k { out.push_str(m); ins.next(); } else { break; } }
            out.push_str(&u.text);
        }
        for (_, m) in ins { out.push_str(m); }
        out
    };
    let line = |r: usize| format!("| {} |", (0..columns).map(|c| cell(r, c).replace('|', "\\|").replace('\n', " ").replace('\u{2028}', "<br>")).collect::<Vec<_>>().join(" | "));
    let mut lines = vec![line(0), format!("|{}", " --- |".repeat(columns))];
    lines.extend((1..rows.len()).map(line));
    lines.join("\n")
}

/// The content as Markdown: each line's style as its marker (`# `, `- `, `- [ ] `, `3. `, `> `), formatting as
/// `==`, `**`, `*` and `~~`, and objects as text (tags `#name`, links `[title](url)`, widgets by name, tables as
/// Markdown tables, stamps in brackets); images left out. Ends with a line break unless empty.
pub fn export(c: &Content, o: &MarkdownOptions) -> String {
    let opened = super::checklist_widget::opened(c);
    let c = opened.as_ref().unwrap_or(c);
    let count = c.line_count();
    let mut code = vec![false; count];
    for (a, b) in c.fenced_blocks() { for k in a..=b { code[k] = true; } }
    let style = |k: usize| if code[k] { "body" } else { c.lines[k].name() };
    // Numbered items' numbers, as the core counts them (`OpenNote::numbering`).
    let mut numbers: HashMap<usize, u32> = HashMap::new();
    {
        let mut open: BTreeMap<usize, u32> = BTreeMap::new();
        let mut latest: BTreeMap<usize, u32> = BTreeMap::new();
        for k in 0..count {
            let ends = c.objects.get(&c.content_start(k)).is_some_and(|x| x.list == "widgets" && s(&x.json, "kind") == "end");
            if ends { open.clear(); latest.clear(); continue; }
            let indent = c.indent(k);
            if style(k) != "numbered" { open.retain(|i, _| *i < indent); continue; }
            let start = c.lines[k].style.as_ref().and_then(|st| st.get("start")).and_then(Json::as_str).unwrap_or("auto");
            let previous = match start { "resume" => latest.get(&indent), "restart" => None, _ => open.get(&indent) }.copied();
            let n = previous.unwrap_or(0) + 1;
            open.retain(|i, _| *i < indent);
            open.insert(indent, n);
            latest.insert(indent, n);
            numbers.insert(k, n);
        }
    }
    // Quotes: each line's depth in its run, and the run's base indent.
    let mut quotes: HashMap<usize, (usize, usize)> = HashMap::new();
    let mut k = 0;
    while k < count {
        if style(k) != "quote" { k += 1; continue; }
        let mut e = k;
        while e + 1 < count && style(e + 1) == "quote" { e += 1; }
        let base = (k..=e).map(|i| c.indent(i)).min().unwrap_or(0);
        for i in k..=e { quotes.insert(i, (c.indent(i) - base + 1, base)); }
        k = e + 1;
    }
    // The note's headings, for links to them.
    let headings: Vec<Heading> = {
        let mut out: Vec<Heading> = Vec::new();
        for k in (0..count).filter(|&k| !code[k] && c.lines[k].heading() > 0) {
            let mut text = String::new();
            for at in c.content_start(k)..c.end(k) {
                match c.objects.get(&at) {
                    Some(x) if x.list == "links" => text.push_str(&if note_link(s(&x.json, "url")).is_none() { display_title(&x.json, o.note_title) } else { s(&x.json, "title").to_string() }),
                    Some(x) if x.list == "stamps" => text.push_str(&(o.stamp_text)(&x.json)),
                    Some(_) => {}
                    None => text.push_str(&char_text(&c.text, at)),
                }
            }
            let text = text.trim_matches(|ch| ch == ' ' || ch == '\t').to_string();
            if text.is_empty() { continue; }
            let anchor = c.lines[k].anchor.as_ref().and_then(|a| a.get("id")).and_then(Json::as_str).map(String::from);
            out.push(Heading { slug: String::new(), text, anchor });
        }
        let mut seen: HashMap<String, usize> = HashMap::new();
        for h in &mut out {
            let base = slug(&h.text);
            let n = seen.entry(base.clone()).or_insert(0);
            h.slug = if *n == 0 { base } else { format!("{base}-{n}") };
            *n += 1;
        }
        out
    };
    let resolve = |fragment: &str| headings.iter().find(|h| h.anchor.as_deref() == Some(fragment))
        .or_else(|| headings.iter().find(|h| h.slug == fragment.to_lowercase()))
        .or_else(|| headings.iter().find(|h| h.text.to_lowercase() == fragment.to_lowercase()));
    let links = c.objects.values().filter(|x| x.list == "links").count();
    let lone = links == 1 && c.text.len() == 1;
    let object_text = |x: &Placed| -> Option<String> {
        let j = &x.json;
        Some(match x.list.as_str() {
            "tags" => format!("#{}", s(j, "name")),
            "links" => {
                let url = s(j, "url");
                if let Some((id, Some(fragment))) = note_link(url) && id == o.note_id.to_uppercase() && let Some(h) = resolve(&fragment) {
                    let title = if s(j, "title").trim().is_empty() { h.text.clone() } else { s(j, "title").to_string() };
                    return Some(format!("[{title}](#{})", h.slug));
                }
                if lone { url.to_string() } else { format!("[{}]({url})", display_title(j, o.note_title)) }
            }
            "images" => String::new(),
            "widgets" => widget_text(j, o.widget_char),
            "tables" => table(j, o),
            "stamps" => (o.stamp_text)(j),
            "checklist" => if s(j, "kind") == "done" { "Done".into() } else { s(j, "text").to_string() },
            _ => return None,
        })
    };
    let flag_of = |at: usize, kind: usize| c.marks.iter().any(|(k, spans)| {
        let m = match k.as_str() { "bold" => 1, "italic" => 2, "strikethrough" => 3, k if k.starts_with("highlight-") => 0, _ => 9 };
        m == kind && spans.iter().any(|sp| sp.contains(at))
    });
    let mut out_lines: Vec<String> = Vec::new();
    for k in 0..count {
        let (start, end) = (c.start(k), c.end(k));
        // A line holding only an image goes, its line break with it.
        if end == start + 1 && c.objects.get(&start).is_some_and(|x| x.list == "images") && k + 1 < count { continue; }
        let indent = c.indent(k);
        let units: Vec<Unit> = (start..end).map(|at| {
            let ch = c.text[at];
            match c.objects.get(&at).and_then(|x| object_text(x).map(|t| (x, t))) {
                Some((x, t)) => {
                    let formatted = x.list == "tags" || x.list == "links";
                    Unit { text: t, flags: if formatted { [flag_of(at, 0), flag_of(at, 1), flag_of(at, 2), flag_of(at, 3)] } else { [false; 4] }, space: false }
                }
                None => Unit { text: char_text(&c.text, at), flags: [flag_of(at, 0), flag_of(at, 1), flag_of(at, 2), flag_of(at, 3)], space: is_space(ch) },
            }
        }).collect();
        // Emphasis, paragraph by paragraph (a line break, U+2028, ends one), after each one's tabs.
        let mut inserts: Vec<(usize, String)> = Vec::new();
        let mut p = 0;
        while p <= units.len() {
            let mut q = p;
            while q < units.len() && c.text[start + q] != 0x2028 { q += 1; }
            let mut from = p;
            while from < q && c.text[start + from] == 0x09 { from += 1; }
            inserts.extend(emphasize(&units[from..q]).into_iter().map(|(i, m)| (from + i, m)));
            p = q + 1;
        }
        let mut body = String::new();
        let mut ins = inserts.iter().peekable();
        for (i, u) in units.iter().enumerate() {
            while let Some((at, m)) = ins.peek() { if *at == i { body.push_str(m); ins.next(); } else { break; } }
            body.push_str(&u.text);
        }
        for (_, m) in ins { body.push_str(m); }
        // The line's marker after its tabs; a quote's `> ` for each level of nesting in place of its extra tabs.
        let tabs = "\t".repeat(indent);
        let rest = &body[indent.min(body.len())..];
        let data = &c.lines[k];
        let line = match style(k) {
            "heading" => format!("{tabs}{} {rest}", "#".repeat(data.heading())),
            "bullet" => format!("{tabs}- {rest}"),
            "checklist" => {
                let checked = data.style.as_ref().and_then(|st| st.get("checked")).and_then(Json::as_bool).unwrap_or(false);
                format!("{tabs}- [{}] {rest}", if checked { "x" } else { " " })
            }
            "numbered" => format!("{tabs}{}. {rest}", numbers.get(&k).copied().unwrap_or(1).max(1)),
            "quote" => {
                let (depth, base) = quotes.get(&k).copied().unwrap_or((1, indent));
                format!("{}{}{rest}", "\t".repeat(base.min(indent)), "> ".repeat(depth))
            }
            _ => format!("{tabs}{rest}"),
        };
        out_lines.push(line);
    }
    let mut text = out_lines.join("\n");
    if !text.is_empty() && !text.ends_with('\n') { text.push('\n'); }
    text
}

// MARK: Pasting

/// What happens to the list markers and heading marks on the first line of what's pasted: made its line's style
/// (pasted at a line's start), dropped (pasted on an item's text, which keeps its own), or left as text (pasted in
/// the middle of a line).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FirstLine { Convert, Strip, Keep }

/// What pasting needs to know besides the text.
pub struct ImportOptions<'a> {
    pub first_line: FirstLine,
    /// Pasted into code: nothing's converted.
    pub in_code: bool,
    /// The formatting what's pasted takes (the caret's, as typing would).
    pub kinds: Vec<String>,
    /// What starts a widget's name: `:` (older exports) and the current character.
    pub widget_chars: Vec<char>,
    pub aliases: &'a [(String, String)],
    /// The title of the note a `goby://note/<id>` link goes to, for a link titled just that (it follows the note).
    pub note_title: &'a dyn Fn(&str) -> Option<String>,
    /// Minutes east of UTC, for stamp text without a zone (`[2026-11-19 14:30]`).
    pub utc_offset_minutes: i32,
}

use super::content::Change;
use serde_json::json;

fn utf16_index(s: &str, byte: usize) -> usize { s[..byte].encode_utf16().count() }

/// The URL if `s` is nothing but one web address.
fn web_url(s: &str) -> Option<String> {
    let t = s.trim();
    if t.is_empty() || t.chars().any(char::is_whitespace) { return None; }
    let lower = t.to_lowercase();
    let rest = lower.strip_prefix("https://").or_else(|| lower.strip_prefix("http://"))?;
    let host: String = rest.chars().take_while(|c| !"/?#".contains(*c)).collect();
    (!host.is_empty()).then(|| t.to_string())
}

/// `2026-11-19 14:30`, `2026-11-19`, with a weekday, or RFC 3339: the stamp it is (`now` with a time, `today`
/// without), its date in UTC.
fn parse_stamp(text: &str, offset: i32) -> Option<(&'static str, String)> {
    let parts: Vec<&str> = text.split(' ').filter(|p| !p.is_empty()).collect();
    let date = *parts.first()?;
    let (date, rfc_time) = match date.split_once('T') { Some((d, t)) => (d, Some(t)), None => (date, None) };
    let ymd: Vec<i64> = date.split('-').map(|p| p.parse().ok()).collect::<Option<_>>()?;
    if ymd.len() != 3 || date.len() != 10 || !(1..=12).contains(&ymd[1]) || !(1..=31).contains(&ymd[2]) { return None; }
    if let Some(t) = rfc_time {
        if parts.len() != 1 { return None; }
        let secs = crate::note::parse_iso_date(text)?;
        let _ = t;
        return Some(("now", crate::note::iso_date(secs)));
    }
    let mut rest = &parts[1..];
    if let Some(w) = rest.first() && w.len() == 3 && w.chars().all(char::is_alphabetic) { rest = &rest[1..]; }
    let days = days_from_civil(ymd[0], ymd[1], ymd[2]);
    match rest {
        [] => Some(("today", crate::note::iso_date(days * 86400 + 12 * 3600 - offset as i64 * 60))),
        [time] => {
            let (h, m) = time.split_once(':')?;
            let (h, m): (i64, i64) = (h.parse().ok()?, m.parse().ok()?);
            if time.len() != 5 || h > 23 || m > 59 { return None; }
            Some(("now", crate::note::iso_date(days * 86400 + h * 3600 + m * 60 - offset as i64 * 60)))
        }
        _ => None,
    }
}

/// Days since 1970-01-01 (Howard Hinnant's days-from-civil).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// A line that spells a widget (`:sum`, `;count ↑`, an alias) or a Markdown rule: its kind and direction.
fn parse_widget(line: &str, chars: &[char], aliases: &[(String, String)]) -> Option<(String, String)> {
    let t = line.trim_matches(|c| c == ' ' || c == '\t');
    if t.chars().count() >= 3 && let Some(first) = t.chars().next() && "-*_".contains(first) && t.chars().all(|c| c == first) {
        return Some(("hr".into(), "down".into()));
    }
    let parts: Vec<&str> = t.split(' ').filter(|p| !p.is_empty()).collect();
    if !(1..=2).contains(&parts.len()) { return None; }
    let first = parts[0].chars().next()?;
    if !chars.contains(&first) { return None; }
    let typed = parts[0][first.len_utf8()..].to_lowercase();
    let typed = if typed == "wc" { "count".to_string() } else { typed };
    let kind = if WIDGET_KINDS.contains(&typed.as_str()) { typed } else { aliases.iter().find(|(a, _)| *a == typed).map(|(_, n)| n.clone())? };
    if kind == "numlist" || !WIDGET_KINDS.contains(&kind.as_str()) { return None; }
    let has_direction = !matches!(kind.as_str(), "end" | "hr" | "toc");
    let default = if has_direction && kind != "paste" { "both" } else { "down" };
    let Some(d) = parts.get(1) else { return Some((kind, default.into())) };
    let direction = match d.to_lowercase().as_str() {
        "↕" | "both" if default == "both" => "both",
        "↑" | "up" if has_direction => "up",
        "↓" | "down" => "down",
        "←" | "left" if kind == "paste" => "left",
        "→" | "right" if kind == "paste" => "right",
        _ => return None,
    };
    Some((kind, direction.into()))
}

/// A Markdown table's rows (`| a | b |`, `| --- | --- |`, rows…), or none.
pub(super) fn parse_table(lines: &[String]) -> Option<Vec<Vec<String>>> {
    fn cells(line: &str) -> Option<Vec<String>> {
        let t = line.trim();
        if !t.starts_with('|') || !t.ends_with('|') || t.len() < 2 { return None; }
        let inner = &t[1..t.len() - 1];
        let (mut out, mut current, mut escaped) = (Vec::new(), String::new(), false);
        for ch in inner.chars() {
            if escaped { if ch != '|' { current.push('\\'); } current.push(ch); escaped = false; }
            else if ch == '\\' { escaped = true; }
            else if ch == '|' { out.push(current.trim().to_string()); current.clear(); }
            else { current.push(ch); }
        }
        if escaped { current.push('\\'); }
        out.push(current.trim().to_string());
        Some(out.into_iter().map(|c| c.replace("<br>", "\u{2028}").replace("<br/>", "\u{2028}").replace("<br />", "\u{2028}")).collect())
    }
    if lines.len() < 2 { return None; }
    let header = cells(&lines[0])?;
    let rule = cells(&lines[1])?;
    if rule.len() != header.len() || !rule.iter().all(|r| !r.is_empty() && r.contains('-') && r.chars().all(|c| c == '-' || c == ':')) { return None; }
    let mut rows = vec![header];
    for l in &lines[2..] { rows.push(cells(l)?); }
    let width = rows.iter().map(Vec::len).max().unwrap_or(1);
    for r in &mut rows { r.resize(width, String::new()); }
    Some(rows)
}

/// Characters standing for objects while a table's rows are read. (shortcut: text using these private characters itself
/// in a pasted table with links loses them; worth a better way only if someone does.)
const HELD: std::ops::Range<u16> = 0xE000..0xF8FF;

/// Pasted text made into the note's content: Markdown made structure as copy-and-paste.md says (lists, checklists,
/// numbered items, quotes, headings, `**bold**`, `*italic*`, `~~strikethrough~~`, `==highlights==`, `[title](url)` and lone web addresses, bracketed stamps, widget
/// names and rules on lines of their own, Markdown tables), except in code.
pub fn import(text: &str, o: &ImportOptions) -> Content {
    let mut clean = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\r' => { if chars.peek() == Some(&'\n') { chars.next(); } clean.push('\n'); }
            '\u{2028}' | '\u{2029}' => clean.push('\n'),
            '\u{FFFC}' | '\0' => {}
            ch => clean.push(ch),
        }
    }
    let mut c = Content::plain(&clean);
    let len = c.text.len();
    for k in &o.kinds { if len > 0 && !(o.in_code && k.starts_with("highlight-")) { c.marks.entry(k.clone()).or_default().push(Span::new(0, len)); } }
    if o.in_code { c } else { import_content(c, o) }
}

/// `import`, for text that has formatting already, and maybe links and stamps.
pub fn import_content(mut c: Content, o: &ImportOptions) -> Content {
    let code_at = |c: &Content, at: usize| {
        let line = c.line_of(at);
        c.is_in_code(line) || code_parser::inline_spans(&c.text, Span::new(c.start(line), c.end(line) - c.start(line))).iter().any(|s| s.contains(at))
    };
    // `==text==` as highlighted text.
    let pattern = fancy_regex::Regex::new(r"(?<![=\\])==(?=[^\s=])([^\n]*?[^\s=\\])==(?!=)").unwrap();
    let string = String::from_utf16_lossy(&c.text);
    let found: Vec<(Span, Span)> = pattern.captures_iter(&string).filter_map(|m| m.ok()).map(|m| {
        let (all, inner) = (m.get(0).unwrap(), m.get(1).unwrap());
        let a = utf16_index(&string, all.start());
        (Span::new(a, utf16_index(&string, all.end()) - a), Span::new(utf16_index(&string, inner.start()), utf16_index(&string, inner.end()) - utf16_index(&string, inner.start())))
    }).collect();
    for (all, inner) in found.into_iter().rev() {
        if (all.location..all.end()).any(|at| code_at(&c, at)) { continue; }
        let mut frag = c.fragment(inner);
        frag.marks.push(("highlight-yellow".into(), Span::new(0, inner.length)));
        let lines = c.lines_touched(all.location, all.end());
        c.apply(&Change { at: all.location, removed: all.length, text: frag.text, marks: frag.marks, objects: frag.objects, lines });
    }
    let place = |c: &mut Content, range: Span, list: &str, json: Json| {
        let lines = vec![c.lines[c.line_of(range.location)].clone()];
        let object = Placed { list: list.into(), json: json.as_object().cloned().unwrap_or_default() };
        c.apply(&Change { at: range.location, removed: range.length, text: vec![OBJECT], marks: Vec::new(), objects: vec![(0, object)], lines });
    };
    // Links: a paste that's only a web address (or a link to a note), else `[title](url)`s.
    let whole = String::from_utf16_lossy(&c.text);
    if let Some(url) = web_url(&whole).or_else(|| note_link(whole.trim()).map(|_| whole.trim().to_string())) {
        let all = Span::new(0, c.text.len());
        place(&mut c, all, "links", json!({"url": url, "title": ""}));
        return c;
    }
    let link = fancy_regex::Regex::new(r"\[([^\[\]\n]*)\]\(((?:https?|goby)://[^\s()]+)\)").unwrap();
    let string = String::from_utf16_lossy(&c.text);
    let found: Vec<(Span, String, String)> = link.captures_iter(&string).filter_map(|m| m.ok()).map(|m| {
        let all = m.get(0).unwrap();
        let a = utf16_index(&string, all.start());
        (Span::new(a, utf16_index(&string, all.end()) - a), m[1].to_string(), m[2].to_string())
    }).collect();
    for (range, mut title, url) in found.into_iter().rev() {
        if let Some((id, _)) = note_link(&url) && (o.note_title)(&id).as_deref() == Some(title.as_str()) { title.clear(); }
        place(&mut c, range, "links", json!({"url": url, "title": title}));
    }
    // Stamps: dates between square brackets.
    let bracket = fancy_regex::Regex::new(r"\[([^\[\]\n]+)\]").unwrap();
    let string = String::from_utf16_lossy(&c.text);
    let found: Vec<(Span, &str, String)> = bracket.captures_iter(&string).filter_map(|m| m.ok()).filter_map(|m| {
        let all = m.get(0).unwrap();
        let (kind, date) = parse_stamp(&m[1], o.utc_offset_minutes)?;
        let a = utf16_index(&string, all.start());
        Some((Span::new(a, utf16_index(&string, all.end()) - a), kind, date))
    }).collect();
    for (range, kind, date) in found.into_iter().rev() {
        if code_at(&c, range.location) { continue; }
        place(&mut c, range, "stamps", json!({"kind": kind, "date": date}));
    }
    // Widget names and rules on lines of their own; Markdown tables.
    for k in (0..c.line_count()).rev() {
        if c.is_in_code(k) { continue; }
        let line = String::from_utf16_lossy(&c.text[c.start(k)..c.end(k)]);
        if let Some((kind, direction)) = parse_widget(&line, &o.widget_chars, o.aliases) {
            let range = Span::new(c.start(k), c.end(k) - c.start(k));
            let json = if kind == "checklist" { super::checklist_widget::empty() } else { json!({"kind": kind, "direction": direction}) };
            place(&mut c, range, "widgets", json);
        }
    }
    let mut k = 0;
    while k < c.line_count() {
        let mut e = k;
        // (The links and stamps in its rows go through the reading of them as characters of their own.)
        let held: Vec<(usize, Placed)> = c.objects.iter().map(|(at, o)| (*at, o.clone())).collect();
        let row = |c: &Content, i: usize| String::from_utf16_lossy(&(c.start(i)..c.end(i)).map(|at| match held.binary_search_by_key(&at, |h| h.0) {
            Ok(n) if n < HELD.len() => HELD.start + n as u16,
            _ => c.text[at],
        }).collect::<Vec<_>>());
        while e < c.line_count() && !c.is_in_code(e) && row(&c, e).trim().starts_with('|') { e += 1; }
        if e - k >= 2 && let Some(rows) = parse_table(&(k..e).map(|i| row(&c, i)).collect::<Vec<_>>()) {
            let (a, b) = (c.start(k), c.end(e - 1));
            let lines = c.lines_touched(a, b)[..1].to_vec();
            let mut table = super::tables::of_rows(rows, o);
            for cell in table.cells.iter_mut().flatten() {
                for at in 0..cell.text.text.len() {
                    let ch = cell.text.text[at];
                    let Some((_, object)) = HELD.contains(&ch).then(|| held.get((ch - HELD.start) as usize)).flatten() else { continue };
                    cell.text.text[at] = OBJECT;
                    cell.text.objects.push((at, object.clone()));
                }
                cell.text.objects.sort_by_key(|(at, _)| *at);
            }
            let object = Placed { list: "tables".into(), json: table.to_json() };
            c.apply(&Change { at: a, removed: b - a, text: vec![OBJECT], marks: Vec::new(), objects: vec![(0, object)], lines });
            k += 1;
        } else {
            k = e.max(k + 1);
        }
    }
    // List markers, checkboxes, numbers and quotes, with their spaces as indent levels; then headings.
    let unit = {
        let spaces: Vec<usize> = (0..c.line_count()).filter(|&k| !c.is_in_code(k)).filter_map(|k| {
            let n = c.text[c.start(k)..c.end(k)].iter().take_while(|ch| **ch == ' ' as u16 || **ch == '\t' as u16).filter(|ch| **ch == ' ' as u16).count();
            (n > 0 && list_marker(&String::from_utf16_lossy(&c.text[c.start(k)..c.end(k)])).is_some()).then_some(n)
        }).collect();
        spaces.iter().min().copied().unwrap_or(4).clamp(2, 4)
    };
    for k in (0..c.line_count()).rev() {
        if c.is_in_code(k) || (k == 0 && o.first_line == FirstLine::Keep) { continue; }
        let line = String::from_utf16_lossy(&c.text[c.start(k)..c.end(k)]);
        let (cut, style, level) = if let Some((marker_len, whitespace, style, nesting)) = list_marker(&line) {
            let tabs = whitespace.chars().filter(|ch| *ch == '\t').count();
            let spaces = whitespace.chars().filter(|ch| *ch == ' ').count();
            (marker_len, style, (tabs + spaces / unit + nesting).min(super::indentation::MAX_INDENT))
        } else {
            let tabs = line.chars().take_while(|ch| *ch == '\t').count();
            let hashes = line[tabs..].chars().take_while(|ch| *ch == '#').count();
            if (1..=6).contains(&hashes) && line[tabs + hashes..].starts_with(' ') {
                // The heading's marks go; its tabs stay.
                let at = c.start(k) + tabs;
                let mut data = c.lines[k].clone();
                if !(k == 0 && o.first_line == FirstLine::Strip) { data.style = json!({"style": "heading", "level": hashes}).as_object().cloned(); }
                c.apply(&Change { at, removed: hashes + 1, text: Vec::new(), marks: Vec::new(), objects: Vec::new(), lines: vec![data] });
            }
            continue;
        };
        let strip = k == 0 && o.first_line == FirstLine::Strip;
        let mut data = c.lines[k].clone();
        if !strip { data.style = style.as_object().cloned(); }
        let text: Vec<u16> = if strip { Vec::new() } else { vec!['\t' as u16; level] };
        c.apply(&Change { at: c.start(k), removed: cut, text, marks: Vec::new(), objects: Vec::new(), lines: vec![data] });
    }
    for k in (0..c.line_count()).rev() { if !c.is_in_code(k) { read_emphasis(&mut c, k); } }
    c
}

/// A run of `*`s, or a `~~`: how much of it is left to pair, and whether it can open and close.
struct Delimiter { at: usize, left: usize, length: usize, ch: u16, opens: bool, closes: bool }

/// Makes line `k`'s `**bold**`, `*italic*` and `~~strikethrough~~` formatting, paired by CommonMark's rules; but two that
/// are each up against text on both sides aren't a pair, so `2*3*4` and `src/*.js, lib/*.js` stay as they are.
fn read_emphasis(c: &mut Content, k: usize) {
    let (start, end) = (c.start(k), c.end(k));
    let (star, tilde) = ('*' as u16, '~' as u16);
    if !c.text[start..end].iter().any(|ch| *ch == star || *ch == tilde) { return; }
    let mut skipped = code_parser::inline_spans(&c.text, Span::new(start, end - start));
    // Web addresses keep theirs, but for any around the address.
    let line: String = c.text[start..end].iter().map(|u| char::from_u32(*u as u32).unwrap_or('x')).collect();
    let url = fancy_regex::Regex::new(r"(?:https?|goby)://\S*[\w/]").unwrap();
    skipped.extend(url.find_iter(&line).filter_map(|m| m.ok()).map(|m| Span::new(start + utf16_index(&line, m.start()), m.as_str().encode_utf16().count())));
    let space = |at: Option<usize>| at.is_none_or(|at| char::from_u32(c.text[at] as u32).is_some_and(char::is_whitespace));
    let punctuation = |at: Option<usize>| at.is_some_and(|at| char::from_u32(c.text[at] as u32).is_some_and(|ch| ch.is_ascii_punctuation() || ('\u{2010}'..='\u{205E}').contains(&ch)));
    let mut runs: Vec<Delimiter> = Vec::new();
    let mut at = start;
    while at < end {
        let ch = c.text[at];
        if ch == '\\' as u16 { at += 2; continue; }
        if (ch != star && ch != tilde) || skipped.iter().any(|s| s.contains(at)) { at += 1; continue; }
        let length = c.text[at..end].iter().take_while(|x| **x == ch).count();
        let (before, after) = ((at > start).then(|| at - 1), (at + length < end).then_some(at + length));
        let opens = !space(after) && (!punctuation(after) || space(before) || punctuation(before));
        let closes = !space(before) && (!punctuation(before) || space(after) || punctuation(after));
        if ch == star || length == 2 { runs.push(Delimiter { at, left: length, length, ch, opens, closes }); }
        at += length;
    }
    let mut cuts: Vec<Span> = Vec::new();
    for j in 0..runs.len() {
        while runs[j].closes && runs[j].left > 0 {
            let close = &runs[j];
            let pairs = |open: &Delimiter| {
                let either = open.closes || close.opens;
                open.opens && open.left > 0 && open.ch == close.ch && !(open.closes && close.opens)
                    && !(either && (open.length + close.length) % 3 == 0 && open.length % 3 != 0)
            };
            let Some(i) = (0..j).rev().find(|&i| pairs(&runs[i])) else { break };
            let n = runs[i].left.min(runs[j].left).min(2);
            let kind = if runs[j].ch == tilde { "strikethrough" } else if n == 2 { "bold" } else { "italic" };
            runs[i].left -= n;
            let (from, to) = (runs[i].at + runs[i].left, runs[j].at);
            c.marks.entry(kind.into()).or_default().push(Span::new(from + n, to - from - n));
            cuts.extend([Span::new(from, n), Span::new(to, n)]);
            runs[j].at += n;
            runs[j].left -= n;
            for between in &mut runs[i + 1..j] { between.left = 0; }
        }
    }
    cuts.sort();
    for cut in cuts.into_iter().rev() {
        let lines = vec![c.lines[k].clone()];
        c.apply(&Change { at: cut.location, removed: cut.length, text: Vec::new(), marks: Vec::new(), objects: Vec::new(), lines });
    }
}

/// A line's Markdown list marker or quote marks: how long they are (with the whitespace before them), that
/// whitespace, the style they make, and (for quotes) how much deeper than one level they nest.
fn list_marker(line: &str) -> Option<(usize, String, Json, usize)> {
    let ws: String = line.chars().take_while(|c| *c == ' ' || *c == '\t').collect();
    let rest = &line[ws.len()..];
    let len16 = |s: &str| s.encode_utf16().count();
    // Quotes: `>`, `> >`…
    if rest.starts_with('>') {
        let mut n = 0;
        let mut i = 0;
        let b = rest.as_bytes();
        while i < b.len() && b[i] == b'>' { n += 1; i += 1; if i < b.len() && (b[i] == b' ' || b[i] == b'\t') { i += 1; } }
        return Some((len16(&ws) + len16(&rest[..i]), ws, json!({"style": "quote"}), n - 1));
    }
    let bullets = ['-', '*', '+', '•', '◦', '▪', '‣', '⁃'];
    let mut r = rest;
    let mut had_bullet = false;
    if let Some(first) = r.chars().next() && bullets.contains(&first) {
        let after = &r[first.len_utf8()..];
        let sp = after.chars().take_while(|c| c.is_whitespace()).count();
        if sp > 0 { r = &after[after.char_indices().nth(sp).map_or(after.len(), |(i, _)| i)..]; had_bullet = true; }
    }
    // Checkboxes: `[ ]`, `[x]`, after a bullet or not, then spaces.
    if r.len() >= 4 && r.starts_with('[') && matches!(&r[1..2], " " | "x" | "X") && &r[2..3] == "]" && (r[3..].starts_with(' ') || r[3..].starts_with('\t')) {
        let spaces = r[3..].chars().take_while(|c| *c == ' ' || *c == '\t').count();
        let consumed = len16(line) - len16(&r[3 + spaces..]);
        return Some((consumed, ws, json!({"style": "checklist", "checked": &r[1..2] != " "}), 0));
    }
    if had_bullet {
        let consumed = len16(line) - len16(r);
        // A bullet's spaces must be spaces or tabs, as the Mac's pattern has them.
        return Some((consumed, ws, json!({"style": "bullet"}), 0));
    }
    // Numbered: up to nine digits and `.` or `)`, then spaces.
    let digits = rest.chars().take_while(char::is_ascii_digit).count();
    if (1..=9).contains(&digits) && rest[digits..].starts_with(['.', ')']) {
        let after = &rest[digits + 1..];
        let sp = after.chars().take_while(|c| *c == ' ' || *c == '\t').count();
        if sp > 0 { return Some((len16(&ws) + digits + 1 + sp, ws, json!({"style": "numbered"}), 0)); }
    }
    None
}

/// The content as plain text (Plain Copy): its text as it shows, objects spelled out (tags `#name`, links
/// `[title](url)` or a lone link's address, widgets by name, tables as Markdown, stamps in brackets), images left out,
/// line breaks as new lines, and no Markdown for styles or formatting.
pub fn plain(c: &Content, o: &MarkdownOptions) -> String {
    let opened = super::checklist_widget::opened(c);
    let c = opened.as_ref().unwrap_or(c);
    let lone = c.objects.values().filter(|x| x.list == "links").count() == 1 && c.text.len() == 1;
    let mut out = String::new();
    for at in 0..c.text.len() {
        match c.objects.get(&at) {
            Some(x) => {
                let j = &x.json;
                match x.list.as_str() {
                    "tags" => out.push_str(&format!("#{}", s(j, "name"))),
                    "links" => out.push_str(&if lone { s(j, "url").to_string() } else { format!("[{}]({})", display_title(j, o.note_title), s(j, "url")) }),
                    "widgets" => out.push_str(&widget_text(j, o.widget_char)),
                    "tables" => out.push_str(&table(j, o)),
                    "stamps" => out.push_str(&(o.stamp_text)(j)),
                    "checklist" => out.push_str(if s(j, "kind") == "done" { "Done" } else { s(j, "text") }),
                    _ => {}
                }
            }
            None if c.text[at] == 0x2028 => out.push('\n'),
            None => out.push_str(&char_text(&c.text, at)),
        }
    }
    out
}

#[test]
fn note_links_read_both_schemes() {
    let id = "00000000-0000-4000-8000-000000000003";
    assert_eq!(note_link(&format!("goby://note/{id}#h1")), Some((id.into(), Some("h1".into()))));
    assert_eq!(note_link(&format!("Goby://note/{id}")), Some((id.into(), None)));
    assert_eq!(note_link("goby://note/"), None);
    assert_eq!(note_link("https://example.com"), None);
}
