//! Folding (specs/features/folding.md): what a folded line hides, folding and unfolding, and what inputs do at and
//! past a folded line's ⋯. The Mac's `Folding.swift` and the folding parts of `insertNewline`, `deleteBackward` and
//! `moveLines`; what a fold hides is `OpenNote`'s `hidden`, on lines.
//!
//! The caret "past the ⋯" is, to the core, the end of the section's last hidden line: typing or deleting there unfolds
//! the section and carries on from that end, as the feature says. Folding is how a person sees the note, not an edit:
//! it's no undo step, though the note keeps it (`collapsed`).

use super::content::{Change, OBJECT};
use super::editing::tabs;
use super::{Editor, Input, Run};
use crate::parse::Span;

/// A folded line, and what it hides: whole lines, from the next line's start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FoldSection {
    pub line: usize,
    pub hidden: Span,
}

impl Editor {
    /// Which lines are in code blocks, worked out once for a pass over the note.
    pub(super) fn code_lines(&self) -> Vec<bool> {
        let mut code = vec![false; self.content.line_count()];
        for (a, b) in self.content.fenced_blocks() { for k in a..=b { code[k] = true; } }
        code
    }

    /// A smart checklist's Done header: a line that's one U+FFFC holding a `done` mark.
    pub(super) fn is_done_header(&self, line: usize) -> bool {
        let c = &self.content;
        let start = c.content_start(line);
        c.end(line) == start + 1 && c.text[start] == OBJECT && !c.lines[line].has_marker()
            && c.objects.get(&start).is_some_and(|o| o.list == "checklist" && o.json.get("kind").and_then(|k| k.as_str()) == Some("done"))
    }

    /// No marker, and nothing but spaces in its text.
    pub(super) fn is_blank(&self, line: usize) -> bool {
        let c = &self.content;
        !c.lines[line].has_marker()
            && char::decode_utf16(c.text[c.start(line)..c.end(line)].iter().copied()).all(|ch| ch.is_ok_and(|ch| ch.is_whitespace() && ch != '\u{2028}'))
    }

    /// What folding line `line` hides, or none when nothing's under it: a heading's section up to the next heading of
    /// the same or a higher level (without the blank lines before it); a Done header's items; any other line's
    /// deeper-indented lines straight after it. Never in code.
    pub fn hidden(&self, line: usize) -> Option<Span> { self.hidden_with(line, &self.code_lines()) }

    fn hidden_with(&self, k: usize, code: &[bool]) -> Option<Span> {
        let c = &self.content;
        let count = c.line_count();
        // (A checklist widget's line is folded while its Done is, and hides no lines.)
        if k + 1 >= count || code[k] || self.is_checklist_line(k) { return None; }
        let from = c.start(k + 1);
        if from >= c.text.len() { return None; }
        let base = c.indent(k);
        if self.is_done_header(k) {
            let mut i = k + 1;
            while i < count && c.start(i) < c.text.len() && !code[i] {
                if c.lines[i].is_checkbox() || self.is_done_header(i) {
                    if c.indent(i) < base { break; }
                } else if c.indent(i) <= base || self.is_blank(i) { break; }
                i += 1;
            }
            let end = if i < count { c.start(i) } else { c.text.len() };
            return (end > from).then(|| Span::new(from, end - from));
        }
        let level = if code[k] { 0 } else { c.lines[k].heading() };
        let mut last = from;
        for i in k + 1..count {
            if c.start(i) >= c.text.len() { break; }
            if level > 0 {
                let next = if code[i] { 0 } else { c.lines[i].heading() };
                if next > 0 && next <= level { break; }
                if !self.is_blank(i) { last = c.next(i); }
            } else {
                if c.indent(i) <= base { break; }
                last = c.next(i);
            }
        }
        (last > from).then(|| Span::new(from, last - from))
    }

    /// Every folded line with something under it, and what it hides (nested ones included).
    pub fn fold_sections(&self) -> Vec<FoldSection> {
        if !self.content.lines.iter().any(|l| l.folded) { return Vec::new(); }
        let code = self.code_lines();
        (0..self.content.line_count()).filter(|&k| self.content.lines[k].folded)
            .filter_map(|k| self.hidden_with(k, &code).map(|hidden| FoldSection { line: k, hidden })).collect()
    }

    /// The lines that can be folded: those with something under them.
    pub fn foldable_lines(&self) -> Vec<usize> {
        let code = self.code_lines();
        (0..self.content.line_count()).filter(|&k| self.hidden_with(k, &code).is_some()).collect()
    }

    /// Whether a caret at `at` is hidden by `hidden`: inside it, or at its very end when that's the end of the text
    /// and it doesn't finish its line.
    pub(super) fn hides(&self, hidden: Span, at: usize) -> bool {
        hidden.contains(at) || (at == hidden.end() && at == self.content.text.len() && hidden.length > 0
            && self.content.text[at - 1] != super::content::NEWLINE)
    }

    /// Where the caret past a section's ⋯ is: the end of its last hidden line.
    pub(super) fn past_ellipsis(&self, hidden: Span) -> usize {
        let c = &self.content;
        c.end(c.line_of(hidden.end().saturating_sub(1).max(hidden.location)))
    }

    /// Sets line `line` folded or not, as no undo step.
    fn set_folded(&mut self, line: usize, folded: bool) {
        if self.content.lines[line].folded == folded { return; }
        let mut data = self.content.lines[line].clone();
        data.folded = folded;
        let at = self.content.start(line);
        self.apply(&Change { at, removed: 0, text: Vec::new(), marks: Vec::new(), objects: Vec::new(), lines: vec![data] });
    }

    /// Folds or unfolds the line holding the caret; `recursive`, every foldable line inside it the same way. A
    /// selection end that's hidden by it moves up to the folded line.
    pub(super) fn toggle_fold(&mut self, sel: Span, recursive: bool) -> Option<(Span, Run)> {
        let line = self.content.line_of(sel.location);
        if self.is_checklist_line(line) { self.set_folded(line, !self.content.lines[line].folded); return Some((sel, Run::Alone)); }
        let Some(hidden) = self.hidden(line) else { self.beep(); return Some((sel, Run::Alone)); };
        let fold = !self.content.lines[line].folded;
        let mut lines = vec![line];
        if recursive {
            let code = self.code_lines();
            let (a, b) = (self.content.line_of(hidden.location), self.content.line_of(hidden.end().saturating_sub(1)));
            lines.extend((a..=b).filter(|&k| self.hidden_with(k, &code).is_some()));
        }
        for k in lines { self.set_folded(k, fold); }
        if fold && (self.hides(hidden, sel.location) || self.hides(hidden, sel.end())) {
            let end = self.content.end(line);
            let start = sel.location.min(end);
            return Some((Span::new(start, end - start), Run::Alone));
        }
        Some((sel, Run::Alone))
    }

    /// Unfolds every section hiding one of `positions`, outermost first. Gives whether any was.
    pub(super) fn reveal(&mut self, positions: &[usize]) -> bool { self.reveal_where(positions, false) }

    /// As `reveal`; `past_ellipsis_shows`: a caret just past a section's ⋯ doesn't count as hidden.
    pub(super) fn reveal_where(&mut self, positions: &[usize], past_ellipsis_shows: bool) -> bool {
        let mut any = false;
        for _ in 0..64 {
            let hit = self.fold_sections().into_iter().find(|s| positions.iter().any(|p| self.hides(s.hidden, *p)
                && !(past_ellipsis_shows && *p == self.past_ellipsis(s.hidden))));
            let Some(s) = hit else { break };
            self.set_folded(s.line, false);
            any = true;
        }
        any
    }

    /// Before an input: at a folded line's ⋯, Return starts a line after the section (returned, done); Delete before
    /// it, and anything typed or deleted past it, unfold the section first.
    pub(super) fn at_folds(&mut self, input: &Input, sel: Span) -> Option<(Span, Run)> {
        if sel.length > 0 || self.content.lines.iter().all(|l| !l.folded) { return None; }
        let at = sel.location;
        let line = self.content.line_of(at);
        let own = self.content.lines[line].folded.then(|| self.hidden(line)).flatten().filter(|_| at == self.content.end(line));
        let past = self.fold_sections().into_iter().find(|s| self.hides(s.hidden, at) && at == self.past_ellipsis(s.hidden));
        match input {
            Input::Return => {
                let (owner, hidden) = if let Some(h) = own { (line, h) } else if let Some(s) = past { (s.line, s.hidden) } else { return None };
                if self.is_done_header(owner) { return None; }
                Some(self.line_after_section(owner, hidden))
            }
            Input::Delete if own.is_some() => { self.set_folded(line, false); None }
            _ => {
                if past.is_some() || self.fold_sections().iter().any(|s| self.hides(s.hidden, at)) { self.reveal(&[at]); }
                None
            }
        }
    }

    /// A new line after everything `owner` hides, at its indent with its marker, its text plain.
    fn line_after_section(&mut self, owner: usize, hidden: Span) -> (Span, Run) {
        let c = &self.content;
        let mut end = hidden.end();
        let ends_line = end > 0 && c.text[end - 1] == super::content::NEWLINE;
        if ends_line { end -= 1; }
        let mut text = vec![super::content::NEWLINE];
        text.extend(tabs(c.indent(owner)));
        let style = super::lists::continued(&c.lines[owner]);
        let caret = self.insert(Span::new(end, 0), &text, Some(Vec::new()), style);
        (Span::new(caret, 0), Run::Alone)
    }

    /// After an edit: a folded line with nothing left under it stops being folded.
    pub(super) fn drop_stale_folds(&mut self) {
        if !self.content.lines.iter().any(|l| l.folded) { return; }
        let code = self.code_lines();
        let stale: Vec<usize> = (0..self.content.line_count())
            .filter(|&k| self.content.lines[k].folded && !self.is_checklist_line(k) && self.hidden_with(k, &code).is_none()).collect();
        for k in stale { self.set_folded(k, false); }
    }

    /// The last line of `first`…`last` with what a fold among them hides (lines moved take what they hide along).
    pub(super) fn with_hidden(&self, first: usize, last: usize) -> usize {
        let mut end = last;
        for s in self.fold_sections() {
            if (first..=end).contains(&s.line) { end = end.max(self.content.line_of(s.hidden.end() - 1)); }
        }
        end
    }

    /// Whether lines starting with `line` would belong to `owner`'s section if they came right after it: under a
    /// heading, anything but a heading as high; otherwise, nested deeper.
    pub(super) fn would_belong(&self, line: usize, owner: usize) -> bool {
        let c = &self.content;
        let level = c.lines[owner].heading();
        if level > 0 {
            let l = c.lines[line].heading();
            return l == 0 || l > level;
        }
        c.indent(line) > c.indent(owner)
    }

    /// The folded section whose hidden lines end just before line `line` (moving up past it), or that starts at line
    /// `line` (moving down past it): its folded line and its last hidden line.
    pub(super) fn folded_neighbour(&self, line: usize, up: bool) -> Option<(usize, usize)> {
        let c = &self.content;
        self.fold_sections().into_iter().filter(|s| {
            if up { line > 0 && s.hidden.end() == c.start(line) } else { s.line == line }
        }).map(|s| (s.line, c.line_of(s.hidden.end() - 1))).min_by_key(|(owner, _)| *owner)
    }
}
