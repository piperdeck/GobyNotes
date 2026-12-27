//! Copy and paste (specs/features/copy-and-paste.md): what the selection gives other apps and Goby, and what
//! pasting does with what comes back. The Mac's `insertPasted`, `reindent`, `styledFragment` and `plainCopy`.

use super::content::{Change, Content, LineData, NEWLINE, TAB};
use super::markdown::{self, FirstLine, ImportOptions, MarkdownOptions};
use super::{Editor, Input, Made, Run, Step};
use crate::note::Note;
use crate::parse::Span;
use serde_json::{Value as Json, json};

/// What copying the selection gives: Goby's own format (a note holding the selection), Markdown for other apps,
/// and the plain text (Plain Copy).
#[derive(Debug, Clone, PartialEq)]
pub struct Copied {
    pub note: Note,
    pub markdown: String,
    pub plain: String,
}

impl Content {
    /// What's in `sel` as a note of its own: its text, formatting and objects, and each line's style when the selection
    /// takes the line's text whole (a line copied only in part is body text).
    pub fn part(&self, sel: Span) -> Content {
        let c = self;
        let frag = c.fragment(sel);
        let mut note = Note::new();
        note.insert("text".into(), String::from_utf16_lossy(&frag.text).into());
        let mut lists: std::collections::BTreeMap<String, Vec<Json>> = Default::default();
        for (at, o) in &frag.objects {
            let mut j = o.json.clone();
            j.insert("location".into(), (*at).into());
            lists.entry(o.list.clone()).or_default().push(Json::Object(j));
        }
        for (list, items) in lists { note.insert(list, Json::Array(items)); }
        let mut highlights = Vec::new();
        for (kind, span) in &frag.marks {
            let range = json!([span.location, span.length]);
            match kind.strip_prefix("highlight-") {
                Some(color) => highlights.push(json!([span.location, span.length, color])),
                None => note.entry(kind.clone()).or_insert_with(|| json!([])).as_array_mut().unwrap().push(range),
            }
        }
        note.insert("highlights".into(), Json::Array(highlights));
        let (first, last) = (c.line_of(sel.location), c.line_of(sel.end()));
        let mut styles = Vec::new();
        let mut anchors = Vec::new();
        for k in first..=last {
            let whole = sel.location <= c.content_start(k) && sel.end() >= c.end(k) && !c.is_in_code(k);
            if !whole { continue; }
            if let Some(s) = &c.lines[k].style { let mut s = s.clone(); s.insert("line".into(), (k - first).into()); styles.push(Json::Object(s)); }
            if let Some(a) = &c.lines[k].anchor { let mut a = a.clone(); a.insert("line".into(), (k - first).into()); anchors.push(Json::Object(a)); }
        }
        note.insert("styles".into(), Json::Array(styles));
        note.insert("anchors".into(), Json::Array(anchors));
        Content::from_note(note)
    }

    /// Whether it holds an object that keeps to a line of its own.
    pub(super) fn has_line_objects(&self) -> bool { self.objects.values().any(super::objects::is_line_object) }
}

impl Editor {
    /// What copying the selections gives, one per line. `stamp_text` writes a stamp for other apps, in the format and zone the person chose.
    pub fn copy(&self, selection: &[Span], note_id: &str, stamp_text: &dyn Fn(&Note) -> String, note_title: &dyn Fn(&str) -> Option<String>) -> Copied {
        let mut sels = selection.to_vec();
        sels.sort();
        if sels.len() > 1 { sels.retain(|s| s.length > 0); }
        let part = super::cursors::joined(sels.into_iter().map(|s| self.content.part(s)).collect());
        let options = MarkdownOptions { note_id: note_id.into(), widget_char: char::from_u32(self.settings.widget_char as u32).unwrap_or(';'), stamp_text, note_title };
        let markdown = markdown::export(&part, &options);
        let markdown = if part.text.last() == Some(&NEWLINE) || markdown.is_empty() { markdown } else { markdown.strip_suffix('\n').unwrap_or(&markdown).to_string() };
        let plain = markdown::plain(&part, &options);
        Copied { note: part.to_note(), markdown, plain }
    }

    /// How the first line of what's pasted at `range` is taken, and where it goes: whole lines pasted after a line's
    /// tabs (or at the start of a heading's text) go in above it, the tabs staying with that line.
    fn paste_place(&self, sel: Span, ends_line: bool) -> (Span, FirstLine) {
        let c = &self.content;
        let line = c.line_of(sel.location);
        let (start, content_start) = (c.start(line), c.content_start(line));
        let mut range = sel;
        if sel.length == 0 && ends_line && !c.lines[line].has_marker() && sel.location == content_start { range.location = start; }
        let mode = if range.location == start { FirstLine::Convert }
            else if range.location == content_start { if c.lines[line].has_marker() { FirstLine::Strip } else { FirstLine::Convert } }
            else { FirstLine::Keep };
        (range, mode)
    }

    /// Pastes text: Markdown made structure (`plain` false), with the formatting typing would have (`kinds`), or exactly
    /// as it is (Plain Paste).
    pub(super) fn paste_text(&mut self, text: &str, plain: bool, sel: Span, kinds: Vec<String>) -> Option<(Span, Run)> {
        if self.is_cell {
            let in_code = self.pastes_plain || self.is_in_code_at(sel.location);
            let cell = self.importing(|o| super::Cell::read(text, &ImportOptions { in_code, kinds, widget_chars: o.widget_chars.clone(), ..*o }));
            let (_, mode) = self.paste_place(sel, false);
            return self.paste_content(cell.content(), sel, mode);
        }
        let ends_line = text.ends_with('\n') || text.ends_with('\r');
        let (_, mode) = self.paste_place(sel, ends_line);
        let incoming = self.import(text, mode, plain || self.is_in_code_at(sel.location), if plain { Vec::new() } else { kinds });
        self.paste_content(incoming, sel, mode)
    }

    /// Pasted text as it would be on lines of its own.
    pub(super) fn imported(&self, text: &str) -> Content { self.import(text, FirstLine::Convert, false, Vec::new()) }

    pub(super) fn import(&self, text: &str, first_line: FirstLine, in_code: bool, kinds: Vec<String>) -> Content {
        let in_code = in_code || self.pastes_plain;
        self.importing(|o| markdown::import(text, &ImportOptions { first_line, in_code, kinds, widget_chars: o.widget_chars.clone(), ..*o }))
    }

    /// Reads text with this note's settings: `f` gets them.
    pub(super) fn importing<T>(&self, f: impl FnOnce(&ImportOptions) -> T) -> T {
        let wc = char::from_u32(self.settings.widget_char as u32).unwrap_or(';');
        f(&ImportOptions {
            first_line: FirstLine::Convert, in_code: false, kinds: Vec::new(), widget_chars: vec![':', wc], aliases: &self.settings.widget_aliases,
            note_title: &|_| None, utc_offset_minutes: self.settings.utc_offset_minutes,
        })
    }

    /// Pastes Goby's own format (copied from a note or a table): everything kept.
    pub(super) fn paste_note(&mut self, note: Note, sel: Span) -> Option<(Span, Run)> {
        // (Copied from before checklist widgets, its Done sections become them.)
        let mut incoming = Content::from_note(super::converted(&note).map_or(note, |c| c.note));
        if self.is_cell { incoming = super::Cell::of(&incoming).content(); }
        let ends_line = incoming.text.last() == Some(&NEWLINE);
        let (_, mode) = self.paste_place(sel, ends_line);
        self.paste_content(incoming, sel, mode)
    }

    /// Pastes text with the formatting it came with.
    pub(super) fn paste_rich(&mut self, note: Note, sel: Span) -> Option<(Span, Run)> {
        let text = Content::from_note(note.clone()).text;
        if self.is_in_code_at(sel.location) { return self.paste_text(&String::from_utf16_lossy(&text), true, sel, Vec::new()); }
        let (_, mode) = self.paste_place(sel, text.last() == Some(&NEWLINE) && !self.is_cell);
        let incoming = if self.is_cell { self.rich_in_cell(note) } else { self.imported_rich(note, mode) };
        self.paste_content(incoming, sel, mode)
    }

    pub(super) fn imported_rich(&self, note: Note, first_line: FirstLine) -> Content {
        if self.pastes_plain { return Content::from_note(note); }
        self.importing(|o| markdown::import_content(Content::from_note(note), &ImportOptions { first_line, widget_chars: o.widget_chars.clone(), kinds: Vec::new(), ..*o }))
    }

    /// For a paste that can make formatting: a copy of this editor that pastes as plain text, and what to give it.
    pub(super) fn with_plain_paste(&self, input: &Input) -> Option<(Editor, Input)> {
        if self.pastes_plain { return None; }
        let input = match input {
            Input::Paste { plain: false, .. } => input.clone(),
            Input::PasteRich { note, plain } => {
                let plain = plain.clone().unwrap_or_else(|| Content::plain(&String::from_utf16_lossy(&Content::from_note(note.clone()).text)).to_note());
                Input::PasteRich { note: plain, plain: None }
            }
            _ => return None,
        };
        Some((self.plain_paster(), input))
    }

    pub(super) fn plain_paster(&self) -> Editor {
        let mut ed = Editor::new(self.content.clone(), self.settings.clone());
        (ed.is_cell, ed.is_checklist, ed.pastes_plain, ed.typing) = (self.is_cell, self.is_checklist, true, self.typing.clone());
        ed
    }

    /// Makes the paste just done two steps, when `plain`, which has pasted the same as plain text, came out different: the
    /// plain text, then its formatting, so that undo gives the plain text first.
    pub(super) fn split_paste(&mut self, mut plain: Editor) {
        let (a, b) = (&self.content, &plain.content);
        if a.text == b.text && a.marks == b.marks && a.objects == b.objects && a.lines == b.lines { return; }
        let Some(text) = plain.undo.pop() else { return };
        let Some(mut formatting) = self.undo.pop() else { return };
        // From the plain text back to what was there, then the paste as it was made.
        let back = text.changes.iter().rev().map(|m| Made { change: m.inverse.clone(), inverse: m.change.clone(), line: m.line });
        formatting.changes = back.chain(std::mem::take(&mut formatting.changes)).collect();
        formatting.before = text.after.clone();
        if let Some(cells) = &mut formatting.cells { cells.0 = text.cells.as_ref().map(|c| c.1.clone()).unwrap_or_default(); }
        formatting.run = Run::Alone;
        self.undo.extend([Step { run: Run::Alone, ..text }, formatting]);
    }

    fn paste_content(&mut self, mut p: Content, mut sel: Span, mut mode: FirstLine) -> Option<(Span, Run)> {
        if self.is_checklist { (p, sel, mode) = self.as_items(p, sel, mode); }
        if p.text.is_empty() { return if sel.length > 0 { self.delete_backward(sel) } else { None }; }
        let ends_line = p.text.last() == Some(&NEWLINE);
        let (range, _) = self.paste_place(sel, ends_line);
        let c = &self.content;
        let line = c.line_of(range.location);
        let at_start = range.location == c.start(line);
        // Lines take the level of the line they're pasted on, keeping how much deeper each was than the others; the
        // first keeps the indent already there unless it's pasted at the line's very start.
        if p.line_count() > 1 {
            let base = c.indent(line);
            let lines: Vec<usize> = (0..p.line_count()).filter(|&k| !(p.is_content_empty(k) && p.indent(k) == 0)).collect();
            if let Some(least) = lines.iter().map(|&k| p.indent(k)).min() {
                for &k in lines.iter().rev() {
                    let indent = if k == 0 && !at_start { 0 } else { base + p.indent(k) - least };
                    if indent == p.indent(k) { continue; }
                    let data = p.lines[k].clone();
                    p.apply(&Change { at: p.start(k), removed: p.indent(k), text: vec![TAB; indent], marks: Vec::new(), objects: Vec::new(), lines: vec![data] });
                }
            }
        }
        // Anchors already in the note stay with their own headings.
        let existing: Vec<String> = c.lines.iter().filter_map(|l| l.anchor.as_ref()?.get("id")?.as_str().map(String::from)).collect();
        for l in &mut p.lines {
            if l.anchor.as_ref().and_then(|a| a.get("id")).and_then(Json::as_str).is_some_and(|id| existing.iter().any(|e| e == id)) { l.anchor = None; }
        }
        let here = c.lines[line].clone();
        let count = p.line_count();
        let mut lines: Vec<LineData> = Vec::with_capacity(count);
        let first_style = p.lines[0].style.clone();
        let first = if at_start && ends_line {
            // Whole lines go in above the line, which moves down with its own data.
            if mode == FirstLine::Convert { LineData { anchor: p.lines[0].anchor.clone(), ..LineData::styled(first_style.map(Json::Object).unwrap_or(Json::Null)) } } else { LineData::default() }
        } else {
            let mut d = here.clone();
            if mode == FirstLine::Convert && first_style.is_some() { d.style = first_style; }
            d
        };
        lines.push(first);
        if count > 1 {
            lines.extend(p.lines[1..count - 1].iter().cloned());
            lines.push(if at_start && ends_line { here } else { p.lines[count - 1].clone() });
        }
        let all = p.fragment(Span::new(0, p.text.len()));
        let n = all.text.len();
        self.change(Change { at: range.location, removed: range.length, text: all.text, marks: all.marks, objects: all.objects, lines });
        Some((Span::new(range.location + n, 0), Run::Alone))
    }
}
