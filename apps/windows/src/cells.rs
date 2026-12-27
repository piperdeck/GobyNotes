//! What's done to a note's tables: going into a cell, which gets an editor of its own over it, moving through and out of the
//! table, selecting its cells, rows and columns, several cursors, and its handles' menus. The table itself is the core's to change.
use crate::pointer::{Press, merge, span};
use crate::stamps;
use crate::table::{Hit, MOST, PAD, Shown, Spot};
use crate::view::{Mods, View};
use goby_core::editor::{CellCursor, CellCursors, CellRange, Copied, Edit, Input, TableOp, markdown};
use goby_core::note::Note;
use goby_core::parse::Span;
use std::collections::HashMap;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::System::Diagnostics::Debug::MessageBeep;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::Result;

/// The cell being edited.
pub(crate) struct Cell {
    pub at: usize,
    pub row: usize,
    pub column: usize,
    /// The column Return goes back to: where Tab started from.
    pub start: usize,
    pub view: Box<View>,
    /// The cursors in other cells.
    pub more: Vec<Spot>,
    /// The core's editor for several cursors, and the cells it's for.
    pub many: Option<(CellCursors, Vec<(usize, usize)>)>,
}
/// Cells selected: where that was started, and where it goes to.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Chosen { pub at: usize, pub anchor: (usize, usize), pub head: (usize, usize) }
impl Chosen {
    pub fn range(&self) -> CellRange {
        let order = |a: usize, b: usize| (a.min(b), a.max(b));
        CellRange { rows: order(self.anchor.0, self.head.0), columns: order(self.anchor.1, self.head.1) }
    }
}
/// What's selected on going into a cell. Keep: the caret where it was in the last one.
#[derive(Clone, Copy, PartialEq)]
pub enum Put { All, Start, End, Keep }

/// A menu item for a table.
#[derive(Clone, PartialEq, Debug)]
pub enum TableAct { Do(TableOp), InsertRow(usize), InsertColumn(usize), Size { columns: bool, first: usize, last: usize, now: i32 }, Delete }

fn beep() { unsafe { let _ = MessageBeep(MB_OK); } }
fn is_arrow(key: VIRTUAL_KEY) -> bool { matches!(key, VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN) }
/// The cell a step that way, if it's in a table that big.
fn beside((r, c): (usize, usize), key: VIRTUAL_KEY, (rows, columns): (usize, usize)) -> Option<(usize, usize)> {
    match key {
        VK_LEFT => Some((r, c.checked_sub(1)?)),
        VK_RIGHT => (c + 1 < columns).then_some((r, c + 1)),
        VK_UP => Some((r.checked_sub(1)?, c)),
        _ => (r + 1 < rows).then_some((r + 1, c)),
    }
}
fn cursor((row, column, ends): &Spot) -> CellCursor { CellCursor { row: *row, column: *column, span: span(*ends) } }
fn spot(c: &CellCursor) -> Spot { (c.row, c.column, (c.span.location, c.span.location + c.span.length)) }

impl View {
    /// The table the keyboard's in.
    fn table_in(&self) -> Option<usize> { self.cell.as_ref().map(|c| c.at).or(self.chosen.map(|c| c.at)) }
    fn shape(&self, at: usize) -> (usize, usize) { self.tables.get(&at).map_or((1, 1), |d| (d.table.rows(), d.table.columns())) }
    pub fn editing(&mut self) -> Option<&mut View> { self.inner_mut() }
    /// The cell being edited: its row and column.
    pub fn active(&self) -> Option<(usize, usize)> { self.cell.as_ref().map(|c| (c.row, c.column)) }

    // MARK: Going in and out

    pub fn edit_cell(&mut self, at: usize, row: usize, column: usize) -> Result<()> { self.enter(at, (row, column), Put::End, false, vec![]) }
    pub(crate) fn enter(&mut self, at: usize, (row, column): (usize, usize), put: Put, keep_start: bool, more: Vec<Spot>) -> Result<()> {
        if !self.tables.contains_key(&at) { return Ok(()); }
        let (rows, columns) = self.shape(at);
        let (row, column) = (row.min(rows - 1), column.min(columns - 1));
        // (Chosen, it can still be copied.)
        if self.read_only { return self.select_cells(at, (row, column), (row, column)); }
        let (start, kept) = self.cell.as_ref().filter(|c| c.at == at).map_or((column, 0), |c| (if keep_start { c.start } else { column }, c.view.ends().1));
        self.close_list();
        self.leave_checklist()?;
        if self.table_in().is_some_and(|t| t != at) { self.leave_table()?; }
        (self.cell, self.chosen) = (None, None);
        // The note's own cursor waits at the table, where undo finds it.
        self.extra.clear();
        self.select(at, at)?;
        // Each cell's edit is an undo step of its own.
        self.ed.break_run();
        let most = |of: fn(&Spot) -> usize, own: usize| more.iter().map(of).fold(own, usize::max);
        self.prune(at, Some(most(|m| m.0, row)), Some(most(|m| m.1, column)))?;
        let Some(ed) = self.ed.cell_editor(at, row, column) else { return Ok(()) };
        let length = ed.content.text.len();
        let mut view = self.for_cell(ed)?;
        view.focus(self.focused)?;
        self.say = Some(format!("Row {}, column {}: {}", row + 1, column + 1, String::from_utf16_lossy(&view.ed.content.text)));
        self.cell = Some(Cell { at, row, column, start, view: Box::new(view), more, many: None });
        self.reveal(at, row, column)?;
        self.place_cell()?;
        let (from, to) = match put { Put::All => (0, length), Put::Start => (0, 0), Put::End => (length, length), Put::Keep => (kept.min(length), kept.min(length)) };
        self.cell.as_ref().unwrap().view.select(from, to)
    }
    fn prune(&mut self, at: usize, row: Option<usize>, column: Option<usize>) -> Result<()> {
        if self.read_only { return Ok(()); }
        let e = self.ed.prune_table(at, row, column);
        if e.changes.is_empty() { Ok(()) } else { self.apply_and(e, false) }
    }
    /// Back to the note, its cursor at the table.
    pub fn leave_table(&mut self) -> Result<()> {
        let Some(at) = self.table_in() else { return Ok(()) };
        (self.cell, self.chosen) = (None, None);
        self.ed.break_run();
        self.prune(at, None, None)?;
        self.focus(self.focused)
    }
    /// To the line after the table, or the one before: into another table there, `by_arrow`; a new one, if there's none.
    fn leave_out(&mut self, below: bool, by_arrow: bool) -> Result<()> {
        let Some(at) = self.table_in() else { return Ok(()) };
        let column = self.active().map_or(0, |c| c.1);
        self.leave_table()?;
        self.go_beyond(at, below, by_arrow, column, None)
    }
    /// To the line after the table or checklist at `at`, or the one before. `x`: where the caret was, going up or down out
    /// of a checklist.
    pub(crate) fn go_beyond(&mut self, at: usize, below: bool, by_arrow: bool, column: usize, x: Option<f32>) -> Result<()> {
        let c = &self.ed.content;
        let k = c.line_of(at);
        let next = if below { (k + 1 < c.line_count()).then_some(k + 1) } else { k.checked_sub(1) };
        let place = next.map(|k| c.content_start(k));
        if by_arrow && let Some(other) = place.filter(|p| self.tables.contains_key(p)) {
            return self.enter(other, (if below { 0 } else { self.shape(other).0 - 1 }, column), if below { Put::Start } else { Put::End }, false, vec![]);
        }
        if by_arrow && let Some(other) = place.filter(|p| self.checklists.contains_key(p)) { return self.enter_checklist(other, below, x); }
        let holds = place.is_none_or(|p| c.objects.get(&p).is_some_and(|o| matches!(o.list.as_str(), "tables" | "images" | "widgets")));
        let to = match (holds, below) {
            // (A line to type on, between the two.)
            (true, _) => {
                if self.read_only { return Ok(()); }
                let edit = self.ed.input(Input::Return, &[Span::new(if below { at + 1 } else { at }, 0)]);
                let to = if below { edit.selection.first().map_or(at + 2, |s| s.location) } else { at };
                self.apply_and(Edit { selection: vec![Span::new(to, 0)], ..edit }, false)?;
                to
            }
            (false, true) => place.unwrap(),
            (false, false) => self.settled(c.end(k - 1), at, true),
        };
        let to = match (x, self.top(to), self.bottom(to)) {
            (Some(x), Some(top), Some(bottom)) if !holds => self.settled(self.character(x, (top + bottom) / 2.0), to, false),
            _ => to,
        };
        self.select(to, to)?;
        self.show_caret();
        Ok(())
    }
    /// The arrows go into a table from the line beside it.
    pub(crate) fn enter_from(&mut self, was: usize, key: VIRTUAL_KEY) -> Result<()> {
        let (from, now) = self.ends();
        // Into a checklist by any key: its line has no place for a caret.
        if from == now && self.extra.is_empty() && let Some((at, _)) = self.beside_checklist(now) {
            let x = if matches!(key, VK_UP | VK_DOWN) { self.point(was).map(|p| p.0) } else { None };
            return self.enter_checklist(at, was < at, x);
        }
        let c = &self.ed.content;
        let k = c.line_of(now);
        let at = c.content_start(k);
        if !is_arrow(key) || from != now || !self.extra.is_empty() || c.line_of(was) == k || !self.tables.contains_key(&at) { return Ok(()); }
        let (rows, columns) = self.shape(at);
        let (down, sideways) = (was < at, matches!(key, VK_LEFT | VK_RIGHT));
        let cell = if down { (0, 0) } else { (rows - 1, if sideways { columns - 1 } else { 0 }) };
        self.enter(at, cell, if !sideways { Put::All } else if down { Put::Start } else { Put::End }, false, vec![])
    }
    fn select_table(&mut self, at: usize) -> Result<()> { self.leave_table()?; self.select(at, at + 1) }
    fn delete_table(&mut self, at: usize) -> Result<()> {
        self.leave_table()?;
        // Its line goes with it.
        let c = &self.ed.content;
        let length = if c.line_of(at) + 1 < c.line_count() { 2 } else { 1 };
        self.act_at(Input::DeleteSelection, vec![Span::new(at, length)])
    }

    // MARK: Changing it

    /// The cell's text changed: into the note with it.
    pub(crate) fn put_cell(&mut self) -> Result<()> {
        let Some(c) = &self.cell else { return Ok(()) };
        let (at, row, column) = (c.at, c.row, c.column);
        let op = TableOp::SetCell { row, column, cell: c.view.ed.content.to_note() };
        let edit = self.does(Input::Table { at, op }, &[Span::new(at, 0)]);
        if edit.changes.is_empty() { return self.place_cell(); }
        self.apply_and(edit, false)?;
        if let Some(c) = &mut self.cell { c.many = None; }
        self.reveal(at, row, column)?;
        self.place_cell()
    }
    pub(crate) fn table_op(&mut self, at: usize, op: TableOp) -> Result<()> {
        let edit = self.does(Input::Table { at, op }, &[Span::new(at, 0)]);
        self.apply_and(edit, false)?;
        self.show_cell()
    }
    /// The note changed under the table (undo, or its rows did): what's in it now.
    pub(crate) fn show_cell(&mut self) -> Result<()> {
        let Some(at) = self.table_in() else { return Ok(()) };
        if !self.tables.contains_key(&at) { (self.cell, self.chosen) = (None, None); return self.focus(self.focused); }
        let (rows, columns) = self.shape(at);
        if let Some(c) = &mut self.chosen { for p in [&mut c.anchor, &mut c.head] { *p = (p.0.min(rows - 1), p.1.min(columns - 1)); } }
        let Some(c) = &mut self.cell else { return Ok(()) };
        (c.row, c.column, c.start, c.many) = (c.row.min(rows - 1), c.column.min(columns - 1), c.start.min(columns - 1), None);
        if let Some(ed) = self.ed.cell_editor(at, c.row, c.column) && ed.content.to_note() != c.view.ed.content.to_note() {
            c.view.ed = ed;
            c.view.extra.clear();
            c.view.close_list();
            c.view.reload()?;
            let end = c.view.ed.content.text.len();
            c.view.select(end, end)?;
        }
        // The other cursors stay in their cells' text, where there still is any.
        let d = &self.tables[&at];
        c.more.retain(|m| m.0 < rows && m.1 < columns);
        for m in &mut c.more { let n = d.length(m.0, m.1); m.2 = (m.2.0.min(n), m.2.1.min(n)); }
        self.place_cell()
    }
    /// What undo or redo gave back.
    pub(crate) fn stepped(&mut self, edit: Edit) -> Result<()> {
        // (Nothing to undo: the keyboard stays where it is.)
        if edit.changes.is_empty() && edit.selection.is_empty() { return self.apply_and(edit, false); }
        let (cells, at) = (edit.cells.clone(), edit.selection.first().map(|s| s.location));
        self.leave_checklist()?;
        self.apply_and(edit, self.table_in().is_none())?;
        if let Some(at) = at.filter(|at| !cells.is_empty() && self.checklists.contains_key(at)) {
            return self.enter_list(at, &cells.iter().map(|c| spot(c).2).collect::<Vec<_>>());
        }
        match at { Some(at) if !cells.is_empty() => self.set_spots(at, cells.iter().map(spot).collect()), _ => self.show_cell() }
    }
    fn insert_line(&mut self, at: usize, columns: bool, index: usize) -> Result<()> {
        let from = self.cell.as_ref().filter(|c| c.at == at).map_or((0, 0), |c| (c.row, c.column));
        self.table_op(at, if columns { TableOp::InsertColumn { at: index } } else { TableOp::InsertRow { at: index } })?;
        self.enter(at, if columns { (from.0, index) } else { (index, from.1) }, Put::All, false, vec![])
    }
    fn move_line(&mut self, key: VIRTUAL_KEY) -> Result<()> {
        let Some(c) = &self.cell else { return Ok(()) };
        let (at, from) = (c.at, (c.row, c.column));
        let Some(to) = beside(from, key, self.shape(at)) else { beep(); return Ok(()) };
        self.table_op(at, if from.0 == to.0 { TableOp::MoveColumn { from: from.1, to: to.1 } } else { TableOp::MoveRow { from: from.0, to: to.0 } })?;
        // (Its text is what it was, but the editor there was given the other's.)
        self.enter(at, to, Put::End, false, vec![])
    }
    /// An input for the cells selected.
    pub(crate) fn act_on_cells(&mut self, input: Input) -> Result<()> {
        let Some(c) = self.chosen else { return Ok(()) };
        let range = c.range();
        match input {
            Input::DeleteSelection | Input::Backspace | Input::Delete | Input::DeleteWordBackward | Input::DeleteWordForward => self.table_op(c.at, TableOp::Clear { range }),
            Input::ToggleFormat(_) | Input::SetHighlight(_) | Input::ClearFormatting | Input::ToggleCode | Input::SetHeading(_) | Input::SetTextStyle(_) | Input::ToggleList(_) | Input::ToggleChecked { .. } =>
                self.table_op(c.at, TableOp::Format { range, input: Box::new(input) }),
            // Typing replaces the first cell's text.
            Input::Type { .. } | Input::InsertObject { .. } | Input::Paste { .. } | Input::PasteNote { .. } => { self.enter_first()?; self.act(input) }
            _ => Ok(()),
        }
    }
    /// From cells selected into the first of them.
    pub(crate) fn enter_first(&mut self) -> Result<()> {
        let Some(c) = self.chosen else { return Ok(()) };
        let r = c.range();
        self.enter(c.at, (r.rows.0, r.columns.0), Put::All, false, vec![])
    }

    // MARK: Copying and pasting

    /// What the cells selected hold, or the selections of several cursors.
    pub(crate) fn copied_cells(&self) -> Option<Copied> {
        if let Some(c) = &self.chosen {
            let options = markdown::MarkdownOptions { note_id: String::new(), widget_char: char::from_u32(self.ed.settings.widget_char as u32).unwrap_or(';'), stamp_text: &stamps::written, note_title: &|_| None };
            return self.ed.copy_cells(c.at, c.range(), &options);
        }
        let at: Vec<CellCursor> = self.spots().iter().map(cursor).collect();
        if at.iter().all(|c| c.span.length == 0) { return None; }
        let copied = self.ed.cell_cursors(self.cell.as_ref()?.at, &at)?.copy(&at, &stamps::written);
        Some(Copied { markdown: copied.plain.clone(), ..copied })
    }
    /// Puts more than one cell's worth in from here on. False for the rest, which goes into the cell.
    pub(crate) fn paste_cells(&mut self, note: Option<&Note>, text: &str) -> Result<bool> {
        if self.chosen.is_none() && (self.cell.is_none() || self.several()) { return Ok(false); }
        let Some(table) = self.ed.clipboard_cells(note.cloned(), text) else { return Ok(false) };
        self.put_cells(table).map(|_| true)
    }
    /// Puts a table's cells over these, from the first that's chosen or the one being edited.
    pub(crate) fn put_cells(&mut self, table: Note) -> Result<()> {
        let (at, (row, column)) = match (&self.chosen, &self.cell) {
            (Some(c), _) => (c.at, (c.range().rows.0, c.range().columns.0)),
            (_, Some(c)) => (c.at, (c.row, c.column)),
            _ => return Ok(()),
        };
        let size = goby_core::editor::Table::from_json(&table);
        self.table_op(at, TableOp::Paste { row, column, table })?;
        self.select_cells(at, (row, column), (row + size.rows() - 1, column + size.columns() - 1))?;
        Ok(())
    }

    // MARK: Keys

    /// The keys a cell takes before its text does. False for the rest.
    pub(crate) fn cell_key(&mut self, key: VIRTUAL_KEY, m: &Mods) -> Result<bool> {
        let Some(c) = &self.cell else { return Ok(false) };
        let (at, here) = (c.at, (c.row, c.column));
        if self.several() {
            match (key, m.ctrl, m.shift, m.alt) {
                (VK_ESCAPE, ..) => { self.only(); return Ok(true); }
                (VK_TAB, false, back, false) => return self.move_spots(if back { VK_LEFT } else { VK_RIGHT }, &Mods { ctrl: true, ..Default::default() }),
                (VK_RETURN, false, false, false) => return self.move_spots(VK_DOWN, &Mods { ctrl: true, ..Default::default() }),
                (VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN | VK_HOME | VK_END, _, _, false) => return self.move_spots(key, m),
                // These make no sense at several: back to one.
                (VK_PRIOR | VK_NEXT, ..) | (VK_A, true, false, false) | (VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN | VK_RETURN, _, _, true) => self.only(),
                _ => return Ok(false),
            }
        }
        let c = self.cell.as_ref().unwrap();
        let (image, start) = (self.tables.get(&at).is_some_and(|d| d.is_image(here.0, here.1)), c.start);
        match (key, m.ctrl, m.shift, m.alt) {
            (VK_TAB, false, back, false) => self.navigate(if back { VK_LEFT } else { VK_RIGHT }, false, true)?,
            (VK_RETURN, false, false, false) => self.navigate(VK_DOWN, true, false)?,
            (VK_RETURN, false, false, true) => { self.cell.as_mut().unwrap().column = start; self.insert_line(at, false, here.0 + 1)?; }
            (VK_RETURN, false, true, true) => self.insert_line(at, true, here.1 + 1)?,
            (VK_RETURN, true, true, false) => self.leave_out(true, false)?,
            (VK_ESCAPE, ..) => self.select_table(at)?,
            (VK_BACK | VK_DELETE, false, _, false) if image => self.table_op(at, TableOp::Clear { range: CellRange { rows: (here.0, here.0), columns: (here.1, here.1) } })?,
            (VK_BACK, false, _, false) if self.shape(at) == (1, 1) && self.tables[&at].is_empty(0, 0) => self.delete_table(at)?,
            (VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN, true, false, false) => self.navigate(key, false, false)?,
            (VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN, false, true, true) => self.move_line(key)?,
            (VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN, false, false, false) => {
                // At the edge of the cell's text it carries on into the next cell, in reading order, or out of the table.
                let (from, to) = c.view.ends();
                if !(image || (from == to && c.view.at_edge(key))) { return Ok(false); }
                let (back, sideways, (rows, columns)) = (matches!(key, VK_LEFT | VK_UP), matches!(key, VK_LEFT | VK_RIGHT), self.shape(at));
                let next = (here.0 * columns + here.1) as isize + if back { -1 } else { 1 } * if sideways { 1 } else { columns as isize };
                if next < 0 || next as usize >= rows * columns { self.leave_out(!back, true)?; }
                else { self.enter(at, (next as usize / columns, next as usize % columns), if back { Put::End } else { Put::Start }, false, vec![])?; }
            }
            (VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN, false, true, false) => {
                // The cell's text until it can go no further that way (or it's all selected), then on into cells.
                let s = c.view.selected();
                if !(s.length == c.view.ed.content.text.len() || c.view.at_edge(key)) { return Ok(false); }
                self.select_cells(at, here, here)?;
                self.extend(key)?;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
    fn navigate(&mut self, key: VIRTUAL_KEY, by_return: bool, by_tab: bool) -> Result<()> {
        let Some(c) = &self.cell else { return Ok(()) };
        let (at, here, (rows, columns)) = (c.at, (c.row, if by_return { c.start } else { c.column }), self.shape(c.at));
        let to = match beside(here, key, (rows, columns)) {
            Some(to) => to,
            None if key == VK_RIGHT && by_tab => { self.table_op(at, TableOp::InsertColumn { at: columns })?; (here.0, columns) }
            None if by_return => { self.table_op(at, TableOp::InsertRow { at: rows })?; (rows, here.1) }
            None if matches!(key, VK_UP | VK_DOWN) => return self.leave_out(key == VK_DOWN, true),
            None => { beep(); return Ok(()); }
        };
        self.enter(at, to, Put::All, by_return || by_tab, vec![])
    }
    /// The keys while cells are selected. False for the ones that act on them as they do on text.
    pub(crate) fn chosen_key(&mut self, key: VIRTUAL_KEY, m: &Mods) -> Result<bool> {
        let Some(c) = self.chosen else { return Ok(false) };
        let (rows, columns) = self.shape(c.at);
        match (key, m.ctrl, m.shift, m.alt) {
            (VK_DELETE, true, true, false) => {
                let r = c.range();
                match (r.columns == (0, columns - 1), r.rows == (0, rows - 1)) {
                    (true, true) => self.delete_table(c.at)?,
                    (true, false) => { self.table_op(c.at, TableOp::RemoveRows { first: r.rows.0, last: r.rows.1 })?; self.enter(c.at, (r.rows.0, 0), Put::End, false, vec![])?; }
                    (false, true) => { self.table_op(c.at, TableOp::RemoveColumns { first: r.columns.0, last: r.columns.1 })?; self.enter(c.at, (0, r.columns.0), Put::End, false, vec![])?; }
                    _ => self.table_op(c.at, TableOp::Clear { range: r })?,
                }
            }
            (VK_A, true, false, false) => self.select_cells(c.at, (0, 0), (rows - 1, columns - 1))?,
            (VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN, _, true, false) => self.extend(key)?,
            // On its own it goes to the cell beside the selection's end.
            (VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN, _, false, false) => self.enter(c.at, beside(c.head, key, (rows, columns)).unwrap_or(c.head), Put::All, false, vec![])?,
            (VK_ESCAPE, ..) => self.select_table(c.at)?,
            (VK_TAB | VK_RETURN, false, _, false) => self.enter_first()?,
            (VK_HOME | VK_END | VK_PRIOR | VK_NEXT, ..) => {}
            _ => return Ok(false),
        }
        Ok(true)
    }
    pub(crate) fn select_cells(&mut self, at: usize, anchor: (usize, usize), head: (usize, usize)) -> Result<()> {
        if self.table_in().is_some_and(|t| t != at) { self.leave_table()?; }
        self.leave_checklist()?;
        self.close_list();
        let (rows, columns) = self.shape(at);
        let within = |p: (usize, usize)| (p.0.min(rows - 1), p.1.min(columns - 1));
        let now = Chosen { at, anchor: within(anchor), head: within(head) };
        if self.chosen == Some(now) { return Ok(()); }
        self.cell = None;
        self.extra.clear();
        self.select(at, at)?;
        self.chosen = Some(now);
        self.ed.break_run();
        let r = now.range();
        self.say = Some(format!("Row {} to {}, column {} to {} selected", r.rows.0 + 1, r.rows.1 + 1, r.columns.0 + 1, r.columns.1 + 1));
        self.focus(self.focused)?;
        // (A whole row or column is selected from its handle, which is in sight already.)
        if (r.rows == (0, rows - 1) || r.columns == (0, columns - 1)) && rows * columns > 1 { return Ok(()); }
        self.reveal(at, now.head.0, now.head.1)
    }
    fn extend(&mut self, key: VIRTUAL_KEY) -> Result<()> {
        let Some(c) = self.chosen else { return Ok(()) };
        match beside(c.head, key, self.shape(c.at)) { Some(head) => self.select_cells(c.at, c.anchor, head), None => { beep(); Ok(()) } }
    }

    // MARK: Several cursors

    /// Every cursor in the table's cells, the main one first.
    pub fn spots(&self) -> Vec<Spot> {
        let Some(c) = &self.cell else { return vec![] };
        c.view.cursors().into_iter().map(|e| (c.row, c.column, e)).chain(c.more.iter().copied()).collect()
    }
    pub(crate) fn several(&self) -> bool { self.cell.as_ref().is_some_and(|c| !c.more.is_empty() || !c.view.extra.is_empty()) }
    fn only(&mut self) { if let Some(c) = &mut self.cell { c.more.clear(); c.view.extra.clear(); c.many = None; } }
    pub(crate) fn set_spots(&mut self, at: usize, wanted: Vec<Spot>) -> Result<()> {
        let Some(&(row, column, _)) = wanted.first() else { return Ok(()) };
        // Those that meet in a cell are made one.
        let mut cells: Vec<(usize, usize)> = vec![];
        for w in &wanted { if !cells.contains(&(w.0, w.1)) { cells.push((w.0, w.1)); } }
        let mut next: Vec<Spot> = vec![];
        for cell in cells { next.extend(merge(&wanted.iter().filter(|w| (w.0, w.1) == cell).map(|w| w.2).collect::<Vec<_>>()).into_iter().map(|e| (cell.0, cell.1, e))); }
        let (own, more): (Vec<Spot>, Vec<Spot>) = next.into_iter().partition(|s| (s.0, s.1) == (row, column));
        if self.cell.as_ref().is_none_or(|c| (c.at, c.row, c.column) != (at, row, column)) { self.enter(at, (row, column), Put::Keep, true, more.clone())?; }
        let Some(c) = &mut self.cell else { return Ok(()) };
        c.more = more;
        c.view.set_cursors(&own.iter().map(|s| s.2).collect::<Vec<_>>())?;
        self.lit = true;
        self.reveal(at, row, column)
    }
    /// Does an input at every cursor.
    pub(crate) fn act_at_spots(&mut self, input: Input) -> Result<()> {
        let at: Vec<CellCursor> = self.spots().iter().map(cursor).collect();
        let cells = |of: &[CellCursor]| { let mut c: Vec<_> = of.iter().map(|c| (c.row, c.column)).collect(); c.sort(); c.dedup(); c };
        let Some(c) = &mut self.cell else { return Ok(()) };
        let table = c.at;
        let mut many = match c.many.take().filter(|m| m.1 == cells(&at)) {
            Some((many, _)) => many,
            None => { self.ed.break_run(); let Some(many) = self.ed.cell_cursors(table, &at) else { return Ok(()) }; many }
        };
        let (edit, after) = self.ed.input_at_cells(&mut many, input, &at, &[Span::new(table, 0)]);
        self.apply_and(edit, false)?;
        self.show_cell()?;
        self.set_spots(table, after.iter().map(spot).collect())?;
        if let Some(c) = &mut self.cell { c.many = Some((many, cells(&after))); }
        Ok(())
    }
    /// Moves every cursor as a key moves one, but never out of the table.
    fn move_spots(&mut self, key: VIRTUAL_KEY, m: &Mods) -> Result<bool> {
        let Some(at) = self.table_in() else { return Ok(false) };
        let shape = self.shape(at);
        let mut views: HashMap<(usize, usize), View> = HashMap::new();
        let mut next = vec![];
        for (row, column, (from, to)) in self.spots() {
            let here = (row, column);
            let length = |c: (usize, usize)| self.tables[&at].length(c.0, c.1);
            if m.ctrl && !m.shift && is_arrow(key) {
                // The next cell, its text selected; one at the table's edge stays.
                next.push(beside(here, key, shape).map_or((row, column, (from, to)), |c| (c.0, c.1, (0, length(c)))));
                continue;
            }
            // (RichEdit moves it, in a copy of the cell.)
            if !views.contains_key(&here) && let Some(ed) = self.ed.cell_editor(at, row, column) {
                let mut v = self.for_cell(ed)?;
                if let Some(area) = self.cell_area(at, row, column) { v.place(area)?; }
                views.insert(here, v);
            }
            let Some(v) = views.get_mut(&here) else { continue };
            v.select(from, to)?;
            if !is_arrow(key) || m.shift || from != to || !v.at_edge(key) {
                v.move_one(key, m)?;
                next.push((row, column, v.ends()));
                continue;
            }
            // From the edge of a cell's text on into the next, as one cursor does.
            let back = matches!(key, VK_LEFT | VK_UP);
            let k = (row * shape.1 + column) as isize + if back { -1 } else { 1 } * if matches!(key, VK_LEFT | VK_RIGHT) { 1 } else { shape.1 as isize };
            if k < 0 || k as usize >= shape.0 * shape.1 { next.push((row, column, (to, to))); continue; }
            let c = (k as usize / shape.1, k as usize % shape.1);
            let to = if back { length(c) } else { 0 };
            next.push((c.0, c.1, (to, to)));
        }
        self.ed.break_run();
        self.set_spots(at, next)?;
        Ok(true)
    }

    // MARK: Where it is

    /// Where a table's room is, in points; none when it's folded away. (Its frozen rows go where they are now, too.)
    pub fn table_place(&self, at: usize) -> Option<(f32, f32)> {
        let d = self.tables.get(&at)?;
        if self.folds.iter().any(|f| at > f.0 && at < f.1) { return None; }
        let (x, y) = self.point(at)?;
        let y = y - self.sizes.get(&at)?.1 as f32;
        let (b, page) = (self.bounds(), self.page());
        d.stick(self.stuck_to.get().max(b.top) - y);
        // One wider than the text's column is in the middle of the note.
        let wide = d.room();
        Some((if wide > b.right - b.left { ((page.left + page.right - wide) / 2.0).round() } else { x }, y))
    }
    /// A cell's place on the note, in points.
    pub fn cell_rect(&self, at: usize, row: usize, column: usize) -> Option<D2D_RECT_F> {
        let (x, y) = self.table_place(at)?;
        let r = self.tables[&at].cell(row, column);
        Some(D2D_RECT_F { left: x + r.left, top: y + r.top, right: x + r.right, bottom: y + r.bottom })
    }
    /// The middle of a handle, or its edge.
    pub fn handle_place(&self, at: usize, hit: Hit) -> Option<(f32, f32)> {
        let (x, y) = self.table_place(at)?;
        let r = self.tables[&at].handle(hit);
        let (mut px, mut py) = ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
        match hit { Hit::ColumnEdge(_) => px = r.right - 2.0, Hit::RowEdge(_) => py = r.bottom - 2.0, _ => {} }
        Some((x + px, y + py))
    }
    /// The table at a point, and the point from its corner.
    fn table_at(&self, x: f32, y: f32) -> Option<(usize, f32, f32)> {
        if y < self.bounds().top { return None; }
        self.tables.iter().find_map(|(at, d)| { let (l, t) = self.table_place(*at)?; d.hit(x - l, y - t).map(|_| (*at, x - l, y - t)) })
    }
    fn table_hit(&self, x: f32, y: f32) -> Option<(usize, Hit)> { let (at, x, y) = self.table_at(x, y)?; Some((at, self.tables[&at].hit(x, y)?)) }

    /// The room for a cell's editor, in pixels: past its row's bottom when that was made shorter than its text.
    /// Where a cell shows, whether it's being edited or not.
    pub fn cell_of(&self, at: usize, row: usize, column: usize) -> Option<D2D_RECT_F> {
        let ((x, y), r) = (self.table_place(at)?, self.tables.get(&at)?.part(row, column));
        Some(crate::draw::rect(x + r.left, y + r.top, x + r.right, y + r.bottom))
    }
    fn cell_area(&self, at: usize, row: usize, column: usize) -> Option<RECT> {
        let r = self.cell_rect(at, row, column)?;
        let p = |v: f32| (v * self.scale).round() as i32;
        let top = p(r.top + PAD.1);
        Some(RECT { left: p(r.left + PAD.0), top, right: p(r.right - PAD.0) + 1, bottom: p(r.bottom).max(top + p(self.tables[&at].tall(row, column) + 1.0)) })
    }
    pub(crate) fn place_cell(&mut self) -> Result<()> {
        let Some(c) = &self.cell else { return Ok(()) };
        let Some(area) = self.cell_area(c.at, c.row, c.column) else { return Ok(()) };
        self.cell.as_mut().unwrap().view.place(area)
    }
    /// Where the cell being edited shows, in points: not over the frozen cells, or outside the table. None: it's an image, or out of sight.
    pub(crate) fn cell_clip(&self) -> Option<D2D_RECT_F> {
        let c = self.cell.as_ref()?;
        let (x, y) = self.table_place(c.at)?;
        let (d, b) = (&self.tables[&c.at], self.bounds());
        let p = d.part(c.row, c.column);
        let r = D2D_RECT_F { left: x + p.left, top: (y + p.top).max(b.top), right: x + p.right, bottom: b.bottom };
        (!d.is_image(c.row, c.column) && r.right > r.left && r.bottom > r.top).then_some(r)
    }
    /// What to draw a table with.
    pub(crate) fn shown(&self, at: usize) -> Shown<'_> {
        let cell = self.cell.as_ref().filter(|c| c.at == at);
        let s = self.selected();
        Shown {
            handles: !self.is_cell,
            active: cell.map(|c| (c.row, c.column)),
            start: cell.map(|c| c.start),
            more: cell.map_or(&[], |c| &c.more),
            chosen: self.chosen.filter(|c| c.at == at).map(|c| c.range()),
            whole: s.location <= at && s.location + s.length > at,
            window: self.shared.window.get(),
            drag: match self.press { Press::Table { at: t, hit, dragged: true, drop, size, .. } if t == at => Some((hit, drop, size)), _ => None },
        }
    }
    /// Scrolls the table and the note so that a cell shows.
    fn reveal(&mut self, at: usize, row: usize, column: usize) -> Result<()> {
        if let Some(d) = self.tables.get_mut(&at) { d.reveal(column); }
        let Some(r) = self.cell_rect(at, row, column) else { return Ok(()) };
        self.show_between(r.top, r.bottom);
        Ok(())
    }
    /// Sideways, with the wheel: true when there's a table there to scroll.
    pub fn scroll_table(&mut self, x: f32, y: f32, by: f32) -> bool {
        let Some((at, ..)) = self.table_at(x, y) else { return false };
        self.tables.get_mut(&at).unwrap().scroll_by(by);
        true
    }

    // MARK: The mouse

    /// The button going down in a table, or outside the one the keyboard's in, which it leaves.
    pub(crate) fn table_down(&mut self, x: f32, y: f32, clicks: u32, m: &Mods) -> Result<bool> {
        let Some((at, tx, ty)) = self.table_at(x, y) else { self.leave_table()?; return Ok(false) };
        let d = &self.tables[&at];
        let hit = d.hit(tx, ty).unwrap();
        if clicks == 2 && !m.alt {
            match hit {
                Hit::ColumnEdge(c) => { self.table_op(at, TableOp::SetWidths { first: c, last: c, size: None })?; return Ok(true); }
                Hit::RowEdge(r) => { self.table_op(at, TableOp::SetHeights { first: r, last: r, size: None })?; return Ok(true); }
                _ => {}
            }
        }
        if let Hit::Cell(row, column) = hit {
            let (here, image) = ((row, column), d.is_image(row, column));
            if m.alt && !image { return self.add_spot(at, here, (x, y), (tx, ty), clicks).map(|_| true); }
            // A checkbox ticks, wherever the cursor is.
            if d.is_circle(row, column, tx, ty) {
                self.table_op(at, TableOp::Format { range: CellRange { rows: (row, row), columns: (column, column) }, input: Box::new(Input::ToggleChecked { nested: false, at: None }) })?;
                return Ok(true);
            }
            let active = self.cell.as_ref().is_some_and(|c| (c.at, c.row, c.column) == (at, row, column));
            if m.shift && !active {
                let from = self.chosen.filter(|c| c.at == at).map(|c| c.anchor).or(self.cell.as_ref().filter(|c| c.at == at).map(|c| (c.row, c.column))).unwrap_or(here);
                self.select_cells(at, from, here)?;
                return Ok(true);
            }
            if active && !image { self.only(); return self.in_cell(|v| v.down(x, y, clicks, m)).map(|_| true); }
        }
        self.press = Press::Table { at, hit, from: (x, y), dragged: false, drop: None, size: None };
        Ok(true)
    }
    pub(crate) fn table_moved(&mut self, x: f32, y: f32) -> Result<()> {
        let Press::Table { at, hit, from, dragged, .. } = self.press else { return Ok(()) };
        if !dragged && (x - from.0).abs() + (y - from.1).abs() < 5.0 { return Ok(()); }
        let Some((l, t)) = self.table_place(at) else { return Ok(()) };
        let (tx, ty, d) = (x - l, y - t, &self.tables[&at]);
        let line = self.look.size * 1.33 + 2.0 * PAD.1;
        let (drop, size) = match hit {
            Hit::Cell(r, c) => {
                let to = (d.nearest(false, ty), d.nearest(true, tx));
                self.select_cells(at, (r, c), to)?;
                (None, None)
            }
            Hit::Column(_) => (Some(d.nearest(true, tx)), None),
            Hit::Row(_) => (Some(d.nearest(false, ty)), None),
            Hit::ColumnEdge(c) => (None, Some((tx - d.cell(0, c).left).clamp(self.look.size * 3.0, MOST).round())),
            Hit::RowEdge(r) => (None, Some((ty - d.cell(r, 0).top).clamp(line, MOST).round())),
        };
        self.press = Press::Table { at, hit, from, dragged: true, drop, size };
        Ok(())
    }
    pub(crate) fn table_up(&mut self, m: &Mods) -> Result<()> {
        let Press::Table { at, hit, from, dragged, drop, size } = std::mem::take(&mut self.press) else { return Ok(()) };
        let (rows, columns) = self.shape(at);
        let anchor = self.chosen.filter(|c| c.at == at && m.shift).map(|c| c.anchor);
        match (hit, dragged) {
            (Hit::Cell(r, c), false) => {
                self.enter(at, (r, c), Put::All, false, vec![])?;
                self.place_cell()?;
                // (A chip there is clicked at once.)
                self.in_cell(|v| match v.clickable(from.0, from.1) { Some(on) => v.clicked(on, from), None => Ok(()) })
            }
            (Hit::Column(c), false) => self.select_cells(at, (0, anchor.map_or(c, |a| a.1)), (rows - 1, c)),
            (Hit::Row(r), false) => self.select_cells(at, (anchor.map_or(r, |a| a.0), 0), (r, columns - 1)),
            (Hit::Column(c), true) if drop.is_some_and(|to| to != c) => { let to = drop.unwrap(); self.table_op(at, TableOp::MoveColumn { from: c, to })?; self.select_cells(at, (0, to), (rows - 1, to)) }
            (Hit::Row(r), true) if drop.is_some_and(|to| to != r) => { let to = drop.unwrap(); self.table_op(at, TableOp::MoveRow { from: r, to })?; self.select_cells(at, (to, 0), (to, columns - 1)) }
            (Hit::ColumnEdge(c), true) => self.table_op(at, TableOp::SetWidths { first: c, last: c, size: size.map(f64::from) }),
            (Hit::RowEdge(r), true) => self.table_op(at, TableOp::SetHeights { first: r, last: r, size: size.map(f64::from) }),
            _ => Ok(()),
        }
    }
    fn place_in(&self, at: usize, (row, column): (usize, usize), (x, y): (f32, f32), (tx, ty): (f32, f32)) -> usize {
        match &self.cell { Some(c) if (c.at, c.row, c.column) == (at, row, column) => c.view.character(x, y), _ => self.tables[&at].character(row, column, tx, ty) }
    }
    fn add_spot(&mut self, at: usize, here: (usize, usize), p: (f32, f32), t: (f32, f32), clicks: u32) -> Result<()> {
        if self.cell.as_ref().is_some_and(|c| c.at != at) { self.leave_table()?; }
        let place = self.place_in(at, here, p, t);
        let mut before = self.spots();
        let content = self.tables[&at].table.cells[here.0][here.1].content();
        let all = content.text.len();
        if clicks > 1 {
            // The word (or all of it), in place of what the first click added.
            if before.first().is_some_and(|s| (s.0, s.1) == here) { before.remove(0); }
            before.insert(0, (here.0, here.1, if clicks == 2 { crate::pointer::word(&content, place) } else { (0, all) }));
            return self.set_spots(at, before);
        }
        // In a cell without one, all its text, as a click into it selects. A click in a selection puts a caret there in its place.
        let is_new = !before.iter().any(|s| (s.0, s.1) == here);
        before.retain(|s| { let r = span(s.2); (s.0, s.1) != here || r.length == 0 || place < r.location || place > r.location + r.length });
        let added = (here.0, here.1, if is_new { (0, all) } else { (place, place) });
        self.set_spots(at, [&[added][..], &before].concat())?;
        self.press = Press::Spots { at, cell: here, from: place, start: p, before, dragged: false };
        Ok(())
    }
    pub(crate) fn spots_moved(&mut self, x: f32, y: f32) -> Result<()> {
        let Press::Spots { at, cell, from, start, before, dragged } = self.press.clone() else { return Ok(()) };
        if !dragged && (x - start.0).abs() + (y - start.1).abs() < 5.0 { return Ok(()); }
        let Some((l, t)) = self.table_place(at) else { return Ok(()) };
        let to = self.place_in(at, cell, (x, y), (x - l, y - t));
        self.set_spots(at, [&[(cell.0, cell.1, (from, to))][..], &before].concat())?;
        self.press = Press::Spots { at, cell, from, start, before, dragged: true };
        Ok(())
    }
    pub(crate) fn spots_up(&mut self) -> Result<()> {
        let Press::Spots { at, cell, from, mut before, dragged, .. } = std::mem::take(&mut self.press) else { return Ok(()) };
        // A click on a caret that was already there, when there are others, takes it away.
        if dragged || before.len() < 2 { return Ok(()); }
        let Some(k) = before.iter().position(|s| *s == (cell.0, cell.1, (from, from))) else { return Ok(()) };
        before.remove(k);
        // (The last one added is the main one then.)
        if k == 0 && let Some(last) = before.pop() { before.insert(0, last); }
        self.set_spots(at, before)
    }
    /// The right button going down in a table: into the cell there, unless it's in or among those selected.
    pub(crate) fn table_right_down(&mut self, x: f32, y: f32) -> Result<bool> {
        self.menu_for = self.table_hit(x, y);
        let Some((at, hit)) = self.menu_for else { self.leave_table()?; return Ok(false) };
        if let Hit::Cell(r, c) = hit {
            let chosen = self.chosen.is_some_and(|s| { let s = s.range(); s.rows.0 <= r && r <= s.rows.1 && s.columns.0 <= c && c <= s.columns.1 });
            if self.cell.as_ref().is_some_and(|s| (s.at, s.row, s.column) == (at, r, c)) { if !self.several() { self.in_cell(|v| v.right_down(x, y))?; } }
            else if !chosen { self.enter(at, (r, c), Put::All, false, vec![])?; }
        }
        Ok(true)
    }
    /// The mouse's shape in a table; none outside one.
    pub fn table_cursor(&self, x: f32, y: f32) -> Option<windows::core::PCWSTR> {
        let (at, tx, ty) = self.table_at(x, y)?;
        let d = &self.tables[&at];
        Some(match d.hit(tx, ty)? { Hit::ColumnEdge(_) => IDC_SIZEWE, Hit::RowEdge(_) => IDC_SIZENS, Hit::Cell(r, c) if !d.is_circle(r, c, tx, ty) => IDC_IBEAM, _ => IDC_ARROW })
    }

    // MARK: Menus

    /// A table's menu items: what each says and does, whether it can and whether it's ticked (none: a line between), and
    /// whether they're all of the menu, as they are for a handle's. For where the right button went down, or else where the
    /// keyboard is.
    pub fn table_menu(&self) -> (Vec<Option<(&'static str, TableAct, bool, bool)>>, bool) {
        let here = self.cell.as_ref().map(|c| (c.at, Hit::Cell(c.row, c.column))).or(self.chosen.map(|c| (c.at, Hit::Cell(c.head.0, c.head.1))));
        let Some((at, hit)) = self.menu_for.or(here) else { return (vec![], false) };
        let Some(d) = self.tables.get(&at) else { return (vec![], false) };
        let (rows, columns) = self.shape(at);
        let (r, c, of_row, of_column) = match hit { Hit::Cell(r, c) => (r, c, false, false), Hit::Column(c) | Hit::ColumnEdge(c) => (0, c, false, true), Hit::Row(r) | Hit::RowEdge(r) => (r, 0, true, false) };
        // Every row or column selected whole, when this is one of them.
        let s = self.chosen.filter(|s| s.at == at).map(|s| s.range());
        let (r0, r1) = s.filter(|s| s.columns == (0, columns - 1) && s.rows.0 <= r && r <= s.rows.1).map_or((r, r), |s| s.rows);
        let (c0, c1) = s.filter(|s| s.rows == (0, rows - 1) && s.columns.0 <= c && c <= s.columns.1).map_or((c, c), |s| s.columns);
        let set = |of: &[serde_json::Value], k: usize| of.get(k).and_then(|v| v.as_f64());
        let mut out = vec![];
        let mut item = |name, act, can, ticked| out.push(Some((name, act, can, ticked)));
        if !of_column {
            item("Insert Row Above", TableAct::InsertRow(r), true, false);
            item("Insert Row Below", TableAct::InsertRow(r + 1), true, false);
            item(if r1 > r0 { "Delete Rows" } else { "Delete Row" }, TableAct::Do(TableOp::RemoveRows { first: r0, last: r1 }), rows > 1, false);
        }
        if !of_row {
            item("Insert Column Left", TableAct::InsertColumn(c), true, false);
            item("Insert Column Right", TableAct::InsertColumn(c + 1), true, false);
            item(if c1 > c0 { "Delete Columns" } else { "Delete Column" }, TableAct::Do(TableOp::RemoveColumns { first: c0, last: c1 }), columns > 1, false);
        }
        if of_column {
            let frozen = d.table.frozen_columns == c + 1;
            item("Freeze Up to This Column", TableAct::Do(TableOp::FreezeColumns { count: if frozen { 0 } else { c + 1 } }), c < 3, frozen);
            item("Maximum Width…", TableAct::Size { columns: true, first: c0, last: c1, now: set(&d.table.widths, c).unwrap_or(self.look.size as f64 * 16.0).round() as i32 }, true, false);
            item("Reset Maximum Width", TableAct::Do(TableOp::SetWidths { first: c0, last: c1, size: None }), set(&d.table.widths, c).is_some(), false);
        }
        if of_row {
            let frozen = d.table.frozen_rows == r + 1;
            item("Freeze Up to This Row", TableAct::Do(TableOp::FreezeRows { count: if frozen { 0 } else { r + 1 } }), r < 3, frozen);
            item("Maximum Height…", TableAct::Size { columns: false, first: r0, last: r1, now: (d.ys[r + 1] - d.ys[r]).round() as i32 }, true, false);
            item("Reset Maximum Height", TableAct::Do(TableOp::SetHeights { first: r0, last: r1, size: None }), set(&d.table.heights, r).is_some(), false);
        }
        item("Delete Table", TableAct::Delete, true, false);
        // A line after each three.
        for k in (1..out.len().div_ceil(3)).rev() { out.insert(3 * k, None); }
        (out, !matches!(hit, Hit::Cell(..)))
    }
    pub fn table_act(&mut self, act: TableAct) -> Result<()> {
        let Some(at) = self.menu_for.map(|m| m.0).filter(|at| self.tables.contains_key(at)).or(self.table_in()) else { return Ok(()) };
        match act {
            TableAct::Do(op) => {
                if matches!(op, TableOp::RemoveRows { .. } | TableOp::RemoveColumns { .. }) { self.leave_table()?; }
                self.table_op(at, op)
            }
            TableAct::InsertRow(r) => self.insert_line(at, false, r),
            TableAct::InsertColumn(c) => self.insert_line(at, true, c),
            TableAct::Delete => self.delete_table(at),
            TableAct::Size { .. } => Ok(()),
        }
    }
    /// The most columns are wide or rows tall, as typed.
    pub fn set_most(&mut self, columns: bool, first: usize, last: usize, size: f64) -> Result<()> {
        let size = Some(size.clamp(if columns { (self.look.size * 3.0) as f64 } else { 10.0 }, MOST as f64));
        self.table_act(TableAct::Do(if columns { TableOp::SetWidths { first, last, size } } else { TableOp::SetHeights { first, last, size } }))
    }
}
