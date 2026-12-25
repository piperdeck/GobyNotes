//! The note open in an editor, as the core keeps it: its text and each paragraph's line style, kept up to date by the
//! editor's edits (at most one call per keystroke, core/README.md, "API rules"), and what the editor asks
//! about its structure, worked out once per edit. Step 5 of the core.
//!
//! Paragraphs are as `NSString` has them: any line or paragraph separator (`\n`, `\r`, U+2028, U+2029) ends one, so a
//! line broken with U+2028 is two paragraphs with its style. The editor's text is the truth until the editing rules move
//! into the core (step 8); this is its mirror.
//! shortcut: `\r\n` counts as two paragraph breaks where `NSString` counts one; Goby doesn't write `\r`.

use crate::parse::{Span, is_newline};
use crate::widgets;
use std::sync::Mutex;

/// A paragraph's line style, as the editor has it: `style` (`body`, `heading`, `bullet`, `checklist`, `quote`,
/// `numbered`, or one this version doesn't know, shown as body) and, for a heading, its `level`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ParagraphStyle {
    /// Where the paragraph starts, in UTF-16.
    pub location: u32,
    pub style: String,
    pub level: u32,
    /// A Done section's header: the paragraph is one U+FFFC, a smart checklist's Done mark.
    pub done: bool,
    /// A numbered item's options: where its count comes from, and its format (none: the default for its indent).
    pub numbering: Option<NumberingOptions>,
    /// It holds an `:end` widget, which ends every numbered list above it.
    pub ends_lists: bool,
}

/// A numbered item's own options (`NumlistOptions`): `start` is `auto`, `resume` or `restart`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct NumberingOptions {
    pub start: String,
    pub format: Option<NumberFormat>,
}

/// How a numbered list's labels look (`NumlistFormat`): `style` is `numbers`, `upperRoman`, `lowerRoman`,
/// `upperLetters` or `lowerLetters`; `punctuation` `period`, `parenthesis`, `parentheses`, `dash`, `none`, `circle` or
/// `square`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct NumberFormat {
    pub style: String,
    pub punctuation: String,
    pub background: bool,
    pub background_color: Option<i32>,
}

/// A numbered item, counted (`NumberedLists.Item`).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct NumberedItem {
    /// Where its paragraph starts.
    pub location: u32,
    pub indent: u32,
    pub number: u32,
    /// Where the first item of its succession starts.
    pub head: u32,
    pub format: NumberFormat,
    pub label: String,
    /// There's an earlier item at its indent it could resume from.
    pub can_resume: bool,
    /// It carries on from an earlier item.
    pub continues: bool,
}

/// A run of consecutive quote lines: each line's paragraph and indent, and `base`, the shallowest indent among them (the
/// outer quote's level).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct QuoteRun {
    pub lines: Vec<QuoteLine>,
    pub base: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct QuoteLine {
    pub paragraph: TextSpan,
    pub indent: u32,
}

/// A folded paragraph and what it hides.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct FoldSection {
    pub paragraph: TextSpan,
    pub hidden: TextSpan,
}

/// A UTF-16 range.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct TextSpan {
    pub location: u32,
    pub length: u32,
}

impl From<Span> for TextSpan {
    fn from(s: Span) -> Self { TextSpan { location: s.location as u32, length: s.length as u32 } }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct Style {
    style: String,
    level: u32,
    done: bool,
    numbering: Option<NumberingOptions>,
    ends_lists: bool,
}

impl Style {
    /// A list item or quote: a line with a marker, which is never a fence or a heading.
    fn has_marker(&self) -> bool { matches!(self.style.as_str(), "bullet" | "checklist" | "quote" | "numbered") }
    /// Its heading level, 1–6, or 0.
    fn heading(&self) -> usize { if self.style == "heading" { (self.level as usize).clamp(1, 6) } else { 0 } }
}

/// A paragraph: where it starts, where its text ends (before its break), and where the next starts.
#[derive(Debug, Clone, Copy)]
struct Para { start: usize, end: usize, next: usize }

#[derive(Default, Clone)]
struct State {
    text: Vec<u16>,
    /// One per paragraph, in order.
    styles: Vec<Style>,
    /// Worked out since the last edit.
    blocks: Option<Vec<Span>>,
    paras: Option<Vec<Para>>,
}

#[derive(Default)]
struct Mirror {
    /// The text and styles as of the editor's last edit.
    base: State,
    /// With a batch of edits the editor hasn't finished (`preview`), until its next edit.
    pending: Option<State>,
}

impl Mirror {
    /// What questions are answered from.
    fn current(&mut self) -> &mut State { self.pending.as_mut().unwrap_or(&mut self.base) }
}

/// A widget as the editor has it: where it is, and its JSON (format/NoteFormat.md, "Widget").
#[derive(Debug, Clone, uniffi::Record)]
pub struct WidgetInput {
    pub location: u32,
    pub json: String,
    /// For a checklist widget, whether its Done is folded (its line is), which Ignore Folded leaves out.
    #[uniffi(default = false)]
    pub done_folded: bool,
}

/// An object's text, where the U+FFFC standing for it is: a tag's, a date stamp's or a link chip's, as a heading
/// that holds it reads in a table of contents.
#[derive(Debug, Clone, uniffi::Record)]
pub struct ObjectText {
    pub location: u32,
    pub text: String,
}

/// A heading as a table of contents lists it: its level (1–6), its text (objects' text in place of theirs, trimmed),
/// and where its paragraph starts.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct TocEntry {
    pub level: u32,
    pub text: String,
    pub location: u32,
}

/// A table's cells' text, row by row, by where the table is: for sums and counts that look in tables.
#[derive(Debug, Clone, uniffi::Record)]
pub struct TableCells {
    pub location: u32,
    pub cells: Vec<Vec<String>>,
    /// The cells that are headings, which widgets that ignore headings skip.
    #[uniffi(default = [])]
    pub headings: Vec<crate::table_paste::CellSpot>,
}

/// What a widget shows: a sum's total or a count's number, by the widget's location.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct WidgetValue {
    pub location: u32,
    pub text: String,
}

/// A number sums saw, with where each of them is.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct WidgetHighlight {
    pub range: TextSpan,
    pub sums: Vec<u32>,
}

/// A number in a table's cell that sums saw: the table's location, the cell, where in its text, and the sums. In a
/// checklist widget, the row is the line of its list, Done or not.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct WidgetTableHighlight {
    pub table: u32,
    pub row: u32,
    pub column: u32,
    pub range: TextSpan,
    pub sums: Vec<u32>,
}

/// A math line's answer: the character it's drawn after, its text, its value (none for `err` or several values), the
/// line's content (which a sum that sees it adds up as just the answer), and the sums that added it up.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct WidgetAnswer {
    pub location: u32,
    pub text: String,
    pub value: Option<f64>,
    pub line: Option<TextSpan>,
    pub sums: Vec<u32>,
}

/// A variable set in a math area: its name as first typed, its value, where its line starts, and the area.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct WidgetVariable {
    pub name: String,
    pub value: f64,
    pub line: u32,
    pub area: TextSpan,
}

/// A number or variable math works with, or an empty slot (`□`) for one.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct WidgetTerm {
    pub range: TextSpan,
    pub placeholder: bool,
}

/// A widget as the front ends draw it, with no pixels or colours in it: what it is, what it shows beside its name, what
/// it's worked out, and which way it looks. How each part looks (a sum's `Σ` or its name) is the front end's.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct WidgetDisplay {
    pub location: u32,
    /// Its kind as its file has it (`sum`, `count`, `math`, `end`, `hr`, `paste`, `numlist`, `toc`, `checklist`; `wc` reads as
    /// `count`), or for a kind this version doesn't know, the kind it was written with.
    pub kind: String,
    /// Whether this version knows its kind. One it doesn't is shown as "Unknown Widget: <kind>".
    pub known: bool,
    /// What it shows beside its name: a count's unit (`words`, `characters`…, or its regex, `regex` while it has none), a
    /// paste's mode (`insert`, `overwrite`, `back and forth`); empty for the rest.
    pub detail: String,
    /// What it's worked out: a sum's total or a count's number; empty for the rest.
    pub value: String,
    /// Its value is an error: a count's regex that doesn't compile (`?`).
    pub error: bool,
    /// Which way it looks (`down`, `up`, `both`, and `left` or `right` for a paste in a table's cell), for a widget that
    /// looks one way or another.
    pub direction: Option<String>,
    /// For a table of contents, which of `WidgetResults.headings` it sits under (the nearest above it), if any.
    pub current: Option<u32>,
}

/// What happens to the list markers on the first line of what a `:paste` writes (`NoteDocument.normalizeLists`): made
/// the line's style, dropped (the line keeps its own), or left as they are.
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Enum)]
pub enum FirstLine { Convert, Strip, Untouched }

/// A piece of what a `:paste` writes in place of `PasteEdit.range`, in order.
#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum PastePiece {
    /// The note's own text, with its formatting and objects.
    Existing { span: TextSpan },
    /// A line break, formatted as the widget's line.
    Break,
    /// The new line's indentation, in tabs.
    Indent { tabs: u32 },
    /// What was copied, its lists made the note's as `first_line` says. With `style_of`, the line it's written into
    /// keeps the line style of the paragraph that starts there.
    Copied { first_line: FirstLine, style_of: Option<u32> },
}

/// Where a `:paste` writes what was copied, and what with (`OpenNote.paste_edit`).
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct PasteEdit {
    pub range: TextSpan,
    pub pieces: Vec<PastePiece>,
    /// The widget inserts lines from now on (it's set to overwrite and is up against an `:end`): its options change,
    /// in the same undo step.
    pub then_insert: bool,
}

/// What every widget shows (`OpenNote.widgets`).
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct WidgetResults {
    /// Every widget given, in order, as the front ends draw it.
    pub displays: Vec<WidgetDisplay>,
    pub values: Vec<WidgetValue>,
    pub highlights: Vec<WidgetHighlight>,
    pub table_highlights: Vec<WidgetTableHighlight>,
    pub answers: Vec<WidgetAnswer>,
    pub variables: Vec<WidgetVariable>,
    pub terms: Vec<WidgetTerm>,
    pub math_areas: Vec<TextSpan>,
    /// The note's headings, in order, not counting those in code or with no text: what tables of contents list. Empty
    /// when no widget given is one.
    pub headings: Vec<TocEntry>,
}

/// What every widget shows in text read by `lines`: the core's records for `widgets::evaluate`'s results.
/// A widget read from its JSON, and that JSON without a checklist's list.
type ReadWidget = std::rc::Rc<(widgets::Widget, serde_json::Value)>;

thread_local! {
    /// The widgets `widget_results` was last given, by their JSON.
    static READ: std::cell::RefCell<std::collections::HashMap<String, ReadWidget>> = Default::default();
}

fn widget_results(lines: &dyn widgets::Lines, widgets: Vec<WidgetInput>, tables: Vec<TableCells>, folded: Vec<TextSpan>, objects: Vec<ObjectText>) -> WidgetResults {
    // Read again only when its JSON has changed: checklist widgets hold whole lists, and a keystroke changes one at most.
    let read: Vec<ReadWidget> = READ.with(|last| {
        let mut last = last.borrow_mut();
        let read: Vec<ReadWidget> = widgets.iter().map(|w| last.get(&w.json).cloned().unwrap_or_else(|| {
            let mut json = serde_json::from_str(&w.json).unwrap_or(serde_json::Value::Null);
            let widget = widgets::Widget::from_json(0, &json);
            if let Some(json) = json.as_object_mut() { json.remove("content"); }
            std::rc::Rc::new((widget, json))
        })).collect();
        *last = widgets.iter().zip(&read).map(|(w, read)| (w.json.clone(), read.clone())).collect();
        read
    });
    let found: Vec<widgets::Widget> = widgets.iter().zip(&read)
        .map(|(w, read)| widgets::Widget { location: w.location as usize, done_folded: w.done_folded, ..read.0.clone() }).collect();
    let tables: std::collections::BTreeMap<usize, Vec<Vec<String>>> = tables.into_iter().map(|t| (t.location as usize, t.cells)).collect();
    let folded: Vec<Span> = folded.iter().map(|f| Span::new(f.location as usize, f.length as usize)).collect();
    let r = widgets::evaluate(lines, &found, &tables, &folded);
    let sums = |v: &[usize]| v.iter().map(|x| *x as u32).collect::<Vec<u32>>();
    let headings = if found.iter().any(|w| w.kind == widgets::Kind::Toc) { headings(lines, &objects) } else { Vec::new() };
    WidgetResults {
        displays: found.iter().zip(&read).map(|(w, read)| display(w, &read.1, &r, &headings)).collect(),
        values: r.values.iter().map(|(location, text)| WidgetValue { location: *location as u32, text: text.clone() }).collect(),
        highlights: r.highlights.iter().map(|h| WidgetHighlight { range: h.range.into(), sums: sums(&h.sums) }).collect(),
        table_highlights: r.table_highlights.iter().map(|(spot, s)| WidgetTableHighlight {
            table: spot.table as u32, row: spot.row as u32, column: spot.column as u32, range: spot.range.into(), sums: sums(s),
        }).collect(),
        answers: r.answers.iter().map(|a| WidgetAnswer {
            location: a.location as u32, text: a.text.clone(), value: a.value, line: a.line.map(Into::into),
            sums: r.answer_sums.get(&a.location).map(|v| sums(v)).unwrap_or_default(),
        }).collect(),
        variables: r.variables.iter().map(|v| WidgetVariable { name: v.name.clone(), value: v.value, line: v.line as u32, area: v.area.into() }).collect(),
        terms: r.terms.iter().map(|t| WidgetTerm { range: t.range.into(), placeholder: t.is_placeholder }).collect(),
        math_areas: r.math_areas.iter().map(|a| (*a).into()).collect(),
        headings,
    }
}

/// The headings tables of contents list (`HeadingLinks.headings`): outside code, each with some text once its objects'
/// text is in place of them and spaces and tabs are trimmed.
fn headings(lines: &dyn widgets::Lines, objects: &[ObjectText]) -> Vec<TocEntry> {
    let text = lines.text();
    let code = lines.fenced_blocks();
    let mut objects: Vec<(usize, &str)> = objects.iter().map(|o| (o.location as usize, o.text.as_str())).collect();
    objects.sort_unstable_by_key(|o| o.0);
    // Swift's `.whitespaces`: tabs and spaces, not line breaks.
    let space = |c: char| c == '\t' || (c.is_whitespace() && !matches!(c, '\n'..='\r' | '\u{85}' | '\u{2028}' | '\u{2029}'));
    lines.paragraphs().into_iter().filter_map(|p| {
        if code.iter().any(|b| b.contains(p.location)) { return None; }
        let line = lines.line(p);
        if line.heading == 0 { return None; }
        let mut s = String::new();
        let mut at = line.content.location;
        for c in char::decode_utf16(text[line.content.location..line.content.end()].iter().copied()) {
            let c = c.unwrap_or('\u{FFFD}');
            if c == '\u{FFFC}' { s.push_str(objects.binary_search_by_key(&at, |o| o.0).map_or("", |k| objects[k].1)) } else { s.push(c) }
            at += c.len_utf16();
        }
        let s = s.trim_matches(space);
        (!s.is_empty()).then(|| TocEntry { level: line.heading as u32, text: s.to_string(), location: p.location as u32 })
    }).collect()
}

/// A widget as the front ends draw it, from its JSON alone: one that isn't worked out (a `:paste` in a table cell), so
/// with no value.
#[uniffi::export]
pub fn widget_display(widget: WidgetInput) -> WidgetDisplay {
    let json: serde_json::Value = serde_json::from_str(&widget.json).unwrap_or(serde_json::Value::Null);
    display(&widgets::Widget::from_json(widget.location as usize, &json), &json, &widgets::Results::default(), &[])
}

/// A widget as the front ends draw it (`WidgetDisplay`), from its JSON and what's been worked out.
fn display(w: &widgets::Widget, json: &serde_json::Value, r: &widgets::Results, headings: &[TocEntry]) -> WidgetDisplay {
    use widgets::{CountMode, Direction, Kind};
    let named = json.get("kind").and_then(serde_json::Value::as_str).unwrap_or("");
    let kind = match w.kind {
        Kind::Sum => "sum", Kind::Count => "count", Kind::Math => "math", Kind::End => "end", Kind::Hr => "hr",
        Kind::Paste => "paste", Kind::Numlist => "numlist", Kind::Toc => "toc", Kind::Checklist => "checklist", Kind::Unknown => named,
    };
    let paste = json.get("paste");
    let detail = match w.kind {
        Kind::Count => match w.count.mode {
            CountMode::Words => "words".into(), CountMode::Characters => "characters".into(), CountMode::Lines => "lines".into(),
            CountMode::Sentences => "sentences".into(),
            CountMode::Regex => if w.count.pattern.is_empty() { "regex".into() } else { w.count.pattern.clone() },
        },
        Kind::Paste if paste.and_then(|p| p.get("backAndForth")).is_some_and(|v| !v.is_null()) => "back and forth".into(),
        Kind::Paste if paste.and_then(|p| p.get("overwrite")).and_then(serde_json::Value::as_bool) == Some(true) => "overwrite".into(),
        Kind::Paste => "insert".into(),
        _ => String::new(),
    };
    let value = r.values.get(&w.location).cloned().unwrap_or_default();
    let looks = matches!(w.kind, Kind::Sum | Kind::Count | Kind::Math | Kind::Paste);
    let direction = looks.then(|| match w.direction {
        Direction::Down => "down", Direction::Up => "up", Direction::Left => "left", Direction::Right => "right", Direction::Both => "both",
    }.to_string());
    WidgetDisplay {
        location: w.location as u32, kind: kind.to_string(), known: w.kind != Kind::Unknown, detail,
        error: w.kind == Kind::Count && value == "?", value, direction,
        current: if w.kind == Kind::Toc { headings.iter().rposition(|h| (h.location as usize) < w.location).map(|i| i as u32) } else { None },
    }
}

/// What every widget shows in text in formatVersion 1's form, its styles in its characters (markers and heading marks):
/// text as the Mac's checks write it, and as old files and table cells have it.
#[uniffi::export]
pub fn widgets_in_marked_text(text: String, widgets: Vec<WidgetInput>, tables: Vec<TableCells>, folded: Vec<TextSpan>) -> WidgetResults {
    let text: Vec<u16> = text.encode_utf16().collect();
    widget_results(&widgets::Marked(&text), widgets, tables, folded, vec![])
}

/// The open note's lines as the widgets read them: indentation left out, styles beside the text.
struct NoteLines<'a> {
    text: &'a [u16],
    styles: &'a [Style],
    paras: &'a [Para],
    blocks: &'a [Span],
    heading_cells: std::collections::HashSet<(usize, usize, usize)>,
}

impl widgets::Lines for NoteLines<'_> {
    fn text(&self) -> &[u16] { self.text }
    fn line(&self, paragraph: Span) -> widgets::Line {
        let heading = self.paras.binary_search_by_key(&paragraph.location, |p| p.start).ok()
            .and_then(|k| self.styles.get(k)).map_or(0, Style::heading);
        let mut end = paragraph.end().min(self.text.len());
        while end > paragraph.location && is_newline(self.text[end - 1]) { end -= 1; }
        let indent = self.text[paragraph.location..end].iter().take_while(|c| **c == 0x09).count();
        let start = paragraph.location + indent;
        widgets::Line { paragraph, content: Span::new(start, end - start), heading }
    }
    fn fenced_blocks(&self) -> Vec<Span> { self.blocks.to_vec() }
    fn is_heading_cell(&self, table: usize, row: usize, column: usize) -> bool { self.heading_cells.contains(&(table, row, column)) }
    fn paragraphs(&self) -> Vec<Span> { self.paras.iter().filter(|p| p.next > p.start).map(|p| Span::new(p.start, p.next - p.start)).collect() }
}

#[derive(uniffi::Object, Default)]
pub struct OpenNote {
    state: Mutex<Mirror>,
}

impl State {
    fn edit(&mut self, location: u32, length: u32, replacement: &str) {
        let (at, end) = (location as usize, (location + length) as usize);
        if end > self.text.len() { return; }
        let new: Vec<u16> = replacement.encode_utf16().collect();
        let first = self.text[..at].iter().filter(|c| is_newline(**c)).count();
        let removed = self.text[at..end].iter().filter(|c| is_newline(**c)).count();
        let added = new.iter().filter(|c| is_newline(**c)).count();
        let kept = self.styles.get(first).cloned().unwrap_or_default();
        let from = (first + 1).min(self.styles.len());
        let to = (first + 1 + removed).min(self.styles.len());
        self.styles.splice(from..to, std::iter::repeat_n(kept, added));
        self.text.splice(at..end, new);
        self.blocks = None;
        self.paras = None;
    }

    fn set_styles(&mut self, mut styles: Vec<ParagraphStyle>) {
        if styles.is_empty() { return; }
        styles.sort_by_key(|p| p.location);
        // One pass over the text, counting paragraphs up to each location.
        let (mut index, mut at) = (0, 0usize);
        for p in styles {
            let target = (p.location as usize).min(self.text.len());
            index += self.text[at..target].iter().filter(|c| is_newline(**c)).count();
            at = target;
            if let Some(slot) = self.styles.get_mut(index) { *slot = Style { style: p.style, level: p.level, done: p.done, numbering: p.numbering, ends_lists: p.ends_lists }; }
        }
        self.blocks = None;
    }

    fn blocks(&mut self) -> &[Span] {
        if self.blocks.is_none() { self.blocks = Some(fenced_blocks(&self.text, &self.styles)); }
        self.blocks.as_ref().unwrap()
    }

    /// The paragraphs and code blocks, worked out once per edit.
    fn structure(&mut self) -> (&[Para], &[Span]) {
        if self.paras.is_none() { self.paras = Some(paragraphs(&self.text)); }
        if self.blocks.is_none() { self.blocks = Some(fenced_blocks(&self.text, &self.styles)); }
        (self.paras.as_ref().unwrap(), self.blocks.as_ref().unwrap())
    }
}

#[uniffi::export]
impl OpenNote {
    /// A note opened with `text`, its paragraphs' styles as `styles` gives them (body where it gives none).
    #[uniffi::constructor]
    pub fn new(text: String, styles: Vec<ParagraphStyle>) -> std::sync::Arc<Self> {
        let text: Vec<u16> = text.encode_utf16().collect();
        let count = paragraph_count(&text);
        let note = OpenNote { state: Mutex::new(Mirror { base: State { text, styles: vec![Style::default(); count], blocks: None, paras: None }, pending: None }) };
        note.set_styles(styles);
        std::sync::Arc::new(note)
    }

    /// The characters from `location` (`length` of them) replaced by `replacement`. Paragraphs it makes take the style
    /// of the one it starts in, until `set_styles` says otherwise.
    pub fn edit(&self, location: u32, length: u32, replacement: String) {
        let mut m = self.state.lock().unwrap();
        m.pending = None;
        m.base.edit(location, length, &replacement);
    }

    /// Paragraphs' styles, each found by where it starts.
    pub fn set_styles(&self, styles: Vec<ParagraphStyle>) {
        let mut m = self.state.lock().unwrap();
        m.pending = None;
        m.base.set_styles(styles);
    }

    /// What the editor has changed in a batch of edits it hasn't finished: the characters from `location` (`length` of
    /// them, as of the last edit) now `replacement` (none when only attributes changed), and the styles of the
    /// paragraphs it touched. Answers are about that until the batch's edit comes.
    pub fn preview(&self, location: u32, length: u32, replacement: Option<String>, styles: Vec<ParagraphStyle>) {
        let mut m = self.state.lock().unwrap();
        let mut pending = m.base.clone();
        if let Some(r) = replacement { pending.edit(location, length, &r); }
        pending.set_styles(styles);
        m.pending = Some(pending);
    }

    /// Every complete fenced code block, from its opening ``` line through its closing one (`CodeParser.fencedBlocks`).
    pub fn fenced_blocks(&self) -> Vec<TextSpan> {
        self.state.lock().unwrap().current().blocks().iter().map(|b| (*b).into()).collect()
    }

    /// What folding the paragraph starting at `location` hides, or none when nothing's under it (`FoldParser.hiddenRange`):
    /// a heading, everything up to the next heading of the same or a higher level but the blank lines just before it;
    /// a Done header, its items; any other paragraph, the lines straight after it indented deeper. Never in code.
    pub fn hidden_range(&self, location: u32) -> Option<TextSpan> {
        let mut m = self.state.lock().unwrap();
        let s = m.current();
        s.structure();
        let (paras, blocks) = (s.paras.as_ref().unwrap(), s.blocks.as_ref().unwrap());
        let k = paras.binary_search_by_key(&(location as usize), |p| p.start).ok()?;
        hidden(&s.text, &s.styles, paras, blocks, k).map(Into::into)
    }

    /// Every folded paragraph with something to hide, and what it hides (`FoldParser.sections`). Which paragraphs are
    /// folded is the editor's to say (`folded`, where they start): it keeps that with the text, not as part of a line.
    pub fn fold_sections(&self, folded: Vec<u32>) -> Vec<FoldSection> {
        let mut m = self.state.lock().unwrap();
        let s = m.current();
        s.structure();
        let (paras, blocks) = (s.paras.as_ref().unwrap(), s.blocks.as_ref().unwrap());
        folded.iter().filter_map(|f| paras.binary_search_by_key(&(*f as usize), |p| p.start).ok()).filter_map(|k| {
            let hidden = hidden(&s.text, &s.styles, paras, blocks, k)?;
            let p = paras[k];
            Some(FoldSection { paragraph: Span::new(p.start, p.next - p.start).into(), hidden: hidden.into() })
        }).collect()
    }

    /// Every run of consecutive quote lines that touches the range from `location` (`length` long), whole
    /// (`QuoteParser.runs`). A quote line in code isn't one.
    pub fn quote_runs(&self, location: u32, length: u32) -> Vec<QuoteRun> {
        let mut m = self.state.lock().unwrap();
        let s = m.current();
        s.structure();
        let (paras, blocks) = (s.paras.as_ref().unwrap(), s.blocks.as_ref().unwrap());
        let quote = |k: usize| {
            let p = paras[k];
            s.styles.get(k).is_some_and(|st| st.style == "quote") && p.next > p.start && !blocks.iter().any(|b| b.contains(p.start))
        };
        let at = (location as usize).min(s.text.len());
        let end = (location + length) as usize;
        // The paragraph holding `location` (at the end of the text, the last one), and back to its quote's first line.
        let mut k = paras.partition_point(|p| p.start <= at).saturating_sub(1);
        while k > 0 && quote(k - 1) { k -= 1; }
        let mut runs = Vec::new();
        let mut current: Vec<QuoteLine> = Vec::new();
        let finish = |current: &mut Vec<QuoteLine>, runs: &mut Vec<QuoteRun>| {
            if current.is_empty() { return; }
            let base = current.iter().map(|l| l.indent).min().unwrap_or(0);
            runs.push(QuoteRun { lines: std::mem::take(current), base });
        };
        while k < paras.len() {
            let p = paras[k];
            if p.next == p.start { break; }
            if quote(k) {
                current.push(QuoteLine { paragraph: Span::new(p.start, p.next - p.start).into(), indent: indent(&s.text, &p) as u32 });
            } else {
                finish(&mut current, &mut runs);
                if p.start > end { break; }
            }
            k += 1;
        }
        finish(&mut current, &mut runs);
        runs
    }

    /// Every numbered item, counted (`NumberedLists.evaluate`). `defaults` are the formats for each indent's items that
    /// have none of their own (deeper indents take turns with them). `changes` are paragraphs' styles to count with for
    /// this once: the empty last line's, which the editor keeps apart from the text, or an item's options as they'd be.
    pub fn numbering(&self, defaults: Vec<NumberFormat>, changes: Vec<ParagraphStyle>) -> Vec<NumberedItem> {
        let mut m = self.state.lock().unwrap();
        let s = m.current();
        s.structure();
        let paras = s.paras.as_ref().unwrap();
        let default = Style::default();
        let mut styles: Vec<Style> = (0..paras.len()).map(|k| s.styles.get(k).unwrap_or(&default).clone()).collect();
        for c in changes {
            if let Ok(k) = paras.binary_search_by_key(&(c.location as usize), |p| p.start) {
                styles[k] = Style { style: c.style, level: c.level, done: c.done, numbering: c.numbering, ends_lists: c.ends_lists };
            }
        }
        let mut out = Vec::new();
        // The item each indent could carry on from directly, with nothing but deeper lines since; and the last item at
        // each indent, for resuming.
        let mut open: std::collections::BTreeMap<u32, NumberedItem> = Default::default();
        let mut latest: std::collections::BTreeMap<u32, NumberedItem> = Default::default();
        for (k, p) in paras.iter().enumerate() {
            let style = &styles[k];
            if style.ends_lists { open.clear(); latest.clear(); continue; }
            let indent = indent(&s.text, p) as u32;
            if style.style != "numbered" { open.retain(|i, _| *i < indent); continue; }
            let options = style.numbering.clone().unwrap_or(NumberingOptions { start: "auto".into(), format: None });
            let previous = match options.start.as_str() { "resume" => latest.get(&indent), "restart" => None, _ => open.get(&indent) }.cloned();
            let number = previous.as_ref().map_or(0, |p| p.number) + 1;
            let format = previous.as_ref().map(|p| p.format.clone()).or(options.format)
                .unwrap_or_else(|| defaults.get(indent as usize % defaults.len().max(1)).cloned().unwrap_or(NumberFormat {
                    style: "numbers".into(), punctuation: "period".into(), background: true, background_color: None }));
            let item = NumberedItem {
                location: p.start as u32, indent, number, head: previous.as_ref().map_or(p.start as u32, |p| p.head),
                label: label(number, &format), format, can_resume: latest.contains_key(&indent), continues: previous.is_some(),
            };
            open.retain(|i, _| *i < indent);
            open.insert(indent, item.clone());
            latest.insert(indent, item.clone());
            out.push(item);
        }
        out
    }

    /// What every widget shows (specs/features/widgets.md): sums' totals and counts' numbers, the numbers sums saw (in
    /// the text and in tables' cells), and math's answers, variables, terms and areas (`WidgetEngine.evaluate`).
    /// `widgets` are where each is and its JSON; `tables` the text of each table's cells, by its location; `folded`
    /// the text collapsed sections hide; `objects` the text of the objects in headings, for tables of contents.
    pub fn widgets(&self, widgets: Vec<WidgetInput>, tables: Vec<TableCells>, folded: Vec<TextSpan>, objects: Vec<ObjectText>) -> WidgetResults {
        let mut m = self.state.lock().unwrap();
        let s = m.current();
        s.structure();
        let heading_cells = tables.iter().flat_map(|t| t.headings.iter().map(|h| (t.location as usize, h.row as usize, h.column as usize))).collect();
        let lines = NoteLines { text: &s.text, styles: &s.styles, paras: s.paras.as_ref().unwrap(), blocks: s.blocks.as_ref().unwrap(), heading_cells };
        widget_results(&lines, widgets, tables, folded, objects)
    }

    /// Where the `:paste` `widget` writes what was copied, and moves on past it (specs/features/paste-widget.md, "In
    /// the text"). Inserting, a new line with the widget's indentation, above it pointing down, below it pointing up.
    /// Overwriting, the next line its way in place of what's after its indentation (keeping its style), hopping over
    /// lines holding only an image, table or widget (`blocks`, every one's location), the widget moving past it; at an
    /// `:end` (`ends`) or past the end of the note, it inserts. `copied_blocks`: what was copied holds images or
    /// tables, so it takes the whole line. None when `widget` isn't a `:paste`.
    pub fn paste_edit(&self, widget: WidgetInput, blocks: Vec<u32>, ends: Vec<u32>, copied_blocks: bool) -> Option<PasteEdit> {
        let json: serde_json::Value = serde_json::from_str(&widget.json).unwrap_or(serde_json::Value::Null);
        let w = widgets::Widget::from_json(widget.location as usize, &json);
        if w.kind != widgets::Kind::Paste { return None; }
        let overwrite = json.get("paste").and_then(|p| p.get("overwrite")).and_then(serde_json::Value::as_bool) == Some(true);
        let up = w.direction.vertical() == widgets::Direction::Up;
        let mut m = self.state.lock().unwrap();
        let s = m.current();
        s.structure();
        let (text, paras) = (&s.text, s.paras.as_ref().unwrap());
        if w.location >= text.len() { return None; }
        let own_k = paras.partition_point(|p| p.start <= w.location) - 1;
        let own = paras[own_k];
        // A line holding nothing but one of `set`.
        let only = |p: &Para, set: &[u32]| { let start = p.start + indent(text, p); p.end == start + 1 && set.contains(&(start as u32)) };
        enum Target { Insert, End, Overwrite(usize, Option<(usize, usize)>) }
        // The line the widget overwrites next, from the paragraph `k` it's after (or before).
        let target = |mut k: usize| {
            let mut skipped: Option<(usize, usize)> = None;
            loop {
                if up {
                    if k == 0 { return Target::Insert; }
                    k -= 1;
                } else {
                    if paras[k].next >= text.len() { return Target::Insert; }
                    k += 1;
                }
                if only(&paras[k], &ends) { return Target::End; }
                if !only(&paras[k], &blocks) { return Target::Overwrite(k, skipped); }
                skipped = Some(skipped.map_or((k, k), |(a, b)| (a.min(k), b.max(k))));
            }
        };
        let span = |start: usize, end: usize| PastePiece::Existing { span: Span::new(start, end - start).into() };
        let found = if overwrite { target(own_k) } else { Target::Insert };
        let (range, pieces, then_insert) = match found {
            Target::Insert | Target::End => {
                let at_end = matches!(found, Target::End);
                let line = [PastePiece::Indent { tabs: indent(text, &own) as u32 }, PastePiece::Copied { first_line: FirstLine::Convert, style_of: None }];
                if up { (Span::new(own.end, 0), [vec![PastePiece::Break], line.to_vec()].concat(), at_end) }
                else { (Span::new(own.start, 0), [line.to_vec(), vec![PastePiece::Break]].concat(), at_end) }
            }
            Target::Overwrite(k, skipped) => {
                let t = paras[k];
                let written = if copied_blocks {
                    vec![PastePiece::Copied { first_line: FirstLine::Untouched, style_of: None }]
                } else {
                    let keep = t.start + indent(text, &t);
                    let marker = s.styles.get(k).is_some_and(Style::has_marker);
                    let copied = PastePiece::Copied { first_line: if marker { FirstLine::Strip } else { FirstLine::Convert }, style_of: Some(t.start as u32) };
                    if keep > t.start { vec![span(t.start, keep), copied] } else { vec![copied] }
                };
                let between = skipped.map(|(a, b)| vec![span(paras[a].start, paras[b].end)]);
                let own_line = vec![span(own.start, own.end)];
                let (range, lines) = if up {
                    (Span::new(t.start, own.next - t.start), [Some(own_line), Some(written), between].into_iter().flatten().collect::<Vec<_>>())
                } else {
                    (Span::new(own.start, t.next - own.start), [between, Some(written), Some(own_line)].into_iter().flatten().collect())
                };
                let mut pieces = Vec::new();
                for (i, line) in lines.into_iter().enumerate() {
                    if i > 0 { pieces.push(PastePiece::Break); }
                    pieces.extend(line);
                }
                if range.end() > 0 && is_newline(text[range.end() - 1]) { pieces.push(PastePiece::Break); }
                // Moved past the line it wrote, is the widget up against an `:end` now?
                (range, pieces, matches!(target(k), Target::End))
            }
        };
        Some(PasteEdit { range: range.into(), pieces, then_insert })
    }

    /// Each paragraph's style as the core has it (`style level`, `done`), for checking the mirror.
    pub fn debug_styles(&self) -> Vec<String> {
        self.state.lock().unwrap().current().styles.iter()
            .map(|s| format!("{} {}{}", s.style, s.level, if s.done { " done" } else { "" })).collect()
    }

    /// The text as the core has it, for checking the mirror.
    pub fn text(&self) -> String { String::from_utf16_lossy(&self.state.lock().unwrap().current().text) }
}

fn paragraphs(text: &[u16]) -> Vec<Para> {
    let mut out = Vec::new();
    let mut start = 0;
    loop {
        let mut end = start;
        while end < text.len() && !is_newline(text[end]) { end += 1; }
        let next = if end < text.len() { end + 1 } else { end };
        out.push(Para { start, end, next });
        if next >= text.len() {
            if next > start && next == text.len() && end < text.len() { out.push(Para { start: next, end: next, next }); }
            break;
        }
        start = next;
    }
    out
}

fn indent(text: &[u16], p: &Para) -> usize { text[p.start..p.end].iter().take_while(|c| **c == 0x09).count() }

/// No marker, and nothing but spaces in its text.
fn is_blank(text: &[u16], p: &Para, style: &Style) -> bool {
    !style.has_marker() && char::decode_utf16(text[p.start..p.end].iter().copied()).all(|c| c.is_ok_and(|c| c.is_whitespace() && c != '\u{2028}'))
}

fn hidden(text: &[u16], styles: &[Style], paras: &[Para], blocks: &[Span], k: usize) -> Option<Span> {
    let default = Style::default();
    let style = |i: usize| styles.get(i).unwrap_or(&default);
    let in_code = |i: usize| blocks.iter().any(|b| b.contains(paras[i].start));
    let p = paras[k];
    // A paragraph with something after it, ending in a break, outside code.
    if p.next == p.start || p.next >= text.len() || p.end == p.next || in_code(k) { return None; }
    let base = indent(text, &p);
    if style(k).done && !style(k).has_marker() {
        let mut i = k + 1;
        while i < paras.len() && paras[i].next > paras[i].start && !in_code(i) {
            let (line, st) = (&paras[i], style(i));
            if st.style == "checklist" || (st.done && !st.has_marker()) {
                if indent(text, line) < base { break; }
            } else if indent(text, line) <= base || is_blank(text, line, st) { break; }
            i += 1;
        }
        let end = paras.get(i).map_or(text.len(), |q| q.start);
        return (end > p.next).then(|| Span::new(p.next, end - p.next));
    }
    let level = style(k).heading();
    let mut last = p.next;
    for i in k + 1..paras.len() {
        let line = &paras[i];
        if line.next == line.start { break; }
        if level > 0 {
            let next_level = if in_code(i) { 0 } else { style(i).heading() };
            if next_level > 0 && next_level <= level { break; }
            if !is_blank(text, line, style(i)) { last = line.next; }
        } else {
            if indent(text, line) <= base { break; }
            last = line.next;
        }
    }
    (last > p.next).then(|| Span::new(p.next, last - p.next))
}

/// A numbered item's whole label: `3.`, `c)`, `(iii)`… (`NumlistFormat.label`).
pub fn label(n: u32, format: &NumberFormat) -> String {
    let counter = match format.style.as_str() {
        "upperRoman" => roman(n).unwrap_or_else(|| n.to_string()),
        "lowerRoman" => roman(n).map(|r| r.to_lowercase()).unwrap_or_else(|| n.to_string()),
        "upperLetters" => letters(n).to_uppercase(),
        "lowerLetters" => letters(n),
        _ => n.to_string(),
    };
    match format.punctuation.as_str() {
        "parenthesis" => format!("{counter})"),
        "parentheses" => format!("({counter})"),
        "dash" => format!("{counter}–"),
        "none" | "circle" | "square" => counter,
        _ => format!("{counter}."),
    }
}

/// 1 → a, 26 → z, 27 → aa… 703 → aaa.
fn letters(n: u32) -> String {
    if n == 0 { return "0".into(); }
    let (mut n, mut out) = (n, Vec::new());
    while n > 0 { n -= 1; out.push((b'a' + (n % 26) as u8) as char); n /= 26; }
    out.iter().rev().collect()
}

/// Roman numerals up to 3999; none beyond.
fn roman(n: u32) -> Option<String> {
    if !(1..=3999).contains(&n) { return None; }
    let table = [(1000, "M"), (900, "CM"), (500, "D"), (400, "CD"), (100, "C"), (90, "XC"), (50, "L"), (40, "XL"), (10, "X"),
                 (9, "IX"), (5, "V"), (4, "IV"), (1, "I")];
    let (mut n, mut out) = (n, String::new());
    for (value, numeral) in table { while n >= value { out.push_str(numeral); n -= value; } }
    Some(out)
}

/// Paragraphs: a text with n breaks has n + 1 (the last one empty after a final break).
fn paragraph_count(text: &[u16]) -> usize { text.iter().filter(|c| is_newline(**c)).count() + 1 }

/// A fence line: no list or quote style, then (after any tabs) ``` and an optional language name.
fn is_fence(text: &[u16], start: usize, end: usize, style: &Style) -> bool {
    if style.has_marker() { return false; }
    let mut i = start;
    while i < end && text[i] == 0x09 { i += 1; }
    let content = &text[i..end];
    let tick = '`' as u16;
    content.len() >= 3 && content[..3] == [tick; 3]
        && char::decode_utf16(content[3..].iter().copied()).all(|c| c.is_ok_and(|c| c.is_alphabetic() || c.is_numeric() || "+-#_.".contains(c)))
}

fn fenced_blocks(text: &[u16], styles: &[Style]) -> Vec<Span> {
    let mut blocks = Vec::new();
    let mut open: Option<usize> = None;
    let (mut start, mut index) = (0, 0);
    while start < text.len() {
        let mut end = start;
        while end < text.len() && !is_newline(text[end]) { end += 1; }
        let next = if end < text.len() { end + 1 } else { end };
        let default = Style::default();
        if is_fence(text, start, end, styles.get(index).unwrap_or(&default)) {
            match open.take() {
                Some(o) => blocks.push(Span::new(o, next - o)),
                None => open = Some(start),
            }
        }
        start = next;
        index += 1;
    }
    blocks
}

#[cfg(test)]
mod tests {
    use super::*;

    fn style(location: u32, style: &str) -> ParagraphStyle { ParagraphStyle { location, style: style.into(), level: 0, done: false, numbering: None, ends_lists: false } }

    #[test]
    fn paste_widgets_insert_or_overwrite() {
        use PastePiece::*;
        let paste = |location, json: &str| WidgetInput { location, json: json.into(), done_folded: false };
        let existing = |location, length| Existing { span: TextSpan { location, length } };
        let copied = |first_line, style_of| Copied { first_line, style_of };
        // Inserting going up: a line below the widget, at its indentation.
        let n = OpenNote::new("top\n\t\u{FFFC}\nx".into(), vec![]);
        let e = n.paste_edit(paste(5, r#"{"kind": "paste", "direction": "up"}"#), vec![5], vec![], false).unwrap();
        assert_eq!((e.range, e.then_insert), (TextSpan { location: 6, length: 0 }, false));
        assert_eq!(e.pieces, vec![Break, Indent { tabs: 1 }, copied(FirstLine::Convert, None)]);
        // Overwriting going down: the next line's indentation and style kept, the widget moving below it.
        let mut bullet = style(4, "bullet");
        bullet.level = 0;
        let n = OpenNote::new("a\n\u{FFFC}\n\tb\nc".into(), vec![bullet]);
        let over = r#"{"kind": "paste", "direction": "down", "paste": {"overwrite": true}}"#;
        let e = n.paste_edit(paste(2, over), vec![2], vec![], false).unwrap();
        assert_eq!((e.range, e.then_insert), (TextSpan { location: 2, length: 5 }, false));
        assert_eq!(e.pieces, vec![existing(4, 1), copied(FirstLine::Strip, Some(4)), Break, existing(2, 1), Break]);
        // An image or table copied takes the whole line.
        let e = n.paste_edit(paste(2, over), vec![2], vec![], true).unwrap();
        assert_eq!(e.pieces, vec![copied(FirstLine::Untouched, None), Break, existing(2, 1), Break]);
        // Hopping over a widget's line to the next, then up against an `:end`.
        let n = OpenNote::new("\u{FFFC}\n\u{FFFC}\nX\n\u{FFFC}".into(), vec![]);
        let e = n.paste_edit(paste(0, over), vec![0, 2, 6], vec![6], false).unwrap();
        assert_eq!((e.range, e.then_insert), (TextSpan { location: 0, length: 6 }, true));
        assert_eq!(e.pieces, vec![existing(2, 1), Break, copied(FirstLine::Convert, Some(4)), Break, existing(0, 1), Break]);
        // Against an `:end` already, or at the end of the note, it inserts.
        let e = n.paste_edit(paste(0, over), vec![0, 2, 6], vec![2], false).unwrap();
        assert_eq!((e.range, e.then_insert), (TextSpan { location: 0, length: 0 }, true));
        let e = n.paste_edit(paste(6, over), vec![0, 2, 6], vec![], false).unwrap();
        assert_eq!((e.range, e.then_insert), (TextSpan { location: 6, length: 0 }, false));
        assert!(n.paste_edit(paste(0, r#"{"kind": "sum"}"#), vec![], vec![], false).is_none());
    }

    #[test]
    fn tables_of_contents_list_the_headings() {
        // A heading with an emoji and a tag, ":toc", a heading in code, a heading of only an image, and one more.
        let text = "\u{1F600} Plan \u{FFFC} \n\u{FFFC}\n```\nCode\n```\n\u{FFFC}\nLater";
        let h = |location, level| ParagraphStyle { location, style: "heading".into(), level, done: false, numbering: None, ends_lists: false };
        let n = OpenNote::new(text.into(), vec![h(0, 1), h(17, 2), h(26, 2), h(28, 3)]);
        let toc = vec![WidgetInput { location: 11, json: r#"{"kind": "toc"}"#.into(), done_folded: false }];
        let r = n.widgets(toc, vec![], vec![], vec![ObjectText { location: 8, text: "#work".into() }]);
        assert_eq!(r.headings, vec![
            TocEntry { level: 1, text: "\u{1F600} Plan #work".into(), location: 0 },
            TocEntry { level: 3, text: "Later".into(), location: 28 },
        ]);
        assert_eq!(r.displays[0].current, Some(0));
        // No table of contents, no headings worked out.
        assert!(n.widgets(vec![], vec![], vec![], vec![]).headings.is_empty());
    }

    #[test]
    fn widgets_read_the_open_notes_styles() {
        // ":math", a heading "5 + 5 =" (by its style, no marks in the text), "2 + 3 =" as a bullet, then ":sum ↑".
        let text = "\u{FFFC}\n5 + 5 =\n\t2 + 3 =\n\u{FFFC}";
        let mut heading = style(2, "heading");
        heading.level = 1;
        let n = OpenNote::new(text.into(), vec![heading, style(10, "bullet")]);
        let widgets = vec![
            WidgetInput { location: 0, json: r#"{"kind": "math", "direction": "down"}"#.into(), done_folded: false },
            WidgetInput { location: 19, json: r#"{"kind": "sum", "direction": "up", "sum": {"endOfLine": true}}"#.into(), done_folded: false },
        ];
        let r = n.widgets(widgets, vec![], vec![], vec![]);
        // Math leaves headings out; the item's answer is drawn after its `=`, and the sum adds it up.
        assert_eq!(r.answers.iter().map(|a| (a.location, a.text.as_str())).collect::<Vec<_>>(), [(17, "5")]);
        assert_eq!(r.answers[0].sums, [19]);
        assert_eq!(r.values, [WidgetValue { location: 19, text: "5".into() }]);
        assert_eq!(r.math_areas, [TextSpan { location: 2, length: 18 }]);
        assert_eq!(r.displays.iter().map(|d| (d.kind.as_str(), d.value.as_str(), d.direction.as_deref())).collect::<Vec<_>>(),
            [("math", "", Some("down")), ("sum", "5", Some("up"))]);
    }

    #[test]
    fn widgets_are_displayed_without_pixels() {
        let n = OpenNote::new("\u{FFFC}\n\u{FFFC}\n\u{FFFC}\n\u{FFFC}\nsome words".into(), vec![]);
        let widgets = vec![
            WidgetInput { location: 0, json: r#"{"kind": "wc", "direction": "down", "count": {"mode": "regex", "pattern": "("}}"#.into(), done_folded: false },
            WidgetInput { location: 2, json: r#"{"kind": "paste", "direction": "down", "paste": {"overwrite": true}}"#.into(), done_folded: false },
            WidgetInput { location: 4, json: r#"{"kind": "graph", "series": [1, 2]}"#.into(), done_folded: false },
            WidgetInput { location: 6, json: r#"{"kind": "end", "direction": "down"}"#.into(), done_folded: false },
        ];
        let d = n.widgets(widgets, vec![], vec![], vec![]).displays;
        assert_eq!((d[0].kind.as_str(), d[0].detail.as_str(), d[0].value.as_str(), d[0].error), ("count", "(", "?", true));
        assert_eq!((d[1].kind.as_str(), d[1].detail.as_str()), ("paste", "overwrite"));
        assert_eq!((d[2].kind.as_str(), d[2].known, d[2].direction.as_deref()), ("graph", false, None));
        assert_eq!((d[3].kind.as_str(), d[3].direction.as_deref()), ("end", None));
    }

    #[test]
    fn a_batch_in_progress_is_previewed_and_its_edit_replaces_the_preview() {
        let n = OpenNote::new("a\nb".into(), vec![]);
        // Mid-batch: "b" became "```\nc\n```".
        n.preview(2, 1, Some("```\nc\n```".into()), vec![]);
        assert_eq!(n.fenced_blocks(), [TextSpan { location: 2, length: 9 }]);
        // The batch's edit arrives: applied once, to the text as of before the preview.
        n.edit(2, 1, "```\nc\n```".into());
        assert_eq!(n.text(), "a\n```\nc\n```");
        assert_eq!(n.fenced_blocks(), [TextSpan { location: 2, length: 9 }]);
    }

    #[test]
    fn quote_runs() {
        let quote = |location| ParagraphStyle { location, style: "quote".into(), level: 0, done: false, numbering: None, ends_lists: false };
        // Two quotes, the first with a line quoted inside it; a run is found whole from any line of it.
        let n = OpenNote::new("x\na\n\tb\nc\ny\nd".into(), vec![quote(2), quote(4), quote(7), quote(11)]);
        let lines = |runs: Vec<QuoteRun>| runs.iter().map(|r| (r.lines.iter().map(|l| (l.paragraph.location, l.indent)).collect::<Vec<_>>(), r.base)).collect::<Vec<_>>();
        assert_eq!(lines(n.quote_runs(5, 0)), [(vec![(2, 0), (4, 1), (7, 0)], 0)]);
        assert_eq!(lines(n.quote_runs(0, 12)), [(vec![(2, 0), (4, 1), (7, 0)], 0), (vec![(11, 0)], 0)]);
    }

    #[test]
    fn numbering() {
        let item = |location, start: &str| ParagraphStyle { location, style: "numbered".into(), level: 0, done: false,
            numbering: Some(NumberingOptions { start: start.into(), format: None }), ends_lists: false };
        let defaults = vec![
            NumberFormat { style: "numbers".into(), punctuation: "period".into(), background: true, background_color: None },
            NumberFormat { style: "lowerLetters".into(), punctuation: "parenthesis".into(), background: true, background_color: None },
        ];
        // 1., a), b) nested, 2. carrying on past them; text ends a list, and `resume` carries on from the last item at its
        // indent, the new list's 1.
        let n = OpenNote::new("a\n\tb\n\tc\nd\ntext\ne\nf".into(),
            vec![item(0, "auto"), item(2, "auto"), item(5, "auto"), item(8, "auto"), item(15, "auto"), item(17, "resume")]);
        let labels: Vec<_> = n.numbering(defaults, vec![]).into_iter().map(|i| (i.label, i.continues)).collect();
        assert_eq!(labels, [("1.".into(), false), ("a)".into(), false), ("b)".into(), true), ("2.".into(), true),
                            ("1.".into(), false), ("2.".into(), true)]);
        assert_eq!(roman(1994).as_deref(), Some("MCMXCIV"));
        assert_eq!((letters(27), letters(703)), ("aa".into(), "aaa".into()));
    }

    #[test]
    fn folds() {
        let heading = |location, level| ParagraphStyle { location, style: "heading".into(), level, done: false, numbering: None, ends_lists: false };
        // A heading hides its section, up to the next heading as high, but not the blank line before that.
        let n = OpenNote::new("Top\na\n\tb\n\nNext\nc".into(), vec![heading(0, 1), heading(10, 1)]);
        assert_eq!(n.hidden_range(0), Some(TextSpan { location: 4, length: 5 }));
        // A line hides the deeper-indented ones after it; the last one, with no break, hides nothing.
        assert_eq!(n.hidden_range(4), Some(TextSpan { location: 6, length: 3 }));
        assert_eq!(n.hidden_range(15), None);
        assert_eq!(n.fold_sections(vec![0]), [FoldSection { paragraph: TextSpan { location: 0, length: 4 }, hidden: TextSpan { location: 4, length: 5 } }]);
    }

    #[test]
    fn fences_follow_edits_and_styles() {
        let n = OpenNote::new("a\n```\ncode\n```\nb".into(), vec![]);
        assert_eq!(n.fenced_blocks(), [TextSpan { location: 2, length: 13 }]);
        // A list item is never a fence.
        n.set_styles(vec![style(2, "bullet")]);
        assert_eq!(n.fenced_blocks(), []);
        n.set_styles(vec![style(2, "body")]);
        // Typing a line break inside the block, then a language on the opening fence.
        n.edit(7, 0, "x\n".into());
        assert_eq!(n.text(), "a\n```\ncx\node\n```\nb");
        n.edit(5, 0, "swift".into());
        assert_eq!(n.fenced_blocks(), [TextSpan { location: 2, length: 20 }]);
        // Deleting one of the closing fence's backticks, and it's no fence.
        n.edit(18, 1, "".into());
        assert_eq!(n.fenced_blocks(), []);
        // A new paragraph takes its first one's style until told.
        n.set_styles(vec![style(0, "quote")]);
        n.edit(1, 0, "\n```\n".into());
        assert_eq!(n.fenced_blocks(), []);
    }
}
