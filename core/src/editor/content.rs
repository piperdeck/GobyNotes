//! A note's content as its editor holds it (specs/old/edit-api.md, "The content"): the text, its formatting by
//! kind, the objects on its U+FFFCs, and each line's data, loaded from the note's JSON and written back to it. Every
//! change to it is a `Change`, and applying one gives back the change that undoes it, exactly.

use crate::note::{self, Note};
use crate::parse::Span;
use serde_json::{Value as Json, json};
use std::collections::BTreeMap;

pub const NEWLINE: u16 = 0x0A;
pub const TAB: u16 = 0x09;
pub const OBJECT: u16 = 0xFFFC;
/// A line break that doesn't end its line (⇧⏎).
pub const LINE_BREAK: u16 = 0x2028;

/// The lists of objects that sit on a U+FFFC, each at its `location` (format/NoteFormat.md, "Objects in the text").
const LOCATED: [&str; 7] = ["links", "images", "widgets", "tables", "stamps", "checklist", "tags"];
/// Formatting kinds kept as plain ranges; highlights are `highlight-<color>`.
const PLAIN_KINDS: [&str; 3] = ["bold", "italic", "strikethrough"];

/// The keys of a note an editor owns: its text and everything placed in it, and its lines' data. A note's other keys
/// are kept as they were when it was opened, and may have changed since (`NoteLibrary::write_edit`).
pub fn owned_keys() -> impl Iterator<Item = &'static str> {
    ["text", "highlights", "styles", "collapsed", "anchors", "smartChecklists"].into_iter().chain(PLAIN_KINDS).chain(LOCATED)
}

/// A line's own data: its `styles` entry without `line` (none: body text), its `anchors` entry without `line`, and
/// whether it's folded (`collapsed`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LineData {
    pub style: Option<Note>,
    pub anchor: Option<Note>,
    pub folded: bool,
}

impl LineData {
    pub fn styled(style: Json) -> Self { LineData { style: style.as_object().cloned(), ..Default::default() } }
    /// The style's name: `body` when it has none.
    pub fn name(&self) -> &str { self.style.as_ref().and_then(|s| s.get("style")).and_then(Json::as_str).unwrap_or("body") }
    /// A heading's level, 1–6, or 0.
    pub fn heading(&self) -> usize {
        if self.name() != "heading" { return 0; }
        self.style.as_ref().and_then(|s| s.get("level")).and_then(Json::as_i64).unwrap_or(1).clamp(1, 6) as usize
    }
    /// A list item or quote: a line with a marker, which is never a fence or a heading.
    pub fn has_marker(&self) -> bool { matches!(self.name(), "bullet" | "checklist" | "quote" | "numbered") }
    pub fn is_checkbox(&self) -> bool { self.name() == "checklist" }
    /// Just the style, as a new line gets it.
    pub fn style_only(&self) -> LineData { LineData { style: self.style.clone(), ..Default::default() } }
}

/// An object on a U+FFFC: the list it's in and its JSON, without `location`.
#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    pub list: String,
    pub json: Note,
}

/// The characters from `at` (`removed` of them) replaced by `text`, which has the formatting `marks` and the objects
/// `objects` (both relative to `text`). `lines` is the data of every line the result touches, from the line holding
/// `at` on: one more than `text` has `\n`s.
#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    pub at: usize,
    pub removed: usize,
    pub text: Vec<u16>,
    pub marks: Vec<(String, Span)>,
    pub objects: Vec<(usize, Placed)>,
    pub lines: Vec<LineData>,
}

impl Change {
    /// Where a position before the change is after it: one inside what's replaced goes to the end of the new text.
    pub fn map(&self, p: usize) -> usize {
        if p < self.at { p } else if p >= self.at + self.removed { p - self.removed + self.text.len() } else { self.at + self.text.len() }
    }
}

/// A piece of the content: its text, and its formatting and objects relative to it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Fragment {
    pub text: Vec<u16>,
    pub marks: Vec<(String, Span)>,
    pub objects: Vec<(usize, Placed)>,
}

impl Fragment {
    /// Its first `len` characters.
    pub fn truncate(&mut self, len: usize) {
        self.text.truncate(len);
        self.marks.retain_mut(|(_, s)| { s.length = s.length.min(len.saturating_sub(s.location)); s.length > 0 });
        self.objects.retain(|(at, _)| *at < len);
    }

    /// `other` after this one.
    pub fn append(&mut self, other: Fragment) {
        let shift = self.text.len();
        self.marks.extend(other.marks.into_iter().map(|(k, s)| (k, Span::new(s.location + shift, s.length))));
        self.objects.extend(other.objects.into_iter().map(|(at, o)| (at + shift, o)));
        self.text.extend(other.text);
    }
}

/// An object that isn't on a U+FFFC, kept to be written back as it was.
#[derive(Debug, Clone, PartialEq)]
struct Stray {
    list: String,
    json: Note,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Content {
    pub text: Vec<u16>,
    /// Each formatting kind's ranges, sorted and never overlapping or touching.
    pub marks: BTreeMap<String, Vec<Span>>,
    pub objects: BTreeMap<usize, Placed>,
    pub lines: Vec<LineData>,
    /// Where each line starts.
    starts: Vec<usize>,
    strays: Vec<Stray>,
    /// The rest of the note, kept as it was.
    rest: Note,
    /// Each line is a table's cell, so none makes a code block with another.
    pub(super) cells: bool,
    /// The fenced blocks, worked out once per change.
    blocks: BlockCache,
}

/// A cache that's never part of what the content is (two contents are equal whatever it holds).
#[derive(Debug, Clone, Default)]
struct BlockCache(std::cell::RefCell<Option<Vec<(usize, usize)>>>);

impl PartialEq for BlockCache {
    fn eq(&self, _: &Self) -> bool { true }
}

/// A checklist widget's key for whether checked items go in a Done section.
pub(super) const DONE_SECTION: &str = "doneSection";

impl Content {
    /// Plain text with no formatting, objects or styles, in a note of its own.
    pub fn plain(text: &str) -> Content {
        let mut note = Note::new();
        note.insert("text".into(), text.into());
        Content::from_note(note)
    }

    /// The content of `note`, formatVersion 2's (`note::load` reads any file as one).
    pub fn from_note(mut note: Note) -> Content {
        let text: Vec<u16> = note.remove("text").and_then(|t| t.as_str().map(|s| s.encode_utf16().collect())).unwrap_or_default();
        let starts = line_starts(&text);
        let mut lines = vec![LineData::default(); starts.len()];
        let mut marks: BTreeMap<String, Vec<Span>> = BTreeMap::new();
        let range = |v: &Json| -> Option<Span> {
            let a = v.as_array()?;
            let (at, length) = (a.first()?.as_u64()? as usize, a.get(1)?.as_u64()? as usize);
            (at + length <= text.len() && length > 0).then(|| Span::new(at, length))
        };
        for kind in PLAIN_KINDS {
            for r in note.remove(kind).and_then(|v| v.as_array().cloned()).unwrap_or_default() {
                if let Some(s) = range(&r) { marks.entry(kind.into()).or_default().push(s); }
            }
        }
        for h in note.remove("highlights").and_then(|v| v.as_array().cloned()).unwrap_or_default() {
            let color = h.get(2).and_then(Json::as_str).unwrap_or("yellow");
            if let Some(s) = range(&h) { marks.entry(format!("highlight-{color}")).or_default().push(s); }
        }
        for spans in marks.values_mut() { *spans = merged(std::mem::take(spans)); }
        let mut objects = BTreeMap::new();
        let mut strays = Vec::new();
        for list in LOCATED {
            let Some(Json::Array(items)) = note.remove(list) else { continue };
            for item in items {
                let Json::Object(mut json) = item else { continue };
                let at = json.get("location").and_then(Json::as_u64).map(|l| l as usize);
                match at {
                    Some(at) if text.get(at) == Some(&OBJECT) && !objects.contains_key(&at) => {
                        json.remove("location");
                        objects.insert(at, Placed { list: list.into(), json });
                    }
                    _ => strays.push(Stray { list: list.into(), json }),
                }
            }
        }
        let count = lines.len();
        let line = |v: &Note| v.get("line").and_then(Json::as_u64).map(|l| l as usize).filter(|l| *l < count);
        for s in note.remove("styles").and_then(|v| v.as_array().cloned()).unwrap_or_default() {
            let Json::Object(mut s) = s else { continue };
            if let Some(k) = line(&s) { s.remove("line"); lines[k].style = Some(s); }
        }
        for c in note.remove("collapsed").and_then(|v| v.as_array().cloned()).unwrap_or_default() {
            if let Some(k) = c.as_u64().map(|l| l as usize).filter(|l| *l < count) { lines[k].folded = true; }
        }
        for a in note.remove("anchors").and_then(|v| v.as_array().cloned()).unwrap_or_default() {
            let Json::Object(mut a) = a else { continue };
            if let Some(k) = line(&a) { a.remove("line"); lines[k].anchor = Some(a); }
        }
        Content { text, marks, objects, lines, starts, strays, rest: note, cells: false, blocks: BlockCache::default() }
    }

    /// The note, with this content.
    pub fn to_note(&self) -> Note { note::normalize(self.raw_note()) }

    /// A checklist widget's `content`, when this is one's.
    pub(super) fn to_widget_content(&self) -> Note {
        let mut note = self.raw_note();
        note.remove(DONE_SECTION);
        note::normalize_content(note)
    }

    /// Whether a checklist widget's list has a Done section: its widget's choice, kept with its content once it's read
    /// (`content_in`) and never written there.
    pub(super) fn has_done(&self) -> bool { self.rest.get(DONE_SECTION) != Some(&Json::Bool(false)) }
    pub(super) fn set_has_done(&mut self, on: bool) {
        if on { self.rest.remove(DONE_SECTION); } else { self.rest.insert(DONE_SECTION.into(), false.into()); }
    }

    fn raw_note(&self) -> Note {
        let mut note = self.rest.clone();
        note.insert("text".into(), String::from_utf16_lossy(&self.text).into());
        let ranges = |kind: &str| -> Vec<Json> {
            self.marks.get(kind).map(|s| s.iter().map(|s| json!([s.location, s.length])).collect()).unwrap_or_default()
        };
        for kind in PLAIN_KINDS { note.insert(kind.into(), Json::Array(ranges(kind))); }
        let mut highlights: Vec<(Span, &str)> = self.marks.iter()
            .filter_map(|(k, spans)| k.strip_prefix("highlight-").map(|c| spans.iter().map(move |s| (*s, c))))
            .flatten().collect();
        highlights.sort();
        note.insert("highlights".into(), highlights.into_iter().map(|(s, c)| json!([s.location, s.length, c])).collect());
        let mut lists: BTreeMap<&str, Vec<Json>> = BTreeMap::new();
        for (at, o) in &self.objects {
            let mut json = Note::new();
            json.insert("location".into(), (*at).into());
            json.extend(o.json.clone());
            lists.entry(o.list.as_str()).or_default().push(Json::Object(json));
        }
        for s in &self.strays { lists.entry(s.list.as_str()).or_default().push(Json::Object(s.json.clone())); }
        for list in LOCATED { note.insert(list.into(), Json::Array(lists.remove(list).unwrap_or_default())); }
        let mut styles = Vec::new();
        let mut collapsed = Vec::new();
        let mut anchors = Vec::new();
        for (k, line) in self.lines.iter().enumerate() {
            let entry = |o: &Note| { let mut e = Note::new(); e.insert("line".into(), k.into()); e.extend(o.clone()); Json::Object(e) };
            if let Some(s) = &line.style { styles.push(entry(s)); }
            if line.folded { collapsed.push(json!(k)); }
            if let Some(a) = &line.anchor { anchors.push(entry(a)); }
        }
        note.insert("styles".into(), Json::Array(styles));
        note.insert("collapsed".into(), Json::Array(collapsed));
        note.insert("anchors".into(), Json::Array(anchors));
        note
    }

    /// Takes everything in `from` that isn't its text, formatting, objects on characters or lines.
    pub(super) fn take_rest(&mut self, from: Content) { self.strays = from.strays; self.rest = from.rest; }

    /// The note's own choice about smart checklists (none: the setting decides).
    pub fn smart_checklists(&self) -> Option<bool> { self.rest.get("smartChecklists").and_then(Json::as_bool) }
    pub fn set_smart_checklists(&mut self, choice: Option<bool>) {
        match choice { Some(on) => { self.rest.insert("smartChecklists".into(), on.into()); } None => { self.rest.remove("smartChecklists"); } }
    }

    // MARK: Lines

    pub fn line_count(&self) -> usize { self.starts.len() }
    /// The line holding `at`.
    pub fn line_of(&self, at: usize) -> usize { self.starts.partition_point(|s| *s <= at).saturating_sub(1) }
    pub fn start(&self, line: usize) -> usize { self.starts[line] }
    /// Where line `line`'s text ends, before its `\n`.
    pub fn end(&self, line: usize) -> usize { self.starts.get(line + 1).map_or(self.text.len(), |s| s - 1) }
    /// Where the next line starts, or the end of the text.
    pub fn next(&self, line: usize) -> usize { self.starts.get(line + 1).copied().unwrap_or(self.text.len()) }
    /// How many tabs it starts with.
    pub fn indent(&self, line: usize) -> usize {
        self.text[self.start(line)..self.end(line)].iter().take_while(|c| **c == TAB).count()
    }
    /// Where its text starts, after its tabs.
    pub fn content_start(&self, line: usize) -> usize { self.start(line) + self.indent(line) }
    pub fn is_content_empty(&self, line: usize) -> bool { self.content_start(line) == self.end(line) }

    /// A fence line: no list or quote style, then (after any tabs) ``` and an optional language name.
    pub fn is_fence(&self, line: usize) -> bool {
        if self.lines[line].has_marker() { return false; }
        let content = &self.text[self.content_start(line)..self.end(line)];
        let tick = '`' as u16;
        content.len() >= 3 && content[..3] == [tick; 3]
            && char::decode_utf16(content[3..].iter().copied()).all(|c| c.is_ok_and(|c| c.is_alphanumeric() || "+-#_.".contains(c)))
    }

    /// Every complete fenced code block, as its first and last lines: worked out from the top once per change.
    pub fn fenced_blocks(&self) -> Vec<(usize, usize)> {
        if let Some(b) = self.blocks.0.borrow().as_ref() { return b.clone(); }
        let blocks = self.find_fenced_blocks();
        *self.blocks.0.borrow_mut() = Some(blocks.clone());
        blocks
    }

    fn find_fenced_blocks(&self) -> Vec<(usize, usize)> {
        let mut blocks = Vec::new();
        if self.cells { return blocks; }
        let mut open = None;
        for k in 0..self.line_count() {
            if self.is_fence(k) {
                match open.take() { Some(o) => blocks.push((o, k)), None => open = Some(k) }
            }
        }
        blocks
    }

    pub fn is_in_code(&self, line: usize) -> bool { self.fenced_blocks().iter().any(|(a, b)| (*a..=*b).contains(&line)) }

    // MARK: Pieces

    /// The text from `range`, with its formatting and objects.
    pub fn fragment(&self, range: Span) -> Fragment {
        let mut marks = Vec::new();
        for (kind, spans) in &self.marks {
            for s in &spans[spans.partition_point(|s| s.end() <= range.location)..] {
                if s.location >= range.end() { break; }
                let (a, b) = (s.location.max(range.location), s.end().min(range.end()));
                if a < b { marks.push((kind.clone(), Span::new(a - range.location, b - a))); }
            }
        }
        let objects = self.objects.range(range.location..range.end()).map(|(at, o)| (at - range.location, o.clone())).collect();
        Fragment { text: self.text[range.location..range.end()].to_vec(), marks, objects }
    }

    /// The formatting kinds on the character at `at`.
    pub fn kinds_at(&self, at: usize) -> Vec<String> {
        self.marks.iter().filter(|(_, spans)| spans.iter().any(|s| s.contains(at))).map(|(k, _)| k.clone()).collect()
    }

    /// The data of every line from the one holding `at` through the one holding `end`.
    pub fn lines_touched(&self, at: usize, end: usize) -> Vec<LineData> {
        self.lines[self.line_of(at)..=self.line_of(end)].to_vec()
    }

    // MARK: Changing

    /// Applies `c`, giving back the change that undoes it.
    pub fn apply(&mut self, c: &Change) -> Change {
        let end = c.at + c.removed;
        assert!(end <= self.text.len(), "change past the end of the text");
        let added = c.text.iter().filter(|ch| **ch == NEWLINE).count();
        assert_eq!(c.lines.len(), added + 1, "a change needs the data of every line it leaves");
        let (first, last) = (self.line_of(c.at), self.line_of(end));
        let old = self.fragment(Span::new(c.at, c.removed));
        let inverse = Change {
            at: c.at, removed: c.text.len(), text: old.text, marks: old.marks, objects: old.objects,
            lines: self.lines[first..=last].to_vec(),
        };
        let n = c.text.len();
        // Fences are lines of backticks with no marker: only a change to backticks, line breaks or lines' data can
        // change where the blocks are.
        let fencey = |t: &[u16]| t.iter().any(|ch| *ch == NEWLINE || *ch == '`' as u16);
        if fencey(&inverse.text) || fencey(&c.text) || inverse.lines != c.lines { *self.blocks.0.borrow_mut() = None; }
        self.text.splice(c.at..end, c.text.iter().copied());
        for spans in self.marks.values_mut() { *spans = shifted(spans, c.at, c.removed, n); }
        for (kind, s) in &c.marks {
            self.marks.entry(kind.clone()).or_default().push(Span::new(c.at + s.location, s.length));
        }
        for spans in self.marks.values_mut() { *spans = merged(std::mem::take(spans)); }
        self.marks.retain(|_, s| !s.is_empty());
        let moved: Vec<(usize, Placed)> = std::mem::take(&mut self.objects).into_iter()
            .filter(|(at, _)| *at < c.at || *at >= end)
            .map(|(at, o)| (if at >= end { at - c.removed + n } else { at }, o)).collect();
        self.objects = moved.into_iter().collect();
        for (at, o) in &c.objects { self.objects.insert(c.at + at, o.clone()); }
        self.lines.splice(first..=last, c.lines.iter().cloned());
        let tail: Vec<usize> = self.starts[last + 1..].iter().map(|s| s + n - c.removed).collect();
        self.starts.truncate(first + 1);
        self.starts.extend(c.text.iter().enumerate().filter(|(_, ch)| **ch == NEWLINE).map(|(i, _)| c.at + i + 1));
        self.starts.extend(tail);
        inverse
    }
}

fn line_starts(text: &[u16]) -> Vec<usize> {
    std::iter::once(0).chain(text.iter().enumerate().filter(|(_, c)| **c == NEWLINE).map(|(i, _)| i + 1)).collect()
}

/// Ranges sorted, with those that overlap or touch made one.
fn merged(mut spans: Vec<Span>) -> Vec<Span> {
    spans.retain(|s| s.length > 0);
    spans.sort();
    let mut out: Vec<Span> = Vec::with_capacity(spans.len());
    for s in spans {
        match out.last_mut() {
            Some(last) if s.location <= last.end() => last.length = last.length.max(s.end() - last.location),
            _ => out.push(s),
        }
    }
    out
}

/// `spans` after `removed` characters at `at` are replaced by `n`. What's inserted takes none of them (its own
/// formatting comes with it), so a range it lands inside is split around it.
fn shifted(spans: &[Span], at: usize, removed: usize, n: usize) -> Vec<Span> {
    let end = at + removed;
    let gone = |p: usize| if p <= at { p } else if p >= end { p - removed } else { at };
    let mut out = Vec::with_capacity(spans.len() + 1);
    for s in spans {
        let (a, b) = (gone(s.location), gone(s.end()));
        if a >= b { continue; }
        if b <= at { out.push(Span::new(a, b - a)); }
        else if a >= at { out.push(Span::new(a + n, b - a)); }
        else {
            out.push(Span::new(a, at - a));
            out.push(Span::new(at + n, b - at));
        }
    }
    out
}
