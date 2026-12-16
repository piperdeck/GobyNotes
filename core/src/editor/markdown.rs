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
    /// The title of the note a `stickler://note/<id>` link goes to, if there is one.
    pub note_title: &'a dyn Fn(&str) -> Option<String>,
}

/// A stamp in the default ISO format, in UTC (as the conformance tests write them).
pub fn iso_stamp_text(stamp: &Note) -> String {
    let date = stamp.get("date").and_then(Json::as_str).and_then(crate::note::parse_iso_date).unwrap_or(0);
    let iso = crate::note::iso_date(date);
    let text = if stamp.get("kind").and_then(Json::as_str) == Some("today") { iso[..10].to_string() } else { format!("{} {}", &iso[..10], &iso[11..16]) };
    format!("[{text}]")
}

const WIDGET_KINDS: [&str; 8] = ["sum", "count", "math", "end", "hr", "paste", "numlist", "toc"];

fn s<'a>(o: &'a Note, key: &str) -> &'a str { o.get(key).and_then(Json::as_str).unwrap_or("") }

/// A widget as text: its name (`:sum`), with an arrow when it doesn't look its kind's default way; `---` for a rule.
pub fn widget_text(w: &Note, wc: char) -> String {
    let kind = w.get("kind").and_then(Json::as_str).unwrap_or("?");
    if kind == "hr" { return "---".into(); }
    if !WIDGET_KINDS.contains(&kind) { return format!("{wc}{kind}"); }
    let has_direction = !matches!(kind, "end" | "hr" | "numlist" | "toc");
    let default = if has_direction && kind != "paste" { "both" } else { "down" };
    let direction = w.get("direction").and_then(Json::as_str).unwrap_or(default);
    let arrow = match direction { "up" => "↑", "left" => "←", "right" => "→", "both" => "↕", _ => "↓" };
    if has_direction && direction != default { format!("{wc}{kind} {arrow}") } else { format!("{wc}{kind}") }
}

/// Where a link to a note goes: `stickler://note/<id>`, or a heading in it, `…#<anchor>`.
fn note_link(url: &str) -> Option<(String, Option<String>)> {
    let prefix = "stickler://note/";
    if url.len() <= prefix.len() || !url[..prefix.len()].eq_ignore_ascii_case(prefix) { return None; }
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
