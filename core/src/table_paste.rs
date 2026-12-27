//! Where a `:paste` in a table cell writes (specs/features/paste-widget.md, "In a table cell"): a plan of the rows and
//! columns to add and the cells to fill, which the front end carries out on its table (`TableContent.pasteStep`).

use crate::widgets::{self, Direction, Kind};

/// A table's size and frozen rows and columns.
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct TableShape {
    pub rows: u32,
    pub columns: u32,
    pub frozen_rows: u32,
    pub frozen_columns: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct CellSpot {
    pub row: u32,
    pub column: u32,
}

/// One write of a cell's `:paste`, carried out in this order: add `inserted_row` and `inserted_column`; set the frozen
/// rows and columns, where given; with `moves_to`, take what `pieces_at` holds (the widget's cell); put the pieces in a
/// line of cells from `pieces_at` (along its row when `across_row`, down its column otherwise, adding rows or columns
/// at the table's end as needed); put what was taken at `moves_to`. The widget is in `widget` afterwards, and with
/// `crossed`, its `crossed` is set to that (0: none).
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct CellPasteStep {
    pub inserted_row: Option<u32>,
    pub inserted_column: Option<u32>,
    pub frozen_rows: Option<u32>,
    pub frozen_columns: Option<u32>,
    pub pieces_at: CellSpot,
    pub across_row: bool,
    pub moves_to: Option<CellSpot>,
    pub widget: CellSpot,
    pub crossed: Option<u32>,
}

impl CellPasteStep {
    /// Where a cell is once this step's row or column is in.
    pub fn map(&self, (row, column): (usize, usize)) -> (usize, usize) {
        (row + self.inserted_row.is_some_and(|r| row >= r as usize) as usize, column + self.inserted_column.is_some_and(|c| column >= c as usize) as usize)
    }
}

/// Where the `:paste` (`widget`, its JSON) in the cell at `row` and `column` of a table shaped `table` writes the next
/// thing copied. Inserting, a new row (or column, pointing sideways) on its far side. Overwriting, the next cell its way,
/// the widget moving into it, a row or column added at the edge (frozen ones are the edge, unless it's in one). Back and
/// forth, across the row so many cells, then back to the column it started in, a row down. None when it isn't a
/// `:paste`, or the cell isn't in the table.
#[uniffi::export]
pub fn cell_paste_step(widget: String, table: TableShape, row: u32, column: u32) -> Option<CellPasteStep> {
    let json: serde_json::Value = serde_json::from_str(&widget).unwrap_or(serde_json::Value::Null);
    let w = widgets::Widget::from_json(0, &json);
    if w.kind != Kind::Paste || row >= table.rows || column >= table.columns { return None; }
    let paste = json.get("paste");
    let option = |key| paste.and_then(|p| p.get(key)).and_then(serde_json::Value::as_u64);
    let (dr, dc): (i64, i64) = match w.direction { Direction::Up => (-1, 0), Direction::Right => (0, 1), Direction::Left => (0, -1), _ => (1, 0) };
    let cell = CellSpot { row, column };
    let mut step = CellPasteStep {
        inserted_row: None, inserted_column: None, frozen_rows: None, frozen_columns: None,
        pieces_at: cell, across_row: dc == 0, moves_to: None, widget: cell, crossed: None,
    };
    if paste.and_then(|p| p.get("overwrite")).and_then(serde_json::Value::as_bool) != Some(true) {
        // A new row (or column) on the widget's far side. Leaving the last frozen one, the widget doesn't take the
        // frozen ones with it: the new one is frozen in its place.
        match w.direction {
            Direction::Up => { step.inserted_row = Some(row + 1); step.pieces_at.row += 1; }
            Direction::Left => { step.inserted_column = Some(column + 1); step.pieces_at.column += 1; }
            Direction::Right => {
                step.inserted_column = Some(column);
                if column + 1 == table.frozen_columns { step.frozen_columns = Some(table.frozen_columns); }
                step.widget.column += 1;
            }
            _ => {
                step.inserted_row = Some(row);
                if row + 1 == table.frozen_rows { step.frozen_rows = Some(table.frozen_rows); }
                step.widget.row += 1;
            }
        }
        return Some(step);
    }
    if let (Some(across), 0) = (option("backAndForth"), dr) {
        let crossed = option("crossed").unwrap_or(0);
        if crossed + 1 < across {
            step = overwrite(step, table, dr, dc);
            step.crossed = Some(crossed as u32 + 1);
            return Some(step);
        }
        // The row's last cell: back to the column it started in, a row down, adding a row at the bottom.
        let start = (column as i64 - crossed as i64 * dc).clamp(0, table.columns as i64 - 1) as u32;
        let target = CellSpot { row: row + 1, column: start };
        if target.row >= table.rows { step.inserted_row = Some(table.rows); }
        step.across_row = false;
        step.moves_to = Some(target);
        step.widget = target;
        step.crossed = Some(0);
        return Some(step);
    }
    Some(overwrite(step, table, dr, dc))
}

/// An overwriting step: what was copied goes where the widget is, and the widget's cell over the next one its way.
fn overwrite(mut step: CellPasteStep, table: TableShape, dr: i64, dc: i64) -> CellPasteStep {
    let cell = step.pieces_at;
    let (in_frozen_row, in_frozen_column) = (cell.row < table.frozen_rows, cell.column < table.frozen_columns);
    let (mut tr, mut tc) = (cell.row as i64 + dr, cell.column as i64 + dc);
    let at_edge = tr < 0 || tc < 0 || tr >= table.rows as i64 || tc >= table.columns as i64
        || (dr < 0 && !in_frozen_row && tr < table.frozen_rows as i64) || (dc < 0 && !in_frozen_column && tc < table.frozen_columns as i64);
    let mut own = cell;
    if at_edge {
        // A row or column is added just inside the edge, and the widget moves into it.
        match (dr, dc) {
            (1, _) => step.inserted_row = Some(tr as u32),
            (_, 1) => step.inserted_column = Some(tc as u32),
            (-1, _) => { tr += 1; step.inserted_row = Some(tr as u32); own.row += 1; }
            _ => { tc += 1; step.inserted_column = Some(tc as u32); own.column += 1; }
        }
    }
    let target = CellSpot { row: tr as u32, column: tc as u32 };
    step.pieces_at = own;
    step.moves_to = Some(target);
    step.widget = target;
    step
}

#[cfg(test)]
mod tests {
    use super::*;

    const TABLE: TableShape = TableShape { rows: 3, columns: 3, frozen_rows: 1, frozen_columns: 0 };
    fn at(row: u32, column: u32) -> CellSpot { CellSpot { row, column } }

    #[test]
    fn inserting_adds_a_row_on_the_far_side() {
        let s = cell_paste_step(r#"{"kind": "paste", "direction": "down"}"#.into(), TABLE, 0, 1).unwrap();
        // In the last frozen row, the new row stays frozen and the widget leaves it.
        assert_eq!((s.inserted_row, s.frozen_rows, s.pieces_at, s.widget, s.moves_to), (Some(0), Some(1), at(0, 1), at(1, 1), None));
        let s = cell_paste_step(r#"{"kind": "paste", "direction": "left"}"#.into(), TABLE, 1, 1).unwrap();
        assert_eq!((s.inserted_column, s.pieces_at, s.widget, s.across_row), (Some(2), at(1, 2), at(1, 1), false));
    }

    #[test]
    fn overwriting_moves_into_the_next_cell_and_adds_one_at_the_edge() {
        let over = |direction: &str| format!(r#"{{"kind": "paste", "direction": "{direction}", "paste": {{"overwrite": true}}}}"#);
        let s = cell_paste_step(over("right"), TABLE, 1, 0).unwrap();
        assert_eq!((s.inserted_column, s.pieces_at, s.moves_to, s.widget), (None, at(1, 0), Some(at(1, 1)), at(1, 1)));
        // Going up into the frozen row is the edge: a row goes in above the widget, which moves into it.
        let s = cell_paste_step(over("up"), TABLE, 1, 0).unwrap();
        assert_eq!((s.inserted_row, s.pieces_at, s.moves_to, s.widget), (Some(1), at(2, 0), Some(at(1, 0)), at(1, 0)));
        let s = cell_paste_step(over("down"), TABLE, 2, 2).unwrap();
        assert_eq!((s.inserted_row, s.pieces_at, s.widget), (Some(3), at(2, 2), at(3, 2)));
    }

    #[test]
    fn back_and_forth_goes_back_a_row_down() {
        let json = |crossed: u32| format!(r#"{{"kind": "paste", "direction": "right", "paste": {{"overwrite": true, "backAndForth": 2, "crossed": {crossed}}}}}"#);
        let s = cell_paste_step(json(0), TABLE, 1, 0).unwrap();
        assert_eq!((s.widget, s.crossed), (at(1, 1), Some(1)));
        let s = cell_paste_step(json(1), TABLE, 2, 1).unwrap();
        assert_eq!((s.inserted_row, s.pieces_at, s.across_row, s.moves_to, s.widget, s.crossed), (Some(3), at(2, 1), false, Some(at(3, 0)), at(3, 0), Some(0)));
        assert!(cell_paste_step(r#"{"kind": "sum"}"#.into(), TABLE, 0, 0).is_none());
    }
}
