//! Typing, Backspace and Delete, joining lines, and deleting whole lines (specs/features/editing.md): the Mac's
//! `insertText`, `deleteBackward` and `deleteForward` (`NoteTextView.swift`).

use super::content::{NEWLINE, TAB};
use super::{Editor, Run};
use crate::parse::Span;
use unicode_segmentation::UnicodeSegmentation;

impl Editor {
    pub(super) fn type_text(&mut self, text: &str, kinds: Option<Vec<String>>, sel: Span, dash_bullet: Option<usize>) -> Option<(Span, Run)> {
        let typed: Vec<u16> = text.encode_utf16().collect();
        if typed.is_empty() && sel.length == 0 { return None; }
        if typed.len() == 1 && let Some(done) = self.pair(typed[0], sel, dash_bullet, kinds.clone()) { return Some(done); }
        let typed = self.curl(typed, sel.location);
        let run = if typed.contains(&NEWLINE) { Run::Alone } else { Run::Typing };
        let new_line = self.content.lines[self.content.line_of(sel.location)].style_only();
        let caret = self.insert(sel, &typed, kinds, new_line);
        if matches!(text, " " | "[" | "]") && let Some(done) = self.typed_trigger(text, caret, dash_bullet, run) {
            return Some(done);
        }
        Some((Span::new(caret, 0), run))
    }

    /// Backspace: an empty automatic pair goes whole; at the start of a line's text it takes off a heading, then a
    /// marker, then an indent; otherwise it deletes the character before (joining the line to the one above, which
    /// keeps its own style, even when it was empty).
    pub(super) fn delete_backward(&mut self, sel: Span) -> Option<(Span, Run)> {
        if sel.length > 0 {
            self.delete(sel);
            return Some((Span::new(sel.location, 0), Run::Deleting));
        }
        let at = sel.location;
        let text = &self.content.text;
        if at > 0 && at < text.len() && self.closers.contains(&at) && self.is_empty_pair(text[at - 1], text[at]) {
            self.delete(Span::new(at - 1, 2));
            return Some((Span::new(at - 1, 0), Run::Deleting));
        }
        let line = self.content.line_of(at);
        let data = &self.content.lines[line];
        if at == self.content.content_start(line) {
            if data.heading() > 0 && !self.content.is_in_code(line) {
                self.set_style(line, None);
                return Some((sel, Run::Alone));
            }
            if data.has_marker() {
                self.set_style(line, None);
                return Some((sel, Run::Alone));
            }
            if self.content.indent(line) > 0 {
                self.delete(Span::new(self.content.start(line), 1));
                return Some((Span::new(at - 1, 0), Run::Alone));
            }
        }
        if at == 0 { return None; }
        let from = self.previous_character(at);
        self.delete(Span::new(from, at - from));
        Some((Span::new(from, 0), Run::Deleting))
    }

    /// Delete: at the end of a line, joining the next takes its indent away with its line break; otherwise it deletes
    /// the character after.
    pub(super) fn delete_forward(&mut self, sel: Span) -> Option<(Span, Run)> {
        if sel.length > 0 {
            self.delete(sel);
            return Some((Span::new(sel.location, 0), Run::Deleting));
        }
        let at = sel.location;
        let c = &self.content;
        let line = c.line_of(at);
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
