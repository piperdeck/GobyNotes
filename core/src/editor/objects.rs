//! Objects in the text (specs/features/widgets.md, date-stamps.md, tags.md, links.md, images.md, tables.md): making
//! them by typing or from a list, inserting them, and keeping widgets and tables on lines of their own. The Mac's
//! `NoteTextView+Widgets`, `+Stamps`, `+Tags` and `+Tables`.
//!
//! What starts the list of widgets (and tables, numbered items and stamps) is `Settings::widget_char`, `;` unless the
//! person chose another (widgets.md, "Planned: the widget character").

use super::editing::tabs;
use super::content::{Change, LineData, NEWLINE, OBJECT, Placed};
use super::{Editor, Run, style};
use crate::note::Note;
use crate::parse::{Span, tag_parser};
use serde_json::{Value as Json, json};

/// What can be made from the list, by its name after the widget character, in the list's order: widgets, a numbered
/// item, a table (before a table of contents, so `;t` offers it first) and date stamps.
pub const MACROS: [&str; 12] = ["sum", "count", "math", "end", "hr", "paste", "numlist", "table", "toc", "checklist", "now", "today"];
const STAMPS: [&str; 2] = ["now", "today"];

/// What's being typed that a list can complete: the widget list (a line holding only the widget character and a
/// name), the stamps (`;now` where a word starts mid-line), math's operations (`@root`) and variables, or tags (`#name`). `range` is what a choice replaces (the
/// character and the name, the `#` and the name); `query` what's typed after it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Completion {
    pub kind: CompletionKind,
    pub range: Span,
    pub query: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompletionKind { Widgets, Stamps, Operations, Variables, Tags }

impl CompletionKind {
    /// Its name, as the bridges give it.
    pub fn name(self) -> &'static str {
        match self {
            CompletionKind::Widgets => "widgets", CompletionKind::Stamps => "stamps", CompletionKind::Operations => "operations",
            CompletionKind::Variables => "variables", CompletionKind::Tags => "tags",
        }
    }
}

/// An object that keeps to a line of its own.
pub(super) fn is_line_object(o: &Placed) -> bool {
    o.list == "tables" || o.list == "images" || (o.list == "widgets" && o.json.get("kind").and_then(Json::as_str) != Some("numlist"))
}

fn is_letter(c: u16) -> bool { char::from_u32(c as u32).is_some_and(char::is_alphabetic) }

impl Editor {
    /// The macros offered for `query`, by the names they're offered as: their own name if it starts with the query,
    /// otherwise their first alias that does. `stamps_only` for a stamp typed mid-line.
    pub fn macros(&self, query: &str, stamps_only: bool) -> Vec<(String, String)> {
        let query = query.to_lowercase();
        MACROS.iter().filter(|m| (!stamps_only || STAMPS.contains(m)) && self.has_macro(m)).filter_map(|m| {
            if m.starts_with(&query) { return Some((m.to_string(), m.to_string())); }
            self.settings.widget_aliases.iter().find(|(alias, name)| name == m && alias.starts_with(&query))
                .map(|(alias, _)| (alias.clone(), m.to_string()))
        }).collect()
    }

    /// The macro typed as `name`: its own name or an alias.
    fn macro_named(&self, name: &str) -> Option<&'static str> {
        let name = name.to_lowercase();
        let own = self.settings.widget_aliases.iter().find(|(alias, _)| *alias == name).map_or(name.as_str(), |(_, n)| n.as_str());
        MACROS.iter().copied().find(|m| *m == own && self.has_macro(m))
    }

    /// A table's cell holds stamps and a `:paste`, and no other widget; a checklist widget, only stamps.
    fn has_macro(&self, name: &str) -> bool { !(self.is_cell || self.is_checklist) || (name == "paste" && self.is_cell) || STAMPS.contains(&name) }

    /// What a list could complete at a caret at `at`, if anything.
    pub fn completion(&self, at: usize) -> Option<Completion> {
        let c = &self.content;
        let line = c.line_of(at.min(c.text.len()));
        if c.is_in_code(line) || self.is_in_code_at(at) { return None; }
        let (start, end) = (c.content_start(line), c.end(line));
        if at <= start || at > end { return None; }
        let text = &c.text;
        let wc = self.settings.widget_char;
        // The whole list: a line of nothing but the character and letters, the caret at its end.
        if at == end && !c.lines[line].has_marker() && text[start] == wc && text[start + 1..end].iter().all(|ch| is_letter(*ch))
            && !self.macros(&String::from_utf16_lossy(&text[start + 1..end]), false).is_empty() {
            return Some(Completion { kind: CompletionKind::Widgets, range: Span::new(start, end - start), query: String::from_utf16_lossy(&text[start + 1..end]) });
        }
        // A stamp where a word starts.
        let mut word = at;
        while word > start && is_letter(text[word - 1]) { word -= 1; }
        if word < at && word > start && text[word - 1] == wc {
            let mark = word - 1;
            let starts_word = mark == start || char::from_u32(text[mark - 1] as u32).is_some_and(|p| p.is_whitespace() || "([{\"'“‘".contains(p));
            let ends_word = at == end || !char::from_u32(text[at] as u32).is_some_and(char::is_alphanumeric);
            let query = String::from_utf16_lossy(&text[word..at]);
            if starts_word && ends_word && !self.macros(&query, true).is_empty() {
                return Some(Completion { kind: CompletionKind::Stamps, range: Span::new(mark, at - mark), query });
            }
        }
        if let Some((range, query)) = self.typed_operation(at) { return Some(Completion { kind: CompletionKind::Operations, range, query }); }
        if let Some((range, query, _)) = self.typed_variable(at) { return Some(Completion { kind: CompletionKind::Variables, range, query }); }
        if self.is_cell { return None; }
        // A tag: `#` and name characters back from the caret, with only spaces (or the line's end) after it.
        if at < end && !char::from_u32(text[at] as u32).is_some_and(char::is_whitespace) { return None; }
        let mut hash = at;
        while hash > start && tag_parser::is_name_character(text[hash - 1]) { hash -= 1; }
        if hash == start || text[hash - 1] != '#' as u16 { return None; }
        let hash = hash - 1;
        let follows_tag = hash > 0 && c.objects.get(&(hash - 1)).is_some_and(|o| o.list == "tags");
        if !(hash == start || tag_parser::can_precede(text[hash - 1]) || follows_tag) { return None; }
        Some(Completion { kind: CompletionKind::Tags, range: Span::new(hash, at - hash), query: String::from_utf16_lossy(&text[hash + 1..at]) })
    }

    /// The names of this note's tags, in order, each once.
    pub fn tag_names(&self) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        for o in self.content.objects.values().filter(|o| o.list == "tags") {
            if let Some(n) = o.json.get("name").and_then(Json::as_str)
                && !names.iter().any(|m| m.to_lowercase() == n.to_lowercase()) { names.push(n.to_string()); }
        }
        names
    }

    /// Choosing `name` from the list at the caret: a macro (by its name or alias) replaces the typed name, or a tag
    /// named `name` replaces the typed `#name`. What was typed is an undo step of its own before it.
    pub(super) fn complete(&mut self, name: &str, sel: Span) -> Option<(Span, Run)> {
        let comp = self.completion(sel.location)?;
        self.commit(Run::Typing, vec![sel]);
        match comp.kind {
            CompletionKind::Operations => self.insert_operation(name, comp.range, false),
            CompletionKind::Variables => {
                let name: Vec<u16> = name.encode_utf16().collect();
                let caret = self.insert(comp.range, &name, None, LineData::default());
                Some((Span::new(caret, 0), Run::Alone))
            }
            CompletionKind::Tags => {
                let valid = !name.is_empty() && name.encode_utf16().all(tag_parser::is_name_character) && name.chars().any(char::is_alphabetic);
                if !valid { self.beep(); return Some((sel, Run::Alone)); }
                Some(self.place(comp.range, "tags", json!({"name": name})))
            }
            CompletionKind::Widgets | CompletionKind::Stamps => {
                let m = self.macro_named(name)?;
                Some(self.make_macro(m, comp.range))
            }
        }
    }

    /// A space typed at `caret` just after a whole name: `;name` on a line of its own makes the macro, and `;now` where
    /// a word starts makes a stamp, as an undo step of its own (undo gives back the name), the space not typed.
    pub(super) fn typed_macro(&mut self, caret: usize) -> Option<(Span, Run)> {
        let comp = self.completion(caret)?;
        if !matches!(comp.kind, CompletionKind::Widgets | CompletionKind::Stamps) || comp.range.end() != caret { return None; }
        let m = self.macro_named(&comp.query)?;
        if comp.kind == CompletionKind::Stamps && !STAMPS.contains(&m) { return None; }
        self.commit(Run::Typing, vec![Span::new(caret, 0)]);
        Some(self.make_macro(m, comp.range))
    }

    /// Makes macro `m` in place of `range`.
    fn make_macro(&mut self, m: &str, range: Span) -> (Span, Run) {
        match m {
            "now" | "today" => {
                let date = crate::note::iso_date_now();
                let (at, _) = self.place(range, "stamps", json!({"kind": m, "date": date}));
                // Followed by a space, unless one's there.
                let after = at.location;
                if self.content.text.get(after) != Some(&(' ' as u16)) {
                    self.insert(Span::new(after, 0), &[' ' as u16], Some(Vec::new()), LineData::default());
                }
                (Span::new(after + 1, 0), Run::Alone)
            }
            "numlist" => {
                self.delete(range);
                let line = self.content.line_of(range.location);
                self.set_style(line, Some(style("numbered")));
                (Span::new(range.location, 0), Run::Alone)
            }
            "table" => self.place_on_own_line(range, "tables", json!({"cells": [[""]]})),
            "checklist" => {
                let done = self.place_on_own_line(range, "widgets", super::checklist_widget::empty());
                self.enter_new_checklist(range.location).unwrap_or(done)
            }
            "paste" if self.is_cell => self.place(range, "widgets", json!({"kind": "paste", "direction": "down"})),
            kind => {
                let direction = match kind { "sum" | "count" | "math" => "both", _ => "down" };
                self.place_on_own_line(range, "widgets", json!({"kind": kind, "direction": direction}))
            }
        }
    }

    /// Replaces `range` with an object, its text plain; the caret after it.
    pub(super) fn place(&mut self, range: Span, list: &str, json: Json) -> (Span, Run) {
        let lines = vec![self.content.lines[self.content.line_of(range.location)].clone()];
        let object = Placed { list: list.into(), json: json.as_object().cloned().unwrap_or_default() };
        self.change(Change { at: range.location, removed: range.length, text: vec![OBJECT], marks: Vec::new(), objects: vec![(0, object)], lines });
        (Span::new(range.location + 1, 0), Run::Alone)
    }

    /// Replaces `range` (a line's text) with an object that keeps to its own line, and leaves the caret on an empty
    /// line below it (the next line, when that's empty already).
    fn place_on_own_line(&mut self, range: Span, list: &str, json: Json) -> (Span, Run) {
        let c = &self.content;
        let end = range.end();
        let reuse_next = end < c.text.len() && c.text[end] == NEWLINE && {
            let next = c.line_of(end + 1);
            c.start(next) == end + 1 && c.end(next) == end + 1
        };
        let line = c.line_of(range.location);
        let data = LineData { style: None, ..c.lines[line].clone() };
        let object = Placed { list: list.into(), json: json.as_object().cloned().unwrap_or_default() };
        let mut text = vec![OBJECT];
        let mut lines = vec![data];
        if !reuse_next { text.push(NEWLINE); lines.push(LineData::default()); }
        self.change(Change { at: range.location, removed: range.length, text, marks: Vec::new(), objects: vec![(0, object)], lines });
        (Span::new(range.location + 2, 0), Run::Alone)
    }

    /// Inserts an object (a link, an image, a stamp, a widget…) in place of the selection. One that keeps to a line
    /// of its own gets one, with line breaks around it as needed.
    pub(super) fn insert_object(&mut self, list: &str, json: Note, sel: Span) -> Option<(Span, Run)> {
        let is_checklist = list == "widgets" && json.get("kind").and_then(Json::as_str) == Some("checklist");
        let json = if is_checklist && !json.contains_key("content") { super::checklist_widget::empty().as_object().cloned().unwrap() } else { json };
        let object = Placed { list: list.into(), json };
        if self.is_cell || !is_line_object(&object) { return Some(self.place(sel, list, Json::Object(object.json))); }
        let c = &self.content;
        let line = c.line_of(sel.location);
        let before = sel.location > c.start(line);
        let after = sel.end() < c.end(c.line_of(sel.end()));
        let mut text = Vec::new();
        let mut lines = vec![c.lines[line].clone()];
        if before { text.push(NEWLINE); lines.push(LineData::default()); }
        let at = text.len();
        text.push(OBJECT);
        if after || sel.end() == c.text.len() { text.push(NEWLINE); lines.push(LineData::default()); }
        if !before { lines[0] = LineData { style: None, ..lines[0].clone() }; }
        let end = sel.location + at + 1;
        self.change(Change { at: sel.location, removed: sel.length, text, marks: Vec::new(), objects: vec![(at, object)], lines });
        if is_checklist { return self.enter_new_checklist(end - 1); }
        Some((Span::new((end + 1).min(self.content.text.len()), 0), Run::Alone))
    }

    /// Whether the character at `at` keeps to a line of its own (a widget, a table, an image).
    pub(super) fn is_line_object_at(&self, at: usize) -> bool {
        !self.is_cell && self.content.objects.get(&at).is_some_and(is_line_object)
    }

    /// Typing right after a widget starts a new line first; typing right before one (at the start of its line)
    /// pushes it down a line. Gives where the typing goes.
    pub(super) fn off_object_lines(&mut self, sel: Span) -> Span {
        if sel.length > 0 { return sel; }
        let at = sel.location;
        let len = self.content.text.len();
        let line_end = at == len || self.content.text[at] == NEWLINE;
        let line_start = at == 0 || self.content.text[at - 1] == NEWLINE;
        // In a checklist widget, the new line is an item as the image is.
        let line = self.content.line_of(at);
        let (indent, new) = if self.is_checklist { (self.content.indent(line), super::lists::continued(&self.content.lines[line])) } else { (0, LineData::default()) };
        if at > 0 && self.is_line_object_at(at - 1) && line_end {
            let mut text = vec![NEWLINE];
            text.extend(tabs(indent));
            let caret = self.insert(sel, &text, Some(Vec::new()), new);
            return Span::new(caret, 0);
        }
        if at < len && self.is_line_object_at(at) && line_start {
            let data = self.content.lines[self.content.line_of(at)].clone();
            self.change(Change { at, removed: 0, text: vec![NEWLINE], marks: Vec::new(), objects: Vec::new(), lines: vec![new, data] });
            return Span::new(at, 0);
        }
        sel
    }

    /// Backspace at the start of a line with text that follows a widget's line selects the widget, rather than
    /// pulling the line up beside it.
    pub(super) fn select_object_before(&self, sel: Span) -> Option<Span> {
        let at = sel.location;
        let c = &self.content;
        if sel.length > 0 || at < 2 || c.text[at - 1] != NEWLINE || !self.is_line_object_at(at - 2) { return None; }
        let line = c.line_of(at);
        (c.end(line) > c.start(line)).then(|| Span::new(at - 2, 1))
    }

    /// Return at the end of a `---` line (or `***`, `___`) makes it a horizontal rule.
    pub(super) fn markdown_rule(&mut self, sel: Span) -> Option<(Span, Run)> {
        let c = &self.content;
        let line = c.line_of(sel.location);
        if self.is_checklist || sel.length > 0 || sel.location != c.end(line) || c.lines[line].has_marker() || c.is_in_code(line) { return None; }
        let text: String = String::from_utf16_lossy(&c.text[c.start(line)..c.end(line)]);
        let trimmed = text.trim_matches(|ch: char| ch == ' ' || ch == '\t');
        let first = trimmed.chars().next()?;
        if trimmed.chars().count() < 3 || !"-*_".contains(first) || !trimmed.chars().all(|ch| ch == first) { return None; }
        let start = c.start(line);
        Some(self.place_on_own_line(Span::new(start, c.end(line) - start), "widgets", json!({"kind": "hr", "direction": "down"})))
    }
}
