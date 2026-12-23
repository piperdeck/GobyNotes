//! Changes from elsewhere (specs/features/live-editing.md): the note as it now is, changed on another device or by
//! someone else, put into the open editor as the changes it makes. They're no undo step: every step on the undo and
//! redo stacks is moved through them instead, so undoing still takes back only the person's own edits.
//!
//! The changes are found by comparing the two notes. Checklists aren't tidied here: the device that made the change did
//! that, and two devices tidying the same groups would both move the same items.

use super::content::{Change, Content, LineData, NEWLINE, OBJECT};
use super::cursors::carried;
use super::tables::{Cell, CellCursor, Table};
use super::{Edit, Editor, Made, merged};
use crate::note::Note;
use crate::parse::Span;
use similar::{Algorithm, DiffOp, capture_diff_slices};
use unicode_segmentation::UnicodeSegmentation;

/// What mine and theirs each leave a value as once the other has been made, from what each changed it from and to.
/// None: both changed it, differently.
fn settle<T: PartialEq + Clone>(mine: (&T, &T), theirs: (&T, &T)) -> Option<(T, T)> {
    match (mine.0 != mine.1, theirs.0 != theirs.1) {
        (true, true) if mine.1 != theirs.1 => None,
        (true, true) => Some((mine.1.clone(), theirs.1.clone())),
        (true, false) => Some((mine.1.clone(), mine.1.clone())),
        (false, true) => Some((theirs.1.clone(), theirs.1.clone())),
        (false, false) => Some((theirs.1.clone(), mine.1.clone())),
    }
}

fn settle_line(mine: (&LineData, &LineData), theirs: (&LineData, &LineData)) -> Option<(LineData, LineData)> {
    let style = settle((&mine.0.style, &mine.1.style), (&theirs.0.style, &theirs.1.style))?;
    let anchor = settle((&mine.0.anchor, &mine.1.anchor), (&theirs.0.anchor, &theirs.1.anchor))?;
    let folded = settle((&mine.0.folded, &mine.1.folded), (&theirs.0.folded, &theirs.1.folded))?;
    Some((LineData { style: style.0, anchor: anchor.0, folded: folded.0 }, LineData { style: style.1, anchor: anchor.1, folded: folded.1 }))
}

/// Cell by cell, for tables with the same rows and columns.
fn settle_table(mine: (&Table, &Table), theirs: (&Table, &Table)) -> Option<(Table, Table)> {
    let size = |t: &Table| (t.rows(), t.columns());
    if [mine.1, theirs.0, theirs.1].iter().any(|t| size(t) != size(mine.0)) { return None; }
    let (mut m, mut t) = (mine.1.clone(), theirs.1.clone());
    for r in 0..m.rows() {
        for c in 0..m.columns() {
            (m.cells[r][c], t.cells[r][c]) = settle((&mine.0.cells[r][c], &mine.1.cells[r][c]), (&theirs.0.cells[r][c], &theirs.1.cells[r][c]))?;
        }
    }
    for c in 0..m.columns() { (m.widths[c], t.widths[c]) = settle((&mine.0.widths[c], &mine.1.widths[c]), (&theirs.0.widths[c], &theirs.1.widths[c]))?; }
    for r in 0..m.rows() { (m.heights[r], t.heights[r]) = settle((&mine.0.heights[r], &mine.1.heights[r]), (&theirs.0.heights[r], &theirs.1.heights[r]))?; }
    (m.frozen_rows, t.frozen_rows) = settle((&mine.0.frozen_rows, &mine.1.frozen_rows), (&theirs.0.frozen_rows, &theirs.1.frozen_rows))?;
    (m.frozen_columns, t.frozen_columns) = settle((&mine.0.frozen_columns, &mine.1.frozen_columns), (&theirs.0.frozen_columns, &theirs.1.frozen_columns))?;
    (m.rest, t.rest) = settle((&mine.0.rest, &mine.1.rest), (&theirs.0.rest, &theirs.1.rest))?;
    Some((m, t))
}

/// Takes two changes made to the same note, and makes each what it is once the other has been made: mine then theirs,
/// or theirs then mine, give the same note. False when they can't both stand, as they changed the same thing.
pub(super) fn pass(mine: &mut Made, theirs: &mut Made) -> bool {
    let (m, t) = (&mine.change, &theirs.change);
    let (before, after) = (m.at + m.removed <= t.at, t.at + t.removed <= m.at);
    // At one place, mine goes first, unless they put lines in above it, or it's to the line alone, which stays with the
    // line's text.
    let theirs_first = t.text.last() == Some(&NEWLINE) || (m.text.is_empty() && !t.text.is_empty());
    if before && !(after && theirs_first) { return in_order(mine, theirs, true); }
    if after { return in_order(theirs, mine, false); }
    both_in_table(mine, theirs) || both_in_checklist(mine, theirs)
}

/// `pass` for `x`, which is before `y` in the text.
fn in_order(x: &mut Made, y: &mut Made, x_is_mine: bool) -> bool {
    // The last line of `x` is the first of `y`.
    if x.line + x.inverse.lines.len() - 1 == y.line {
        let last = x.change.lines.len() - 1;
        let (was_x, now_x) = (x.inverse.lines.last().unwrap().clone(), x.change.lines[last].clone());
        let (was_y, now_y) = (y.inverse.lines[0].clone(), y.change.lines[0].clone());
        let (a, b) = ((&was_x, &now_x), (&was_y, &now_y));
        let settled = if x_is_mine { settle_line(a, b) } else { settle_line(b, a).map(|(m, t)| (t, m)) };
        let Some((new_x, new_y)) = settled else { return false };
        x.change.lines[last] = new_x;
        *x.inverse.lines.last_mut().unwrap() = now_y;
        y.change.lines[0] = new_y;
        y.inverse.lines[0] = now_x;
    }
    let at = y.change.at - x.change.removed + x.change.text.len();
    (y.change.at, y.inverse.at) = (at, at);
    y.line = y.line + x.change.lines.len() - x.inverse.lines.len();
    true
}

/// `pass` for changes to the same table.
fn both_in_table(mine: &mut Made, theirs: &mut Made) -> bool {
    let is_table = |c: &Change| c.removed == 1 && c.text == [OBJECT] && matches!(&c.objects[..], [(0, o)] if o.list == "tables");
    let all = [&mine.change, &mine.inverse, &theirs.change, &theirs.inverse];
    if !all.iter().all(|c| is_table(c) && c.marks == mine.change.marks) { return false; }
    let table = |c: &Change| Table::from_json(&c.objects[0].1.json);
    let Some((m, t)) = settle_table((&table(&mine.inverse), &table(&mine.change)), (&table(&theirs.inverse), &table(&theirs.change))) else { return false };
    let Some((m_line, t_line)) = settle_line((&mine.inverse.lines[0], &mine.change.lines[0]), (&theirs.inverse.lines[0], &theirs.change.lines[0])) else { return false };
    let (now_mine, now_theirs) = (mine.change.clone(), theirs.change.clone());
    (mine.inverse, theirs.inverse) = (now_theirs, now_mine);
    mine.change.objects[0].1.json = m.to_json();
    theirs.change.objects[0].1.json = t.to_json();
    (mine.change.lines[0], theirs.change.lines[0]) = (m_line, t_line);
    true
}

/// `pass` for changes to the same checklist widget.
fn both_in_checklist(mine: &mut Made, theirs: &mut Made) -> bool {
    let is_list = |c: &Change| c.removed == 1 && c.text == [OBJECT] && matches!(&c.objects[..], [(0, o)] if super::checklist_widget::is_checklist(o));
    let all = [&mine.change, &mine.inverse, &theirs.change, &theirs.inverse];
    if !all.iter().all(|c| is_list(c) && c.marks == mine.change.marks) { return false; }
    let list = |c: &Change| c.objects[0].1.clone();
    let Some((m, t)) = super::checklist_widget::settle_lists((&list(&mine.inverse), &list(&mine.change)), (&list(&theirs.inverse), &list(&theirs.change))) else { return false };
    let Some((m_line, t_line)) = settle_line((&mine.inverse.lines[0], &mine.change.lines[0]), (&theirs.inverse.lines[0], &theirs.change.lines[0])) else { return false };
    let (now_mine, now_theirs) = (mine.change.clone(), theirs.change.clone());
    (mine.inverse, theirs.inverse) = (now_theirs, now_mine);
    mine.change.objects[0].1 = m;
    theirs.change.objects[0].1 = t;
    (mine.change.lines[0], theirs.change.lines[0]) = (m_line, t_line);
    true
}

/// Where a selection goes when someone else's change is made: a caret stays before what they put in at it (lines put in
/// above its line go above it), and a selection takes in none of what they put at its ends.
fn moved(s: Span, c: &Change) -> Span {
    if s.length == 0 { return Span::new(carried(c, s.location, c.text.last() != Some(&NEWLINE)), 0); }
    let (a, b) = (carried(c, s.location, false), carried(c, s.end(), true));
    Span::new(a.min(b), b.saturating_sub(a))
}

/// Where each of `old` is in `new`; none for one that's gone.
fn places<T: Ord + std::hash::Hash>(old: &[T], new: &[T]) -> Vec<Option<usize>> {
    let mut out = vec![None; old.len()];
    for op in capture_diff_slices(Algorithm::Myers, old, new) {
        let (from, to) = (op.old_range(), op.new_range());
        if from.len() == to.len() { for (k, n) in from.zip(to) { out[k] = Some(n); } }
    }
    out
}

/// Where `cursors` in the table `old` are in `new`, without those whose cells are gone.
fn placed(old: &Table, new: &Table, cursors: &[CellCursor]) -> Vec<CellCursor> {
    let row = |t: &Table, r: usize| t.cells[r].iter().map(|c| c.text.text.clone()).collect::<Vec<_>>();
    let column = |t: &Table, c: usize| t.cells.iter().map(|r| r[c].text.text.clone()).collect::<Vec<_>>();
    let all = |t: &Table| ((0..t.rows()).map(|r| row(t, r)).collect::<Vec<_>>(), (0..t.columns()).map(|c| column(t, c)).collect::<Vec<_>>());
    let ((old_rows, old_columns), (new_rows, new_columns)) = (all(old), all(new));
    let (rows, columns) = (places(&old_rows, &new_rows), places(&old_columns, &new_columns));
    cursors.iter().filter_map(|c| {
        let (row, column) = ((*rows.get(c.row)?)?, (*columns.get(c.column)?)?);
        let cell = |cell: &Cell| cell.content();
        let mut ed = Editor::new(cell(&old.cells[c.row][c.column]), Default::default());
        let span = ed.take(cell(&new.cells[row][column]), None, vec![c.span], &mut None)[0];
        Some(CellCursor { row, column, span })
    }).collect()
}

impl Editor {
    /// Makes the note what `note` is (formatVersion 2's: `note::load`), as it now is with changes from elsewhere in it,
    /// giving the changes to apply and where the selection goes. `note` has to hold what's been done here too: save
    /// first, or edits since the last save are taken back. With `cells`, a table and the cursors in its cells, the edit
    /// has where those go (none: the cells are gone), and its selection is at the table.
    pub fn receive(&mut self, note: Note, selection: &[Span], cells: Option<(usize, &[CellCursor])>) -> Edit {
        self.receive_with(note, None, selection, cells)
    }

    /// `receive`, with what happened to the text known exactly (`sync::text_edits`, from the documents' patches): each
    /// `(at, removed, added)` in text order, `at` where it is in `note`'s text. They're taken as they are rather than
    /// worked out by comparing the texts, which can only guess where a character went among others like it. Whatever
    /// they leave different is compared as `receive` does.
    pub fn receive_with(&mut self, note: Note, edits: Option<&[(usize, usize, usize)]>, selection: &[Span],
                        cells: Option<(usize, &[CellCursor])>) -> Edit {
        let len = self.content.text.len();
        let selection = selection.iter().map(|s| { let a = s.location.min(len); Span::new(a, s.length.min(len - a)) }).collect();
        let old = cells.and_then(|(at, _)| self.table(at));
        let old_list = cells.and_then(|(at, _)| self.checklist(at));
        let mut at = cells.map(|(at, _)| at).filter(|_| old.is_some() || old_list.is_some());
        self.receiving = true;
        let selection = self.take(Content::from_note(note), edits, selection, &mut at);
        self.receiving = false;
        // The test's documents didn't get what came from elsewhere: they're made again from the note.
        #[cfg(test)]
        { self.documents = None; }
        let mut edit = Edit { changes: std::mem::take(&mut self.output), selection: merged(&selection), ..Default::default() };
        if let (Some(old), Some(at), Some((_, cursors))) = (old, at, cells) && let Some(new) = self.table(at) {
            edit.cells = placed(&old, &new, cursors);
            if !edit.cells.is_empty() { edit.selection = vec![Span::new(at, 0)]; }
        }
        if let (Some(old), Some(at), Some((_, cursors))) = (old_list, at, cells) && let Some(cells) = self.moved_in_checklist(&old, at, cursors) {
            edit.cells = cells;
            edit.selection = vec![Span::new(at, 0)];
        }
        edit
    }

    /// Makes the content `new`, moving `selection`, and the character at `follow` (none once it's gone).
    pub(super) fn take(&mut self, new: Content, edits: Option<&[(usize, usize, usize)]>, mut selection: Vec<Span>, follow: &mut Option<usize>) -> Vec<Span> {
        // `removed` characters at `at` made what's there in `new`, `added` of them.
        let piece = |at: usize, removed: usize, added: usize| {
            let f = new.fragment(Span::new(at, added));
            Change { at, removed, text: f.text, marks: f.marks, objects: f.objects, lines: new.lines_touched(at, at + added) }
        };
        let mut take = |ed: &mut Editor, c: Change| {
            if let Some(p) = *follow && c.removed != c.text.len() {
                *follow = (p < c.at || p >= c.at + c.removed).then(|| c.map(p));
            }
            for s in &mut selection { *s = moved(*s, &c); }
            ed.take_change(c);
        };
        // The text edits as they were made, if they fit: in order, each within the text it's made to and the new text.
        if let Some(edits) = edits {
            let (mut len, mut last) = (self.content.text.len(), 0);
            let fits = edits.iter().all(|&(at, removed, added)| {
                let ok = at >= last && at + removed <= len && at + added <= new.text.len();
                len = len - removed + added;
                last = at + added;
                ok
            }) && len == new.text.len();
            if fits {
                for &(at, removed, added) in edits { take(self, piece(at, removed, added)); }
            }
        }
        if self.content.text != new.text {
            let (old_text, new_text) = (String::from_utf16_lossy(&self.content.text), String::from_utf16_lossy(&new.text));
            let (a, b): (Vec<&str>, Vec<&str>) = (old_text.graphemes(true).collect(), new_text.graphemes(true).collect());
            let width = |t: &[&str]| t.iter().map(|g| g.encode_utf16().count()).sum::<usize>();
            let mut at = 0;
            for op in capture_diff_slices(Algorithm::Myers, &a, &b) {
                let (removed, added) = (width(&a[op.old_range()]), width(&b[op.new_range()]));
                if !matches!(op, DiffOp::Equal { .. }) {
                    // Whole lines put in or taken out between others are those lines, rather than the end of the line
                    // before and all but the end of the last.
                    let text = &self.content.text;
                    let whole = text.get(at + removed) == Some(&NEWLINE) && match (removed, added) {
                        (0, _) => new.text[at] == NEWLINE,
                        (_, 0) => text[at] == NEWLINE,
                        _ => false,
                    };
                    take(self, piece(at + whole as usize, removed, added));
                }
                at += added;
            }
        }
        // The text is the same now. Then what's on it: objects one by one, so a table's change is its own; formatting.
        let objects: std::collections::BTreeSet<usize> = self.content.objects.keys().chain(new.objects.keys()).copied().collect();
        for at in objects {
            if self.content.objects.get(&at) != new.objects.get(&at) { take(self, piece(at, 1, 1)); }
        }
        if self.content.marks != new.marks {
            let mut differs = vec![false; new.text.len()];
            let kinds: std::collections::BTreeSet<&String> = self.content.marks.keys().chain(new.marks.keys()).collect();
            for kind in kinds {
                let mut here = vec![false; new.text.len()];
                for s in [&self.content.marks, &new.marks].into_iter().filter_map(|m| m.get(kind)).flatten() {
                    for h in &mut here[s.location..s.end()] { *h = !*h; }
                }
                for (d, h) in differs.iter_mut().zip(here) { *d |= h; }
            }
            let mut at = 0;
            for run in differs.chunk_by(|a, b| a == b) {
                if run[0] { take(self, piece(at, run.len(), run.len())); }
                at += run.len();
            }
        }
        for k in 0..new.line_count() {
            if self.content.lines[k] != new.lines[k] { take(self, piece(new.start(k), 0, 0)); }
        }
        self.content.take_rest(new);
        // A caret a fold from another device hides goes to the folded line.
        let folds = self.fold_sections();
        let shown = |p: usize| folds.iter().find(|s| self.hides(s.hidden, p) && p != self.past_ellipsis(s.hidden)).map_or(p, |s| self.content.end(s.line));
        selection.into_iter().map(|s| { let a = shown(s.location); Span::new(a, shown(s.end()).saturating_sub(a)) }).collect()
    }

    /// Makes someone else's change: no undo step, with the steps there are moved through it.
    fn take_change(&mut self, c: Change) {
        self.dash_bullets.iter_mut().for_each(|p| *p = carried(&c, *p, true));
        if let Some((at, _)) = &mut self.typing { *at = carried(&c, *at, true); }
        let made = self.make(c);
        let back = |s: &mut Vec<Span>, c: &Change| s.iter_mut().for_each(|s| *s = moved(*s, c));
        // From the last step back: each is what undoes it, made to the note as it's left by those after it. One that
        // can't stand beside the change goes, and those under it, which the change can't be taken back to.
        let mut theirs = made.clone();
        let mut gone = 0;
        for (k, step) in self.undo.iter_mut().enumerate().rev() {
            back(&mut step.after, &theirs.change);
            let fits = step.changes.iter_mut().rev().all(|mine| {
                std::mem::swap(&mut mine.change, &mut mine.inverse);
                let fits = pass(mine, &mut theirs);
                std::mem::swap(&mut mine.change, &mut mine.inverse);
                fits
            });
            if !fits { gone = k + 1; break; }
            back(&mut step.before, &theirs.change);
        }
        self.undo.drain(..gone);
        let mut theirs = made;
        let mut gone = 0;
        for (k, step) in self.redo.iter_mut().enumerate().rev() {
            back(&mut step.before, &theirs.change);
            if !step.changes.iter_mut().all(|mine| pass(mine, &mut theirs)) { gone = k + 1; break; }
            back(&mut step.after, &theirs.change);
        }
        self.redo.drain(..gone);
    }
}
