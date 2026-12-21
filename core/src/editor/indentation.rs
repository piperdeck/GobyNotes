//! Indenting, outdenting and moving lines, always with what's nested under them (specs/features/indentation.md): the
//! Mac's `shiftIndent`, `indentEdit` and `moveLines`.

use super::content::{Change, Fragment, LineData, NEWLINE};
use super::editing::tabs;
use super::{Editor, Run, style};
use crate::parse::Span;

/// The deepest a line can be indented (`LineParser.maxIndent`).
pub const MAX_INDENT: usize = 10;

impl Editor {
    /// The first and last lines `sel` touches. A selection ending right at the start of a line doesn't take that line.
    pub(super) fn selected_lines(&self, sel: Span) -> (usize, usize) {
        let c = &self.content;
        let last = if sel.length > 0 { sel.end() - 1 } else { sel.location };
        (c.line_of(sel.location), c.line_of(last))
    }

    /// Every line any of `sels` touches.
    pub(super) fn all_selected_lines(&self, sels: &[Span]) -> std::collections::BTreeSet<usize> {
        sels.iter().flat_map(|s| { let (first, last) = self.selected_lines(*s); first..=last }).collect()
    }

    /// The last of the lines nested under `first`…`last` (indented deeper than the shallowest of them, straight
    /// after), or `last`.
    pub(super) fn children_end(&self, first: usize, last: usize) -> usize {
        let c = &self.content;
        let level = (first..=last).map(|k| c.indent(k)).min().unwrap_or(0);
        let mut end = last;
        while end + 1 < c.line_count() && c.indent(end + 1) > level { end += 1; }
        end
    }

    /// Moves line `line` `delta` levels in or out. A numbered item is made a fresh one as it goes, so it counts and
    /// looks like its new level; out from the top level, it stops being numbered. Gives whether anything changed.
    pub(super) fn indent_line(&mut self, line: usize, delta: isize) -> bool {
        let c = &self.content;
        let (start, indent) = (c.start(line), c.indent(line));
        let data = c.lines[line].clone();
        let new = indent as isize + delta;
        if data.name() == "numbered" {
            if new < 0 { self.set_style(line, None); return true; }
            if new as usize > MAX_INDENT { return false; }
            let fresh = LineData { style: style("numbered").as_object().cloned(), ..data };
            self.change(Change { at: start, removed: indent, text: tabs(new as usize), marks: Vec::new(), objects: Vec::new(), lines: vec![fresh] });
            return true;
        }
        if delta > 0 && indent < MAX_INDENT {
            self.insert(Span::new(start, 0), &tabs(1), Some(Vec::new()), LineData::default());
            true
        } else if delta < 0 && indent > 0 {
            self.delete(Span::new(start, 1));
            true
        } else {
            false
        }
    }

    /// Indents or outdents every line the selection touches, bringing their nested lines along. Indenting takes a
    /// nested line only when it's exactly one level under a line that moves, so lines already deeper stay put.
    pub(super) fn shift_indent(&mut self, sels: &[Span], delta: isize) -> Option<(Vec<Span>, Run)> {
        let selected = self.all_selected_lines(sels);
        let mut lines = selected.clone();
        for s in sels {
            let (first, last) = self.selected_lines(*s);
            lines.extend(last..=self.children_end(first, last));
        }
        let mut lines: Vec<usize> = lines.into_iter().collect();
        if delta > 0 {
            let mut parents: Vec<(usize, bool)> = Vec::new();
            lines.retain(|&k| {
                let indent = self.content.indent(k);
                while parents.last().is_some_and(|p| p.0 >= indent) { parents.pop(); }
                let moves = selected.contains(&k) || parents.last().is_some_and(|p| p.1 && indent == p.0 + 1);
                parents.push((indent, moves));
                moves
            });
            // Indenting a line as far as it goes would flatten what's nested under it, so nothing moves.
            if lines.iter().any(|&k| self.content.indent(k) >= MAX_INDENT) { self.beep(); return Some((sels.to_vec(), Run::Alone)); }
        }
        let from = self.pending.len();
        let mut changed = false;
        let joins = if delta > 0 { self.joins_done_if_indented() } else { Default::default() };
        for &k in lines.iter().rev() {
            let mut k = k;
            if joins.contains(&k) {
                let data = vec![LineData::default(), self.content.lines[k].clone()];
                self.change(Change { at: self.content.start(k), removed: 0, text: vec![NEWLINE], marks: Vec::new(), objects: Vec::new(), lines: data });
                k += 1;
            }
            changed |= self.indent_line(k, delta);
        }
        if !changed { self.beep(); return Some((sels.to_vec(), Run::Alone)); }
        Some((sels.iter().map(|s| {
            let map = |p: usize| self.pending[from..].iter().fold(p, |p, made| made.change.map(p));
            let (a, b) = (map(s.location), map(s.end()));
            Span::new(a, b.saturating_sub(a))
        }).collect(), Run::Alone))
    }

    /// Swaps the lines the selection touches (with what's nested under them) with the line above or below, hopping
    /// over a neighbour at their level together with what's nested under it. The selection stays on the moved text.
    pub(super) fn move_lines(&mut self, sel: Span, up: bool) -> Option<(Span, Run)> {
        let (first, last) = self.selected_lines(sel);
        // What's nested under the lines, and what folds among them hide, come along.
        let last = self.with_hidden(first, self.children_end(first, last));
        let c = &self.content;
        let level = (first..=last).map(|k| c.indent(k)).min().unwrap_or(0);
        // Lines hop over a neighbour at their level with what's nested under it, and over a folded section whole,
        // unless they'd belong to it where they land.
        let ((a, b), (b1, d)) = if up {
            if first == 0 { self.beep(); return Some((sel, Run::Alone)); }
            let mut start = first - 1;
            while c.indent(start) > level && start > 0 { start -= 1; }
            if start == first - 1 && let Some((owner, _)) = self.folded_neighbour(first, true)
                && !self.would_belong(first, owner) { start = owner; }
            ((start, first - 1), (first, last))
        } else {
            if last + 1 >= c.line_count() { self.beep(); return Some((sel, Run::Alone)); }
            let neighbour = last + 1;
            let mut end = if c.indent(neighbour) == level { self.children_end(neighbour, neighbour) } else { neighbour };
            if end == neighbour && let Some((_, hidden_end)) = self.folded_neighbour(neighbour, false)
                && !self.would_belong(first, neighbour) { end = hidden_end; }
            ((first, last), (neighbour, end))
        };
        let (block, neighbour) = if up { ((b1, d), (a, b)) } else { ((a, b), (b1, d)) };
        let Some((block, neighbour)) = self.checklist_move(block, neighbour, up) else { self.beep(); return Some((sel, Run::Alone)); };
        let ((a, b), (b1, d)) = if up { (neighbour, block) } else { (block, neighbour) };
        let c = &self.content;
        let mut upper = c.fragment(Span::new(c.start(a), c.next(b) - c.start(a)));
        let mut lower = c.fragment(Span::new(c.start(b1), c.next(d) - c.start(b1)));
        // The lower block may be the note's last, without a line break: the break then goes between them.
        if lower.text.last() != Some(&NEWLINE) {
            upper.truncate(upper.text.len() - 1);
            lower.append(Fragment { text: vec![NEWLINE], ..Default::default() });
        }
        let mut lines: Vec<LineData> = c.lines[b1..=d].to_vec();
        lines.extend(c.lines[a..=b].iter().cloned());
        if d + 1 < c.line_count() { lines.push(c.lines[d + 1].clone()); }
        let at = c.start(a);
        let removed = c.next(d) - at;
        let (moved_from, moved_to) = if up { (c.start(b1), at) } else { (at, at + lower.text.len()) };
        let mut text = lower;
        text.append(upper);
        self.change(Change { at, removed, text: text.text, marks: text.marks, objects: text.objects, lines });
        let start = sel.location - moved_from + moved_to;
        Some((Span::new(start, sel.length), Run::Alone))
    }
}
