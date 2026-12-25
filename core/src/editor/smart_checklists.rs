//! Smart checklists (specs/old/smart-checklists-done-sections.md): checked items move to a Done section at the end of their
//! group, with copies of the unchecked items they were nested in. The Mac's `SmartChecklists.swift` and
//! `NoteTextView+SmartChecklists.swift`.
//!
//! A Done section is ordinary lines: its header (a U+FFFC holding a `done` mark), then the checked items. After each
//! edit, `tidy` puts the groups in order, as part of the edit's own undo step; before that, `change` notices any
//! change that would cut into a Done section, and `input` takes the whole edit back.

use super::content::{Change, Content, Fragment, LineData, NEWLINE, OBJECT, Placed, TAB};
use super::indentation::MAX_INDENT;
use super::{Edit, Editor, Input, Run};
use crate::note::Note;
use crate::parse::Span;
use serde_json::{Value as Json, json};
use std::collections::{HashMap, HashSet};

/// A Done section: its header's line, its last line, the text it takes up, and how many checked items it holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DoneSection {
    pub header: usize,
    pub last: usize,
    pub range: Span,
    pub count: usize,
}

/// A run of checklist lines, `first`…`last`, the first at `base`, and the line of its Done header.
#[derive(Debug, Clone, Copy)]
struct Group {
    first: usize,
    last: usize,
    base: usize,
    header: Option<usize>,
}

fn new_id() -> String { crate::sync::new_key()[..8].to_string() }

fn is_checked(data: &LineData) -> bool {
    data.is_checkbox() && data.style.as_ref().and_then(|s| s.get("checked")).and_then(Json::as_bool).unwrap_or(false)
}

fn item_id(data: &LineData) -> Option<&str> {
    if !data.is_checkbox() { return None; }
    data.style.as_ref()?.get("id")?.as_str()
}

fn copy_id(o: &Placed) -> Option<&str> {
    (o.list == "checklist" && o.json.get("kind").and_then(Json::as_str) == Some("copy")).then(|| o.json.get("id")?.as_str())?
}

/// Gives a pasted note's items and their copies ids of their own, so its copies never stand for the items they were
/// copied from.
pub(super) fn renew_ids(p: &mut super::content::Content) {
    let mut renamed: HashMap<String, Json> = HashMap::new();
    let mut rename = |id: &str| renamed.entry(id.into()).or_insert_with(|| new_id().into()).clone();
    for l in &mut p.lines {
        if let Some(id) = item_id(l).map(&mut rename) { l.style.as_mut().unwrap().insert("id".into(), id); }
    }
    for o in p.objects.values_mut() {
        if let Some(id) = copy_id(o).map(&mut rename) { o.json.insert("id".into(), id); }
    }
}

impl Editor {
    /// Whether this note still makes Done sections: the setting, unless the note's own choice turns them off. (An app
    /// with checklist widgets never sets it, whatever a note chose before them.)
    pub fn smart_checklists(&self) -> bool { !self.is_cell && !self.is_checklist && self.settings.smart_checklists && self.content.smart_checklists() != Some(false) }

    /// Turns smart checklists on or off for this note (none: the setting decides), and puts its checklists in order.
    pub fn set_smart_checklists(&mut self, choice: Option<bool>, selection: &[Span]) -> Edit {
        self.content.set_smart_checklists(choice);
        self.journal.changed = true;
        self.conform(selection)
    }

    /// Brings the note in line with the setting, as no undo step: with smart checklists on, checked items go into Done
    /// sections; off, Done sections are taken apart. For when a note is opened, or the setting changes. Undo starts
    /// afresh if that changed anything.
    pub fn conform(&mut self, selection: &[Span]) -> Edit {
        let selection = self.arrange(selection.to_vec(), if self.smart_checklists() { Arrange::Tidy(&[]) } else { Arrange::Dissolve }, None, false);
        if !self.pending.is_empty() {
            self.pending.clear();
            self.undo.clear();
            self.redo.clear();
            self.drop_stale_folds();
        }
        Edit { changes: std::mem::take(&mut self.output), selection: super::merged(&selection), ..Default::default() }
    }

    /// A copy, standing for an unchecked item: its id.
    fn copy_at(&self, line: usize) -> Option<&str> {
        if !self.content.lines[line].is_checkbox() { return None; }
        copy_id(self.content.objects.get(&self.content.content_start(line))?)
    }

    /// The checklist groups: each starts at a checklist line or a Done header, and takes in the checklist lines and
    /// headers after it indented at least as deep, and the lines nested deeper under them. A blank line, or any other
    /// line as shallow, ends it.
    fn groups(&self) -> Vec<Group> {
        let c = &self.content;
        if !c.lines.iter().any(LineData::is_checkbox) && !self.has_done_marks() { return Vec::new(); }
        let code = self.code_lines();
        let mut groups = Vec::new();
        let mut i = 0;
        while i < c.line_count() {
            if code[i] || !(c.lines[i].is_checkbox() || self.is_done_header(i)) { i += 1; continue; }
            let base = c.indent(i);
            let mut header = self.is_done_header(i).then_some(i);
            let mut j = i + 1;
            while j < c.line_count() && !code[j] {
                let is_header = self.is_done_header(j);
                if c.lines[j].is_checkbox() || is_header {
                    if c.indent(j) < base { break; }
                } else if c.indent(j) <= base || self.is_blank(j) { break; }
                if is_header && header.is_none() { header = Some(j); }
                j += 1;
            }
            groups.push(Group { first: i, last: j - 1, base, header });
            i = j;
        }
        groups
    }

    fn has_done_marks(&self) -> bool { self.content.objects.values().any(|o| o.list == "checklist") }

    pub fn done_sections(&self) -> Vec<DoneSection> {
        if !self.has_done_marks() { return Vec::new(); }
        let c = &self.content;
        self.groups().into_iter().filter_map(|g| {
            let header = g.header?;
            let start = c.start(header);
            let count = (header..=g.last).filter(|&k| is_checked(&c.lines[k]) && self.copy_at(k).is_none()).count();
            Some(DoneSection { header, last: g.last, range: Span::new(start, c.next(g.last) - start), count })
        }).collect()
    }

    /// Whether `at` is on one of the section's items (or at the end of its last, when that ends the note).
    fn on_items(&self, s: &DoneSection, at: usize) -> bool {
        let c = &self.content;
        at >= c.next(s.header) && s.last > s.header
            && (at < s.range.end() || (at == c.text.len() && at == s.range.end() && c.text[at - 1] != NEWLINE))
    }

    /// Where a caret that's moved from `from` to `at` goes: one can't sit on a Done section's items, so it goes past
    /// the section, or back to the end of its header, whichever way it was going.
    pub fn off_done_items(&self, at: usize, from: usize) -> usize {
        if !self.smart_checklists() { return at; }
        let Some(s) = self.done_sections().into_iter().find(|s| self.on_items(s, at)) else { return at };
        let c = &self.content;
        let after = s.range.end();
        if at > from && c.text[after - 1] == NEWLINE { after } else { c.end(s.header) }
    }

    // MARK: Keeping Done sections as they are

    /// Before an input: whether it's refused, since it would edit inside a Done section. Reading, folding, checking and
    /// moving it whole are allowed, and what Return and Backspace do at its header. A change that reaches into one
    /// from outside is caught by `guard`.
    pub(super) fn refuses(&self, input: &Input, sel: Span, sections: &[DoneSection]) -> bool {
        if matches!(input, Input::ToggleFold { .. } | Input::Reveal | Input::ToggleChecked { .. } | Input::MoveLinesUp | Input::MoveLinesDown
            | Input::DeleteDoneItem { .. } | Input::UncheckDone { .. } | Input::DeleteDone { .. } | Input::Tags(_)) { return false; }
        sections.iter().any(|s| {
            if sel.length > 0 {
                let apart = sel.end() <= s.range.location || sel.location >= s.range.end();
                return !apart && !(sel.location <= s.range.location && sel.end() >= s.range.end());
            }
            if sel.location == s.range.location { return matches!(input, Input::Type { .. } | Input::LineBreak); }
            let at_header_end = sel.location == self.content.end(s.header);
            if at_header_end && matches!(input, Input::Return | Input::Backspace | Input::DeleteWordBackward) { return false; }
            s.range.contains(sel.location) || self.on_items(s, sel.location)
        })
    }

    /// Notices a change that would cut into a Done section, rather than leaving it be or taking it whole; its header
    /// also stays at the start of its line.
    pub(super) fn guard(&mut self, c: &Change) {
        if self.guarded.is_empty() { return; }
        let text = &self.content.text;
        let (at, end) = (c.at, c.at + c.removed);
        let cuts = |s: &Span| {
            if end <= s.location {
                if end < s.location { return false; }
                return match c.text.last() {
                    Some(last) => *last != NEWLINE,
                    None => c.removed == 0 || (at > 0 && text[at - 1] != NEWLINE),
                };
            }
            if at >= s.end() {
                return at == s.end() && text[at - 1] != NEWLINE && c.text.first().is_some_and(|ch| *ch != NEWLINE);
            }
            true
        };
        let mut kept = Vec::new();
        for s in std::mem::take(&mut self.guarded) {
            if c.removed > 0 && at <= s.location && end >= s.end() { continue; }
            if cuts(&s) { self.refused = true; }
            kept.push(if end <= s.location { Span::new(s.location - c.removed + c.text.len(), s.length) } else { s });
        }
        self.guarded = kept;
    }

    // MARK: Checking, and the Done section's own commands

    /// Checking checks everything under an item too, and moves it all to the Done section; checking a copy checks its
    /// item. Unchecking moves an item back, with what's under it when `nested`.
    pub(super) fn toggle_smart(&mut self, sels: &[Span], boxes: Vec<usize>, nested: bool) -> Option<(Vec<Span>, Run)> {
        let c = &self.content;
        let copies: Vec<String> = boxes.iter().filter_map(|&k| self.copy_at(k).map(String::from)).collect();
        let items: Vec<usize> = boxes.into_iter().filter(|&k| self.copy_at(k).is_none()).collect();
        let check = !copies.is_empty() || items.iter().any(|&k| !is_checked(&c.lines[k]));
        let mut targets = items.clone();
        if check || nested {
            for k in items {
                targets.extend((k + 1..=self.children_end(k, k)).filter(|&j| c.lines[j].is_checkbox() && self.copy_at(j).is_none()));
            }
        }
        targets.sort();
        targets.dedup();
        self.guarded.clear();
        for k in targets { self.set_checked(k, check); }
        Some((self.arrange(sels.to_vec(), Arrange::Tidy(if check { &copies } else { &[] }), None, false), Run::Alone))
    }

    fn done_section_at(&self, at: usize) -> Option<DoneSection> {
        self.done_sections().into_iter().find(|s| s.range.contains(at))
    }

    /// Unchecks everything in the Done section holding `at`.
    pub(super) fn uncheck_done(&mut self, at: usize, sel: Span) -> Option<(Span, Run)> {
        let s = self.done_section_at(at)?;
        self.guarded.clear();
        for k in s.header + 1..=s.last { if self.copy_at(k).is_none() { self.set_checked(k, false); } }
        Some((sel, Run::Alone))
    }

    /// Deletes the Done section holding `at`. A caret in it goes to the end of the line before.
    pub(super) fn delete_done(&mut self, at: usize, sel: Span) -> Option<(Span, Run)> {
        let s = self.done_section_at(at)?;
        let inside = s.range.contains(sel.location);
        let sel = self.delete_whole_lines(s.header, s.last, sel);
        Some((if inside { Span::new(s.range.location.saturating_sub(1), 0) } else { sel }, Run::Alone))
    }

    /// Deletes the checked item on the line holding `at`, in a Done section, with everything under it.
    pub(super) fn delete_done_item(&mut self, at: usize, sel: Span) -> Option<(Span, Run)> {
        let s = self.done_section_at(at)?;
        let line = self.content.line_of(at);
        if line == s.header { return None; }
        let last = self.children_end(line, line);
        Some((self.delete_whole_lines(line, last, sel), Run::Alone))
    }

    fn delete_whole_lines(&mut self, first: usize, last: usize, sel: Span) -> Span {
        self.guarded.clear();
        let c = &self.content;
        self.delete_lines(Span::new(c.start(first), c.end(last) - c.start(first)));
        let Some(change) = self.pending.last().map(|made| &made.change) else { return sel };
        let (a, b) = (change.map(sel.location), change.map(sel.end()));
        Span::new(a, b.saturating_sub(a))
    }

    /// Backspace at the end of a Done header deletes the section; on an empty line just after one, it deletes that
    /// line and goes to the end of the header (the note's last line stays, to type on).
    pub(super) fn backspace_at_done(&mut self, sel: Span) -> Option<(Span, Run)> {
        if sel.length > 0 || !self.smart_checklists() { return None; }
        let sections = self.done_sections();
        let c = &self.content;
        let line = c.line_of(sel.location);
        if sections.iter().any(|s| s.header == line) && sel.location == c.end(line) { return self.delete_done(sel.location, sel); }
        if c.start(line) != c.end(line) || c.lines[line].has_marker() { return None; }
        let s = sections.into_iter().find(|s| s.last + 1 == line)?;
        let header_end = c.end(s.header);
        if line + 1 < c.line_count() {
            let next = c.lines[line + 1].clone();
            self.change(Change { at: sel.location, removed: 1, text: Vec::new(), marks: Vec::new(), objects: Vec::new(), lines: vec![next] });
        }
        Some((Span::new(header_end, 0), Run::Alone))
    }

    /// Return at the end of a Done header starts a line below the section, since nothing can be typed among its items.
    pub(super) fn return_at_done(&mut self, sel: Span) -> Option<(Span, Run)> {
        if sel.length > 0 || !self.smart_checklists() { return None; }
        let c = &self.content;
        let line = c.line_of(sel.location);
        if sel.location != c.end(line) { return None; }
        let s = self.done_sections().into_iter().find(|s| s.header == line)?;
        let indent = super::editing::tabs(c.indent(line));
        let end = s.range.end();
        let caret = if s.last + 1 < c.line_count() {
            let next = c.lines[s.last + 1].clone();
            let caret = end + indent.len();
            let mut text = indent;
            text.push(NEWLINE);
            self.change(Change { at: end, removed: 0, text, marks: Vec::new(), objects: Vec::new(), lines: vec![LineData::default(), next] });
            caret
        } else {
            let mut text = vec![NEWLINE];
            text.extend(indent);
            self.insert(Span::new(end, 0), &text, Some(Vec::new()), LineData::default())
        };
        Some((Span::new(caret, 0), Run::Alone))
    }

    /// The line just after a Done section that would be taken into it once indented: an empty line goes in to keep it
    /// out.
    pub(super) fn joins_done_if_indented(&self) -> HashSet<usize> {
        if !self.smart_checklists() { return HashSet::new(); }
        let c = &self.content;
        self.done_sections().iter().filter(|s| {
            let k = s.last + 1;
            k < c.line_count() && !self.is_blank(k) && c.indent(k) + 1 > c.indent(s.header)
        }).map(|s| s.last + 1).collect()
    }

    /// A move of lines `block` past `neighbour` that keeps Done sections with their groups: a group's items all moving
    /// bring its Done section along; a line from outside hops over the whole group; the last item moving down hops out
    /// over the Done section and the line after it, and an item coming back up hops in over it. None when the move
    /// would part a Done section from its group, or split one.
    pub(super) fn checklist_move(&self, mut block: (usize, usize), mut neighbour: (usize, usize), up: bool) -> Option<((usize, usize), (usize, usize))> {
        if !self.smart_checklists() || !self.has_done_marks() { return Some((block, neighbour)); }
        let c = &self.content;
        let meets = |a: (usize, usize), b: (usize, usize)| a.0 <= b.1 && b.0 <= a.1;
        // The empty line after the note's last line break is nothing to hop over.
        let has_line = |k: usize| k < c.line_count() && c.start(k) < c.text.len();
        let groups: Vec<(Group, usize)> = self.groups().into_iter().filter_map(|g| Some((g, g.header?))).collect();
        for (g, header) in &groups {
            let takes_items = block.0 <= g.first && block.1 + 1 >= *header && block.1 >= g.first;
            if takes_items && block.1 < g.last {
                block.1 = g.last;
                if !up {
                    if !has_line(block.1 + 1) { return None; }
                    neighbour = (block.1 + 1, block.1 + 1);
                }
            }
        }
        for (g, header) in &groups {
            let (whole, done) = ((g.first, g.last), (*header, g.last));
            if meets(block, whole) {
                let takes_done = block.0 <= done.0 && block.1 >= done.1;
                if meets(block, done) && !takes_done { return None; }
                if !takes_done && meets(neighbour, done) {
                    if up || c.indent(block.0) != g.base || !has_line(g.last + 1) { return None; }
                    return Some((block, (block.1 + 1, self.children_end(g.last + 1, g.last + 1))));
                }
                continue;
            }
            // An item moving up to just under a Done section would be part of its group, so it hops over that too.
            if up && neighbour.0 == g.last + 1 && c.lines[block.0].is_checkbox() && c.indent(block.0) == g.base {
                neighbour.0 = done.0;
                continue;
            }
            if !meets(neighbour, done) { continue; }
            if up { neighbour.0 = g.first; } else { neighbour.1 = g.last; }
        }
        Some((block, neighbour))
    }

    // MARK: Tidying

    /// Puts the checklist groups in order after an edit, giving where the selection goes: it stays on the lines it was
    /// on, unless they've gone into a Done section. Then it stays where it was, or if the line was `pasted`, goes after
    /// the section.
    pub(super) fn tidy(&mut self, sels: Vec<Span>, pasted: bool) -> Vec<Span> {
        let near = self.touched_lines();
        self.arrange(sels, Arrange::Tidy(&[]), near, pasted)
    }

    /// The lines the input's changes touched, and one either side: only the groups there can be out of order. None
    /// when that can't be said: a change to backticks can put lines anywhere in code, or take them out.
    fn touched_lines(&self) -> Option<(usize, usize)> {
        let tick = '`' as u16;
        let (mut lo, mut hi) = (usize::MAX, 0);
        for super::Made { change: c, inverse, .. } in &self.pending {
            if c.text.contains(&tick) || inverse.text.contains(&tick) { return None; }
            if lo != usize::MAX { (lo, hi) = (c.map(lo), c.map(hi)); }
            (lo, hi) = (lo.min(c.at), hi.max(c.at + c.text.len()));
        }
        let c = &self.content;
        let (first, last) = (c.line_of(lo.min(c.text.len())).saturating_sub(1), c.line_of(hi) + 1);
        if c.text[c.start(first)..c.next(last.min(c.line_count() - 1))].contains(&tick) { return None; }
        Some((first, last))
    }

    /// `near`: only the groups with lines in this range.
    pub(super) fn arrange(&mut self, mut sels: Vec<Span>, how: Arrange, near: Option<(usize, usize)>, pasted: bool) -> Vec<Span> {
        self.guarded.clear();
        let groups = self.groups();
        if groups.is_empty() { return sels; }
        // An item's id is only ever on one line: a second line with it (a line split, or text copied) loses it.
        let mut seen = HashSet::new();
        let twice: HashSet<usize> = groups.iter().flat_map(|g| g.first..=g.last)
            .filter(|&k| item_id(&self.content.lines[k]).is_some_and(|id| !seen.insert(id))).collect();
        for g in groups.into_iter().rev() {
            if near.is_some_and(|(a, b)| g.last < a || g.first > b) { continue; }
            let c = &self.content;
            let in_order = match how {
                // A group with nothing checked, no Done section, no copies and no ids has nothing to put in order.
                Arrange::Tidy(_) => g.header.is_none() && (g.first..=g.last)
                    .all(|k| !is_checked(&c.lines[k]) && item_id(&c.lines[k]).is_none() && self.copy_at(k).is_none()),
                Arrange::Dissolve => g.header.is_none(),
            };
            if !in_order { sels = self.arrange_group(g, &twice, how, sels, pasted); }
        }
        sels
    }

    fn arrange_group(&mut self, g: Group, twice: &HashSet<usize>, how: Arrange, sels: Vec<Span>, pasted: bool) -> Vec<Span> {
        let c = &self.content;
        let ends_note = g.last + 1 == c.line_count();
        let old: Vec<Row> = (g.first..=g.last).map(|k| Row {
            text: c.fragment(Span::new(c.start(k), c.next(k) - c.start(k))), data: c.lines[k].clone(), origin: Some(k), kids: Vec::new(),
        }).collect();
        let mut rows = old.clone();
        for (k, r) in rows.iter_mut().enumerate() { if twice.contains(&(g.first + k)) { r.set_id(None); } }
        if ends_note { rows.last_mut().unwrap().text.append(newline()); }
        let offset = self.settings.utc_offset_minutes;
        let mut work = Work::new(rows, g, offset);
        match how { Arrange::Tidy(copies) => work.run(copies), Arrange::Dissolve => work.dissolve() }
        let (mut new, header) = work.assemble();
        if ends_note {
            // At the very end of the note, a Done section keeps a line after it to type on.
            if header.is_some() || new.is_empty() {
                new.push(Row { text: Fragment::default(), data: LineData::default(), origin: None, kids: Vec::new() });
            } else {
                let last = new.last_mut().unwrap();
                last.text.truncate(last.text.text.len() - 1);
            }
        }

        // Only the lines that change are replaced.
        let same = |a: &Row, b: &Row| a.data == b.data && a.text == b.text;
        let shorter = old.len().min(new.len());
        let prefix = (0..shorter).take_while(|&k| same(&old[k], &new[k])).count();
        let suffix = (0..shorter - prefix).take_while(|&k| same(&old[old.len() - 1 - k], &new[new.len() - 1 - k])).count();
        let c = &self.content;
        let moved = sels.into_iter().map(|s| self.moved_selection(g, &new, header, s, pasted)).collect();
        if prefix == old.len() && prefix == new.len() { return moved; }
        let (first, after) = (g.first + prefix, g.last + 1 - suffix);
        let at = c.start(first);
        let end = if after < c.line_count() { c.start(after) } else { c.text.len() };
        let mut text = Fragment::default();
        let mut lines = Vec::new();
        for r in &new[prefix..new.len() - suffix] {
            text.append(r.text.clone());
            lines.push(r.data.clone());
        }
        if after < c.line_count() { lines.push(c.lines[after].clone()); }
        self.change(Change { at, removed: end - at, text: text.text, marks: text.marks, objects: text.objects, lines });
        moved
    }

    /// Where `sel` goes when the group's lines become `new` (its Done header, if any, the line `header` of them).
    fn moved_selection(&self, g: Group, new: &[Row], header: Option<usize>, sel: Span, pasted: bool) -> Span {
        let c = &self.content;
        let group_start = c.start(g.first);
        let starts: Vec<usize> = new.iter().scan(group_start, |at, r| { let s = *at; *at += r.text.text.len(); Some(s) }).collect();
        let new_end = new.iter().map(|r| r.text.text.len()).sum::<usize>() + group_start;
        let old_end = c.next(g.last);
        let past = |p: usize| p < group_start || c.line_of(p) > g.last;
        let place = |p: usize| -> (usize, bool) {
            if p < group_start { return (p, false); }
            if past(p) { return (p - old_end + new_end, false); }
            let k = c.line_of(p);
            let row = new.iter().position(|r| r.origin == Some(k));
            // A line that's gone into the Done section leaves the caret where it was.
            let was_done = g.header.is_some_and(|h| k > h);
            if let Some(h) = header && (row.is_none() || !was_done) && row.is_none_or(|r| r > h) {
                return (if pasted { new_end } else { p.min(starts[h].saturating_sub(1)) }, true);
            }
            let Some(row) = row else { return (p.min(new_end), false) };
            let (column, indent) = (p - c.start(k), c.indent(k));
            let column = if column < indent { column.min(new[row].indent()) } else { column - indent + new[row].indent() };
            (starts[row] + column, false)
        };
        let (start, gone) = place(sel.location);
        if sel.length == 0 { return Span::new(start, 0); }
        let (end, end_gone) = place(sel.end());
        // A selection whose text went into a Done section becomes a caret where it was.
        Span::new(start, if gone || end_gone { 0 } else { end.saturating_sub(start) })
    }
}

/// What to do with the groups: put them in order (checking the copies with these ids, and their items), or take their
/// Done sections apart.
#[derive(Clone, Copy)]
pub(super) enum Arrange<'a> { Tidy(&'a [String]), Dissolve }

/// One line of a group (its text with its tabs and line break), the line of the note it was, and the lines nested
/// under it.
#[derive(Clone)]
struct Row {
    text: Fragment,
    data: LineData,
    origin: Option<usize>,
    kids: Vec<usize>,
}

fn newline() -> Fragment { Fragment { text: vec![NEWLINE], ..Default::default() } }

impl Row {
    fn new(indent: usize, content: Fragment, data: LineData, origin: Option<usize>) -> Row {
        let mut text = Fragment { text: vec![TAB; indent], ..Default::default() };
        text.append(content);
        text.append(newline());
        Row { text, data, origin, kids: Vec::new() }
    }

    fn indent(&self) -> usize { self.text.text.iter().take_while(|c| **c == TAB).count() }

    fn set_indent(&mut self, indent: usize) {
        let old = self.indent();
        if old == indent { return; }
        let mut text = Fragment { text: vec![TAB; indent], ..Default::default() };
        // What's after the tabs, with its formatting cut to it.
        let rest = std::mem::take(&mut self.text);
        text.append(Fragment {
            text: rest.text[old..].to_vec(),
            marks: rest.marks.into_iter().filter(|(_, s)| s.end() > old)
                .map(|(k, s)| { let a = s.location.max(old); (k, Span::new(a - old, s.end() - a)) }).collect(),
            objects: rest.objects.into_iter().map(|(at, o)| (at - old, o)).collect(),
        });
        self.text = text;
    }

    fn is_checkbox(&self) -> bool { self.data.is_checkbox() }
    fn is_checked(&self) -> bool { is_checked(&self.data) }
    fn set_checked(&mut self, checked: bool) {
        if self.is_checkbox() && let Some(s) = self.data.style.as_mut() { s.insert("checked".into(), checked.into()); }
    }

    fn id(&self) -> Option<String> { if self.is_copy() { None } else { item_id(&self.data).map(String::from) } }
    fn set_id(&mut self, id: Option<String>) {
        let Some(s) = self.data.style.as_mut() else { return };
        match id { Some(id) => { s.insert("id".into(), id.into()); } None => { s.remove("id"); } }
    }

    fn mark(&self) -> Option<&Placed> {
        let at = self.indent();
        self.text.objects.iter().find(|(k, _)| *k == at).map(|(_, o)| o)
    }
    fn copy_id(&self) -> Option<String> { if self.is_checkbox() { copy_id(self.mark()?).map(String::from) } else { None } }
    fn is_copy(&self) -> bool { self.copy_id().is_some() }

    /// Its text as a copy shows it: objects written out.
    fn shown(&self, utc_offset_minutes: i32) -> String {
        let mut out = String::new();
        let end = self.text.text.len() - 1;
        let mut from = self.indent();
        for (at, o) in &self.text.objects {
            out.push_str(&String::from_utf16_lossy(&self.text.text[from..*at]));
            from = at + 1;
            let s = |k: &str| o.json.get(k).and_then(Json::as_str).unwrap_or("");
            match o.list.as_str() {
                "tags" => { out.push('#'); out.push_str(s("name")); }
                "links" => out.push_str(if s("title").trim().is_empty() { s("url") } else { s("title") }),
                // shortcut: stamps in ISO format, until the stamp format setting reaches the core.
                "stamps" => out.push_str(&super::markdown::iso_stamp_text_at(&o.json, utc_offset_minutes)),
                _ => {}
            }
        }
        out + &String::from_utf16_lossy(&self.text.text[from..end])
    }
}

/// A list of lines in a group being put in order: its unchecked items, its Done section, or what's under a line.
#[derive(Clone, Copy, PartialEq)]
enum List { Active, Done, Under(usize) }

/// One group being put in order.
struct Work {
    rows: Vec<Row>,
    active: Vec<usize>,
    done: Vec<usize>,
    header: Option<usize>,
    base: usize,
    utc_offset_minutes: i32,
}

impl Work {
    fn new(rows: Vec<Row>, g: Group, utc_offset_minutes: i32) -> Work {
        let is_header = |r: &Row| !r.data.has_marker() && r.text.text.len() == r.indent() + 2
            && r.mark().is_some_and(|o| o.list == "checklist" && o.json.get("kind").and_then(Json::as_str) == Some("done"));
        let header = rows.iter().position(is_header);
        let split = header.unwrap_or(rows.len());
        let active: Vec<usize> = (0..split).collect();
        // Two Done sections in one group (two groups that have met) become one.
        let done: Vec<usize> = (split..rows.len()).filter(|&k| !is_header(&rows[k])).collect();
        let base = active.first().copied().or(header).map_or(g.base, |k| rows[k].indent());
        let mut w = Work { rows, active: Vec::new(), done: Vec::new(), header, base, utc_offset_minutes };
        w.active = w.forest(active);
        w.done = w.forest(done);
        w
    }

    /// Nests `lines` by their indents, giving the outermost.
    fn forest(&mut self, lines: Vec<usize>) -> Vec<usize> {
        let mut roots = Vec::new();
        let mut stack: Vec<usize> = Vec::new();
        for n in lines {
            while stack.last().is_some_and(|&t| self.rows[t].indent() >= self.rows[n].indent()) { stack.pop(); }
            match stack.last() { Some(&p) => self.rows[p].kids.push(n), None => roots.push(n) }
            stack.push(n);
        }
        roots
    }

    fn list(&mut self, l: List) -> &mut Vec<usize> {
        match l { List::Active => &mut self.active, List::Done => &mut self.done, List::Under(n) => &mut self.rows[n].kids }
    }

    /// `nodes` and everything under them, in order.
    fn all(&self, nodes: &[usize]) -> Vec<usize> {
        let mut out = Vec::new();
        for &n in nodes { out.push(n); out.extend(self.all(&self.rows[n].kids)); }
        out
    }

    fn active_item(&self, id: &str) -> Option<usize> {
        self.all(&self.active).into_iter().find(|&n| self.rows[n].id().as_deref() == Some(id))
    }

    fn done_copy(&self, id: &str) -> Option<usize> {
        self.all(&self.done).into_iter().find(|&n| self.rows[n].copy_id().as_deref() == Some(id))
    }

    fn remove(&mut self, n: usize) {
        self.active.retain(|&k| k != n);
        self.done.retain(|&k| k != n);
        for r in &mut self.rows { r.kids.retain(|&k| k != n); }
    }

    /// Moves a line and everything under it so the line is `indent` deep.
    fn reindent(&mut self, n: usize, indent: usize) {
        let delta = indent as isize - self.rows[n].indent() as isize;
        if delta == 0 { return; }
        for k in self.all(&[n]) {
            let to = (self.rows[k].indent() as isize + delta).clamp(0, MAX_INDENT as isize) as usize;
            self.rows[k].set_indent(to);
        }
    }

    fn append(&mut self, n: usize, parent: Option<usize>, root: List) {
        let indent = parent.map_or(self.base, |p| self.rows[p].indent() + 1);
        self.reindent(n, indent);
        self.list(parent.map_or(root, List::Under)).push(n);
    }

    /// A copy made into an item of its own again, with the text it last showed.
    fn uncopy(&mut self, n: usize, checked: bool) {
        let r = &self.rows[n];
        let shown: Vec<u16> = r.mark().and_then(|o| o.json.get("text")).and_then(Json::as_str).unwrap_or("")
            .replace('\n', "\u{2028}").encode_utf16().collect();
        let content = Fragment { text: shown, ..Default::default() };
        let item = Row::new(r.indent(), content, LineData::styled(json!({"style": "checklist", "checked": checked})), r.origin);
        self.rows[n] = Row { kids: std::mem::take(&mut self.rows[n].kids), ..item };
    }

    fn copy_of(&self, item: usize, id: &str, indent: usize) -> Row {
        let json = json!({"kind": "copy", "id": id, "text": self.rows[item].shown(self.utc_offset_minutes)});
        let mark = Placed { list: "checklist".into(), json: json.as_object().cloned().unwrap() };
        let content = Fragment { text: vec![OBJECT], marks: Vec::new(), objects: vec![(0, mark)] };
        Row::new(indent, content, LineData::styled(json!({"style": "checklist", "checked": false})), None)
    }

    fn run(&mut self, checking: &[String]) {
        // A copy anywhere but a Done section is just an item.
        for n in self.all(&self.active) { if self.rows[n].is_copy() { self.uncopy(n, false); } }
        for id in checking { self.check_copy(id); }
        self.bring_out_unchecked(List::Done, &[]);
        // A copy whose item has gone becomes a checked item of its own.
        for n in self.all(&self.done) {
            if self.rows[n].copy_id().is_some_and(|id| self.active_item(&id).is_none()) { self.uncopy(n, true); }
        }
        self.put_away_checked(List::Active, &[]);
        self.merge_copies(List::Done);
        self.drop_empty_copies(List::Done);
        for n in self.done.clone() { self.reindent(n, self.base); }
        // Items keep an id only while they have a copy.
        let copied: HashSet<String> = self.all(&self.done).into_iter().filter_map(|n| self.rows[n].copy_id()).collect();
        for n in self.all(&self.active) { if self.rows[n].id().is_some_and(|id| !copied.contains(&id)) { self.rows[n].set_id(None); } }
        for n in self.all(&self.done) { if self.rows[n].id().is_some() { self.rows[n].set_id(None); } }
        // Copies show their items as they are now.
        for n in self.all(&self.done) {
            let Some(item) = self.rows[n].copy_id().and_then(|id| self.active_item(&id)) else { continue };
            let shown = self.rows[item].shown(self.utc_offset_minutes);
            let at = self.rows[n].indent();
            if let Some((_, o)) = self.rows[n].text.objects.iter_mut().find(|(k, _)| *k == at)
                && o.json.get("text").and_then(Json::as_str) != Some(&shown) { o.json.insert("text".into(), shown.into()); }
        }
    }

    /// Checking a copy checks its item, which moves to where the copy was, bringing what's still under it along.
    fn check_copy(&mut self, id: &str) {
        let (Some(copy), Some(item)) = (self.done_copy(id), self.active_item(id)) else { return };
        self.remove(item);
        for n in self.all(&[item]) { self.rows[n].set_checked(true); }
        self.rows[item].set_id(None);
        self.reindent(item, self.rows[copy].indent());
        let mut kids = std::mem::take(&mut self.rows[copy].kids);
        kids.append(&mut self.rows[item].kids);
        self.rows[copy] = Row { kids, ..self.rows[item].clone() };
    }

    /// Unchecked items in the Done section go back to the end of the group, or under the item they were nested in. A
    /// checked item an unchecked one was nested in is unchecked too, and goes back with it, leaving a copy for what's
    /// still checked under it.
    fn bring_out_unchecked(&mut self, l: List, path: &[usize]) {
        let mut k = 0;
        while k < self.list(l).len() {
            let n = self.list(l)[k];
            let r = &self.rows[n];
            if r.is_checkbox() && !r.is_checked() && !r.is_copy() {
                self.list(l).remove(k);
                let parent = self.active_counterpart(path);
                self.append(n, parent, List::Active);
            } else {
                if r.is_checkbox() { self.bring_out_unchecked(List::Under(n), &[path, &[n]].concat()); }
                k += 1;
            }
        }
    }

    fn active_counterpart(&mut self, path: &[usize]) -> Option<usize> {
        let mut current = None;
        for &n in path {
            if let Some(item) = self.rows[n].copy_id().and_then(|id| self.active_item(&id)) { current = Some(item); continue; }
            if self.rows[n].is_copy() { self.uncopy(n, true); }
            let id = new_id();
            let mut item = Row { kids: Vec::new(), ..self.rows[n].clone() };
            item.set_checked(false);
            item.set_id(Some(id.clone()));
            self.rows.push(item);
            let item = self.rows.len() - 1;
            self.append(item, current, List::Active);
            let copy = self.copy_of(item, &id, self.rows[n].indent());
            self.rows[n] = Row { kids: std::mem::take(&mut self.rows[n].kids), ..copy };
            current = Some(item);
        }
        current
    }

    /// Checked items whose items are all checked go to the end of the Done section, under copies of the unchecked
    /// items they're nested in.
    fn put_away_checked(&mut self, l: List, path: &[usize]) {
        let mut k = 0;
        while k < self.list(l).len() {
            let n = self.list(l)[k];
            if !self.rows[n].is_checkbox() { k += 1; continue; }
            if self.all(&[n]).iter().all(|&j| !self.rows[j].is_checkbox() || self.rows[j].is_checked()) {
                self.list(l).remove(k);
                self.put_away(n, path);
            } else {
                self.put_away_checked(List::Under(n), &[path, &[n]].concat());
                k += 1;
            }
        }
    }

    fn put_away(&mut self, n: usize, path: &[usize]) {
        let mut parent: Option<usize> = None;
        for &item in path {
            let id = self.rows[item].id().unwrap_or_else(new_id);
            self.rows[item].set_id(Some(id.clone()));
            let siblings = self.list(parent.map_or(List::Done, List::Under)).clone();
            let copy = siblings.into_iter().find(|&s| self.rows[s].copy_id().as_deref() == Some(&id)).unwrap_or_else(|| {
                let copy = self.copy_of(item, &id, self.base);
                self.rows.push(copy);
                let copy = self.rows.len() - 1;
                self.append(copy, parent, List::Done);
                copy
            });
            parent = Some(copy);
        }
        // An item with a copy already takes over what's under the copy.
        if let Some(id) = self.rows[n].id() {
            if let Some(copy) = self.done_copy(&id) {
                self.remove(copy);
                let mut kids = std::mem::take(&mut self.rows[copy].kids);
                for &kid in &kids { self.reindent(kid, self.rows[n].indent() + 1); }
                kids.append(&mut self.rows[n].kids);
                self.rows[n].kids = kids;
            }
            self.rows[n].set_id(None);
        }
        self.append(n, parent, List::Done);
    }

    fn merge_copies(&mut self, l: List) {
        let mut kept: Vec<usize> = Vec::new();
        let mut first: HashMap<String, usize> = HashMap::new();
        for n in self.list(l).clone() {
            let id = self.rows[n].copy_id();
            if let Some(&into) = id.as_ref().and_then(|id| first.get(id)) {
                for kid in std::mem::take(&mut self.rows[n].kids) { self.append(kid, Some(into), List::Done); }
                continue;
            }
            if let Some(id) = id { first.insert(id, n); }
            kept.push(n);
        }
        *self.list(l) = kept.clone();
        for n in kept { self.merge_copies(List::Under(n)); }
    }

    fn drop_empty_copies(&mut self, l: List) {
        for n in self.list(l).clone() { self.drop_empty_copies(List::Under(n)); }
        let kept = self.list(l).clone().into_iter().filter(|&n| !(self.rows[n].is_copy() && self.rows[n].kids.is_empty())).collect();
        *self.list(l) = kept;
    }

    /// Checked items go back under the items their copies stood for, or to the end of the group.
    fn dissolve(&mut self) {
        for n in std::mem::take(&mut self.done) { self.merge_back(n, None); }
        // A copy anywhere but a Done section is just an item.
        for n in self.all(&self.active) { if self.rows[n].is_copy() { self.uncopy(n, false); } }
        for n in self.all(&self.active) { self.rows[n].set_id(None); }
    }

    fn merge_back(&mut self, n: usize, parent: Option<usize>) {
        let kids = std::mem::take(&mut self.rows[n].kids);
        let into = match self.rows[n].copy_id().and_then(|id| self.active_item(&id)) {
            Some(item) => item,
            None => {
                if self.rows[n].is_copy() { self.uncopy(n, true); }
                self.append(n, parent, List::Active);
                n
            }
        };
        for kid in kids { self.merge_back(kid, Some(into)); }
    }

    /// The group's lines in order, and which of them is the Done header (none: nothing's checked).
    fn assemble(mut self) -> (Vec<Row>, Option<usize>) {
        let mut order = self.all(&self.active);
        if self.done.is_empty() { return (order.into_iter().map(|n| self.rows[n].clone()).collect(), None); }
        let header = self.header.unwrap_or_else(|| {
            let mark = Placed { list: "checklist".into(), json: json!({"kind": "done"}).as_object().cloned().unwrap() };
            // A new Done section starts folded.
            let data = LineData { folded: true, ..Default::default() };
            self.rows.push(Row::new(self.base, Fragment { text: vec![OBJECT], marks: Vec::new(), objects: vec![(0, mark)] }, data, None));
            self.rows.len() - 1
        });
        self.rows[header].set_indent(self.base);
        let at = order.len();
        order.push(header);
        order.extend(self.all(&self.done));
        (order.into_iter().map(|n| self.rows[n].clone()).collect(), Some(at))
    }
}

// MARK: Converting to checklist widgets

/// A note whose Done sections have been made checklist widgets, and how: the changes to its text, in order, and where
/// the Done headers that are now widgets were in it.
pub(crate) struct Converted {
    pub note: Note,
    pub changes: Vec<Change>,
    pub headers: Vec<usize>,
}

/// `note` with each checklist that has a Done section made a checklist widget, in the header's own U+FFFC, so that
/// devices converting a note each on their own make the same changes. A checklist holding something a widget can't
/// becomes ordinary lines. None when there's nothing to convert.
pub(crate) fn converted(note: &Note) -> Option<Converted> {
    if note.get("checklist").and_then(Json::as_array).is_none_or(Vec::is_empty) { return None; }
    let mut ed = Editor::new(Content::from_note(note.clone()), Default::default());
    let (mut changes, mut headers) = (Vec::new(), Vec::new());
    for g in ed.groups().into_iter().rev() {
        if g.header.is_none() && (g.first..=g.last).all(|k| ed.copy_at(k).is_none()) { continue; }
        let c = &mut ed.content;
        let mut old: Vec<Row> = (g.first..=g.last).map(|k| Row {
            text: c.fragment(Span::new(c.start(k), c.next(k) - c.start(k))), data: c.lines[k].clone(), origin: Some(k), kids: Vec::new(),
        }).collect();
        if g.last + 1 == c.line_count() { old.last_mut().unwrap().text.append(newline()); }
        let mut work = Work::new(old, g, 0);
        work.dissolve();
        let (rows, _) = work.assemble();
        let mut list = Fragment::default();
        for r in &rows { list.append(r.text.clone()); }
        list.truncate(list.text.len().saturating_sub(1));
        let data: Vec<LineData> = rows.into_iter().map(|r| r.data).collect();
        let widget = g.header.filter(|_| !data.is_empty()).and_then(|header| Some((header, super::checklist_widget::holding(&list, &data)?)));
        let mut apply = |c: &mut Content, change: Change| { c.apply(&change); changes.push(change); };
        let cut = |at: usize, end: usize, line: LineData| Change { at, removed: end - at, text: Vec::new(), marks: Vec::new(), objects: Vec::new(), lines: vec![line] };
        if let Some((header, mut json)) = widget {
            // Keys a newer Goby gave the header stay.
            for (k, v) in &c.objects[&c.content_start(header)].json { json.entry(k).or_insert_with(|| v.clone()); }
            headers.push(c.content_start(header));
            let kept = c.lines[header].clone();
            if g.last > header { apply(c, cut(c.end(header), c.end(g.last), kept.clone())); }
            if g.first < header { apply(c, cut(c.start(g.first), c.start(header), kept)); }
            let at = c.content_start(g.first);
            c.objects.insert(at, Placed { list: "widgets".into(), json });
        } else if data.is_empty() {
            // A header alone.
            let line = c.lines.get(g.last + 1).cloned().unwrap_or_default();
            apply(c, cut(c.start(g.first), c.next(g.last), line));
        } else {
            let at = c.start(g.first);
            apply(c, Change { at, removed: c.end(g.last) - at, text: list.text, marks: list.marks, objects: list.objects, lines: data });
        }
    }
    if changes.is_empty() && headers.is_empty() { return None; }
    ed.content.set_smart_checklists(None);
    let mut out = note.clone();
    let made = ed.content.to_note();
    for k in super::content::owned_keys() { match made.get(k) { Some(v) => { out.insert(k.into(), v.clone()); } None => { out.remove(k); } } }
    Some(Converted { note: crate::note::canonical(out), changes, headers })
}
