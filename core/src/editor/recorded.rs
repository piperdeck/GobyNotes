//! Edits a front end's text view has already made itself: a spelling correction, text dragged in, an image resized, or
//! whatever else the platform does to a text view. They become the editor's as they are, undone like any other. What
//! follows from them (checklists put in order, folds opened) comes from `settle`, once the view has put the selection
//! where it goes.

use super::Journal;
use super::content::{Change, Content};
use super::tables::CellCursor;
use super::smart_checklists::Arrange;
use super::{Edit, Editor, Run};
use crate::parse::Span;

/// How an edit the view made counts for undo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recorded {
    /// A step of its own.
    Step,
    /// Part of the last step, when there is one.
    Joined,
    /// No step: undo goes back to the edit before.
    Unrecorded,
}

/// `change` without the text at either end it leaves as it was. A view reports an edit as the range it touched, which
/// takes in the restyling after it: a word put in a line came as the rest of the line and its end, which written into
/// the note's documents took the line's block out and made a new one, and others' carets at the line's end went
/// with it onto the next line. Only when it makes the content exactly as `change` would.
fn trimmed(content: &Content, change: Change) -> Change {
    let old = &content.text[change.at.min(content.text.len())..(change.at + change.removed).min(content.text.len())];
    let new = &change.text;
    let prefix = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let suffix = old[prefix..].iter().rev().zip(new[prefix..].iter().rev()).take_while(|(a, b)| a == b).count();
    if prefix + suffix == 0 { return change; }
    let mut after = content.clone();
    after.apply(&change);
    let (at, removed, added) = (change.at + prefix, old.len() - prefix - suffix, new.len() - prefix - suffix);
    let f = after.fragment(Span::new(at, added));
    let small = Change { at, removed, text: f.text, marks: f.marks, objects: f.objects, lines: after.lines_touched(at, at + added) };
    let mut check = content.clone();
    check.apply(&small);
    if check == after { small } else { change }
}

impl Editor {
    /// Takes in `change`, which the view has made, with the selection either side. `cells`: where the cursors in a
    /// table's cells were and are.
    pub fn record(&mut self, change: Change, before: &[Span], after: &[Span], how: Recorded, cells: Option<(Vec<CellCursor>, Vec<CellCursor>)>) {
        self.typing = None;
        self.dash_bullets.clear();
        let made = self.make(trimmed(&self.content, change));
        self.output.clear();
        if made.change == made.inverse || how == Recorded::Unrecorded { return; }
        self.step_before = before.to_vec();
        self.pending.push(made);
        if how == Recorded::Joined && let Some(last) = self.undo.last_mut() {
            last.changes.append(&mut self.pending);
            last.after = after.to_vec();
            if let (Some(last), Some((_, after))) = (last.cells.as_mut(), cells) { last.1 = after; }
            self.redo.clear();
        } else {
            self.cell_cursors = cells;
            self.commit(Run::Alone, after.to_vec());
        }
        // (An accent typed in a table's cell is part of the cell's edit, which carries on.)
        self.run_broken = how != Recorded::Joined || self.undo.last().is_none_or(|last| last.run != Run::Cell);
    }

    /// What follows from the edits recorded since the last input, as part of their step, with the selection at `after`.
    pub fn settle(&mut self, after: &[Span]) -> Edit {
        let after = if self.smart_checklists() { super::merged(&self.arrange(after.to_vec(), Arrange::Tidy(&[]), None, false)) } else { after.to_vec() };
        let made = std::mem::take(&mut self.pending);
        if let Some(last) = self.undo.last_mut() {
            last.changes.extend(made);
            last.after = after.clone();
        }
        self.drop_stale_folds();
        let at: Vec<usize> = after.iter().flat_map(|s| [s.location, s.end()]).collect();
        self.reveal(&at);
        Edit { changes: std::mem::take(&mut self.output), selection: after, ..Default::default() }
    }

    /// Forgets what could be undone and redone.
    pub fn forget_undo(&mut self) { self.undo.clear(); self.redo.clear(); }

    /// Starts again with everything in `whole`, a change to an empty note, and nothing to undo.
    pub fn load(&mut self, whole: &Change) {
        let mut content = Content::plain("");
        content.apply(whole);
        let is_cell = self.is_cell;
        *self = Editor::new(content, self.settings.clone());
        self.is_cell = is_cell;
        self.journal = Journal { changes: Vec::new(), changed: true, whole: true };
    }
}
