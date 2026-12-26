//! Formatting and code (specs/features/formatting.md, highlights.md, code.md): toggling a kind on the selection or for
//! what's typed next, Clear Formatting, inline code and code blocks, and headings. The Mac's "Format menu actions",
//! "Code" and "Headings" (`NoteTextView.swift`).

use super::content::{Change, Fragment, LineData, NEWLINE};
use super::{Editor, Run};
use crate::parse::{Span, code_parser, is_newline};
use serde_json::json;

const TICK: u16 = '`' as u16;

/// The kinds Clear Formatting takes off: those set on the text, not written into it as code is.
fn is_clearable(kind: &str) -> bool { matches!(kind, "bold" | "italic" | "strikethrough") || kind.starts_with("highlight-") }

/// Whether `kind` counts as `wanted`: a highlight of any colour counts as any other.
fn same_kind(kind: &str, wanted: &str) -> bool {
    kind == wanted || (kind.starts_with("highlight-") && wanted.starts_with("highlight-"))
}

impl Editor {
    /// Inline code spans on line `line` (not in a code block), backticks included.
    fn inline_code(&self, line: usize) -> Vec<Span> {
        let c = &self.content;
        if c.is_in_code(line) { return Vec::new(); }
        let start = c.content_start(line);
        code_parser::inline_spans(&c.text, Span::new(start, c.end(line) - start))
    }

    /// The parts of `range` that aren't code: code blocks and inline code.
    pub(super) fn outside_code(&self, range: Span) -> Vec<Span> {
        let c = &self.content;
        let (first, last) = (c.line_of(range.location), c.line_of(range.end()));
        let mut code: Vec<Span> = Vec::new();
        for k in first..=last {
            if c.is_in_code(k) { code.push(Span::new(c.start(k), c.next(k) - c.start(k))); } else { code.extend(self.inline_code(k)); }
        }
        let mut out = Vec::new();
        let mut at = range.location;
        for s in code {
            if s.end() <= at || s.location >= range.end() { continue; }
            if s.location > at { out.push(Span::new(at, s.location - at)); }
            at = at.max(s.end());
        }
        if at < range.end() { out.push(Span::new(at, range.end() - at)); }
        out
    }

    /// The parts of every selection outside code, in the text's order.
    fn all_outside_code(&self, sels: &[Span]) -> Vec<Span> {
        let mut all: Vec<Span> = sels.iter().filter(|s| s.length > 0).flat_map(|s| self.outside_code(*s)).collect();
        all.sort();
        all
    }

    /// The inline code span `sel` is in: a selection within it, backticks and all, or a caret inside it.
    pub fn code_around(&self, sel: Span) -> Option<Span> {
        self.inline_code(self.content.line_of(sel.location)).into_iter().find(|s| sel.location >= s.location && sel.end() <= s.end()
            && (sel.length > 0 || (sel.location > s.location && sel.location < s.end())))
    }

    fn has_kind(&self, kind: &str, at: usize) -> bool {
        self.content.marks.iter().any(|(k, spans)| same_kind(k, kind) && spans.iter().any(|s| s.contains(at)))
    }

    /// Whether every character of text in `ranges` (leaving out indents and line breaks) has `kind`.
    pub fn is_applied(&self, kind: &str, ranges: &[Span]) -> bool {
        let c = &self.content;
        let mut saw_text = false;
        for r in ranges {
            for k in c.line_of(r.location)..=c.line_of(r.end()) {
                let (a, b) = (c.content_start(k).max(r.location), c.end(k).min(r.end()));
                if a >= b { continue; }
                saw_text = true;
                if !(a..b).all(|at| self.has_kind(kind, at)) { return false; }
            }
        }
        saw_text || ranges.iter().all(|r| (r.location..r.end()).all(|at| self.has_kind(kind, at)))
    }

    /// Replaces `range` with itself, its formatting as `f` makes it (relative to the range).
    fn restyle(&mut self, range: Span, f: impl FnOnce(&mut Vec<(String, Span)>)) {
        if range.length == 0 { return; }
        let mut frag = self.content.fragment(range);
        let before = frag.marks.clone();
        f(&mut frag.marks);
        if frag.marks == before { return; }
        let lines = self.content.lines_touched(range.location, range.end());
        self.change(Change { at: range.location, removed: range.length, text: frag.text, marks: frag.marks, objects: frag.objects, lines });
    }

    pub(super) fn toggle_format(&mut self, kind: &str, want: Option<bool>, sels: &[Span], typing: Option<Vec<String>>) -> Option<(Vec<Span>, Run)> {
        if sels.iter().all(|s| s.length == 0) {
            let sel = sels[0];
            let line = self.content.line_of(sel.location);
            if self.content.is_in_code(line) { self.beep(); return Some((sels.to_vec(), Run::Alone)); }
            // A caret in inline code steps out of it: before it from its start, past it from anywhere else.
            let mut sel = sel;
            if let Some(span) = self.inline_code(line).into_iter().find(|s| sel.location > s.location && sel.location < s.end()) {
                let n = self.content.text[span.location..span.end()].iter().take_while(|c| **c == TICK).count();
                sel = Span::new(if sel.location <= span.location + n { span.location } else { span.end() }, 0);
            }
            let mut kinds = typing.unwrap_or_else(|| self.kinds_before(sel.location));
            let on = want.unwrap_or_else(|| !kinds.iter().any(|k| same_kind(k, kind)));
            kinds.retain(|k| !same_kind(k, kind));
            if on { kinds.push(kind.to_string()); }
            self.typing = Some((sel.location, kinds));
            let mut sels = sels.to_vec();
            sels[0] = sel;
            return Some((sels, Run::Alone));
        }
        // Turning formatting on turns inline code off: the code the selection touches loses its backticks.
        let mut sels = sels.to_vec();
        let outside = self.all_outside_code(&sels);
        if want.unwrap_or_else(|| outside.is_empty() || !self.is_applied(kind, &outside)) {
            for k in 0..sels.len() {
                if sels[k].length == 0 { continue; }
                let from = self.pending.len();
                let after = self.leave_inline_code(sels[k]);
                for s in &mut sels { *s = super::cursors::carry(*s, &self.pending[from..], false); }
                sels[k] = after;
            }
        }
        let mut ranges = self.all_outside_code(&sels);
        // Tags can't be bold or italic.
        if matches!(kind, "bold" | "italic") {
            let tags: Vec<usize> = self.content.objects.iter().filter(|(_, o)| o.list == "tags").map(|(at, _)| *at).collect();
            ranges = ranges.into_iter().flat_map(|r| {
                let mut at = r.location;
                let mut parts = Vec::new();
                for t in tags.iter().copied().filter(|t| r.contains(*t)).chain([r.end()]) {
                    if t > at { parts.push(Span::new(at, t - at)); }
                    at = t + 1;
                }
                parts
            }).collect();
        }
        if ranges.is_empty() { self.beep(); return Some((sels, Run::Alone)); }
        let on = want.unwrap_or_else(|| !self.is_applied(kind, &ranges));
        for r in ranges.into_iter().rev() {
            self.restyle(r, |marks| {
                marks.retain(|(k, _)| !same_kind(k, kind));
                if on { marks.push((kind.to_string(), Span::new(0, r.length))); }
            });
        }
        Some((sels, Run::Alone))
    }

    /// Takes the formatting off what was typed in `typed` if it's code now, and off the whole inline span it's in: code
    /// never has bold, italic, strikethrough or highlights.
    pub(super) fn plain_in_code(&mut self, typed: Span) {
        let line = self.content.line_of(typed.location);
        let code = if self.content.is_in_code(line) { Some(typed) }
            else { self.inline_code(line).into_iter().find(|s| s.location <= typed.location && typed.end() <= s.end()) };
        if let Some(range) = code { self.restyle(range, |marks| marks.retain(|(k, _)| !is_clearable(k))); }
    }

    pub(super) fn clear_formatting(&mut self, sels: &[Span], typing: Option<Vec<String>>) -> Option<(Vec<Span>, Run)> {
        if sels.iter().all(|s| s.length == 0) {
            let sel = sels[0];
            let mut kinds = typing.unwrap_or_else(|| self.kinds_before(sel.location));
            kinds.retain(|k| !is_clearable(k));
            self.typing = Some((sel.location, kinds));
            return Some((sels.to_vec(), Run::Alone));
        }
        for s in sels { self.restyle(*s, |marks| marks.retain(|(k, _)| !is_clearable(k))); }
        Some((sels.to_vec(), Run::Alone))
    }

    /// Takes the backticks off the inline code `sel` touches, giving the same text's new range.
    fn leave_inline_code(&mut self, sel: Span) -> Span {
        let (first, last) = (self.content.line_of(sel.location), self.content.line_of(sel.end()));
        let mut cuts: Vec<Span> = Vec::new();
        for k in first..=last {
            for s in self.inline_code(k) {
                if s.end() <= sel.location || s.location >= sel.end() { continue; }
                let n = self.content.text[s.location..s.end()].iter().take_while(|c| **c == TICK).count();
                cuts.push(Span::new(s.location, n));
                cuts.push(Span::new(s.end() - n, n));
            }
        }
        let mapped = |p: usize| p - cuts.iter().map(|c| p.min(c.end()).saturating_sub(c.location)).sum::<usize>();
        let (a, b) = (mapped(sel.location), mapped(sel.end()));
        for c in cuts.iter().rev() { self.delete(*c); }
        Span::new(a, b - a)
    }

    pub(super) fn toggle_code(&mut self, sel: Span) -> Option<(Span, Run)> {
        let line = self.content.line_of(sel.location);
        if self.content.is_in_code(line) { self.beep(); return Some((sel, Run::Alone)); }
        let spans = self.inline_code(line);
        let ticks = |e: &Editor, s: &Span| e.content.text[s.location..s.end()].iter().take_while(|c| **c == TICK).count();
        // In inline code: it becomes text again.
        if let Some(span) = self.code_around(sel) {
            let n = ticks(self, &span);
            self.delete(Span::new(span.end() - n, n));
            self.delete(Span::new(span.location, n));
            let a = sel.location.saturating_sub(n).max(span.location);
            let b = (sel.end().saturating_sub(n)).max(a).min(span.end() - 2 * n);
            return Some((Span::new(a, b.max(a) - a), Run::Alone));
        }
        if sel.length == 0 {
            self.insert(sel, &[TICK, TICK], Some(Vec::new()), LineData::default());
            self.closers.insert(sel.location + 1);
            return Some((Span::new(sel.location + 1, 0), Run::Alone));
        }
        if !self.is_cell && self.content.text[sel.location..sel.end()].iter().any(|c| is_newline(*c)) {
            return Some(self.wrap(sel, TICK, TICK));
        }
        // The code the selection overlaps is taken in, so the result is one span, with no formatting.
        let mut range = sel;
        for s in spans.iter().filter(|s| s.location < sel.end() && sel.location < s.end()) {
            let start = range.location.min(s.location);
            range = Span::new(start, range.end().max(s.end()) - start);
        }
        let mut cuts: Vec<Span> = Vec::new();
        for s in spans.iter().filter(|s| s.location >= range.location && s.end() <= range.end()) {
            let n = ticks(self, s);
            cuts.push(Span::new(s.location, n));
            cuts.push(Span::new(s.end() - n, n));
        }
        let mut inner = Fragment::default();
        let mut at = range.location;
        for c in &cuts {
            inner.append(self.content.fragment(Span::new(at, c.location - at)));
            at = c.end();
        }
        inner.append(self.content.fragment(Span::new(at, range.end() - at)));
        inner.marks.retain(|(k, _)| !is_clearable(k));
        let fence: Vec<u16> = if inner.text.contains(&TICK) { vec![TICK, TICK] } else { vec![TICK] };
        let mut text = Fragment { text: fence.clone(), ..Default::default() };
        let inner_len = inner.text.len();
        text.append(inner);
        text.append(Fragment { text: fence.clone(), ..Default::default() });
        let lines = self.content.lines_touched(range.location, range.end());
        self.change(Change { at: range.location, removed: range.length, text: text.text, marks: text.marks, objects: text.objects, lines });
        Some((Span::new(range.location + fence.len(), inner_len), Run::Alone))
    }

    /// The fenced block holding line `line`, as its first and last lines.
    fn block_of(&self, line: usize) -> Option<(usize, usize)> {
        self.content.fenced_blocks().into_iter().find(|(a, b)| (*a..=*b).contains(&line))
    }

    pub(super) fn toggle_code_block(&mut self, sel: Span) -> Option<(Span, Run)> {
        let line = self.content.line_of(sel.location);
        if let Some((open, close)) = self.block_of(line) {
            let caret = sel.location;
            let c = &self.content;
            // The closing fence first (the opening one's offsets don't move), each line with its break.
            let (at, end, kept) = if close + 1 < c.line_count() { (c.start(close), c.start(close + 1), c.lines[close + 1].clone()) }
                else { (c.end(close - 1), c.text.len(), c.lines[close - 1].clone()) };
            self.change(Change { at, removed: end - at, text: Vec::new(), marks: Vec::new(), objects: Vec::new(), lines: vec![kept] });
            let c = &self.content;
            let (at, end) = (c.start(open), c.start(open + 1));
            let kept = c.lines[open + 1].clone();
            self.change(Change { at, removed: end - at, text: Vec::new(), marks: Vec::new(), objects: Vec::new(), lines: vec![kept] });
            let caret = caret.saturating_sub(end - at).max(at);
            return Some((Span::new(caret.min(self.content.text.len()), 0), Run::Alone));
        }
        let (first, last) = self.selected_lines(sel);
        Some(self.make_code_block(first, last))
    }

    /// Fences around lines `first`…`last`, their styles gone (lines in code have none), and their text selected.
    pub(super) fn make_code_block(&mut self, first: usize, last: usize) -> (Span, Run) {
        for k in first..=last { self.set_style(k, None); }
        let (start, end) = (self.content.start(first), self.content.end(last));
        let fence: Vec<u16> = "```".encode_utf16().collect();
        let mut closing = vec![NEWLINE];
        closing.extend(&fence);
        self.insert(Span::new(end, 0), &closing, Some(Vec::new()), LineData::default());
        let mut opening = fence;
        opening.push(NEWLINE);
        self.insert(Span::new(start, 0), &opening, Some(Vec::new()), LineData::default());
        (Span::new(start + 4, end - start), Run::Alone)
    }

    /// The selected lines that can take a style: not in code, and not fences.
    pub(super) fn styleable_lines(&self, sels: &[Span]) -> Vec<usize> {
        self.all_selected_lines(sels).into_iter().filter(|&k| !self.content.is_in_code(k) && !self.content.is_fence(k)).collect()
    }

    pub(super) fn set_heading(&mut self, level: usize, sels: &[Span]) -> Option<(Vec<Span>, Run)> {
        let lines = self.styleable_lines(sels);
        if lines.is_empty() { self.beep(); return Some((sels.to_vec(), Run::Alone)); }
        let target = if level > 0 && lines.iter().all(|&k| self.content.lines[k].heading() == level) { 0 } else { level };
        for k in lines {
            let style = (target > 0).then(|| json!({"style": "heading", "level": target}));
            let data = &self.content.lines[k];
            if data.heading() != target || data.has_marker() { self.set_style(k, style); }
        }
        Some((sels.to_vec(), Run::Alone))
    }
}
