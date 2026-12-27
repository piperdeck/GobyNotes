//! The edit API through UniFFI (Swift, Kotlin): `NoteEditor`, a note open for editing, with plain records for its
//! inputs and edits (specs/old/edit-api.md, "The wire"). The `cxx` bridge for Qt carries the same records.

use super::content::{Change, Content, LineData, Placed};
use super::{CellRange, ChecklistOp, Edit, Editor, Effect, Input, Recorded, Settings, SmartQuotes, Table, TableOp};
use crate::CoreError;
use crate::note::Note;
use crate::open_note::{FirstLine, NumberFormat, TextSpan};
use crate::parse::Span;
use serde_json::Value as Json;
use std::sync::{Arc, Mutex};

/// What the person did (`Input`).
#[derive(Debug, Clone, uniffi::Enum)]
pub enum EditInput {
    /// Typed text; `kinds` is the formatting it gets when the front end has set it (none: the formatting before it).
    Type { text: String, kinds: Option<Vec<String>> },
    Return,
    LineBreak,
    Tab,
    Backtab,
    Backspace,
    Delete,
    /// Deletes what's selected, and nothing at a caret (Cut).
    DeleteSelection,
    Indent,
    Outdent,
    MoveLinesUp,
    MoveLinesDown,
    DeleteLines,
    DeleteWordBackward,
    DeleteWordForward,
    ToggleFormat { kind: String },
    ClearFormatting,
    ToggleCode,
    ToggleCodeBlock,
    SetHeading { level: u8 },
    ToggleList { kind: String },
    SetTextStyle { style: String },
    /// `at`: the item on the line holding it, clicked; the selection stays where it is (none: the selected items).
    ToggleChecked { nested: bool, at: Option<u32> },
    ToggleFold { recursive: bool },
    Reveal,
    Complete { name: String },
    /// One of math's operations, by its name, in place of the selection (which goes in its first box).
    InsertOperation { name: String },
    /// `json` is the object's JSON without `location`.
    InsertObject { list: String, json: String },
    Paste { text: String, plain: bool },
    /// `note` is Goby's own format, as `NoteEditor::copy` gives it.
    PasteNote { note: String },
    /// Text from another app with the formatting it came with, as a note: its Markdown is made structure.
    /// `plain` is the plain text it's first pasted as, as a note, which undoing the formatting gives back (none: `note`'s text).
    PasteRich { note: String, plain: Option<String> },
    /// Makes the selected checklist lines a checklist widget (with nothing selected, the list the caret's in).
    MakeChecklist,
    /// Puts the items of the checklist widget at `at` back as ordinary lines.
    DissolveChecklist { at: u32 },
    /// Checks or unchecks an item of the checklist widget at `at`, by its line in the whole list (`done_rows`).
    ToggleChecklistItem { at: u32, line: u32 },
    DeleteChecklistItem { at: u32, line: u32 },
    /// Unchecks everything in the widget's Done, or deletes it.
    UncheckChecklistDone { at: u32 },
    DeleteChecklistDone { at: u32 },
    /// Gives the widget a Done section, or none: checked items then stay in the list.
    SetChecklistDone { at: u32, on: bool },
}

/// What an input did in a checklist widget's list: to the note, and to the list. `inside`: the cursors are in the widget
/// at `at`, where `list` says. Otherwise the caret's out in the note, where `edit` says.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ListEdit {
    pub edit: EditResult,
    pub list: EditResult,
    pub at: u32,
    pub inside: bool,
}

/// What a checklist widget's Done shows: its lines, as one change into an empty view, and what each is.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct DoneInfo {
    pub whole: TextChange,
    pub rows: Vec<DoneRow>,
}

/// A line in Done: its line in the widget's whole list, and whether it's only there to show what's nested in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct DoneRow {
    pub line: u32,
    pub context: bool,
}

/// A change to a table (`TableOp`): rows and columns are counted from 0, sizes in points (none: the default).
#[derive(Debug, Clone, uniffi::Enum)]
pub enum TableEdit {
    /// Before the one at `at`, or after the last.
    InsertRow { at: u32 },
    InsertColumn { at: u32 },
    RemoveRows { first: u32, last: u32 },
    RemoveColumns { first: u32, last: u32 },
    MoveRow { from: u32, to: u32 },
    MoveColumn { from: u32, to: u32 },
    SetWidths { first: u32, last: u32, size: Option<f64> },
    SetHeights { first: u32, last: u32, size: Option<f64> },
    FreezeRows { count: u32 },
    FreezeColumns { count: u32 },
    Clear { range: CellArea },
    /// `cells` is a table's JSON, as `clipboard_cells` gives it.
    Paste { row: u32, column: u32, cells: String },
}

/// A rectangle of cells, its last row and column included.
#[derive(Debug, Clone, Copy, uniffi::Record)]
pub struct CellArea {
    pub top: u32,
    pub left: u32,
    pub bottom: u32,
    pub right: u32,
}

/// A cell to draw: everything it holds as one change into an empty view, and the image it holds instead, as JSON.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct CellInfo {
    pub whole: TextChange,
    pub image: Option<String>,
}

/// A table to draw: its cells row by row, the most each column is wide and row tall (none: the default), and how many
/// of each are frozen.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct TableInfo {
    pub cells: Vec<Vec<CellInfo>>,
    pub widths: Vec<Option<f64>>,
    pub heights: Vec<Option<f64>>,
    pub frozen_rows: u32,
    pub frozen_columns: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum EditEffect { Beep }

/// The settings the rules read. `auto_pairs` are the straight openers whose pairs close themselves; `smart_quotes`, the
/// curly quotes `"` and `'` become outside code (each a single character: double opening, double closing, single
/// opening, single closing), when smart quotes are on.
#[derive(Debug, Clone, uniffi::Record)]
pub struct EditSettings {
    pub auto_pairs: Vec<String>,
    pub smart_quotes: Option<Vec<String>>,
    pub tab_types_tab: bool,
    pub numbered_formats: Vec<NumberFormat>,
    /// What starts the list of widgets (one character; empty: `;`).
    pub widget_char: String,
    pub widget_aliases: Vec<WidgetAlias>,
    /// Giving lines the checklist style, or pasting them, makes a checklist widget of them.
    #[uniffi(default = false)]
    pub auto_checklist_widgets: bool,
}

/// What a list could complete at the caret.
#[derive(Debug, Clone, uniffi::Record)]
pub struct CompletionInfo {
    pub kind: String,
    pub range: TextSpan,
    pub query: String,
}

/// What a list could complete in a table's cell, and its rows.
#[derive(Debug, Clone, uniffi::Record)]
pub struct CellCompletion {
    pub info: CompletionInfo,
    pub rows: Vec<WidgetAlias>,
}

/// Another name for something in the list of widgets: `alias` for `name` (`total` for `sum`).
#[derive(Debug, Clone, uniffi::Record)]
pub struct WidgetAlias {
    pub alias: String,
    pub name: String,
}

/// A row of math's lists.
#[derive(Debug, Clone, uniffi::Record)]
pub struct ListRow {
    pub title: String,
    pub detail: String,
}

/// A math line's answer, drawn after the character at `location`.
#[derive(Debug, Clone, uniffi::Record)]
pub struct MathAnswer {
    pub location: u32,
    pub text: String,
    pub error: bool,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct MathInfo {
    pub answers: Vec<MathAnswer>,
    pub terms: Vec<TextSpan>,
}

/// A formatting kind's range in a change's text.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MarkRange {
    pub kind: String,
    pub location: u32,
    pub length: u32,
}

/// An object on a U+FFFC in a change's text: the list it's in, and its JSON without `location`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PlacedObject {
    pub location: u32,
    pub list: String,
    pub json: String,
}

/// A line's data: its `styles` entry and its `anchors` entry, as JSON without `line` (none: body text, no anchor), and
/// whether it's folded.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct LineInfo {
    pub style: Option<String>,
    pub anchor: Option<String>,
    pub folded: bool,
}

/// The characters from `location` (`length` of them) replaced by `text`, which has exactly the formatting `marks` and
/// the objects `objects`; then every line from the one holding `location` through the last the text reaches has the
/// data in `lines`, in order.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TextChange {
    pub location: u32,
    pub length: u32,
    pub text: String,
    pub marks: Vec<MarkRange>,
    pub objects: Vec<PlacedObject>,
    pub lines: Vec<LineInfo>,
}

/// What an input did: the changes to apply in order, the selection afterwards (the main one first), and anything else
/// to do. Nothing in it: the input did nothing.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct EditResult {
    pub changes: Vec<TextChange>,
    pub selection: Vec<TextSpan>,
    pub effects: Vec<EditEffect>,
    /// Where the cursors in the table at the selection go (the main one first), when undo or redo puts several back. In a
    /// checklist widget, each is at row and column 0, its span in the list's text; making one gives where the caret goes.
    pub cells: Vec<CellCaret>,
}

/// A folded line: where it starts, and what it hides.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoldedLine {
    pub location: u32,
    pub hidden: TextSpan,
}

/// What's drawn beside the text and isn't in it (`structure`): where the lines that can fold start, the
/// folded ones, numbered items' labels, and the widgets worked out.
#[derive(Debug, Clone, PartialEq)]
pub struct NoteStructure {
    pub foldable: Vec<u32>,
    pub folded: Vec<FoldedLine>,
    pub numbers: Vec<crate::open_note::NumberedItem>,
    pub widgets: Vec<crate::open_note::WidgetDisplay>,
    /// What tables of contents list, when there is one; and the numbers sums saw, in the text, and in tables and checklists.
    pub headings: Vec<crate::open_note::TocEntry>,
    pub summed: Vec<crate::open_note::WidgetHighlight>,
    pub summed_inside: Vec<crate::open_note::WidgetTableHighlight>,
}

/// A cursor in a table's cell: a caret or a selection in its text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct CellCaret {
    pub row: u32,
    pub column: u32,
    pub span: TextSpan,
}

/// How an edit the text view made counts for undo: a step of its own, part of the last one, or no step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum RecordedEdit { Step, Joined, Unrecorded }

/// What an input did at several cells' cursors, and where those go.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CellsEdit {
    pub edit: EditResult,
    pub cursors: Vec<CellCaret>,
}

/// The editor for several cursors in a table's cells, kept while they stay in the same ones.
#[derive(uniffi::Object)]
pub struct CellCursorsEditor(Mutex<super::CellCursors>);

fn caret(c: &super::CellCursor) -> CellCaret { CellCaret { row: c.row as u32, column: c.column as u32, span: c.span.into() } }

fn core_carets(c: &[CellCaret]) -> Vec<super::CellCursor> {
    c.iter().map(|c| super::CellCursor { row: c.row as usize, column: c.column as usize, span: spans(&[c.span.clone()])[0] }).collect()
}

/// Cursors that overlap or meet made one: the main one first (as given), then the rest in the text's order.
#[uniffi::export]
pub fn merge_cursors(cursors: Vec<TextSpan>) -> Vec<TextSpan> { super::merged(&spans(&cursors)).into_iter().map(Into::into).collect() }

/// Writes date stamps as text, brackets included, in the format chosen in settings and the device's zone.
#[uniffi::export(with_foreign)]
pub trait StampWriter: Send + Sync {
    /// `kind` is `now` or `today`, `date` as a note has it.
    fn text(&self, kind: String, date: String) -> String;
}

/// The note in `file` as a Markdown text file (specs/features/export.md). Links to other notes have to have their titles.
#[uniffi::export]
pub fn note_markdown(file: String, widget_char: String, stamps: Arc<dyn StampWriter>) -> Result<String, CoreError> {
    let note = crate::note::load(&file).map_err(|e| CoreError::NotANote(e.0))?;
    let string = |o: &serde_json::Map<String, Json>, key: &str| o.get(key).and_then(Json::as_str).unwrap_or("").to_string();
    Ok(super::markdown::export(&Content::from_note(note.clone()), &super::markdown::MarkdownOptions {
        note_id: string(&note, "id"), widget_char: widget_char.chars().next().unwrap_or(';'),
        stamp_text: &|stamp| stamps.text(string(stamp, "kind"), string(stamp, "date")), note_title: &|_| None,
    }))
}

/// Math's operations for `query`: what each puts in, with `□` for each number, and its name.
#[uniffi::export]
pub fn math_operations(query: String) -> Vec<ListRow> { super::operations(&query).into_iter().map(|(t, n)| ListRow { title: t.into(), detail: n.into() }).collect() }

/// A note open for editing: the core holds its content, and the front end applies what each input changes.
#[derive(uniffi::Object)]
pub struct NoteEditor {
    editor: Mutex<Editor>,
    /// An editor the library opened (`NoteLibrary::open`): what each call does is written into its note's documents.
    bound: Option<Bound>,
    /// The editor of a checklist widget's list (`checklist_editor`): what it needs besides `editor`.
    list: Option<Mutex<super::ChecklistEditor>>,
}

/// What ties an editor to its note in the library: each call's edits go into the note's documents (`write`). Public for
/// a front end in Rust, which holds its own `Editor`.
pub struct Bound {
    library: std::sync::Weak<crate::library::NoteLibrary>,
    id: String,
    /// Kept by the library's writer thread, which writes the edits in turn (`NoteLibrary::enqueue`).
    text: Arc<Mutex<Written>>,
    /// The last job handed to the writer thread, by number, and the edits it's to write: none once it's started.
    waiting: Mutex<(u64, Waiting)>,
}

/// Edits to write, in order, each with the editor's content after it if it changed other than by changes.
type Waiting = Arc<Mutex<Option<Vec<(super::Journal, Option<Content>)>>>>;

/// What the writer thread knows of a library's editor.
struct Written {
    /// The editor's text as the documents have it, which the next changes are made from, and where it is in them.
    text: Vec<u16>,
    heads: crate::sync::Heads,
    /// The editor's content, kept up by making its changes to it here, so the keystroke needn't copy the note.
    mirror: Content,
    /// What's been done to `text` since that isn't in the documents: only an edit that couldn't be written, for the
    /// next to write with its own.
    unwritten: super::Journal,
}

impl Bound {
    /// The library's note `id`, open for editing with `settings`, and what ties the editor to it.
    pub fn open(library: &Arc<crate::library::NoteLibrary>, id: String, settings: Settings) -> Result<(Editor, Bound), CoreError> {
        let note = library.note(id.clone()).ok_or_else(|| CoreError::NotANote(format!("no note {id}")))?;
        let note = crate::note::load(&note).map_err(|e| CoreError::NotANote(e.0))?;
        let editor = Editor::new(Content::from_note(note), settings);
        library.opened(&id);
        let heads = library.heads(&id).unwrap_or_default();
        let text = Arc::new(Mutex::new(Written { text: editor.content.text.clone(), heads, mirror: editor.content.clone(), unwritten: Default::default() }));
        let bound = Bound { library: Arc::downgrade(library), id, text, waiting: Default::default() };
        Ok((editor, bound))
    }

    /// Takes in what's come into the note's documents from elsewhere since the editor last did (`NoteEditor::catch_up`).
    pub fn catch_up(&self, ed: &mut Editor, selection: &[Span], table: Option<(usize, &[super::CellCursor])>) -> Result<super::Edit, CoreError> {
        let library = self.library.upgrade().ok_or_else(|| CoreError::NotANote("the library's gone".into()))?;
        let base = self.written().unwrap_or_default();
        let (note, heads, edits) = library.since(&self.id, &base).ok_or_else(|| CoreError::NotANote(format!("no note {}", self.id)))?;
        let edit = ed.receive_with(note, edits.as_deref(), selection, table);
        self.caught_up(ed, Some(heads));
        self.write(ed);
        Ok(edit)
    }

    /// What the call did, handed to the library's writer thread: the keystroke doesn't wait for Automerge, or copy
    /// the note (unless it changed other than by changes, which is rare). Edits made while the writer is busy are
    /// written together, so it can't fall behind the typing: what's waiting is lost if the app is killed, and opening
    /// a note waits for it.
    pub fn write(&self, ed: &mut Editor) {
        let journal = ed.take_journal();
        if !journal.changed { return; }
        let Some(library) = self.library.upgrade() else { return };
        let whole = (journal.whole || journal.changes.is_empty()).then(|| ed.content.clone());
        let (state, id, weak) = (self.text.clone(), self.id.clone(), self.library.clone());
        let mut waiting = self.waiting.lock().unwrap();
        // With the job before still waiting and nothing after it (a save has to stay between the edits around it).
        if waiting.0 == library.last_job() && let Some(edits) = waiting.1.lock().unwrap().as_mut() {
            edits.push((journal, whole));
            return;
        }
        let edits: Waiting = Arc::new(Mutex::new(Some(vec![(journal, whole)])));
        waiting.1 = edits.clone();
        waiting.0 = library.enqueue(Box::new(move || {
            let edits = edits.lock().unwrap().take().unwrap_or_default();
            let Some(library) = weak.upgrade() else { return };
            let mut w = state.lock().unwrap();
            for (journal, whole) in edits {
                match whole {
                    Some(content) => w.mirror = content,
                    None => for c in &journal.changes { w.mirror.apply(c); },
                }
                w.unwritten.changes.extend(journal.changes);
                w.unwritten.whole |= journal.whole;
            }
            let edited = w.mirror.to_note();
            if let Some(heads) = library.write_edit(&id, &w.text, &w.heads, &w.unwritten, edited) {
                w.text = w.mirror.text.clone();
                w.heads = heads;
                w.unwritten = Default::default();
            }
        }));
    }

    /// Where the editor's text is in the documents, once everything it did is written.
    fn written(&self) -> Option<crate::sync::Heads> {
        self.library.upgrade()?.flush();
        Some(self.text.lock().unwrap().heads.clone())
    }

    /// The editor took in the note as the library has it at `heads` (now, if none).
    pub fn caught_up(&self, ed: &Editor, heads: Option<crate::sync::Heads>) {
        let Some(library) = self.library.upgrade() else { return };
        let Some(heads) = heads.or_else(|| library.heads(&self.id)) else { return };
        *self.text.lock().unwrap() = Written { text: ed.content.text.clone(), heads, mirror: ed.content.clone(), unwritten: Default::default() };
    }
}

impl Drop for Bound {
    fn drop(&mut self) { if let Some(library) = self.library.upgrade() { library.closed(&self.id); } }
}

/// The editor, for one call; what the call did goes into the note's documents when it's done.
struct Editing<'a> {
    ed: std::sync::MutexGuard<'a, Editor>,
    bound: Option<&'a Bound>,
}

impl std::ops::Deref for Editing<'_> { type Target = Editor; fn deref(&self) -> &Editor { &self.ed } }
impl std::ops::DerefMut for Editing<'_> { fn deref_mut(&mut self) -> &mut Editor { &mut self.ed } }
impl Drop for Editing<'_> {
    fn drop(&mut self) { if let Some(b) = self.bound { b.write(&mut self.ed); } }
}

impl NoteEditor {
    /// Where a library's editor's text is in its note's documents.
    pub(crate) fn base(&self) -> Option<crate::sync::Heads> { self.bound.as_ref()?.written() }

    fn ed(&self) -> Editing<'_> { Editing { ed: self.editor.lock().unwrap(), bound: self.bound.as_ref() } }

    /// An editor of the library's note `id`, whose edits go into the note's documents.
    pub(crate) fn bound(library: &Arc<crate::library::NoteLibrary>, id: String, settings: EditSettings) -> Result<Arc<Self>, CoreError> {
        let (editor, bound) = Bound::open(library, id, settings.into())?;
        Ok(Arc::new(NoteEditor { editor: Mutex::new(editor), bound: Some(bound), list: None }))
    }
}

#[uniffi::export]
impl NoteEditor {
    /// The note in `file` (its file's JSON, any format version), open for editing.
    #[uniffi::constructor]
    pub fn new(file: String, settings: EditSettings) -> Result<Arc<Self>, CoreError> {
        let note = crate::note::load(&file).map_err(|e| CoreError::NotANote(e.0))?;
        let editor = Editor::new(Content::from_note(note), settings.into());
        Ok(Arc::new(NoteEditor { editor: Mutex::new(editor), bound: None, list: None }))
    }

    pub fn input(&self, input: EditInput, selection: Vec<TextSpan>) -> EditResult {
        self.ed().input(input.into(), &spans(&selection)).into()
    }

    pub fn undo(&self) -> EditResult { self.ed().undo().into() }
    pub fn redo(&self) -> EditResult { self.ed().redo().into() }
    pub fn can_undo(&self) -> bool { self.ed().can_undo() }
    pub fn can_redo(&self) -> bool { self.ed().can_redo() }
    /// Makes the note what `file` is: this note as it now is, with changes from elsewhere in it (and everything done
    /// here: save first). Undo still takes back only what was done here. With `table`, the one at that place and the
    /// cursors in its cells, gives where those go in `cells` (none: their cells are gone), the selection then at the
    /// table. While an input method is composing, wait until it's done.
    pub fn receive(&self, file: String, selection: Vec<TextSpan>, table: Option<u32>, cells: Vec<CellCaret>) -> Result<EditResult, CoreError> {
        let note = crate::note::load(&file).map_err(|e| CoreError::NotANote(e.0))?;
        let cells = core_carets(&cells);
        let mut ed = self.ed();
        let edit = ed.receive(note, &spans(&selection), table.map(|at| (at as usize, &cells[..])));
        // A library's editor takes changes from elsewhere with `catch_up`, which knows exactly what it has. Given one
        // here, `file` is taken as the library's note as it is now.
        if let Some(b) = &self.bound { b.caught_up(&ed, None); }
        Ok(edit.into())
    }
    /// For an editor the library opened: takes in what's come into the note's documents from elsewhere since it last
    /// did, placed exactly as it was made, as `receive` does otherwise. The library says when (`LibraryHost::changed`).
    pub fn catch_up(&self, selection: Vec<TextSpan>, table: Option<u32>, cells: Vec<CellCaret>) -> Result<EditResult, CoreError> {
        let b = self.bound.as_ref().ok_or_else(|| CoreError::NotANote("not the library's editor".into()))?;
        let cells = core_carets(&cells);
        let mut ed = self.editor.lock().unwrap();
        Ok(b.catch_up(&mut ed, &spans(&selection), table.map(|at| (at as usize, &cells[..])))?.into())
    }
    /// Takes in an edit the text view made itself: the `length` characters at `location` are now what the note `with`
    /// holds (its text, formatting and objects), and the lines from the one holding `location` on have the data `lines`.
    /// `cells`: the cursors in a table's cells, before and after. `settle` gives what follows from it.
    pub fn record(&self, location: u32, length: u32, with: String, lines: Vec<LineInfo>, before: Vec<TextSpan>, after: Vec<TextSpan>,
                  how: RecordedEdit, cells_before: Vec<CellCaret>, cells_after: Vec<CellCaret>) {
        let mut change = change_from(location, length, &with, lines);
        let cells = (!cells_after.is_empty()).then(|| (core_carets(&cells_before), core_carets(&cells_after)));
        let how = match how { RecordedEdit::Step => Recorded::Step, RecordedEdit::Joined => Recorded::Joined, RecordedEdit::Unrecorded => Recorded::Unrecorded };
        let mut ed = self.ed();
        kept_unknown(&ed.content, &mut change);
        ed.record(change, &spans(&before), &spans(&after), how, cells);
    }
    /// What follows from the edits recorded since the last input, to apply, once the selection is at `after`.
    pub fn settle(&self, after: Vec<TextSpan>) -> EditResult { self.ed().settle(&spans(&after)).into() }
    pub fn forget_undo(&self) { self.ed().forget_undo() }
    /// Starts again with the text, formatting and objects of the note `with` and its lines' data, with nothing to undo.
    /// A library's editor given its note's own text takes the note as the library has it, which a front end's copy may
    /// not hold all of (keys it doesn't know), and writes nothing; given other text, it takes `with` and writes it.
    pub fn load(&self, with: String, lines: Vec<LineInfo>) {
        let given = change_from(0, 0, &with, lines);
        if let Some(b) = &self.bound && let Some(library) = b.library.upgrade() && let Some(note) = library.note(b.id.clone())
            && let Ok(note) = crate::note::load(&note) {
            let c = Content::from_note(note);
            if c.text == given.text {
                let all = c.fragment(Span::new(0, c.text.len()));
                let mut ed = self.editor.lock().unwrap();
                ed.load(&Change { at: 0, removed: 0, text: all.text, marks: all.marks, objects: all.objects, lines: c.lines.clone() });
                ed.take_journal();
                b.caught_up(&ed, None);
                return;
            }
        }
        self.ed().load(&given);
    }
    pub fn undo_count(&self) -> u32 { self.ed().undo_count() as u32 }
    /// Ends the run of typing or deleting, so the next input is undone on its own.
    pub fn break_run(&self) { self.ed().break_run() }
    /// The formatting a caret at `at` types with.
    pub fn typing_kinds(&self, at: u32) -> Vec<String> { self.ed().typing_kinds(at as usize) }
    /// The text style of the line holding `at`, as `SetTextStyle` names them.
    pub fn text_style(&self, at: u32) -> String { self.ed().text_style(at as usize) }
    /// What a list could complete at a caret at `at`: `widgets`, `stamps`, `operations` (math's), `variables` or `tags`, what a choice replaces, and what's
    /// typed after the character or `#`.
    pub fn completion(&self, at: u32) -> Option<CompletionInfo> {
        let c = self.ed().completion(at as usize)?;
        Some(CompletionInfo { kind: c.kind.name().into(), range: c.range.into(), query: c.query })
    }
    /// The widget list's rows for `query`: (the name offered, its own name).
    pub fn macros(&self, query: String, stamps_only: bool) -> Vec<WidgetAlias> {
        self.ed().macros(&query, stamps_only).into_iter().map(|(alias, name)| WidgetAlias { alias, name }).collect()
    }
    /// The rows for `variables` at a caret at `at` (each name, which chooses it, and its value).
    pub fn variables(&self, at: u32) -> Vec<ListRow> {
        self.ed().variables(at as usize).into_iter().map(|(title, detail)| ListRow { title, detail }).collect()
    }
    /// Whether `InsertOperation` can put one in place of `selection`.
    pub fn takes_operation(&self, selection: TextSpan) -> bool { self.ed().takes_operation(spans(&[selection])[0]) }
    /// Where the variable whose name is selected where it's set is set and used, `selection` first; empty when that's not
    /// what's selected. A cursor at each renames it.
    pub fn variable_uses(&self, selection: TextSpan) -> Vec<TextSpan> {
        self.ed().variable_uses(spans(&[selection])[0]).into_iter().map(Into::into).collect()
    }
    /// What math draws: its answers, and the numbers, names and empty boxes it outlines.
    pub fn math(&self) -> MathInfo {
        let m = self.ed().math();
        MathInfo {
            answers: m.answers.into_iter().map(|a| MathAnswer { location: a.location as u32, error: a.text == "err", text: a.text }).collect(),
            terms: m.terms.into_iter().map(|t| t.range.into()).collect(),
        }
    }
    pub fn tag_names(&self) -> Vec<String> { self.ed().tag_names() }
    pub fn set_settings(&self, settings: EditSettings) { self.ed().settings = settings.into(); }

    /// The note as its file, to save.
    pub fn file(&self) -> String { crate::note::save(&self.ed().content.to_note()) }

    /// Everything the front end shows, as one change from an empty note: what it applies to start.
    pub fn whole(&self) -> TextChange {
        whole(&self.ed().content)
    }

    /// Text from another app (as `PasteRich` takes it) as the note it's pasted as, its first line as `first_line` says.
    pub fn imported(&self, note: String, first_line: FirstLine) -> String {
        let first_line = match first_line {
            FirstLine::Convert => super::markdown::FirstLine::Convert,
            FirstLine::Strip => super::markdown::FirstLine::Strip,
            FirstLine::Untouched => super::markdown::FirstLine::Keep,
        };
        Json::Object(self.ed().imported_rich(object(&note).unwrap_or_default(), first_line).to_note()).to_string()
    }

    /// Where the note's tables are.
    pub fn tables(&self) -> Vec<u32> { self.ed().tables().into_iter().map(|at| at as u32).collect() }
    pub fn table(&self, at: u32) -> Option<TableInfo> {
        let t = self.ed().table(at as usize)?;
        let sizes = |s: &[Json]| s.iter().map(Json::as_f64).collect();
        Some(TableInfo {
            cells: t.cells.iter().map(|r| r.iter().map(|c| CellInfo { whole: whole(&c.content()), image: json(&c.image) }).collect()).collect(),
            widths: sizes(&t.widths), heights: sizes(&t.heights), frozen_rows: t.frozen_rows as u32, frozen_columns: t.frozen_columns as u32,
        })
    }
    /// An editor of its own for a cell's text, put back with `set_cell` after each edit.
    pub fn cell_editor(&self, at: u32, row: u32, column: u32) -> Option<Arc<NoteEditor>> {
        let cell = self.ed().cell_editor(at as usize, row as usize, column as usize)?;
        Some(Arc::new(NoteEditor { editor: Mutex::new(cell), bound: None, list: None }))
    }
    /// Puts a cell back from its editor. A run of these is one undo step, until `break_run`.
    pub fn set_cell(&self, at: u32, row: u32, column: u32, cell: Arc<NoteEditor>, selection: Vec<TextSpan>) -> EditResult {
        let cell = cell.editor.lock().unwrap().content.to_note();
        self.change_table(at, TableOp::SetCell { row: row as usize, column: column as usize, cell }, selection)
    }
    pub fn edit_table(&self, at: u32, edit: TableEdit, selection: Vec<TextSpan>) -> EditResult { self.change_table(at, edit.into(), selection) }
    /// Does `input` (formatting, a text style, checking) to all of each cell's text.
    pub fn format_cells(&self, at: u32, range: CellArea, input: EditInput, selection: Vec<TextSpan>) -> EditResult {
        self.change_table(at, TableOp::Format { range: range.into(), input: Box::new(input.into()) }, selection)
    }
    /// Drops the empty rows and columns at a table's edges, up to the ones given (where the cursor is), as no undo step.
    pub fn prune_table(&self, at: u32, keep_row: Option<u32>, keep_column: Option<u32>) -> EditResult {
        self.ed().prune_table(at as usize, keep_row.map(|k| k as usize), keep_column.map(|k| k as usize)).into()
    }
    /// What a list could complete at a caret in a cell, and its rows (as `completion` and `macros` give a note's).
    pub fn cell_completion(&self, at: u32, cursor: CellCaret) -> Option<CellCompletion> {
        let cell = self.cell_editor(at, cursor.row, cursor.column)?;
        let info = cell.completion(cursor.span.location)?;
        Some(CellCompletion { rows: cell.macros(info.query.clone(), info.kind == "stamps"), info })
    }
    pub fn cell_cursors(&self, at: u32, cursors: Vec<CellCaret>) -> Option<Arc<CellCursorsEditor>> {
        let many = self.ed().cell_cursors(at as usize, &core_carets(&cursors))?;
        Some(Arc::new(CellCursorsEditor(Mutex::new(many))))
    }
    /// Does `input` at every one of `cursors` (the main one first).
    pub fn input_at_cells(&self, many: Arc<CellCursorsEditor>, input: EditInput, cursors: Vec<CellCaret>, selection: Vec<TextSpan>) -> CellsEdit {
        let mut many = many.0.lock().unwrap();
        let (edit, after) = self.ed().input_at_cells(&mut many, input.into(), &core_carets(&cursors), &spans(&selection));
        CellsEdit { edit: edit.into(), cursors: after.iter().map(caret).collect() }
    }
    /// Where the note's checklist widgets are.
    pub fn checklists(&self) -> Vec<u32> { self.ed().checklists().into_iter().map(|at| at as u32).collect() }
    /// An editor for the list of the checklist widget at `at`, holding the lines that show (those not in Done). It's
    /// read as any other; what's done in it goes through this note's `input_at_checklist` and `record_at_checklist`.
    pub fn checklist_editor(&self, at: u32) -> Option<Arc<NoteEditor>> {
        let mut list = self.ed().checklist_editor(at as usize)?;
        let mut editor = Editor::new(Content::plain(""), Settings::default());
        list.swap(&mut editor);
        Some(Arc::new(NoteEditor { editor: Mutex::new(editor), bound: None, list: Some(Mutex::new(list)) }))
    }
    /// Does `input` at every one of `cursors` (the main one first) in a widget's list.
    pub fn input_at_checklist(&self, list: Arc<NoteEditor>, input: EditInput, cursors: Vec<TextSpan>) -> ListEdit {
        list.with_list(|w| self.ed().input_at_checklist(w, input.into(), &spans(&cursors))).unwrap_or_default().into()
    }
    /// Takes in an edit the list's view made itself, as `record` does.
    #[allow(clippy::too_many_arguments)]
    pub fn record_at_checklist(&self, list: Arc<NoteEditor>, location: u32, length: u32, with: String, lines: Vec<LineInfo>,
                               before: Vec<TextSpan>, after: Vec<TextSpan>, how: RecordedEdit) -> ListEdit {
        let change = change_from(location, length, &with, lines);
        let how = match how { RecordedEdit::Step => Recorded::Step, RecordedEdit::Joined => Recorded::Joined, RecordedEdit::Unrecorded => Recorded::Unrecorded };
        list.with_list(|w| self.ed().record_at_checklist(w, change, &spans(&before), &spans(&after), how)).unwrap_or_default().into()
    }
    /// Brings a list's editor up to date with its widget, now at `at`, after the note changed some other way (undo, another
    /// device, Done's buttons), giving the changes to its view. None: there's no checklist widget there.
    pub fn refresh_checklist(&self, list: Arc<NoteEditor>, at: u32, selection: Vec<TextSpan>) -> Option<EditResult> {
        list.with_list(|w| w.refresh(&self.ed(), at as usize, &spans(&selection)))?.map(Into::into)
    }
    /// A selection as it is in this list: from one item to another, both and every line between, whole.
    pub fn list_selection(&self, selection: TextSpan) -> TextSpan {
        self.with_list(|w| w.selection(spans(&[selection.clone()])[0]).into()).unwrap_or(selection)
    }
    /// What the Done of the checklist widget at `at` shows.
    pub fn done_rows(&self, at: u32) -> Option<DoneInfo> {
        let d = self.ed().done_rows(at as usize)?;
        Some(DoneInfo {
            whole: whole(&Content::from_note(d.note)),
            rows: d.lines.into_iter().map(|(line, context)| DoneRow { line: line as u32, context }).collect(),
        })
    }
    /// The cells as a table of their own (its JSON), for the clipboard.
    pub fn cells_json(&self, at: u32, range: CellArea) -> Option<String> {
        Some(Json::Object(self.ed().table(at as usize)?.part(range.into()).to_json()).to_string())
    }
    /// What's pasted (Goby's own format, or with `rich` text from another app, as `PasteRich` takes it) as cells for
    /// `TableEdit::Paste`; none when it goes into one cell.
    pub fn pasted_cells(&self, note: String, rich: bool) -> Option<String> {
        self.ed().pasted_cells(object(&note)?, rich).map(|t| Json::Object(t).to_string())
    }
    /// What's on the clipboard (Goby's own format and its text) as cells for `TableEdit::Paste`; none when it goes
    /// into one cell, through its own editor.
    pub fn clipboard_cells(&self, note: Option<String>, text: String) -> Option<String> {
        self.ed().clipboard_cells(note.and_then(|n| object(&n)), &text).map(|t| Json::Object(t).to_string())
    }
}

/// A front end may not hold all of a line's style (keys it doesn't know, format/NoteFormat.md, "Unknown data"): a line
/// it says has the style it had keeps the keys the format doesn't define that the front end left out, since it can't
/// mean to remove what it doesn't know of. (Lines are matched from the one the change starts on.)
fn kept_unknown(content: &Content, change: &mut Change) {
    let first = content.line_of(change.at);
    for (k, line) in change.lines.iter_mut().enumerate() {
        let (Some(new), Some(Some(old))) = (line.style.as_mut(), content.lines.get(first + k).map(|l| l.style.as_ref())) else { continue };
        if new.get("style") != old.get("style") { continue; }
        // Not the format's own keys, which every app knows and may take away (a numbered item back to `start`'s default).
        const DEFINED: [&str; 7] = ["line", "style", "level", "checked", "id", "start", "format"];
        for (key, value) in old {
            if !DEFINED.contains(&key.as_str()) && !new.contains_key(key) { new.insert(key.clone(), value.clone()); }
        }
    }
}

/// Changes from the parts a front end has them in (`record`).
fn change_from(location: u32, length: u32, with: &str, lines: Vec<LineInfo>) -> Change {
    let c = Content::from_note(object(with).unwrap_or_default());
    let all = c.fragment(Span::new(0, c.text.len()));
    let data = |json: Option<String>| json.and_then(|j| object(&j)).map(|mut o| { o.remove("line"); o });
    let mut lines: Vec<LineData> = lines.into_iter().map(|l| LineData { style: data(l.style), anchor: data(l.anchor), folded: l.folded }).collect();
    lines.resize(all.text.iter().filter(|c| **c == super::content::NEWLINE).count() + 1, LineData::default());
    Change { at: location as usize, removed: length as usize, text: all.text, marks: all.marks, objects: all.objects, lines }
}

impl NoteEditor {
    /// Runs `f` on a list's editor, whole. None: this isn't one.
    fn with_list<T>(&self, f: impl FnOnce(&mut super::ChecklistEditor) -> T) -> Option<T> {
        let mut w = self.list.as_ref()?.lock().unwrap();
        let mut ed = self.editor.lock().unwrap();
        w.swap(&mut ed);
        let out = f(&mut w);
        w.swap(&mut ed);
        Some(out)
    }

    fn change_table(&self, at: u32, op: TableOp, selection: Vec<TextSpan>) -> EditResult {
        self.ed().input(Input::Table { at: at as usize, op }, &spans(&selection)).into()
    }
}

fn number_format(f: &serde_json::Map<String, Json>) -> NumberFormat {
    let string = |key: &str, or: &str| f.get(key).and_then(Json::as_str).unwrap_or(or).to_string();
    NumberFormat {
        style: string("style", "numbers"), punctuation: string("punctuation", "period"), background: f.get("background").and_then(Json::as_bool).unwrap_or(true),
        background_color: f.get("backgroundColor").and_then(Json::as_i64).map(|v| v as i32),
    }
}
/// A line's style, as numbers are counted from it.
fn paragraph(c: &Content, k: usize) -> Option<crate::open_note::ParagraphStyle> {
    use crate::open_note::{NumberingOptions, ParagraphStyle};
    let style = c.lines[k].style.as_ref()?;
    let numbering = style.get("start").and_then(Json::as_str).map(|start| NumberingOptions { start: start.into(), format: style.get("format").and_then(Json::as_object).map(number_format) });
    let ends_lists = c.objects.get(&c.content_start(k)).is_some_and(|o| o.list == "widgets" && o.json.get("kind").and_then(Json::as_str) == Some("end"));
    Some(ParagraphStyle { location: c.start(k) as u32, style: c.lines[k].name().into(), level: c.lines[k].heading() as u32, numbering, ends_lists })
}
fn counted(c: &Content) -> Arc<crate::open_note::OpenNote> {
    let text: Vec<u16> = c.text.iter().map(|ch| if *ch == 0x2028 { 0x20 } else { *ch }).collect();
    crate::open_note::OpenNote::new(String::from_utf16_lossy(&text), (0..c.line_count()).filter_map(|k| paragraph(c, k)).collect())
}
/// The style of the numbered line starting at `at`, made to carry on from the list above (`on`) or start over: as it does
/// by itself where that's enough, or told to. None: it isn't a numbered line, or there's nothing to carry on from.
pub fn continued(ed: &Editor, at: usize, on: bool) -> Option<Note> {
    let c = &ed.content;
    let k = c.line_of(at);
    let mut style = c.lines[k].style.clone().filter(|_| c.lines[k].name() == "numbered")?;
    style.insert("start".into(), "auto".into());
    let mut line = paragraph(c, k)?;
    line.numbering = Some(crate::open_note::NumberingOptions { start: "auto".into(), format: None });
    let item = counted(c).numbering(Vec::new(), vec![line]).into_iter().find(|n| n.location as usize == c.start(k))?;
    if on && !item.can_resume { return None; }
    if item.continues != on { style.insert("start".into(), if on { "resume" } else { "restart" }.into()); }
    Some(style)
}

/// What a view draws beside the text, after each change, for a front end in Rust. (Swift and Kotlin ask an `OpenNote` of their own.)
/// `shown`: what a chip says, for a heading with one in it.
pub fn structure(ed: &Editor, shown: &dyn Fn(&Placed) -> String) -> NoteStructure {
    use crate::open_note::{TableCells, WidgetInput};
    let c = &ed.content;
    let folds = ed.fold_sections();
    let mut out = NoteStructure {
        foldable: ed.foldable_lines().into_iter().map(|k| c.start(k) as u32).collect(),
        folded: folds.iter().map(|f| FoldedLine { location: c.start(f.line) as u32, hidden: f.hidden.into() }).collect(),
        numbers: Vec::new(), widgets: Vec::new(), headings: Vec::new(), summed: Vec::new(), summed_inside: Vec::new(),
    };
    let numbered = c.lines.iter().any(|l| l.name() == "numbered");
    let widgets: Vec<WidgetInput> = c.objects.iter().filter(|(_, o)| o.list == "widgets")
        .map(|(at, o)| WidgetInput { location: *at as u32, json: Json::Object(o.json.clone()).to_string(), done_folded: c.lines[c.line_of(*at)].folded }).collect();
    if !numbered && widgets.is_empty() { return out; }
    let note = counted(c);
    if numbered { out.numbers = note.numbering(ed.settings.numbered_formats.iter().map(number_format).collect(), Vec::new()); }
    if !widgets.is_empty() {
        let tables = ed.tables().into_iter().filter_map(|at| Some((at, ed.table(at)?))).map(|(at, t)| TableCells {
            location: at as u32,
            cells: t.cells.iter().map(|r| r.iter().map(|c| String::from_utf16_lossy(&c.text.text)).collect()).collect(),
            headings: t.cells.iter().enumerate().flat_map(|(r, row)| row.iter().enumerate()
                .filter(|(_, c)| c.style.as_ref().and_then(|s| s.get("style")).and_then(Json::as_str) == Some("heading"))
                .map(move |(c, _)| crate::table_paste::CellSpot { row: r as u32, column: c as u32 })).collect(),
        }).collect();
        let hidden = folds.iter().map(|f| f.hidden.into()).collect();
        let objects = c.objects.iter().filter(|(at, _)| c.lines[c.line_of(**at)].heading() > 0)
            .map(|(at, o)| crate::open_note::ObjectText { location: *at as u32, text: shown(o) }).collect();
        let all = note.widgets(widgets, tables, hidden, objects);
        (out.widgets, out.headings, out.summed, out.summed_inside) = (all.displays, all.headings, all.highlights, all.table_highlights);
    }
    out
}

fn whole(c: &Content) -> TextChange {
    let all = c.fragment(Span::new(0, c.text.len()));
    (&Change { at: 0, removed: 0, text: all.text, marks: all.marks, objects: all.objects, lines: c.lines.clone() }).into()
}

fn object(json: &str) -> Option<serde_json::Map<String, Json>> { serde_json::from_str::<Json>(json).ok()?.as_object().cloned() }

impl From<CellArea> for CellRange {
    fn from(a: CellArea) -> Self { CellRange { rows: (a.top as usize, a.bottom as usize), columns: (a.left as usize, a.right as usize) } }
}

impl From<TableEdit> for TableOp {
    fn from(e: TableEdit) -> Self {
        let n = |v: u32| v as usize;
        match e {
            TableEdit::InsertRow { at } => TableOp::InsertRow { at: n(at) },
            TableEdit::InsertColumn { at } => TableOp::InsertColumn { at: n(at) },
            TableEdit::RemoveRows { first, last } => TableOp::RemoveRows { first: n(first), last: n(last) },
            TableEdit::RemoveColumns { first, last } => TableOp::RemoveColumns { first: n(first), last: n(last) },
            TableEdit::MoveRow { from, to } => TableOp::MoveRow { from: n(from), to: n(to) },
            TableEdit::MoveColumn { from, to } => TableOp::MoveColumn { from: n(from), to: n(to) },
            TableEdit::SetWidths { first, last, size } => TableOp::SetWidths { first: n(first), last: n(last), size },
            TableEdit::SetHeights { first, last, size } => TableOp::SetHeights { first: n(first), last: n(last), size },
            TableEdit::FreezeRows { count } => TableOp::FreezeRows { count: n(count) },
            TableEdit::FreezeColumns { count } => TableOp::FreezeColumns { count: n(count) },
            TableEdit::Clear { range } => TableOp::Clear { range: range.into() },
            TableEdit::Paste { row, column, cells } => TableOp::Paste { row: n(row), column: n(column), table: Table::from_json(&object(&cells).unwrap_or_default()).to_json() },
        }
    }
}

fn spans(selection: &[TextSpan]) -> Vec<Span> { selection.iter().map(|s| Span::new(s.location as usize, s.length as usize)).collect() }

fn utf16_char(s: &str) -> Option<u16> { let mut u = s.encode_utf16(); let c = u.next()?; u.next().is_none().then_some(c) }

impl From<EditSettings> for Settings {
    fn from(s: EditSettings) -> Self {
        let smart = s.smart_quotes.and_then(|q| {
            let q: Vec<u16> = q.iter().map(|c| utf16_char(c)).collect::<Option<_>>()?;
            (q.len() == 4).then(|| SmartQuotes { double: (q[0], q[1]), single: (q[2], q[3]) })
        });
        let format = |f: NumberFormat| {
            let mut o = serde_json::Map::new();
            o.insert("style".into(), f.style.into());
            o.insert("punctuation".into(), f.punctuation.into());
            o.insert("background".into(), f.background.into());
            if let Some(c) = f.background_color { o.insert("backgroundColor".into(), c.into()); }
            o
        };
        let defaults = Settings::default();
        Settings {
            auto_pairs: s.auto_pairs.iter().filter_map(|c| utf16_char(c)).collect(),
            smart_quotes: smart,
            tab_types_tab: s.tab_types_tab,
            numbered_formats: if s.numbered_formats.is_empty() { defaults.numbered_formats } else { s.numbered_formats.into_iter().map(format).collect() },
            widget_char: utf16_char(&s.widget_char).unwrap_or(defaults.widget_char),
            widget_aliases: s.widget_aliases.into_iter().map(|a| (a.alias.to_lowercase(), a.name)).collect(),
            utc_offset_minutes: 0,
            auto_checklist_widgets: s.auto_checklist_widgets,
        }
    }
}

impl From<EditInput> for Input {
    fn from(i: EditInput) -> Self {
        match i {
            EditInput::Type { text, kinds } => Input::Type { text, kinds },
            EditInput::Return => Input::Return,
            EditInput::LineBreak => Input::LineBreak,
            EditInput::Tab => Input::Tab,
            EditInput::Backtab => Input::Backtab,
            EditInput::Backspace => Input::Backspace,
            EditInput::Delete => Input::Delete,
            EditInput::DeleteSelection => Input::DeleteSelection,
            EditInput::Indent => Input::Indent,
            EditInput::Outdent => Input::Outdent,
            EditInput::MoveLinesUp => Input::MoveLinesUp,
            EditInput::MoveLinesDown => Input::MoveLinesDown,
            EditInput::DeleteLines => Input::DeleteLines,
            EditInput::DeleteWordBackward => Input::DeleteWordBackward,
            EditInput::DeleteWordForward => Input::DeleteWordForward,
            EditInput::ToggleFormat { kind } => Input::ToggleFormat(kind),
            EditInput::ClearFormatting => Input::ClearFormatting,
            EditInput::ToggleCode => Input::ToggleCode,
            EditInput::ToggleCodeBlock => Input::ToggleCodeBlock,
            EditInput::SetHeading { level } => Input::SetHeading(level as usize),
            EditInput::ToggleList { kind } => Input::ToggleList(kind),
            EditInput::SetTextStyle { style } => Input::SetTextStyle(style),
            EditInput::ToggleChecked { nested, at } => Input::ToggleChecked { nested, at: at.map(|a| a as usize) },
            EditInput::ToggleFold { recursive } => Input::ToggleFold { recursive },
            EditInput::Reveal => Input::Reveal,
            EditInput::Complete { name } => Input::Complete { name },
            EditInput::InsertOperation { name } => Input::InsertOperation { name },
            EditInput::Paste { text, plain } => Input::Paste { text, plain },
            EditInput::MakeChecklist => Input::MakeChecklist,
            EditInput::DissolveChecklist { at } => Input::DissolveChecklist { at: at as usize },
            EditInput::ToggleChecklistItem { at, line } => Input::Checklist { at: at as usize, op: ChecklistOp::Toggle { line: line as usize } },
            EditInput::DeleteChecklistItem { at, line } => Input::Checklist { at: at as usize, op: ChecklistOp::Delete { line: line as usize } },
            EditInput::UncheckChecklistDone { at } => Input::Checklist { at: at as usize, op: ChecklistOp::UncheckDone },
            EditInput::SetChecklistDone { at, on } => Input::Checklist { at: at as usize, op: ChecklistOp::SetDone { on } },
            EditInput::DeleteChecklistDone { at } => Input::Checklist { at: at as usize, op: ChecklistOp::DeleteDone },
            EditInput::PasteRich { note, plain } => Input::PasteRich { note: object(&note).unwrap_or_default(), plain: plain.and_then(|p| object(&p)) },
            EditInput::PasteNote { note } => Input::PasteNote {
                note: serde_json::from_str::<Json>(&note).ok().and_then(|j| j.as_object().cloned()).unwrap_or_default(),
            },
            EditInput::InsertObject { list, json } => Input::InsertObject {
                list, json: serde_json::from_str::<Json>(&json).ok().and_then(|j| j.as_object().cloned()).unwrap_or_default(),
            },
        }
    }
}

fn json(o: &Option<serde_json::Map<String, Json>>) -> Option<String> { o.as_ref().map(|o| Json::Object(o.clone()).to_string()) }

impl From<&Change> for TextChange {
    fn from(c: &Change) -> Self {
        TextChange {
            location: c.at as u32,
            length: c.removed as u32,
            text: String::from_utf16_lossy(&c.text),
            marks: c.marks.iter().map(|(k, s)| MarkRange { kind: k.clone(), location: s.location as u32, length: s.length as u32 }).collect(),
            objects: c.objects.iter().map(|(at, o): &(usize, Placed)| PlacedObject {
                location: *at as u32, list: o.list.clone(), json: Json::Object(o.json.clone()).to_string(),
            }).collect(),
            lines: c.lines.iter().map(|l: &LineData| LineInfo { style: json(&l.style), anchor: json(&l.anchor), folded: l.folded }).collect(),
        }
    }
}

impl From<super::ChecklistEdit> for ListEdit {
    fn from(e: super::ChecklistEdit) -> Self { ListEdit { edit: e.edit.into(), list: e.list.into(), at: e.at as u32, inside: e.inside } }
}

impl From<Edit> for EditResult {
    fn from(e: Edit) -> Self {
        EditResult {
            changes: e.changes.iter().map(Into::into).collect(),
            selection: e.selection.into_iter().map(Into::into).collect(),
            cells: e.cells.iter().map(caret).collect(),
            effects: e.effects.into_iter().map(|e| match e { Effect::Beep => EditEffect::Beep }).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_checklist_widget_is_edited_through_the_ffi() {
        let settings = EditSettings { auto_pairs: vec![], smart_quotes: None, tab_types_tab: false, numbered_formats: vec![],
            widget_char: String::new(), widget_aliases: vec![], auto_checklist_widgets: true };
        let ed = NoteEditor::new(r#"{"id": "00000000-0000-4000-8000-000000000001", "formatVersion": 2, "text": ""}"#.into(), settings).unwrap();
        let caret = |at| vec![TextSpan { location: at, length: 0 }];
        let made = ed.input(EditInput::ToggleList { kind: "checklist".into() }, caret(0));
        assert_eq!((made.selection[0].location, made.cells[0].span.clone()), (0, caret(0)[0].clone()));
        let list = ed.checklist_editor(0).unwrap();
        let e = ed.input_at_checklist(list.clone(), EditInput::Type { text: "milk".into(), kinds: None }, caret(0));
        assert!(e.inside && ed.file().contains("milk") && list.file().contains("milk"));
        assert_eq!(e.list.selection, caret(4));
        assert_eq!(list.completion(4).map(|c| c.kind), None);
        ed.input(EditInput::ToggleChecklistItem { at: 0, line: 0 }, caret(0));
        assert_eq!(ed.done_rows(0).unwrap().rows, vec![DoneRow { line: 0, context: false }]);
        assert_eq!(ed.refresh_checklist(list.clone(), 0, caret(4)).unwrap().changes.len(), 1);
        assert_eq!(list.whole().text, "");
        assert!(ed.input(EditInput::DissolveChecklist { at: 0 }, caret(0)).changes[0].text == "milk");
        assert!(ed.refresh_checklist(list, 0, caret(0)).is_none());
    }

    #[test]
    fn a_note_is_edited_through_the_ffi() {
        let file = r#"{"id": "6F9619FF-8B86-D011-B42D-00C04FC964FF", "formatVersion": 2, "text": "one", "styles": [{"line": 0, "style": "bullet"}]}"#;
        let settings = EditSettings { auto_pairs: vec!["(".into()], smart_quotes: None, tab_types_tab: false, numbered_formats: vec![],
            widget_char: String::new(), widget_aliases: vec![], auto_checklist_widgets: false };
        let ed = NoteEditor::new(file.into(), settings).unwrap();
        let e = ed.input(EditInput::Return, vec![TextSpan { location: 3, length: 0 }]);
        assert_eq!(e.selection, vec![TextSpan { location: 4, length: 0 }]);
        assert_eq!(e.changes[0].text, "\n");
        assert_eq!(e.changes[0].lines[1].style.as_deref(), Some(r#"{"style":"bullet"}"#));
        assert!(ed.file().contains("\"text\" : \"one\\n\""));
        ed.undo();
        assert!(ed.file().contains("\"text\" : \"one\""));
        assert_eq!(ed.whole().lines.len(), 1);
        // Changed on another device.
        let e = ed.receive(file.replace("one", "zero one"), vec![TextSpan { location: 3, length: 0 }], None, vec![]).unwrap();
        assert_eq!((e.changes[0].text.as_str(), e.selection[0].location), ("zero ", 8));
        ed.redo();
        assert!(ed.file().contains("\"text\" : \"zero one\\n\""));
        assert!(ed.receive("{".into(), vec![], None, vec![]).is_err());
    }

    #[test]
    fn a_views_structure_comes_with_the_editor() {
        let file = r#"{"id": "6F9619FF-8B86-D011-B42D-00C04FC964FF", "formatVersion": 2, "text": "A\n\ta\nB\n5 \uFFFC", "collapsed": [0],
            "styles": [{"line": 0, "style": "numbered"}, {"line": 1, "style": "bullet"}, {"line": 2, "style": "numbered"}],
            "widgets": [{"location": 9, "kind": "sum", "direction": "up"}]}"#;
        let settings = EditSettings { auto_pairs: vec![], smart_quotes: None, tab_types_tab: false, numbered_formats: vec![],
            widget_char: String::new(), widget_aliases: vec![], auto_checklist_widgets: false };
        let s = structure(&NoteEditor::new(file.into(), settings).unwrap().ed(), &|_| String::new());
        assert_eq!(s.foldable, [0]);
        assert_eq!(s.folded, [FoldedLine { location: 0, hidden: TextSpan { location: 2, length: 3 } }]);
        assert_eq!(s.numbers.iter().map(|n| (n.location, n.label.as_str())).collect::<Vec<_>>(), [(0, "1."), (5, "2.")]);
        assert_eq!((s.widgets[0].location, s.widgets[0].kind.as_str()), (9, "sum"));
    }

    #[test]
    fn a_cell_is_edited_through_the_ffi() {
        let file = r#"{"id": "6F9619FF-8B86-D011-B42D-00C04FC964FF", "formatVersion": 2, "text": "\uFFFC", "tables": [{"location": 0, "cells": [["1", "2"]]}]}"#;
        let settings = EditSettings { auto_pairs: vec![], smart_quotes: None, tab_types_tab: false, numbered_formats: vec![],
            widget_char: String::new(), widget_aliases: vec![], auto_checklist_widgets: false };
        let ed = NoteEditor::new(file.into(), settings).unwrap();
        let cell = ed.cell_editor(0, 0, 1).unwrap();
        cell.input(EditInput::Type { text: "0".into(), kinds: None }, vec![TextSpan { location: 1, length: 0 }]);
        let e = ed.set_cell(0, 0, 1, cell, vec![TextSpan { location: 0, length: 0 }]);
        assert_eq!(e.changes.len(), 1);
        ed.edit_table(0, TableEdit::InsertRow { at: 1 }, vec![TextSpan { location: 0, length: 0 }]);
        let t = ed.table(0).unwrap();
        assert_eq!((t.cells.len(), t.cells[0][1].whole.text.as_str()), (2, "20"));
        assert!(ed.cell_editor(0, 5, 0).is_none());
    }
}
