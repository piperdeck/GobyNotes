//! Typing, Backspace and Delete, joining lines, and deleting whole lines (specs/features/editing.md): the Mac's
//! `insertText`, `deleteBackward` and `deleteForward` (`NoteTextView.swift`).

use super::content::{LineData, NEWLINE, TAB};
use super::{Editor, Run};
use crate::parse::Span;
use unicode_segmentation::UnicodeSegmentation;

impl Editor {
    pub(super) fn type_text(&mut self, text: &str, kinds: Option<Vec<String>>, sel: Span, dash_bullet: Option<usize>) -> Option<(Span, Run)> {
        let typed: Vec<u16> = text.encode_utf16().collect();
        if typed.is_empty() && sel.length == 0 { return None; }
        let sel = self.off_object_lines(sel);
        // A space after a whole name (`;sum`, `;now`) makes it, rather than being typed.
        if text == " " && sel.length == 0 && !self.several && let Some(done) = self.typed_macro(sel.location) { return Some(done); }
        if typed.len() == 1 && let Some(done) = self.type_in_math(typed[0], sel) { return Some(done); }
        if typed.len() == 1 && let Some(done) = self.pair(typed[0], sel, dash_bullet, kinds.clone()) { return Some(done); }
        let typed = self.curl(typed, sel.location);
        let run = if typed.contains(&NEWLINE) { Run::Alone } else { Run::Typing };
        // (Lines in what's typed, a dictation's say, are body text: carrying a list on is Return's.)
        let caret = self.insert(sel, &typed, kinds, LineData::default());
        self.plain_in_code(Span::new(sel.location, typed.len()));
        if !self.several && matches!(text, " " | "[" | "]") && let Some(done) = self.typed_trigger(text, caret, dash_bullet, run) {
            return Some(done);
        }
        Some((Span::new(caret, 0), run))
    }

    /// Whether Backspace with these cursors outdents, as Shift+Tab does: each is at the start of an indented line's text.
    pub(super) fn outdents(&self, sels: &[Span]) -> bool {
        let c = &self.content;
        !self.is_cell && sels.iter().all(|s| {
            let k = c.line_of(s.location);
            s.length == 0 && c.indent(k) > 0 && s.location == c.content_start(k) && !c.is_in_code(k)
        })
    }

    /// Backspace: an empty automatic pair goes whole; at the start of a line's text it takes off a level of its indent,
    /// then a heading or marker; otherwise it deletes the character before (joining the line to the one above, which
    /// keeps its own style, even when it was empty). In a checklist an item goes straight on to the line above.
    pub(super) fn delete_backward(&mut self, sel: Span) -> Option<(Span, Run)> {
        if let Some(done) = self.delete_in_math(sel, false) { return Some(done); }
        if sel.length > 0 { return Some(self.delete_selection(sel)); }
        let at = sel.location;
        let text = &self.content.text;
        if at > 0 && at < text.len() && self.closers.contains(&at) && self.is_empty_pair(text[at - 1], text[at]) {
            self.delete(Span::new(at - 1, 2));
            return Some((Span::new(at - 1, 0), Run::Deleting));
        }
        let line = self.content.line_of(at);
        let data = &self.content.lines[line];
        if at == self.content.content_start(line) {
            // (Here in code, a cell, or with other cursors elsewhere: see `outdents`.)
            if self.content.indent(line) > 0 {
                self.delete(Span::new(self.content.start(line), 1));
                // At the top of a checklist, there are only items.
                if self.is_checklist && self.content.indent(line) == 0 && !self.content.lines[line].is_checkbox() {
                    self.set_style(line, Some(serde_json::json!({"style": "checklist", "checked": false})));
                }
                return Some((Span::new(at - 1, 0), Run::Alone));
            }
            // (In a checklist, only its first item leaves it.)
            if ((data.heading() > 0 && !self.content.is_in_code(line)) || data.has_marker()) && !(self.is_checklist && line > 0) {
                self.set_style(line, None);
                return Some((sel, Run::Alone));
            }
        }
        if let Some(object) = self.select_object_before(sel) { return Some((object, Run::Alone)); }
        // (A cell's text ends where it starts.)
        if at == 0 || (self.is_cell && self.content.text[at - 1] == NEWLINE) { return None; }
        let from = self.previous_character(at);
        self.delete(Span::new(from, at - from));
        Some((Span::new(from, 0), Run::Deleting))
    }

    /// Deletes a selection. One of whole lines leaves the line after them its own style.
    fn delete_selection(&mut self, sel: Span) -> (Span, Run) {
        if self.is_checklist && let Some(done) = self.delete_items(sel) { return done; }
        let c = &self.content;
        let (first, last) = (c.line_of(sel.location), c.line_of(sel.end()));
        if last > first && c.start(first) == sel.location && c.start(last) == sel.end() {
            let lines = vec![c.lines[last].clone()];
            self.change(super::content::Change { at: sel.location, removed: sel.length, text: Vec::new(), marks: Vec::new(), objects: Vec::new(), lines });
        } else {
            self.delete(sel);
        }
        (Span::new(sel.location, 0), Run::Deleting)
    }

    pub(super) fn drag(&mut self, selection: &[Span], to: usize, copy: bool) -> Option<(Vec<Span>, Run)> {
        let mut from: Vec<Span> = selection.iter().copied().filter(|s| s.length > 0).collect();
        from.sort();
        let within = |s: &Span| if copy { to > s.location && to < s.end() } else { to >= s.location && to <= s.end() };
        if from.is_empty() || from.iter().any(within) { return None; }
        let note = super::cursors::joined(from.iter().map(|s| self.content.part(*s)).collect()).to_note();
        // (An image or a table by itself gets a line of its own where it lands.)
        let alone = match from[..] { [s] if s.length == 1 && self.is_line_object_at(s.location) => self.content.objects.get(&s.location).filter(|o| o.list != "widgets").cloned(), _ => None };
        let mut at = Span::new(to, 0);
        if !copy {
            for mut s in from.into_iter().rev() {
                // An image's line goes with it.
                if s.length == 1 && self.is_line_object_at(s.location) {
                    let line = self.content.line_of(s.location);
                    if self.content.start(line) == s.location && self.content.end(line) == s.end() {
                        if s.end() < self.content.text.len() { s.length += 1; } else if s.location > 0 { s = Span::new(s.location - 1, 2); }
                    }
                }
                let before = self.pending.len();
                self.delete_selection(s);
                at = super::cursors::carry(at, &self.pending[before..], false);
            }
        }
        if let Some(o) = alone { return self.insert_object(&o.list, o.json, at).map(|(s, run)| (vec![s], run)); }
        let (after, _) = self.paste_note(note, at)?;
        // Text dropped is selected, to be dragged on or taken further.
        let whole = Span::new(at.location, after.location.saturating_sub(at.location));
        let objects = self.content.objects.range(whole.location..whole.end()).any(|(at, _)| self.is_line_object_at(*at));
        Some((vec![if objects || after.length > 0 { after } else { whole }], Run::Alone))
    }

    /// Delete: at the end of a line, joining the next takes its indent away with its line break; otherwise it deletes
    /// the character after.
    pub(super) fn delete_forward(&mut self, sel: Span) -> Option<(Span, Run)> {
        if let Some(done) = self.delete_in_math(sel, true) { return Some(done); }
        if sel.length > 0 { return Some(self.delete_selection(sel)); }
        let at = sel.location;
        let c = &self.content;
        let line = c.line_of(at);
        if self.is_cell && at == c.end(line) { return None; }
        if at == c.end(line) && line + 1 < c.line_count() && c.indent(line + 1) > 0 {
            let end = c.content_start(line + 1);
            self.delete(Span::new(at, end - at));
            return Some((sel, Run::Deleting));
        }
        if at >= c.text.len() { return None; }
        let to = self.next_character(at);
        self.delete(Span::new(at, to - at));
        Some((sel, Run::Deleting))
    }

    /// Deletes a word: back to the start of the word before the caret (and the spaces after it), or forward through
    /// the word after it and the spaces after that. At a line's start (or end, forward) it deletes as Backspace (or
    /// Delete) does there, taking off a marker or joining lines. With a selection, deletes it.
    pub(super) fn delete_word(&mut self, sel: Span, forward: bool) -> Option<(Span, Run)> {
        if sel.length > 0 { return if forward { self.delete_forward(sel) } else { self.delete_backward(sel) }; }
        let c = &self.content;
        let at = sel.location;
        let line = c.line_of(at);
        let (start, end) = if forward { (at, c.end(line)) } else { (c.content_start(line), at) };
        if start >= end { return if forward { self.delete_forward(sel) } else { self.delete_backward(sel) }; }
        let s = String::from_utf16_lossy(&c.text[start..end]);
        let words: Vec<(usize, bool)> = s.split_word_bounds()
            .map(|w| (w.encode_utf16().count(), w.chars().all(char::is_whitespace))).collect();
        let mut n = 0;
        if forward {
            let mut it = words.iter().peekable();
            if let Some((len, space)) = it.next() {
                n += len;
                if !space { while let Some((len, true)) = it.peek() { n += len; it.next(); } }
            }
            self.delete(Span::new(at, n));
            Some((sel, Run::Deleting))
        } else {
            let mut it = words.iter().rev().peekable();
            while let Some((len, true)) = it.peek() { n += len; it.next(); }
            if let Some((len, _)) = it.next() { n += len; }
            self.delete(Span::new(at - n, n));
            Some((Span::new(at - n, 0), Run::Deleting))
        }
    }

    /// Deletes the lines the selection touches, with everything nested under them; the line after them keeps its own
    /// data.
    pub(super) fn delete_lines(&mut self, sel: Span) -> Option<(Span, Run)> {
        let (first, mut last) = self.selected_lines(sel);
        last = self.children_end(first, last);
        let c = &self.content;
        let count = c.line_count();
        let (at, end, kept) = if last + 1 < count {
            (c.start(first), c.start(last + 1), c.lines[last + 1].clone())
        } else if first > 0 {
            (c.end(first - 1), c.text.len(), c.lines[first - 1].clone())
        } else {
            (0, c.text.len(), Default::default())
        };
        self.change(super::content::Change { at, removed: end - at, text: Vec::new(), marks: Vec::new(), objects: Vec::new(), lines: vec![kept] });
        Some((Span::new(at, 0), Run::Alone))
    }

    /// Where the character before `at` starts: a whole grapheme (an emoji with its modifiers, a letter with its
    /// accents), or a line's `\n`.
    pub(super) fn previous_character(&self, at: usize) -> usize {
        let text = &self.content.text;
        if text[at - 1] == NEWLINE { return at - 1; }
        let start = self.content.start(self.content.line_of(at - 1));
        let s = String::from_utf16_lossy(&text[start..at]);
        let last = s.graphemes(true).next_back().map_or(1, |g| g.encode_utf16().count());
        at - last.max(1)
    }

    /// Where the character after `at` ends.
    pub(super) fn next_character(&self, at: usize) -> usize {
        let c = &self.content;
        if c.text[at] == NEWLINE { return at + 1; }
        let end = c.end(c.line_of(at));
        let s = String::from_utf16_lossy(&c.text[at..end]);
        let first = s.graphemes(true).next().map_or(1, |g| g.encode_utf16().count());
        at + first.max(1)
    }

    /// Whether `at` is in code: a fenced block, or inline code on its line.
    pub(super) fn is_in_code_at(&self, at: usize) -> bool {
        let c = &self.content;
        let line = c.line_of(at);
        if c.is_in_code(line) { return true; }
        let range = Span::new(c.start(line), c.end(line) - c.start(line));
        crate::parse::code_parser::inline_spans(&c.text, range).iter().any(|s| s.location < at && at < s.end())
    }
}

/// `n` tabs.
pub(super) fn tabs(n: usize) -> Vec<u16> { vec![TAB; n] }
