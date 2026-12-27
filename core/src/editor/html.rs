//! A note's content as HTML (specs/features/export.md): what each part of it is, with how it looks left to the
//! stylesheets in `styles/` (Goby's own, `export.css`, then the person's, which starts as `export-user.css` and says at
//! its top how the HTML is put together). A port of the Mac's `NoteHTML`. Copying gives other apps the same (`fragment`).

use super::content::{Content, LINE_BREAK, OBJECT, Placed};
use super::ffi::structure;
use super::headings::{Heading, headings, resolve};
use super::{Editor, Table};
use crate::display::LinkTarget;
use crate::note::Note;
use crate::open_note::{NumberedItem, WidgetDisplay};
use crate::parse::{Span, code_parser};
use serde_json::Value as Json;
use std::collections::HashMap;

pub const STYLES: &str = include_str!("../../styles/export.css");
pub const USER_STYLES: &str = include_str!("../../styles/export-user.css");

/// A picture to put in the page: its type (`image/png`), its bytes in base64, and its size.
pub struct Picture { pub kind: String, pub data: String, pub width: u32, pub height: u32 }

/// What the front end knows that the note doesn't.
pub struct HtmlOptions<'a> {
    pub note_id: String,
    /// What a link's chip shows, and a stamp's (without brackets).
    pub shown: &'a dyn Fn(&Placed) -> String,
    /// The part of an image that's shown.
    pub picture: &'a dyn Fn(&Note) -> Option<Picture>,
    /// For other apps, which don't have the stylesheets: what those would show is written out.
    pub bare: bool,
}

pub fn escape(text: &str) -> String { text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;") }
fn s<'a>(o: &'a Note, key: &str) -> &'a str { o.get(key).and_then(Json::as_str).unwrap_or("") }
fn string(text: &[u16]) -> String { String::from_utf16_lossy(text) }

/// The note as a page that stands alone, with the stylesheets in it, in order. `color` is the note's (`#RRGGBB`); `keys`
/// its own keys (its title, color and font).
pub fn document(ed: &Editor, keys: &Note, title: &str, language: &str, color: &str, styles: &[&str], o: &HtmlOptions) -> String {
    let mut out = format!("<!DOCTYPE html>\n<html lang=\"{}\" style=\"--note-color: {};\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"generator\" content=\"Goby\">\n<title>{}</title>\n", escape(language), escape(color), escape(if title.is_empty() { "Note" } else { title }));
    for (n, css) in styles.iter().enumerate() {
        let id = if n == 0 { "goby".into() } else { format!("user-{n}") };
        out += &format!("<style id=\"{id}\">\n{}\n</style>\n", css.replace("</style", "<\\/style"));
    }
    let or = |key: &str, or: &str| escape(if s(keys, key).is_empty() { or } else { s(keys, key) });
    out += &format!("</head>\n<body>\n<article class=\"note\" data-color=\"{}\" data-font=\"{}\">\n", or("color", "yellow"), or("font", "sans"));
    let custom = s(keys, "customTitle").trim();
    if !custom.is_empty() { out += &format!("<header class=\"note-title\">{}</header>\n", escape(custom)); }
    out + &body(ed, o) + "</article>\n</body>\n</html>\n"
}
/// What the note holds.
pub fn body(ed: &Editor, o: &HtmlOptions) -> String {
    let page = Page::new(ed, o);
    page.blocks(&page.read(), -1)
}
/// What's copied, for other apps (`bare`).
pub fn fragment(c: &Content, settings: &super::Settings, o: &HtmlOptions) -> String {
    let ed = Editor::new(c.clone(), settings.clone());
    // One line's text goes into the line it's pasted in.
    let is_line = c.line_count() == 1 && c.lines[0].name() == "body" && !c.objects.values().any(|x| matches!(x.list.as_str(), "tables" | "widgets" | "images"));
    if is_line { Page::new(&ed, o).inline(Span::new(0, c.text.len())) } else { body(&ed, o) }
}

/// A line, or lines that go together: a code block's from fence to fence, or a run of quotes.
struct Block { kind: Kind, first: usize, last: usize, indent: usize }
#[derive(Clone, Copy, PartialEq)]
enum Kind { Blank, Text, Item(&'static str), Code, Quote }

struct Page<'a> { ed: &'a Editor, c: &'a Content, o: &'a HtmlOptions<'a>, headings: Vec<Heading>, numbers: HashMap<usize, NumberedItem>, widgets: HashMap<usize, WidgetDisplay>, answers: HashMap<usize, String> }

impl<'a> Page<'a> {
    fn new(ed: &'a Editor, o: &'a HtmlOptions<'a>) -> Page<'a> {
        let now = structure(ed, &|x| (o.shown)(x));
        Page {
            ed, c: &ed.content, o,
            headings: headings(&ed.content, &|x| matches!(x.list.as_str(), "links" | "stamps").then(|| (o.shown)(x))),
            numbers: now.numbers.into_iter().map(|n| (n.location as usize, n)).collect(),
            widgets: now.widgets.into_iter().map(|w| (w.location as usize, w)).collect(),
            answers: ed.math().answers.into_iter().map(|a| (a.location, a.text)).collect(),
        }
    }
    fn text(&self, k: usize) -> Span { let a = self.c.content_start(k); Span::new(a, self.c.end(k) - a) }

    fn read(&self) -> Vec<Block> {
        let (c, fenced) = (self.c, self.c.fenced_blocks());
        let (mut out, mut k) = (vec![], 0);
        while k < c.line_count() {
            let (mut last, mut indent) = (k, c.indent(k));
            let kind = if let Some((_, end)) = fenced.iter().find(|b| b.0 == k) { last = *end; Kind::Code } else {
                match c.lines[k].name() {
                    "quote" => {
                        while last + 1 < c.line_count() && c.lines[last + 1].name() == "quote" { last += 1; }
                        indent = (k..=last).map(|l| c.indent(l)).min().unwrap_or(0);
                        Kind::Quote
                    }
                    "bullet" | "checklist" => Kind::Item("ul"),
                    "numbered" => Kind::Item("ol"),
                    _ if string(&c.text[self.text(k).location..c.end(k)]).trim().is_empty() => Kind::Blank,
                    _ => Kind::Text,
                }
            };
            out.push(Block { kind, first: k, last, indent });
            k = last + 1;
        }
        out
    }

    /// Blocks under one indented `parent` (-1 at the top). Each holds those after it that are indented further, up to the
    /// next that isn't, and list items of one kind next to each other share a list.
    fn blocks(&self, all: &[Block], parent: i64) -> String {
        let (mut out, mut open, mut i) = (String::new(), None, 0);
        while i < all.len() {
            let b = &all[i];
            let mut j = i + 1;
            while j < all.len() && all[j].kind != Kind::Blank && all[j].indent > b.indent { j += 1; }
            let inside = &all[i + 1..j];
            let extra = b.indent as i64 - parent - 1;
            let indent = if extra > 0 { format!(" data-indent=\"{extra}\" style=\"--indent: {extra};\"") } else { String::new() };
            let list = match b.kind { Kind::Item(l) => Some(l), _ => None };
            if open != list { if let Some(was) = open { out += &format!("</{was}>\n"); } }
            match list {
                Some(l) => {
                    if open != list { out += &format!("<{l} class=\"list{}\"{indent}>\n", if l == "ol" { " numbered" } else { "" }); }
                    out += &self.item(b.first);
                    if !inside.is_empty() { out.push('\n'); out += &self.blocks(inside, b.indent as i64); }
                    out += "</li>\n";
                }
                None => {
                    out += &self.element(b, extra, &indent);
                    if !inside.is_empty() && b.kind != Kind::Blank { out += &format!("<div class=\"indented\">\n{}</div>\n", self.blocks(inside, b.indent as i64)); }
                    else if !inside.is_empty() { out += &self.blocks(inside, parent); }
                }
            }
            open = list;
            i = j;
        }
        if let Some(l) = open { out += &format!("</{l}>\n"); }
        out
    }

    fn item(&self, k: usize) -> String {
        let text = self.inline(self.text(k));
        match self.c.lines[k].name() {
            "checklist" => {
                let checked = self.c.lines[k].style.as_ref().and_then(|s| s.get("checked")) == Some(&Json::Bool(true));
                if self.o.bare { return format!("<li style=\"list-style-type:none\">{} {text}", if checked { "☑" } else { "☐" }); }
                format!("<li class=\"task{}\"><span class=\"checkbox\" aria-hidden=\"true\"></span><span class=\"task-text\">{text}</span>", if checked { " checked" } else { "" })
            }
            "numbered" => {
                let n = self.numbers.get(&self.c.start(k));
                let (number, label) = n.map_or((1, "1.".into()), |n| (n.number, n.label.clone()));
                if self.o.bare { return format!("<li value=\"{number}\">{text}"); }
                let shape = n.map(|n| n.format.punctuation.as_str()).filter(|p| matches!(*p, "circle" | "square")).map_or(String::new(), |p| format!(" {p}"));
                format!("<li class=\"numbered-item\" value=\"{number}\"><span class=\"marker{shape}\">{}</span><span class=\"item-text\">{text}</span>", escape(&label))
            }
            _ => format!("<li class=\"bullet\">{text}"),
        }
    }

    fn element(&self, b: &Block, extra: i64, indent: &str) -> String {
        let at = self.text(b.first);
        match b.kind {
            Kind::Blank | Kind::Item(_) => String::new(),
            Kind::Code => self.code(b, indent),
            Kind::Quote => self.quote(b.first, b.last, b.indent, indent),
            Kind::Text => {
                if at.length == 1 && let Some(o) = self.c.objects.get(&at.location) {
                    match o.list.as_str() {
                        "tables" => if let Some(t) = self.ed.table(at.location) { return self.table(&t, indent); }
                        "widgets" => return self.widget(o, at.location, indent),
                        "images" => return self.figure(&o.json, extra),
                        "checklist" if s(&o.json, "kind") == "done" => return format!("<p class=\"done-header\"{indent}>Done</p>\n"),
                        _ => {}
                    }
                }
                let (level, text) = (self.c.lines[b.first].heading(), self.inline(at));
                if level == 0 { return format!("<p{indent}>{text}</p>\n"); }
                let id = self.headings.iter().find(|h| h.location == self.c.start(b.first)).map_or(String::new(), |h| format!(" id=\"{}\"", escape(&h.slug)));
                format!("<h{level}{id}{indent}>{text}</h{level}>\n")
            }
        }
    }
    fn code(&self, b: &Block, indent: &str) -> String {
        let c = self.c;
        let fence = string(&c.text[self.text(b.first).location..c.end(b.first)]);
        let language = escape(fence.trim_start_matches('`').trim());
        // Lines keep any indentation beyond the fence's.
        let lines: Vec<String> = (b.first + 1..b.last).map(|k| self.plain(c.start(k) + c.indent(k).min(c.indent(b.first)), c.end(k))).collect();
        let lines = lines.join("\n");
        let (data, class) = if language.is_empty() { (String::new(), String::new()) } else { (format!(" data-language=\"{language}\""), format!(" class=\"language-{language}\"")) };
        format!("<pre class=\"code-block\"{data}{indent}><code{class}>{lines}</code></pre>\n")
    }
    /// A line indented deeper than the quote it's in is quoted inside it.
    fn quote(&self, first: usize, last: usize, level: usize, indent: &str) -> String {
        let (mut out, mut k) = (format!("<blockquote{indent}>\n"), first);
        while k <= last {
            if self.c.indent(k) > level {
                let from = k;
                while k <= last && self.c.indent(k) > level { k += 1; }
                out += &self.quote(from, k - 1, level + 1, "");
            } else {
                if self.text(k).length > 0 { out += &format!("<p>{}</p>\n", self.inline(self.text(k))); }
                k += 1;
            }
        }
        out + "</blockquote>\n"
    }
    fn table(&self, t: &Table, indent: &str) -> String {
        let mut out = format!("<table class=\"table\"{indent}>\n");
        for (r, row) in t.cells.iter().enumerate() {
            out += match r { 0 => "<thead>\n", 1 => "<tbody>\n", _ => "" };
            out += "<tr>";
            let tag = if r == 0 { "th" } else { "td" };
            for cell in row {
                let name = cell.style.as_ref().map_or("", |x| s(x, "style"));
                let text = || { let ed = Editor::new(cell.content(), self.ed.settings.clone()); Page::new(&ed, self.o).inline(Span::new(0, ed.content.text.len())) };
                out += &match (&cell.image, name) {
                    (Some(i), _) => format!("<{tag}>{}", self.image(i, " class=\"cell-image\"")),
                    (_, "checklist") if !self.o.bare => format!("<{tag} class=\"task{}\"><span class=\"checkbox\" aria-hidden=\"true\"></span><span class=\"task-text\">{}</span>", if cell.style.as_ref().and_then(|x| x.get("checked")) == Some(&Json::Bool(true)) { " checked" } else { "" }, text()),
                    (_, "heading") => format!("<{tag}><strong>{}</strong>", text()),
                    _ => format!("<{tag}>{}", text()),
                };
                out += &format!("</{tag}>");
            }
            out += "</tr>\n";
            if r == 0 { out += "</thead>\n"; }
        }
        if t.cells.len() > 1 { out += "</tbody>\n"; }
        out + "</table>\n"
    }
    fn widget(&self, o: &Placed, at: usize, indent: &str) -> String {
        let shown = self.widgets.get(&at);
        let kind = shown.map_or(s(&o.json, "kind"), |w| &w.kind);
        let direction = shown.and_then(|w| w.direction.clone()).unwrap_or("down".into());
        let attributes = format!("class=\"widget {}\" data-direction=\"{direction}\"{indent}", if shown.is_some_and(|w| w.known) { kind } else { "unknown" });
        let value = escape(shown.map(|w| w.value.as_str()).filter(|v| !v.is_empty()).unwrap_or("0"));
        match kind {
            "hr" => format!("<hr{indent}>\n"),
            "sum" => format!("<div {attributes}><span class=\"label\">Sum</span> <span class=\"value\">{value}</span></div>\n"),
            "count" => format!("<div {attributes}><span class=\"label\">Count</span> <span class=\"unit\">{}</span> <span class=\"value\">{value}</span></div>\n", escape(shown.map_or("", |w| &w.detail))),
            "math" | "paste" | "end" => format!("<div {attributes}><span class=\"label\">{}</span></div>\n", match kind { "math" => "Math", "paste" => "Paste", _ => "end" }),
            "numlist" => String::new(),
            "toc" => {
                let least = self.headings.iter().map(|h| h.level).min().unwrap_or(1);
                let rows: String = self.headings.iter().map(|h| format!("<li class=\"level-{}\"><a href=\"#{}\">{}</a></li>\n", h.level - least + 1, escape(&h.slug), escape(&h.text))).collect();
                format!("<nav {attributes}><ul>\n{rows}</ul></nav>\n")
            }
            "checklist" => {
                let ed = Editor::new(super::checklist_widget::content_in(o), self.ed.settings.clone());
                format!("<div class=\"widget checklist\"{indent}>\n{}</div>\n", body(&ed, self.o))
            }
            _ => format!("<div {attributes}><span class=\"label\">Unknown Widget: {}</span></div>\n", escape(kind)),
        }
    }
    fn figure(&self, i: &Note, extra: i64) -> String {
        let mut style = vec![];
        if extra > 0 { style.push(format!("--indent: {extra};")); }
        if let Some(w) = i.get("maxWidth").and_then(Json::as_f64) { style.push(format!("--max-width: {}px;", w.round())); }
        let style = if style.is_empty() { String::new() } else { format!(" style=\"{}\"", style.join(" ")) };
        let data = if extra > 0 { format!(" data-indent=\"{extra}\"") } else { String::new() };
        format!("<figure class=\"image {}\"{data}{style}>{}</figure>\n", escape(if s(i, "alignment").is_empty() { "left" } else { s(i, "alignment") }), self.image(i, ""))
    }
    fn image(&self, i: &Note, class: &str) -> String {
        let Some(p) = (self.o.picture)(i) else { return format!("<span{class} data-missing=\"true\"></span>") };
        let behind = if s(i, "background").is_empty() { String::new() } else { format!(" data-background=\"{}\"", escape(s(i, "background"))) };
        format!("<img{class}{behind} alt=\"\" width=\"{}\" height=\"{}\" src=\"data:{};base64,{}\">", p.width, p.height, p.kind, p.data)
    }

    // MARK: Text

    /// Text as it is, for code: only what stands for something is spelled out.
    fn plain(&self, from: usize, to: usize) -> String {
        let (mut out, mut run) = (String::new(), from);
        for at in (from..to).filter(|at| self.c.text[*at] == OBJECT) {
            out += &string(&self.c.text[run..at]);
            if let Some(o) = self.c.objects.get(&at) { out += &self.spelled(o); }
            run = at + 1;
        }
        escape(&(out + &string(&self.c.text[run..to])))
    }
    fn spelled(&self, o: &Placed) -> String {
        match o.list.as_str() { "links" | "stamps" => (self.o.shown)(o), "tags" => format!("#{}", s(&o.json, "name")), "checklist" => if s(&o.json, "kind") == "done" { "Done".into() } else { s(&o.json, "text").into() }, _ => String::new() }
    }

    /// One line's text: its inline code, the web addresses written out in it, and the rest with its formatting.
    fn inline(&self, all: Span) -> String {
        let text = &self.c.text;
        let mut pieces: Vec<(Span, bool)> = code_parser::inline_spans(text, all).into_iter().map(|s| (s, true)).collect();
        pieces.extend(addresses(text, all).into_iter().filter(|u| !pieces.iter().any(|p| p.0.intersects(u))).map(|u| (u, false)).collect::<Vec<_>>());
        pieces.sort_by_key(|p| p.0.location);
        let (mut out, mut at) = (String::new(), all.location);
        for (p, is_code) in pieces {
            out += &self.formatted(at, p.location);
            if is_code {
                let whole = string(&text[p.location..p.end()]);
                let inner = whole.trim_matches('`');
                let inner = inner.strip_prefix(' ').and_then(|t| t.strip_suffix(' ')).filter(|t| !t.is_empty()).unwrap_or(inner);
                out += &format!("<code>{}</code>", escape(&inner.replace('\u{FFFC}', "")));
            } else { out += &format!("<a class=\"link url\" href=\"{}\">{}</a>", escape(&string(&text[p.location..p.end()])), self.formatted(p.location, p.end())); }
            at = p.end();
        }
        out + &self.formatted(at, all.end())
    }
    fn formatted(&self, from: usize, to: usize) -> String {
        let mut cuts = vec![from, to];
        for spans in self.c.marks.values() { for s in spans { cuts.extend([s.location, s.end()].into_iter().filter(|at| *at > from && *at < to)); } }
        cuts.sort();
        cuts.dedup();
        cuts.windows(2).map(|w| {
            let mut out = String::new();
            let mut run = w[0];
            for at in w[0]..w[1] {
                let (c, answer) = (self.c.text[at], self.answers.get(&at));
                if c != OBJECT && c != LINE_BREAK && answer.is_none() { continue; }
                out += &escape(&string(&self.c.text[run..at]));
                match c { OBJECT => if let Some(o) = self.c.objects.get(&at) { out += &self.object(o); }, LINE_BREAK => out += "<br>", c => out += &escape(&string(&[c])) }
                if let Some(a) = answer { out += &format!(" <span class=\"math-answer\">{}</span>", escape(a)); }
                run = at + 1;
            }
            out += &escape(&string(&self.c.text[run..w[1]]));
            if out.is_empty() { return out; }
            let kinds: Vec<&str> = self.c.marks.iter().filter(|(_, spans)| spans.iter().any(|s| s.contains(w[0]))).map(|(k, _)| k.as_str()).collect();
            for (kind, tag) in [("italic", "em"), ("bold", "strong"), ("strikethrough", "s")] { if kinds.contains(&kind) { out = format!("<{tag}>{out}</{tag}>"); } }
            if let Some(ink) = kinds.iter().find_map(|k| k.strip_prefix("highlight-")) {
                let shade = match ink { "green" => "#C9F2C0", "blue" => "#CDE3FF", "pink" => "#FFD3E2", "purple" => "#E6D7FF", _ => "#FFEF8A" };
                let style = if self.o.bare { format!(" style=\"background-color:{shade}\"") } else { String::new() };
                out = format!("<mark class=\"{}\"{style}>{out}</mark>", escape(ink));
            }
            out
        }).collect()
    }
    fn object(&self, o: &Placed) -> String {
        match o.list.as_str() {
            "links" => {
                let (url, title) = (s(&o.json, "url"), escape(&(self.o.shown)(o)));
                let to = LinkTarget::parse(url);
                // One to a heading here goes to it on the page.
                let here = to.as_ref().filter(|t| t.note.eq_ignore_ascii_case(&self.o.note_id)).and_then(|t| resolve(&self.headings, t.anchor.as_ref()?));
                if let Some(h) = here { return format!("<a class=\"link chip heading\" href=\"#{}\">{title}</a>", escape(&h.slug)); }
                let icon = s(&o.json, "icon");
                let icon = if to.is_none() && !icon.is_empty() { format!("<img class=\"icon\" alt=\"\" src=\"data:image/png;base64,{}\">", escape(icon)) } else { String::new() };
                format!("<a class=\"link chip {}\" href=\"{}\">{icon}{title}</a>", if to.is_some() { "note" } else { "web" }, escape(url))
            }
            "stamps" => {
                let (kind, date) = (s(&o.json, "kind"), s(&o.json, "date"));
                format!("<time class=\"stamp {}\" datetime=\"{}\">{}</time>", escape(kind), escape(if kind == "today" { date.get(..10).unwrap_or(date) } else { date }), escape(&(self.o.shown)(o)))
            }
            "images" => self.image(&o.json, " class=\"inline-image\""),
            "widgets" if s(&o.json, "kind") == "paste" => format!("<span class=\"widget paste\" data-direction=\"{}\"><span class=\"label\">Paste</span></span>", escape(if s(&o.json, "direction").is_empty() { "down" } else { s(&o.json, "direction") })),
            "widgets" => format!("<span class=\"widget {0}\">{0}</span>", escape(s(&o.json, "kind"))),
            "tags" => format!("<span class=\"tag\">#{}</span>", escape(s(&o.json, "name"))),
            _ => escape(&self.spelled(o)),
        }
    }
}

/// Web addresses written out in the text, without the punctuation after them.
fn addresses(text: &[u16], all: Span) -> Vec<Span> {
    let (mut out, mut at) = (vec![], all.location);
    let starts = |at: usize| ["https://", "http://"].iter().find(|p| p.encode_utf16().enumerate().all(|(n, c)| at + n < all.end() && text[at + n] | 0x20 == c | 0x20)).map(|p| p.len());
    while at < all.end() {
        let Some(n) = starts(at) else { at += 1; continue };
        let mut end = at + n;
        while end < all.end() && text[end] > 0x20 && ![OBJECT, LINE_BREAK, 0xA0, '<' as u16, '>' as u16, '"' as u16, '`' as u16].contains(&text[end]) { end += 1; }
        while end > at + n && ".,;:!?)'*".encode_utf16().any(|c| c == text[end - 1]) { end -= 1; }
        if end > at + n { out.push(Span::new(at, end - at)); }
        at = end.max(at + 1);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn made(note: Json, bare: bool) -> String {
        let ed = Editor::new(Content::from_note(note.as_object().unwrap().clone()), Default::default());
        let shown = |o: &Placed| if o.list == "links" { crate::editor::markdown::display_title(&o.json, &|_| None) } else { "a date".into() };
        let picture = |i: &Note| (s(i, "file") == "a.png").then(|| Picture { kind: "image/png".into(), data: "AAAA".into(), width: 40, height: 20 });
        let o = HtmlOptions { note_id: "11111111-1111-4111-8111-111111111111".into(), shown: &shown, picture: &picture, bare };
        if bare { fragment(&ed.content, &ed.settings, &o) } else { body(&ed, &o) }
    }
    fn has(html: &str, all: &[&str]) { for part in all { assert!(html.contains(part), "no {part}\nin {html}"); } }

    #[test]
    fn lines_and_what_is_in_them() {
        let text = "Groceries\neggs\n\tmilk\n\tbread\nsaid\n\tnested\nplain <b>&\n```swift\nlet a = 1 < 2\n```\n\u{FFFC}\nNotes\nsee \u{FFFC} and https://example.com. \u{FFFC}";
        let at: Vec<usize> = text.encode_utf16().enumerate().filter(|c| c.1 == 0xFFFC).map(|c| c.0).collect();
        let find = |w: &str| text[..text.find(w).unwrap()].encode_utf16().count();
        let html = made(json!({"text": text, "bold": [[find("eggs"), 4]], "strikethrough": [[find("milk"), 4]], "highlights": [[find("said"), 4, "green"]],
            "styles": [{"line": 0, "style": "heading", "level": 1}, {"line": 1, "style": "bullet"}, {"line": 2, "style": "checklist", "checked": true}, {"line": 3, "style": "checklist"}, {"line": 4, "style": "quote"}, {"line": 5, "style": "quote"}, {"line": 11, "style": "heading", "level": 2}],
            "links": [{"location": at[1], "url": "https://apple.com", "title": "Apple"}], "widgets": [{"location": at[0], "kind": "hr"}], "tags": [{"location": at[2], "name": "todo"}]}), false);
        has(&html, &["<h1 id=\"groceries\">Groceries</h1>", "<ul class=\"list\">\n<li class=\"bullet\"><strong>eggs</strong>\n<ul class=\"list\">\n<li class=\"task checked\">", "<span class=\"task-text\"><s>milk</s></span>",
            "<li class=\"task\"><span class=\"checkbox\" aria-hidden=\"true\"></span><span class=\"task-text\">bread</span>", "<blockquote>\n<p><mark class=\"green\">said</mark></p>\n<blockquote>\n<p>nested</p>\n</blockquote>\n</blockquote>",
            "<p>plain &lt;b&gt;&amp;</p>", "<pre class=\"code-block\" data-language=\"swift\"><code class=\"language-swift\">let a = 1 &lt; 2</code></pre>", "<hr>", "<h2 id=\"notes\">Notes</h2>",
            "<a class=\"link chip web\" href=\"https://apple.com\">Apple</a>", "<a class=\"link url\" href=\"https://example.com\">https://example.com</a>. ", "<span class=\"tag\">#todo</span>"]);
    }

    #[test]
    fn numbers_widgets_tables_and_pictures() {
        let numbered = |line: usize| json!({"line": line, "style": "numbered"});
        let html = made(json!({"text": "one\ntwo\n\tinner\n3\n4\n\u{FFFC}\n\u{FFFC}\n`x` done\n\u{FFFC}\n\u{FFFC}\nHead\n\u{FFFC}", "styles": [numbered(0), numbered(1), numbered(2), {"line": 10, "style": "heading", "level": 2}],
            "widgets": [{"location": 19, "kind": "sum", "direction": "up"}, {"location": 34, "kind": "toc"}],
            "tables": [{"location": 21, "cells": [["a", "b"], ["1", "2"]], "formatting": [[{}, {}], [{}, {"bold": [[0, 1]]}]]}],
            "images": [{"location": 32, "file": "a.png", "alignment": "center", "maxWidth": 120}],
            "links": [{"location": 41, "url": "goby://note/11111111-1111-4111-8111-111111111111#head", "title": "Up"}]}), false);
        has(&html, &["<ol class=\"list numbered\">\n<li class=\"numbered-item\" value=\"1\"><span class=\"marker\">1.</span><span class=\"item-text\">one</span></li>",
            "<span class=\"item-text\">two</span>\n<ol class=\"list numbered\">\n<li class=\"numbered-item\" value=\"1\"><span class=\"marker\">a.</span>",
            "<div class=\"widget sum\" data-direction=\"up\"><span class=\"label\">Sum</span> <span class=\"value\">7</span></div>",
            "<table class=\"table\">\n<thead>\n<tr><th>a</th><th>b</th></tr>\n</thead>\n<tbody>\n<tr><td>1</td><td><strong>2</strong></td></tr>", "<p><code>x</code> done</p>",
            "<figure class=\"image center\" style=\"--max-width: 120px;\"><img alt=\"\" width=\"40\" height=\"20\" src=\"data:image/png;base64,AAAA\"></figure>",
            "<li class=\"level-1\"><a href=\"#head\">Head</a></li>", "<a class=\"link chip heading\" href=\"#head\">Up</a>"]);
    }

    #[test]
    fn a_page_and_what_is_copied() {
        let ed = Editor::new(Content::plain("Hi"), Default::default());
        let o = HtmlOptions { note_id: String::new(), shown: &|_| String::new(), picture: &|_| None, bare: false };
        let html = document(&ed, json!({"color": "mint", "font": "serif", "customTitle": "A <b>"}).as_object().unwrap(), "A <b>", "en", "#FFFFFF", &["/* one */", "/* two */ </style>"], &o);
        has(&html, &["<!DOCTYPE html>\n<html lang=\"en\"", "<style id=\"goby\">\n/* one */\n</style>", "<style id=\"user-1\">\n/* two */ <\\/style>\n</style>", "<title>A &lt;b&gt;</title>", "<article class=\"note\" data-color=\"mint\" data-font=\"serif\">\n<header class=\"note-title\">A &lt;b&gt;</header>\n<p>Hi</p>"]);
        assert_eq!(made(json!({"text": "a bold word", "bold": [[2, 4]], "highlights": [[2, 4, "pink"]]}), true), "a <mark class=\"pink\" style=\"background-color:#FFD3E2\"><strong>bold</strong></mark> word");
        has(&made(json!({"text": "do\nthis", "styles": [{"line": 0, "style": "checklist", "checked": true}, {"line": 1, "style": "numbered"}]}), true), &["<li style=\"list-style-type:none\">☑ do</li>", "<li value=\"1\">this</li>"]);
    }
}
