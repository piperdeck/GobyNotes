//! HTML from another app, read as what `Input::PasteRich` takes: text with its formatting, links as objects, and the
//! rest (headings, lists, quotes, tables) written as Markdown, which pasting makes structure of.
//! shortcut: pictures are left out, and a list item's further paragraphs become lines of their own; read them when someone misses them.
use crate::note::Note;
use fancy_regex::Regex;
use serde_json::json;

pub(crate) fn found(pattern: &Regex, text: &str) -> Option<String> { let c = pattern.captures(text).ok()??; (1..c.len()).find_map(|n| c.get(n)).map(|m| m.as_str().to_string()) }
/// A tag's attribute, in quotes or without.
pub(crate) fn attribute(tag: &str, name: &str) -> Option<String> { found(&Regex::new(&format!(r#"(?i)\s{name}\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'>]+))"#)).ok()?, tag) }

/// The characters a page's text names: the few that titles use, and any by number.
pub(crate) fn unescaped(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let named = rest.find(';').filter(|end| *end < 12).and_then(|end| {
            let name = &rest[1..end];
            let c = match name {
                "amp" => '&', "lt" => '<', "gt" => '>', "quot" => '"', "apos" => '\'', "nbsp" => ' ', "ndash" => '–', "mdash" => '—', "hellip" => '…', "middot" => '·', "bull" => '•', "raquo" => '»', "laquo" => '«',
                "lsquo" => '‘', "rsquo" => '’', "ldquo" => '“', "rdquo" => '”', "copy" => '©', "reg" => '®', "trade" => '™', "eacute" => 'é',
                _ => { let n = name.strip_prefix('#')?; char::from_u32(match n.strip_prefix(['x', 'X']) { Some(hex) => u32::from_str_radix(hex, 16).ok()?, None => n.parse().ok()? })? }
            };
            Some((c, end + 1))
        });
        match named { Some((c, end)) => { out.push(c); rest = &rest[end..]; } None => { out.push('&'); rest = &rest[1..]; } }
    }
    out + rest
}

/// Formatting, and what a part of the page is in.
#[derive(Clone, Default)]
struct Within { tag: String, bold: bool, italic: bool, strike: bool, ink: Option<&'static str>, code: bool, pre: bool, link: Option<usize>, hidden: bool, list: Option<bool>, depth: usize, quotes: usize }

#[derive(Default)]
struct Reading {
    out: Vec<u16>,
    marks: Vec<(String, usize, usize)>,
    links: Vec<(usize, String, String)>,
    /// A line break is due before more text; a space was seen, and there's text before it on the line.
    broken: bool, space: bool, started: bool,
    /// Items numbered so far in each open list.
    counts: Vec<usize>,
    /// The mark that goes before the line's text.
    mark: Option<String>,
    link: Option<(String, String)>,
    /// A table's rows, while in one: its cells are read as text.
    table: Option<Vec<Vec<String>>>,
}

const BLOCKS: [&str; 27] = ["p", "div", "h1", "h2", "h3", "h4", "h5", "h6", "ul", "ol", "li", "blockquote", "pre", "table", "tr", "section", "article", "header", "footer", "main", "nav", "aside", "figure", "dl", "dt", "dd", "hr"];
const EMPTY: [&str; 8] = ["br", "img", "hr", "input", "meta", "link", "col", "wbr"];

/// The highlighter's color nearest to a background, if it's a color at all (white and grays aren't).
fn ink(style: &str) -> Option<&'static str> {
    let value = style.split(';').filter_map(|p| p.split_once(':')).find(|(k, _)| matches!(k.trim(), "background-color" | "background"))?.1.trim();
    let (r, g, b) = if let Some(hex) = value.strip_prefix('#').filter(|h| h.len() == 6 && h.is_ascii()) { let n = |at: usize| i32::from_str_radix(&hex[at..at + 2], 16).ok(); (n(0)?, n(2)?, n(4)?) }
        else if let Some(rest) = value.strip_prefix("rgb") { let mut all = rest.trim_start_matches('a').trim_start_matches('(').split([',', ' ', ')', '/']).filter(|p| !p.is_empty()).map(|p| p.parse::<f32>().ok()); let mut n = || Some(all.next()?? as i32); let c = (n()?, n()?, n()?); if all.next().flatten() == Some(0.0) { return None; } c }
        else { return match value { "yellow" => Some("yellow"), "lime" | "lightgreen" => Some("green"), "cyan" | "aqua" | "lightblue" => Some("blue"), "pink" => Some("pink"), _ => None } };
    if r.max(g).max(b) - r.min(g).min(b) < 24 { return None; }
    [("yellow", (255, 239, 138)), ("green", (201, 242, 192)), ("blue", (205, 227, 255)), ("pink", (255, 211, 226)), ("purple", (230, 215, 255))].into_iter()
        .min_by_key(|(_, c)| (c.0 - r).pow(2) + (c.1 - g).pow(2) + (c.2 - b).pow(2)).map(|c| c.0)
}

impl Reading {
    fn put(&mut self, text: &str) { self.out.extend(text.encode_utf16()); }
    fn line(&mut self) { if self.started { self.broken = true; } self.space = false; }
    /// Starts the line's text, after what's due before it.
    fn start(&mut self, w: &Within) {
        if self.broken { self.put("\n"); (self.broken, self.started) = (false, false); }
        if self.started { if self.space { self.put(" "); } self.space = false; return; }
        self.space = false;
        self.started = true;
        self.put(&"\t".repeat(w.depth.saturating_sub(1)));
        let mark = self.mark.take().unwrap_or_default();
        self.put(&"> ".repeat(w.quotes));
        self.put(&mark);
    }
    fn text(&mut self, text: &str, w: &Within) {
        if w.hidden { return; }
        if let Some(rows) = &mut self.table { if let Some(cell) = rows.last_mut().and_then(|r| r.last_mut()) { cell.push_str(text); } return; }
        if let Some(link) = &mut self.link { link.1.push_str(text); return; }
        for (n, part) in text.split(if w.pre { '\n' } else { '\0' }).enumerate() {
            if n > 0 { if !self.started { self.start(w); } self.broken = true; }
            let mut words = String::new();
            let mut space = false;
            for c in part.chars() {
                if !w.pre && c.is_whitespace() && c != '\u{A0}' { space = true; continue; }
                if space && !words.is_empty() { words.push(' '); }
                if space && words.is_empty() { self.space = true; }
                space = false;
                words.push(if c == '\u{A0}' { ' ' } else { c });
            }
            if words.is_empty() { self.space |= space; continue; }
            self.start(w);
            let from = self.out.len();
            self.put(&words);
            self.space = space;
            self.mark_from(from, w);
        }
    }
    fn mark_from(&mut self, from: usize, w: &Within) {
        let to = self.out.len();
        let mut add = |kind: &str| match self.marks.iter_mut().rev().find(|m| m.0 == kind) {
            // (Words apart by a space both have are one piece.)
            Some(m) if m.2 == from || (m.2 + 1 == from && self.out[m.2] == 0x20) => m.2 = to,
            _ => self.marks.push((kind.into(), from, to)),
        };
        if w.bold { add("bold"); }
        if w.italic { add("italic"); }
        if w.strike { add("strikethrough"); }
        if let Some(c) = w.ink { add(&format!("highlight-{c}")); }
    }
    fn end_link(&mut self, w: &Within) {
        let Some((url, title)) = self.link.take() else { return };
        let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
        if title.is_empty() { return; }
        self.start(w);
        let from = self.out.len();
        self.links.push((from, url, title));
        self.out.push(0xFFFC);
        self.mark_from(from, w);
    }
    fn end_table(&mut self, w: &Within) {
        let Some(mut rows) = self.table.take() else { return };
        rows.retain(|r| !r.is_empty());
        let wide = rows.iter().map(Vec::len).max().unwrap_or(0);
        if wide == 0 { return; }
        let clean = |c: &str| c.split('\u{2028}').map(|p| p.split_whitespace().collect::<Vec<_>>().join(" ")).collect::<Vec<_>>().join("<br>").replace('|', "\\|");
        for (n, mut row) in rows.into_iter().enumerate() {
            row.resize(wide, String::new());
            self.line();
            self.start(w);
            self.put(&format!("| {} |", row.iter().map(|c| clean(c)).collect::<Vec<_>>().join(" | ")));
            if n == 0 { self.line(); self.start(w); self.put(&format!("|{}", " --- |".repeat(wide))); }
        }
        self.line();
    }
}

/// Where a tag ends: past any `>` in its attributes.
fn tag_end(html: &str) -> Option<usize> {
    let mut quote = None;
    html.char_indices().find_map(|(at, c)| match (quote, c) {
        (Some(q), c) => { if c == q { quote = None; } None }
        (None, '"' | '\'') => { quote = Some(c); None }
        (None, '>') => Some(at),
        _ => None,
    })
}

/// None: there's nothing in it that plain text wouldn't say as well.
pub fn read(html: &str) -> Option<Note> {
    let (mut r, mut open, mut rest, mut rich) = (Reading::default(), vec![Within::default()], html, false);
    while !rest.is_empty() {
        let w = open.last().unwrap().clone();
        let Some(at) = rest.find('<') else { r.text(&unescaped(rest), &w); break };
        if at > 0 { r.text(&unescaped(&rest[..at]), &w); rest = &rest[at..]; }
        if rest.starts_with("<!--") { rest = rest.find("-->").map_or("", |e| &rest[e + 3..]); continue; }
        if !rest[1..].starts_with(|c: char| c.is_ascii_alphabetic() || matches!(c, '/' | '!' | '?')) { r.text("<", &w); rest = &rest[1..]; continue; }
        let Some(end) = tag_end(rest) else { break };
        let tag = &rest[..=end];
        rest = &rest[end + 1..];
        let closing = tag.starts_with("</");
        let name: String = tag[if closing { 2 } else { 1 }..].chars().take_while(|c| c.is_ascii_alphanumeric()).collect::<String>().to_lowercase();
        // (Word's own tags, `o:p`, and declarations.)
        if name.is_empty() || tag[1..].contains(':') && tag[1..].chars().take_while(|c| !c.is_whitespace() && *c != '>').any(|c| c == ':') { continue; }
        if matches!(name.as_str(), "script" | "style" | "title" | "template") && !closing {
            let close = format!("</{name}");
            rest = rest.to_ascii_lowercase().find(&close).map_or("", |e| &rest[e..]);
            continue;
        }
        let block = BLOCKS.contains(&name.as_str());
        if closing {
            if name == "a" { r.end_link(&w); }
            if name == "table" { r.end_table(&w); }
            if matches!(name.as_str(), "ul" | "ol") { r.counts.pop(); }
            if let Some(k) = open.iter().rposition(|o| o.tag == name) { open.truncate(k.max(1)); }
            if block && r.table.is_none() { r.line(); if name == "li" { r.mark = None; } }
            continue;
        }
        if r.table.is_some() {
            match name.as_str() { "tr" => r.table.as_mut().unwrap().push(vec![]), "td" | "th" => { let t = r.table.as_mut().unwrap(); if t.is_empty() { t.push(vec![]); } t.last_mut().unwrap().push(String::new()); } "br" | "p" | "div" => { let cell = r.table.as_mut().unwrap().last_mut().and_then(|row| row.last_mut()); if let Some(c) = cell.filter(|c| !c.trim().is_empty()) { c.push('\u{2028}'); } } _ => {} }
            continue;
        }
        if name == "br" { if !r.started || r.broken { r.start(&w); } r.broken = true; continue; }
        if block { r.line(); }
        if name == "hr" { rich = true; r.start(&w); r.put("---"); r.line(); continue; }
        if EMPTY.contains(&name.as_str()) { continue; }
        let mut now = Within { tag: name.clone(), ..w.clone() };
        let style = attribute(tag, "style").unwrap_or_default().to_lowercase().replace(' ', "");
        match name.as_str() {
            "b" | "strong" => now.bold = !style.contains("font-weight:normal") && !style.contains("font-weight:400"),
            "i" | "em" | "cite" => now.italic = true,
            "s" | "del" | "strike" => now.strike = true,
            "mark" => now.ink = Some("yellow"),
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => { r.mark = Some(format!("{} ", "#".repeat(name.as_bytes()[1] as usize - 48))); rich = true; }
            "ul" | "ol" => { now.list = Some(name == "ol"); now.depth += 1; r.counts.push(attribute(tag, "start").and_then(|n| n.parse::<usize>().ok()).map_or(0, |n| n.saturating_sub(1))); rich = true; }
            "li" => {
                let n = r.counts.last_mut().map(|n| { *n += 1; *n }).unwrap_or(1);
                r.mark = Some(if now.list == Some(true) { format!("{n}. ") } else { "- ".into() });
            }
            "blockquote" => { now.quotes += 1; rich = true; }
            "pre" => now.pre = true,
            "table" => { rich = true; r.table = Some(vec![]); }
            "a" => if let Some(url) = attribute(tag, "href").map(|u| unescaped(&u)).filter(|u| ["http:", "https:", "mailto:", "goby:", "stickler:"].iter().any(|s| u.to_lowercase().starts_with(s))) { rich = true; r.link = Some((url, String::new())); },
            _ => {}
        }
        let says = |all: &[&str]| all.iter().any(|s| style.contains(s));
        if says(&["font-weight:bold", "font-weight:6", "font-weight:7", "font-weight:8", "font-weight:9"]) { now.bold = true; }
        if says(&["font-weight:normal", "font-weight:400"]) { now.bold = false; }
        if says(&["font-style:italic"]) { now.italic = true; }
        if says(&["line-through"]) { now.strike = true; }
        if says(&["white-space:pre"]) { now.pre = true; }
        if says(&["display:none"]) { now.hidden = true; }
        if !block && !matches!(name.as_str(), "body" | "html") && let Some(c) = ink(&style) { now.ink = Some(c); }
        // A heading's or a header cell's bold is only how it looks.
        if name.starts_with('h') && name.len() == 2 { now.bold = false; }
        open.push(now);
    }
    if r.link.is_some() { let w = open.last().unwrap().clone(); r.end_link(&w); }
    if r.table.is_some() { r.end_table(&Within::default()); }
    if !rich && r.marks.is_empty() { return None; }
    let mut note = json!({"text": String::from_utf16_lossy(&r.out)});
    for kind in ["bold", "italic", "strikethrough"] {
        let all: Vec<_> = r.marks.iter().filter(|m| m.0 == kind).map(|m| json!([m.1, m.2 - m.1])).collect();
        if !all.is_empty() { note[kind] = all.into(); }
    }
    let inks: Vec<_> = r.marks.iter().filter_map(|m| Some(json!([m.1, m.2 - m.1, m.0.strip_prefix("highlight-")?]))).collect();
    if !inks.is_empty() { note["highlights"] = inks.into(); }
    if !r.links.is_empty() { note["links"] = r.links.iter().map(|(at, url, title)| json!({"location": at, "url": url, "title": title})).collect(); }
    note.as_object().cloned()
}

/// The part of Windows' `HTML Format` that was copied.
pub fn copied_part(format: &str) -> &str {
    let at = |key: &str| format.split(key).nth(1)?.split(|c: char| !c.is_ascii_digit()).next()?.parse::<usize>().ok();
    match (at("StartFragment:"), at("EndFragment:")) { (Some(a), Some(b)) if a <= b => format.get(a..b).unwrap_or(format), _ => format }
}
/// HTML as Windows' `HTML Format` has it.
pub fn as_format(html: &str) -> String {
    const HEAD: usize = 105;
    let (before, after) = ("<html><body>\r\n<!--StartFragment-->", "<!--EndFragment-->\r\n</body></html>");
    let start = HEAD + before.len();
    let end = start + html.len();
    format!("Version:0.9\r\nStartHTML:{HEAD:010}\r\nEndHTML:{:010}\r\nStartFragment:{start:010}\r\nEndFragment:{end:010}\r\n{before}{html}{after}", end + after.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::{Editor, Input, content::Content};
    use crate::parse::Span;

    fn pasted(html: &str) -> serde_json::Value {
        let mut ed = Editor::new(Content::plain(""), Default::default());
        ed.input(Input::PasteRich { note: read(html).expect("nothing in it"), plain: None }, &[Span::new(0, 0)]);
        ed.content.to_note().into()
    }

    #[test]
    fn pages_become_notes() {
        let n = pasted("<meta charset='utf-8'><h2>Plans</h2>\n<p>Some <b>bold  words</b> &amp; <a href=\"https://a.example/?x=1&amp;y=2\">a <i>link</i></a>.</p><ul><li>one<ul><li><p>two</p></li></ul></li><li>three</li></ul><ol start=3><li>c</li><li>d</li></ol><blockquote><p>said</p></blockquote><hr><p>last<br>line</p>");
        assert_eq!(n["text"], "Plans\nSome bold words & \u{FFFC}.\none\n\ttwo\nthree\nc\nd\nsaid\n\u{FFFC}\nlast\nline");
        assert_eq!(n["bold"], json!([[11, 10]]));
        assert_eq!((&n["links"][0]["url"], &n["links"][0]["title"]), (&json!("https://a.example/?x=1&y=2"), &json!("a link")));
        let styles: Vec<_> = n["styles"].as_array().unwrap().iter().map(|s| (s["line"].as_u64().unwrap(), s["style"].as_str().unwrap().to_string())).collect();
        assert_eq!(styles, [(0, "heading"), (2, "bullet"), (3, "bullet"), (4, "bullet"), (5, "numbered"), (6, "numbered"), (7, "quote")].map(|(l, s)| (l, s.to_string())));
    }

    #[test]
    fn tables_highlights_and_odd_pages() {
        let n = pasted("<table><tr><th>a</th><th>b|c</th></tr><tr><td>1<br>2</td></tr></table>");
        assert_eq!((n["tables"][0]["cells"][0][1].as_str(), n["tables"][0]["cells"].as_array().unwrap().len()), (Some("b|c"), 2));
        let n = pasted("<span style='background-color: rgb(255, 255, 0)'>lit</span> <span style=\"font-weight:700\">x</span><span style='background:#ffffff'>no</span>");
        assert_eq!((&n["text"], &n["highlights"], &n["bold"]), (&json!("lit xno"), &json!([[0, 3, "yellow"]]), &json!([[4, 1]])));
        // Google Docs wraps everything in a bold that isn't; Word has tags of its own.
        let n = pasted("<b style=\"font-weight:normal;\"><p>one <i>two</i><o:p></o:p></p></b><style>p > a { }</style><!-- <b>no</b> -->");
        assert_eq!((&n["text"], &n["bold"], &n["italic"]), (&json!("one two"), &json!([]), &json!([[4, 3]])));
        assert!(read("<div>just</div><div>text</div>").is_none());
        assert_eq!(pasted("<i>a</i> < b <").get("text"), Some(&json!("a < b <")));
        for broken in ["<b>x<a href='https://a.example'>y", "<table><td>z", "<", "<a href=\"", "</b></ul></table><i>q</i>", "<ul><li><b></b></li></ul>"] { let _ = read(broken); }
    }

    #[test]
    fn windows_format() {
        let whole = as_format("<b>é</b>");
        assert_eq!(copied_part(&whole), "<b>é</b>");
        let at = |key: &str| whole.split(key).nth(1).unwrap()[..10].parse::<usize>().unwrap();
        assert!(whole[at("StartHTML:")..].starts_with("<html>") && at("EndHTML:") == whole.len());
        assert_eq!(copied_part("StartFragment:99 EndFragment:9"), "StartFragment:99 EndFragment:9");
    }
}
