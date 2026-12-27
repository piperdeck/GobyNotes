//! Tables (specs/features/tables.md, table-cells.md): what one holds, changing it as steps of the note's undo, and the
//! editor each cell is edited with. The Mac's `TableContent`, `TableClip` and the editing parts of `TableView`.
//!
//! A table is one object in the note, so every change to it replaces that object. A cell's text is exactly one line
//! (its line breaks are U+2028), edited by an `Editor` of its own (`cell_editor`), whose content the front end puts
//! back after each edit (`TableOp::SetCell`): a run of those is one undo step, so undo takes back a cell's whole edit.

use super::content::{Change, Content, Fragment, LINE_BREAK, LineData, NEWLINE, OBJECT, Placed};
use super::markdown::{self, FirstLine, ImportOptions};
use super::{Edit, Editor, Input, Run};
use crate::note::Note;
use crate::parse::Span;
use serde_json::{Value as Json, json};

/// The most rows, and the most columns, that can be frozen.
const MAX_FROZEN: usize = 3;

/// A cell: its text, with its formatting and objects, its one line's style, or the image it holds instead of text.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Cell {
    pub text: Fragment,
    pub style: Option<Note>,
    pub image: Option<Note>,
}

/// Cells `first`…`last` each way, corners included.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CellRange {
    pub rows: (usize, usize),
    pub columns: (usize, usize),
}

/// A change to a table.
#[derive(Debug, Clone, PartialEq)]
pub enum TableOp {
    /// Puts back a cell edited in an editor of its own: the note that editor holds. A run of these at one cell is one
    /// undo step, until `Editor::break_run`.
    SetCell { row: usize, column: usize, cell: Note },
    /// New rows or columns, before the one at `at` (or after the last).
    InsertRow { at: usize },
    InsertColumn { at: usize },
    /// Removes rows or columns `first`…`last`; one always stays.
    RemoveRows { first: usize, last: usize },
    RemoveColumns { first: usize, last: usize },
    /// Moves a row or column so it ends up at `to`. Freezing stays with the places.
    MoveRow { from: usize, to: usize },
    MoveColumn { from: usize, to: usize },
    /// The most columns `first`…`last` are wide, or rows tall, in points (none: the default).
    SetWidths { first: usize, last: usize, size: Option<f64> },
    SetHeights { first: usize, last: usize, size: Option<f64> },
    FreezeRows { count: usize },
    FreezeColumns { count: usize },
    /// Empties cells.
    Clear { range: CellRange },
    /// Puts another table's cells in, the first at `row` and `column`, adding rows and columns as needed.
    Paste { row: usize, column: usize, table: Note },
    /// Does `input` (formatting, a text style, checking) to all of each cell's text, as it does to a selection's lines:
    /// taken off only when every cell has it.
    Format { range: CellRange, input: Box<Input> },
    /// Puts back the cells edited together at several cursors: one a line of the note that editor holds.
    SetCells { cells: Vec<(usize, usize)>, note: Note, paste: Option<(usize, usize, Note)> },
}

/// A cursor in a table's cell: a caret or a selection in its text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CellCursor {
    pub row: usize,
    pub column: usize,
    pub span: Span,
}

/// The editor for several cursors in a table: each cell with one is a line of its content, so what an input does at
/// several cursors in a note (`cursors.rs`) is what it does here. Kept while the cursors stay in the same cells.
pub struct CellCursors {
    at: usize,
    cells: Vec<(usize, usize)>,
    editor: Editor,
}

impl CellCursors {
    /// Where the cursors are in the editor's content, the main one first.
    fn spans(&self, cursors: &[CellCursor]) -> Vec<Span> {
        cursors.iter().filter_map(|c| {
            let k = self.cells.iter().position(|s| *s == (c.row, c.column))?;
            let (start, end) = (self.editor.content.start(k), self.editor.content.end(k));
            let a = (start + c.span.location).min(end);
            Some(Span::new(a, c.span.length.min(end - a)))
        }).collect()
    }

    fn cursors(&self, spans: &[Span]) -> Vec<CellCursor> {
        spans.iter().map(|s| {
            let k = self.editor.content.line_of(s.location);
            let (row, column) = self.cells[k];
            CellCursor { row, column, span: Span::new(s.location - self.editor.content.start(k), s.length) }
        }).collect()
    }

    /// What copying the cursors' selections gives, one a line.
    pub fn copy(&self, cursors: &[CellCursor], stamp_text: &dyn Fn(&Note) -> String) -> super::Copied {
        self.editor.copy(&self.spans(cursors), "", stamp_text, &|_| None)
    }
}

/// What a table holds.
#[derive(Debug, Clone, PartialEq)]
pub struct Table {
    /// Row by row: always a rectangle, at least one cell.
    pub cells: Vec<Vec<Cell>>,
    pub widths: Vec<Json>,
    pub heights: Vec<Json>,
    pub frozen_rows: usize,
    pub frozen_columns: usize,
    /// Keys this version doesn't know.
    pub(super) rest: Note,
}

/// Whether a cell's line can have this style: a heading, a checklist item or a quote (or one this version doesn't
/// know, which is kept).
fn fits_cell(style: &Note) -> bool { !matches!(style.get("style").and_then(Json::as_str), Some("bullet" | "numbered" | "body") | None) }

impl Cell {
    pub fn is_empty(&self) -> bool { self.text.text.is_empty() && self.image.is_none() }

    /// Its text as an editor's content: one line.
    pub fn content(&self) -> Content {
        let mut c = Content::plain("");
        let mut f = self.text.clone();
        for ch in &mut f.text { if *ch == NEWLINE { *ch = LINE_BREAK; } }
        let line = LineData { style: self.style.clone(), ..Default::default() };
        c.apply(&Change { at: 0, removed: 0, text: f.text, marks: f.marks, objects: f.objects, lines: vec![line] });
        c
    }

    /// What `c` holds as a cell: its lines made one, the objects a cell can't hold as their text.
    pub fn of(c: &Content) -> Cell {
        let mut text = Fragment::default();
        for k in 0..c.line_count() {
            // The empty line after a last line break is no line of the cell's.
            if k > 0 && k + 1 == c.line_count() && c.start(k) == c.text.len() { break; }
            if k > 0 { text.append(Fragment { text: vec![LINE_BREAK], ..Default::default() }); }
            let mut line = c.fragment(Span::new(c.content_start(k), c.end(k) - c.content_start(k)));
            for (at, o) in std::mem::take(&mut line.objects).into_iter().rev() {
                let s = |key: &str| o.json.get(key).and_then(Json::as_str).unwrap_or("");
                let spelled = match (o.list.as_str(), s("kind")) {
                    ("links" | "stamps", _) | ("widgets", "paste") => { line.objects.insert(0, (at, o)); continue; }
                    ("tags", _) => format!("#{}", s("name")),
                    ("checklist", "copy") => s("text").to_string(),
                    _ => String::new(),
                };
                let mut rest = Content::plain("");
                rest.apply(&Change { at: 0, removed: 0, text: std::mem::take(&mut line.text), marks: std::mem::take(&mut line.marks),
                    objects: std::mem::take(&mut line.objects), lines: vec![LineData::default()] });
                rest.apply(&Change { at, removed: 1, text: spelled.encode_utf16().collect(), marks: Vec::new(), objects: Vec::new(), lines: vec![LineData::default()] });
                line = rest.fragment(Span::new(0, rest.text.len()));
            }
            text.append(line);
        }
        Cell { text, style: c.lines[0].style.clone().filter(fits_cell), image: None }
    }

    /// `text` as it goes into a cell: links, highlights and stamps read, and a checkbox at its start (`[x] `) its style.
    pub fn read(text: &str, options: &ImportOptions) -> Cell {
        let text = text.replace("\r\n", "\n").replace(['\r', '\u{2028}'], "\n").replace('\t', " ");
        let box_at = |mark: &str| text.strip_prefix(mark).or_else(|| text.strip_prefix("- ")?.strip_prefix(mark));
        let (checked, text) = match (options.in_code, box_at("[ ] "), box_at("[x] ").or(box_at("[X] "))) {
            (false, Some(rest), _) => (Some(false), rest),
            (false, _, Some(rest)) => (Some(true), rest),
            _ => (None, text.as_str()),
        };
        let lines = text.split('\n').map(|line| {
            let read = |in_code| markdown::import(line, &ImportOptions { first_line: FirstLine::Keep, in_code, kinds: options.kinds.clone(), widget_chars: options.widget_chars.clone(), ..*options });
            let c = read(options.in_code);
            if c.has_line_objects() && !is_paste(&c) { read(true) } else { c }
        }).collect();
        let mut cell = Cell::of(&super::cursors::joined(lines));
        cell.style = checked.and_then(|checked| json!({"style": "checklist", "checked": checked}).as_object().cloned());
        cell
    }
}

impl Table {
    /// A table's JSON (with or without its `location`).
    pub fn from_json(json: &Note) -> Table {
        let mut located = json.clone();
        located.entry("location").or_insert(0.into());
        let mut t = crate::note::normalize_table(&located).unwrap_or_default();
        t.remove("location");
        let mut take = |key: &str| t.remove(key);
        let texts: Vec<Vec<Vec<u16>>> = take("cells").and_then(|c| serde_json::from_value::<Vec<Vec<String>>>(c).ok())
            .unwrap_or_else(|| vec![vec![String::new()]]).iter().map(|r| r.iter().map(|c| c.encode_utf16().collect()).collect()).collect();
        let mut cells: Vec<Vec<Cell>> = texts.into_iter().map(|r| r.into_iter()
            .map(|text| Cell { text: Fragment { text, ..Default::default() }, ..Default::default() }).collect()).collect();
        let (rows, columns) = (cells.len(), cells[0].len());
        for (key, grid) in [("formatting", take("formatting")), ("styles", take("styles"))] {
            for (r, row) in grid.as_ref().and_then(Json::as_array).into_iter().flatten().enumerate() {
                for (c, o) in row.as_array().into_iter().flatten().enumerate() {
                    let (Some(cell), Some(o)) = (cells.get_mut(r).and_then(|r| r.get_mut(c)), o.as_object()) else { continue };
                    if key == "styles" { cell.style = (!o.is_empty()).then(|| o.clone()); continue; }
                    for (kind, spans) in o {
                        for s in spans.as_array().into_iter().flatten() {
                            let n = |i: usize| s.get(i).and_then(Json::as_u64).unwrap_or(0) as usize;
                            cell.text.marks.push((kind.clone(), Span::new(n(0), n(1))));
                        }
                    }
                }
            }
        }
        for list in ["images", "links", "widgets", "stamps"] {
            for o in take(list).and_then(|l| l.as_array().cloned()).unwrap_or_default() {
                let Json::Object(mut o) = o else { continue };
                let mut n = |key: &str| o.remove(key).and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                let (r, c, at) = (n("row"), n("column"), n("location"));
                let Some(cell) = cells.get_mut(r).and_then(|r| r.get_mut(c)) else { continue };
                if list == "images" { cell.image = Some(o); } else { cell.text.objects.push((at, Placed { list: list.into(), json: o })); }
            }
        }
        for cell in cells.iter_mut().flatten() { cell.text.objects.sort_by_key(|(at, _)| *at); }
        let mut sizes = |key: &str, n: usize| take(key).and_then(|s| s.as_array().cloned()).unwrap_or_else(|| vec![Json::Null; n]);
        let (widths, heights) = (sizes("columnWidths", columns), sizes("rowHeights", rows));
        let mut frozen = |key: &str| take(key).and_then(|n| n.as_u64()).unwrap_or(0) as usize;
        let (frozen_rows, frozen_columns) = (frozen("frozenRows"), frozen("frozenColumns"));
        Table { cells, widths, heights, frozen_rows, frozen_columns, rest: t }
    }

    /// Its JSON, without its `location`.
    pub fn to_json(&self) -> Note {
        let mut t = self.rest.clone();
        let grid = |f: &dyn Fn(&Cell) -> Json| Json::Array(self.cells.iter().map(|r| Json::Array(r.iter().map(f).collect())).collect());
        t.insert("cells".into(), grid(&|c| String::from_utf16_lossy(&c.text.text).into()));
        t.insert("formatting".into(), grid(&|c| {
            let mut kinds = Note::new();
            for (kind, s) in &c.text.marks {
                kinds.entry(kind.clone()).or_insert_with(|| json!([])).as_array_mut().unwrap().push(json!([s.location, s.length]));
            }
            Json::Object(kinds)
        }));
        t.insert("styles".into(), grid(&|c| Json::Object(c.style.clone().unwrap_or_default())));
        for (r, row) in self.cells.iter().enumerate() {
            for (c, cell) in row.iter().enumerate() {
                let placed = cell.text.objects.iter().map(|(at, o)| (o.list.as_str(), Some(*at), &o.json)).chain(cell.image.iter().map(|i| ("images", None, i)));
                for (list, at, json) in placed {
                    let mut o = json.clone();
                    o.insert("row".into(), r.into());
                    o.insert("column".into(), c.into());
                    if let Some(at) = at { o.insert("location".into(), at.into()); }
                    t.entry(list).or_insert_with(|| json!([])).as_array_mut().unwrap().push(Json::Object(o));
                }
            }
        }
        t.insert("columnWidths".into(), Json::Array(self.widths.clone()));
        t.insert("rowHeights".into(), Json::Array(self.heights.clone()));
        t.insert("frozenRows".into(), self.frozen_rows.into());
        t.insert("frozenColumns".into(), self.frozen_columns.into());
        t.insert("location".into(), 0.into());
        let mut t = crate::note::normalize_table(&t).unwrap_or_default();
        t.remove("location");
        t
    }

    pub fn of_cells(mut cells: Vec<Vec<Cell>>) -> Table {
        let columns = cells.iter().map(Vec::len).max().unwrap_or(1).max(1);
        if cells.is_empty() { cells.push(Vec::new()); }
        for r in &mut cells { r.resize(columns, Cell::default()); }
        Table { widths: vec![Json::Null; columns], heights: vec![Json::Null; cells.len()], cells, frozen_rows: 0, frozen_columns: 0, rest: Note::new() }
    }

    pub fn rows(&self) -> usize { self.cells.len() }
    pub fn columns(&self) -> usize { self.cells[0].len() }

    pub(super) fn insert_row(&mut self, at: usize) {
        let at = at.min(self.rows());
        self.cells.insert(at, vec![Cell::default(); self.columns()]);
        self.heights.insert(at, Json::Null);
        if at < self.frozen_rows { self.frozen_rows = (self.frozen_rows + 1).min(MAX_FROZEN); }
    }

    pub(super) fn insert_column(&mut self, at: usize) {
        let at = at.min(self.columns());
        for r in &mut self.cells { r.insert(at, Cell::default()); }
        self.widths.insert(at, Json::Null);
        if at < self.frozen_columns { self.frozen_columns = (self.frozen_columns + 1).min(MAX_FROZEN); }
    }

    fn remove_row(&mut self, at: usize) {
        if self.rows() < 2 || at >= self.rows() { return; }
        self.cells.remove(at);
        self.heights.remove(at);
        if at < self.frozen_rows { self.frozen_rows -= 1; }
    }

    fn remove_column(&mut self, at: usize) {
        if self.columns() < 2 || at >= self.columns() { return; }
        for r in &mut self.cells { r.remove(at); }
        self.widths.remove(at);
        if at < self.frozen_columns { self.frozen_columns -= 1; }
    }

    /// Puts `from`'s cells over these, from (`row`, `column`) on, with rows and columns added where it runs past the edge.
    pub(super) fn paste(&mut self, row: usize, column: usize, from: Table) {
        while self.rows() < row + from.rows() { self.insert_row(self.rows()); }
        while self.columns() < column + from.columns() { self.insert_column(self.columns()); }
        for (r, cells) in from.cells.into_iter().enumerate() {
            for (c, cell) in cells.into_iter().enumerate() { self.cells[row + r][column + c] = cell; }
        }
    }

    /// Drops empty columns at the right and empty rows at the bottom, as far as `keep_row` and `keep_column`.
    fn prune(&mut self, keep_row: Option<usize>, keep_column: Option<usize>) {
        while self.columns() > 1 && keep_column.is_none_or(|k| self.columns() - 1 > k) && self.cells.iter().all(|r| r.last().unwrap().is_empty()) {
            self.remove_column(self.columns() - 1);
        }
        while self.rows() > 1 && keep_row.is_none_or(|k| self.rows() - 1 > k) && self.cells.last().unwrap().iter().all(Cell::is_empty) {
            self.remove_row(self.rows() - 1);
        }
    }

    /// The cells in `range`, as a table of their own.
    pub fn part(&self, range: CellRange) -> Table {
        let (r, c) = (self.clamped(range.rows, self.rows()), self.clamped(range.columns, self.columns()));
        Table::of_cells(self.cells[r.0..=r.1].iter().map(|row| row[c.0..=c.1].to_vec()).collect())
    }

    fn clamped(&self, (a, b): (usize, usize), count: usize) -> (usize, usize) { let b = b.min(count - 1); (a.min(b), b) }

    fn in_range(&self, range: CellRange) -> Vec<(usize, usize)> {
        let (r, c) = (self.clamped(range.rows, self.rows()), self.clamped(range.columns, self.columns()));
        (r.0..=r.1).flat_map(|r| (c.0..=c.1).map(move |c| (r, c))).collect()
    }

    /// Its cells' text: a line per row, a tab between columns, breaks in a cell as spaces, objects written out.
    pub fn tabbed(&self, options: &markdown::MarkdownOptions) -> String {
        self.cells.iter().map(|r| r.iter().map(|c| markdown::plain(&c.content(), options).replace('\n', " ")).collect::<Vec<_>>().join("\t"))
            .collect::<Vec<_>>().join("\n")
    }
}

/// What's on the clipboard as a table's cells, when it's more than one cell's worth: cells copied from a table, a
/// Markdown table, or text with tabs or line breaks (a row per line, a column per tab). None: it goes into one cell.
pub(super) fn cells_of(note: Option<&Content>, text: &str, options: &ImportOptions) -> Option<Table> {
    if let Some(c) = note {
        if let Some(t) = lone_table(c) { return (t.rows() * t.columns() > 1).then_some(t); }
        let rows: Vec<Vec<Cell>> = (0..c.line_count()).filter(|&k| k + 1 < c.line_count() || c.start(k) < c.text.len())
            .map(|k| vec![Cell::of(&c.part(Span::new(c.start(k), c.end(k) - c.start(k))))]).collect();
        return (rows.len() > 1).then(|| Table::of_cells(rows));
    }
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut lines: Vec<&str> = text.split('\n').collect();
    while lines.len() > 1 && lines.last() == Some(&"") { lines.pop(); }
    let rows: Vec<Vec<String>> = markdown::parse_table(&lines.iter().map(|l| l.to_string()).collect::<Vec<_>>())
        .unwrap_or_else(|| lines.iter().map(|l| l.split('\t').map(String::from).collect()).collect());
    (rows.len() > 1 || rows[0].len() > 1).then(|| of_rows(rows, options))
}

/// A table of cells read from their text (a Markdown table's).
pub(super) fn of_rows(rows: Vec<Vec<String>>, options: &ImportOptions) -> Table {
    Table::of_cells(rows.into_iter().map(|r| r.into_iter().map(|c| Cell::read(&c, options)).collect()).collect())
}

/// How many lines `c` has, but for empty ones at its end.
fn filled_lines(c: &Content) -> usize {
    (0..c.line_count()).rev().find(|&k| c.end(k) > c.start(k)).map_or(1, |k| k + 1)
}

/// Whether `c` is nothing but a `:paste`, the only widget a cell holds.
fn is_paste(c: &Content) -> bool {
    c.text.len() == 1 && c.objects.get(&0).is_some_and(|o| o.list == "widgets" && o.json.get("kind") == Some(&json!("paste")))
}

/// The table `c` is, when it's nothing else.
fn lone_table(c: &Content) -> Option<Table> {
    let o = c.objects.get(&0).filter(|o| o.list == "tables")?;
    let rest = &c.text[1..];
    (rest.is_empty() || rest == [NEWLINE]).then(|| Table::from_json(&o.json))
}

impl Editor {
    /// The table at `at`.
    pub fn table(&self, at: usize) -> Option<Table> {
        self.content.objects.get(&at).filter(|o| o.list == "tables").map(|o| Table::from_json(&o.json))
    }

    /// Where the note's tables are.
    pub fn tables(&self) -> Vec<usize> { self.content.objects.iter().filter(|(_, o)| o.list == "tables").map(|(at, _)| *at).collect() }

    /// An editor for a cell's text. It acts on one line: inputs that would make another, or that a cell has no use for,
    /// do nothing (`cell_input`).
    pub fn cell_editor(&self, at: usize, row: usize, column: usize) -> Option<Editor> {
        let t = self.table(at)?;
        let mut ed = Editor::new(t.cells.get(row)?.get(column)?.content(), self.settings.clone());
        ed.is_cell = true;
        Some(ed)
    }

    /// An editor for the cells `cursors` are in.
    pub fn cell_cursors(&self, at: usize, cursors: &[CellCursor]) -> Option<CellCursors> {
        let t = self.table(at)?;
        let mut cells: Vec<(usize, usize)> = cursors.iter().map(|c| (c.row, c.column)).filter(|(r, c)| *r < t.rows() && *c < t.columns()).collect();
        cells.sort();
        cells.dedup();
        let mut content = super::cursors::joined(cells.iter().map(|&(r, c)| t.cells[r][c].content()).collect());
        content.cells = true;
        let mut editor = Editor::new(content, self.settings.clone());
        editor.is_cell = true;
        Some(CellCursors { at, cells, editor })
    }

    /// Does `input` at every one of `cursors` (the main one first) in a table's cells, giving the change to the note and
    /// where the cursors go. A run of typing or of deleting is one undo step (with one cursor, everything until
    /// `break_run` is, as with `SetCell`), and undo puts the cursors back.
    pub fn input_at_cells(&mut self, many: &mut CellCursors, input: Input, cursors: &[CellCursor], selection: &[Span]) -> (Edit, Vec<CellCursor>) {
        let plain = self.with_plain_paste(&input).map(|(mut ed, input)| {
            let mut many = CellCursors { at: many.at, cells: many.cells.clone(), editor: many.editor.plain_paster() };
            ed.input_at_cells(&mut many, input, cursors, selection);
            ed
        });
        // (The paste is steps of its own, so the last one is all of it.)
        if plain.is_some() { self.break_run(); }
        let done = self.do_input_at_cells(many, input, cursors, selection);
        if let Some(plain) = plain && !done.0.changes.is_empty() { self.split_paste(plain); }
        done
    }

    fn do_input_at_cells(&mut self, many: &mut CellCursors, input: Input, cursors: &[CellCursor], selection: &[Span]) -> (Edit, Vec<CellCursor>) {
        let steps = many.editor.undo.len();
        let (input, at, rest) = match self.lines_past(&input, cursors) {
            Some((input, at, rest)) => (input, at, Some(rest)),
            None => (input, cursors.to_vec(), None),
        };
        let done = many.editor.input(input, &many.spans(&at));
        let mut after = many.cursors(&done.selection);
        let paste = rest.map(|(row, column, table)| {
            if let Some(last) = cursors.iter().position(|c| !at.contains(c)) {
                // It goes to the end of the last cell filled.
                let cell = &table.cells[table.rows() - 1][0];
                let end = CellCursor { row: row + table.rows() - 1, column, span: Span::new(cell.text.text.len(), 0) };
                after.insert(if last == 0 { 0 } else { after.len() }, end);
            }
            (row, column, table.to_json())
        });
        if done.changes.is_empty() && paste.is_none() { return (Edit { effects: done.effects, ..Default::default() }, after); }
        if cursors.len() > 1 && many.editor.undo.len() > steps { self.break_run(); }
        self.cell_cursors = Some((cursors.to_vec(), after.clone()));
        let op = TableOp::SetCells { cells: many.cells.clone(), note: many.editor.content.to_note(), paste: paste.clone() };
        let mut edit = self.input(Input::Table { at: many.at, op }, selection);
        self.cell_cursors = None;
        edit.effects.extend(done.effects);
        if paste.is_some() && let Some(fresh) = self.cell_cursors(many.at, &after) { *many = fresh; }
        (edit, after)
    }

    /// For a paste of more lines than there are cursors in a table: what to paste (a line a cursor), at which cursors,
    /// and the lines the last of them has left, as pasting them there alone would put them: in its cell and on down, a
    /// row a line. (With another cursor in its cell, it takes one line like the others, and the rest start below.)
    fn lines_past(&self, input: &Input, cursors: &[CellCursor]) -> Option<(Input, Vec<CellCursor>, (usize, usize, Table))> {
        if cursors.len() < 2 { return None; }
        let (c, rich) = match input {
            Input::Paste { text, plain } => {
                if !plain && self.imported(text).has_line_objects() { return None; }
                (Content::plain(&text.replace("\r\n", "\n").replace('\r', "\n")), !plain)
            }
            Input::PasteNote { note } | Input::PasteRich { note, .. } => {
                let c = Content::from_note(note.clone());
                let c = lone_table(&c).map_or(c, |t| super::cursors::joined(t.cells.iter().flatten().map(Cell::content).collect()));
                let rich = matches!(input, Input::PasteRich { .. });
                if c.has_line_objects() || (rich && self.imported_rich(c.to_note(), FirstLine::Convert).has_line_objects()) { return None; }
                (c, rich)
            }
            _ => return None,
        };
        let lines = filled_lines(&c);
        if lines <= cursors.len() { return None; }
        let last = *cursors.iter().max_by_key(|c| (c.row, c.column, c.span.location))?;
        let shared = cursors.iter().filter(|c| (c.row, c.column) == (last.row, last.column)).count() > 1;
        let at: Vec<CellCursor> = cursors.iter().filter(|c| shared || **c != last).copied().collect();
        let first = c.part(Span::new(0, c.end(at.len() - 1)));
        let input = match input {
            Input::Paste { plain, .. } => Input::Paste { text: String::from_utf16_lossy(&first.text), plain: *plain },
            Input::PasteNote { .. } => Input::PasteNote { note: first.to_note() },
            _ => Input::PasteRich { note: first.to_note(), plain: None },
        };
        let rest = c.part(Span::new(c.start(at.len()), c.end(lines - 1) - c.start(at.len())));
        let tabs = !matches!(input, Input::PasteNote { .. });
        Some((input, at, (last.row + shared as usize, last.column, Table::of_cells(self.cells_in(&rest, rich, tabs)))))
    }

    /// `c`'s lines as rows of cells, with a column for each tab when `tabs`; `rich`: text from another app, read as it's pasted.
    fn cells_in(&self, c: &Content, rich: bool, tabs: bool) -> Vec<Vec<Cell>> {
        (0..filled_lines(c)).map(|k| {
            let mut cuts = vec![c.start(k)];
            if tabs { cuts.extend((c.start(k)..c.end(k)).filter(|&at| c.text[at] == super::content::TAB).map(|at| at + 1)); }
            (0..cuts.len()).map(|n| {
                let end = cuts.get(n + 1).map_or(c.end(k), |next| next - 1);
                let part = c.part(Span::new(cuts[n], end - cuts[n]));
                if rich { self.rich_cell(part) } else { Cell::of(&part) }
            }).collect()
        }).collect()
    }

    /// A line of text from another app, with its formatting, as it goes into a cell: `Cell::read` for text that has some.
    fn rich_cell(&self, mut c: Content) -> Cell {
        for ch in &mut c.text { if *ch == super::content::TAB { *ch = ' ' as u16; } }
        if self.pastes_plain { return Cell::of(&c); }
        let text = String::from_utf16_lossy(&c.text);
        let text = text.strip_prefix("- ").unwrap_or(&text);
        let checked = if text.starts_with("[ ] ") { Some(false) } else if text.starts_with("[x] ") || text.starts_with("[X] ") { Some(true) } else { None };
        if checked.is_some() { let cut = c.text.len() - text.encode_utf16().count() + 4; c = c.part(Span::new(cut, c.text.len() - cut)); }
        let read = self.imported_rich(c.to_note(), FirstLine::Keep);
        let mut cell = Cell::of(if read.has_line_objects() && !is_paste(&read) { &c } else { &read });
        cell.style = checked.and_then(|checked| json!({"style": "checklist", "checked": checked}).as_object().cloned());
        cell
    }

    /// What text from another app, with its formatting, is in a cell: one line, its breaks kept.
    pub(super) fn rich_in_cell(&self, note: Note) -> Content {
        let cells = self.cells_in(&Content::from_note(note), true, false);
        Cell::of(&super::cursors::joined(cells.iter().flatten().map(Cell::content).collect())).content()
    }

    /// What's pasted (Goby's own format, or with `rich` text from another app) as cells for `TableOp::Paste`: a
    /// table's, or a row a line, with a column for each tab in other apps' text. None when it goes into one cell.
    pub fn pasted_cells(&self, note: Note, rich: bool) -> Option<Note> {
        let c = Content::from_note(note.clone());
        let table = lone_table(&c).or_else(|| if rich { lone_table(&self.imported_rich(note, FirstLine::Convert)) } else { None })
            .unwrap_or_else(|| Table::of_cells(self.cells_in(&c, rich, rich)));
        (table.rows() * table.columns() > 1).then(|| table.to_json())
    }

    /// What an input is in a cell; none when it's nothing there.
    pub(super) fn cell_input(&self, input: Input) -> Option<Input> {
        let one_line = |s: String| s.replace("\r\n", "\n").replace(['\r', '\n'], "\u{2028}");
        let cell_style = |s: &str| matches!(s, "body" | "checklist" | "quote") || s.starts_with("heading");
        Some(match input {
            Input::Type { text, kinds } => Input::Type { text: one_line(text), kinds },
            Input::SetTextStyle(s) if !cell_style(&s) => return None,
            Input::ToggleList(s) if !cell_style(&s) => return None,
            Input::InsertObject { list, json } => {
                let paste = list == "widgets" && json.get("kind").and_then(Json::as_str) == Some("paste");
                if !(list == "links" || list == "stamps" || paste) { return None; }
                Input::InsertObject { list, json }
            }
            Input::Paste { text, plain: true } => Input::PasteNote { note: Content::plain(&text.replace("\r\n", "\n").replace('\r', "\n").replace('\t', " ")).to_note() },
            Input::PasteNote { note } => {
                // (Made one line by `paste_note`, once several cursors have shared the lines out.)
                match lone_table(&Content::from_note(note.clone())) {
                    Some(t) => Input::PasteNote { note: super::cursors::joined(t.cells.iter().flatten().map(Cell::content).collect()).to_note() },
                    None => Input::PasteNote { note },
                }
            }
            input @ (Input::Paste { .. } | Input::LineBreak | Input::Backspace | Input::Delete | Input::DeleteSelection | Input::DeleteWordBackward
                | Input::DeleteWordForward | Input::ToggleFormat(_) | Input::SetHighlight(_) | Input::ClearFormatting | Input::ToggleCode | Input::SetHeading(_)
                | Input::SetTextStyle(_) | Input::ToggleList(_) | Input::ToggleChecked { .. } | Input::Complete { .. } | Input::PasteRich { .. } | Input::SetObject { .. } | Input::BreakOut { .. }) => input,
            _ => return None,
        })
    }

    /// What's on the clipboard (Goby's own format, when it has it, and its text) as a table to paste at a cell with
    /// `TableOp::Paste`. None when it goes into one cell, through its own editor.
    pub fn clipboard_cells(&self, note: Option<Note>, text: &str) -> Option<Note> {
        let content = note.map(Content::from_note);
        self.importing(|o| cells_of(content.as_ref(), text, o)).map(|t| t.to_json())
    }

    /// What copying cells gives: Goby's own format (a note holding a table of them), and tab-separated text.
    pub fn copy_cells(&self, at: usize, range: CellRange, options: &markdown::MarkdownOptions) -> Option<super::Copied> {
        let part = self.table(at)?.part(range);
        let mut note = Content::plain("");
        let object = Placed { list: "tables".into(), json: part.to_json() };
        note.apply(&Change { at: 0, removed: 0, text: vec![OBJECT], marks: Vec::new(), objects: vec![(0, object)], lines: vec![LineData::default()] });
        let text = part.tabbed(options);
        Some(super::Copied { note: note.to_note(), markdown: text.clone(), plain: text })
    }

    /// Puts `table` in place of the one at `at`.
    pub(super) fn replace_table(&self, at: usize, table: &Table) -> Option<Change> {
        let was = self.content.objects.get(&at)?;
        let json = table.to_json();
        if json == was.json { return None; }
        let marks = self.content.kinds_at(at).into_iter().map(|k| (k, Span::new(0, 1))).collect();
        let lines = vec![self.content.lines[self.content.line_of(at)].clone()];
        Some(Change { at, removed: 1, text: vec![OBJECT], marks, objects: vec![(0, Placed { list: was.list.clone(), json })], lines })
    }

    /// Drops the empty columns at a table's right and the empty rows at its bottom, up to the ones given (where the
    /// cursor is). It's no undo step: undo goes back to the edit before.
    pub fn prune_table(&mut self, at: usize, keep_row: Option<usize>, keep_column: Option<usize>) -> Edit {
        let Some(mut t) = self.table(at) else { return Edit::default() };
        let was = (t.rows(), t.columns());
        t.prune(keep_row, keep_column);
        if was != (t.rows(), t.columns()) && let Some(c) = self.replace_table(at, &t) { self.apply(&c); }
        Edit { changes: std::mem::take(&mut self.output), ..Default::default() }
    }

    pub(super) fn change_table(&mut self, at: usize, op: TableOp) -> Option<Run> {
        let mut t = self.table(at)?;
        let mut run = Run::Alone;
        match op {
            TableOp::SetCell { row, column, cell } => {
                let spot = t.cells.get_mut(row)?.get_mut(column)?;
                let new = Cell::of(&Content::from_note(cell));
                // An image stays until something's typed in its place.
                let image = spot.image.take().filter(|_| new.text.text.is_empty());
                *spot = Cell { image, ..new };
                run = Run::Cell;
            }
            TableOp::SetCells { cells, note, paste } => {
                let c = Content::from_note(note);
                for (k, (row, column)) in cells.into_iter().enumerate() {
                    if k >= c.line_count() { break; }
                    let Some(spot) = t.cells.get_mut(row).and_then(|r| r.get_mut(column)) else { continue };
                    let new = Cell::of(&c.part(Span::new(c.start(k), c.end(k) - c.start(k))));
                    let image = spot.image.take().filter(|_| new.text.text.is_empty());
                    *spot = Cell { image, ..new };
                }
                if let Some((row, column, table)) = paste { t.paste(row, column, Table::from_json(&table)); }
                run = Run::Cell;
            }
            TableOp::InsertRow { at } => t.insert_row(at),
            TableOp::InsertColumn { at } => t.insert_column(at),
            TableOp::RemoveRows { first, last } => for k in (first..=last.min(t.rows() - 1)).rev() { t.remove_row(k); },
            TableOp::RemoveColumns { first, last } => for k in (first..=last.min(t.columns() - 1)).rev() { t.remove_column(k); },
            TableOp::MoveRow { from, to } => {
                if from >= t.rows() || to >= t.rows() { return None; }
                let (row, height) = (t.cells.remove(from), t.heights.remove(from));
                t.cells.insert(to, row);
                t.heights.insert(to, height);
            }
            TableOp::MoveColumn { from, to } => {
                if from >= t.columns() || to >= t.columns() { return None; }
                for r in &mut t.cells { let cell = r.remove(from); r.insert(to, cell); }
                let width = t.widths.remove(from);
                t.widths.insert(to, width);
            }
            TableOp::SetWidths { first, last, size } => for k in first..=last.min(t.columns() - 1) { t.widths[k] = json!(size); },
            TableOp::SetHeights { first, last, size } => for k in first..=last.min(t.rows() - 1) { t.heights[k] = json!(size); },
            TableOp::FreezeRows { count } => t.frozen_rows = count.min(MAX_FROZEN),
            TableOp::FreezeColumns { count } => t.frozen_columns = count.min(MAX_FROZEN),
            TableOp::Clear { range } => for (r, c) in t.in_range(range) { t.cells[r][c] = Cell::default(); },
            TableOp::Paste { row, column, table } => t.paste(row, column, Table::from_json(&table)),
            TableOp::Format { range, input } => self.format_cells(&mut t, range, *input),
        }
        if let Some(c) = self.replace_table(at, &t) { self.change(c); }
        Some(run)
    }

    fn format_cells(&self, t: &mut Table, range: CellRange, input: Input) {
        let is_style = matches!(input, Input::SetHeading(_) | Input::ToggleList(_) | Input::SetTextStyle(_) | Input::ToggleChecked { .. });
        let cells: Vec<(usize, usize)> = t.in_range(range).into_iter().filter(|&(r, c)| is_style || !t.cells[r][c].text.text.is_empty()).collect();
        let mut open: Vec<((usize, usize), Editor, Span)> = cells.into_iter().map(|(r, c)| {
            let mut ed = Editor::new(t.cells[r][c].content(), self.settings.clone());
            ed.is_cell = true;
            let all = Span::new(0, ed.content.text.len());
            ((r, c), ed, all)
        }).collect();
        // A cell that's all code keeps it, beside others formatting can go on.
        if matches!(input, Input::ToggleFormat(_) | Input::SetHighlight(_)) && open.iter().any(|(_, ed, all)| !ed.outside_code(*all).is_empty()) {
            open.retain(|(_, ed, all)| !ed.outside_code(*all).is_empty());
        }
        // Whether a cell already has what the input gives, which only comes off when they all do.
        let has = |ed: &Editor, all: Span| match &input {
            Input::ToggleFormat(kind) => { let parts = ed.outside_code(all); parts.is_empty() || ed.is_applied(kind, &parts) }
            Input::ToggleCode => ed.code_around(all).is_some(),
            Input::SetHeading(level) => ed.content.lines[0].heading() == *level,
            Input::ToggleList(kind) => ed.content.lines[0].name() == kind,
            Input::ToggleChecked { .. } => !ed.content.lines[0].is_checkbox() || ed.content.lines[0].style.as_ref().and_then(|s| s.get("checked")) == Some(&Json::Bool(true)),
            _ => false,
        };
        let every = open.iter().all(|(_, ed, all)| has(ed, *all));
        for ((r, c), ed, all) in &mut open {
            if !every && has(ed, *all) { continue; }
            if matches!(input, Input::ToggleChecked { .. }) && !ed.content.lines[0].is_checkbox() { continue; }
            ed.input(input.clone(), &[*all]);
            let image = t.cells[*r][*c].image.take();
            t.cells[*r][*c] = Cell { image, ..Cell::of(&ed.content) };
        }
    }
}
