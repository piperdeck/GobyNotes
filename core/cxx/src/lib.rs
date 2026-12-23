//! The core for C++, through `cxx` (specs/old/edit-api.md, "Bindings"): the edit API's `NoteEditor` with the
//! same records UniFFI gives Swift and Kotlin (`goby_core::editor::ffi`), flattened where `cxx` needs it: no
//! `Option` (an empty string is none) and no enums with data (an input is a kind and its fields). Text is UTF-8 here;
//! positions are UTF-16, as everywhere in Goby. Kept in step with the core by hand, as the front end needs more.

use goby_core::editor::content::{Change as CoreChange, Content};
use goby_core::editor::ffi::Bound;
use goby_core::editor::{Edit, Editor, TableOp, Effect, Input as CoreInput, Settings, SmartQuotes};
use goby_core::parse::Span as CoreSpan;

#[cxx::bridge(namespace = "goby")]
mod ffi {
    /// A UTF-16 range.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    struct Span {
        location: u32,
        length: u32,
    }

    /// A formatting kind's range in a change's text (`bold`, `italic`, `strikethrough`, `highlight-<color>`, or one
    /// this version doesn't know).
    #[derive(Debug, Clone)]
    struct Mark {
        kind: String,
        location: u32,
        length: u32,
    }

    /// An object on a U+FFFC in a change's text: its list (`links`, `images`…) and JSON, without `location`.
    #[derive(Debug, Clone)]
    struct PlacedObject {
        location: u32,
        list: String,
        json: String,
    }

    /// A line's data: its style and anchor as JSON without `line` (empty: none), and whether it's folded.
    #[derive(Debug, Clone)]
    struct Line {
        style: String,
        anchor: String,
        folded: bool,
    }

    /// The characters from `location` (`length` of them) replaced by `text`, with exactly the formatting `marks` and
    /// the objects `objects`; then every line from the one holding `location` on has the data in `lines`, in order.
    #[derive(Debug, Clone)]
    struct Change {
        location: u32,
        length: u32,
        text: String,
        marks: Vec<Mark>,
        objects: Vec<PlacedObject>,
        lines: Vec<Line>,
    }

    /// What an input did: the changes to apply in order, the selection afterwards (the main one first), and whether
    /// to beep. Nothing in it: the input did nothing.
    #[derive(Debug, Clone)]
    struct EditResult {
        changes: Vec<Change>,
        selection: Vec<Span>,
        beep: bool,
        /// Where the cursors in the table at the selection go (the main one first), when undo or redo puts several back.
        cells: Vec<CellCursor>,
    }

    /// A cursor in a table's cell: a caret or a selection in its text.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    struct CellCursor {
        row: u32,
        column: u32,
        location: u32,
        length: u32,
    }

    /// What an input did at several cells' cursors, and where those go.
    struct CellsEdit {
        edit: EditResult,
        cursors: Vec<CellCursor>,
    }

    enum InputKind {
        Type,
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
        /// `text` is the kind: `bold`, `italic`, `strikethrough`, `highlight-<color>`.
        ToggleFormat,
        ClearFormatting,
        ToggleCode,
        ToggleCodeBlock,
        /// `text` is the level, `0`–`6`.
        SetHeading,
        /// `text` is `bullet`, `checklist`, `quote` or `numbered`.
        ToggleList,
        /// `text` is `body`, `heading1`…`heading6`, `bullet`, `numbered`, `checklist`, `quote` or `codeBlock`.
        SetTextStyle,
        /// The selected items, or with `at`, the one on the line holding it (clicked), the selection staying put.
        ToggleChecked,
        ToggleCheckedNested,
        /// Deletes the checked item on the line holding `at`, in a Done section, with what's under it.
        DeleteDoneItem,
        /// Unchecks everything in the Done section holding `at`, or deletes the section.
        UncheckDone,
        DeleteDone,
        /// The line holding the selection's start.
        ToggleFold,
        ToggleFoldRecursive,
        /// Unfolds whatever hides the selection.
        Reveal,
        /// `text` is the name chosen from the list at the caret (a widget's, a stamp's, a tag's).
        Complete,
        /// `text` is the name of one of math's operations, put in place of the selection (which goes in its first box).
        InsertOperation,
        /// `text` is the object's list (`links`, `images`, `stamps`, `widgets`…), `json` its JSON without `location`.
        InsertObject,
        /// `text` is what's pasted: Markdown made structure.
        Paste,
        /// `text` is pasted exactly as it is.
        PastePlain,
        /// `json` is Goby's own format, a note holding what was copied (`Copied::note`).
        PasteNote,
        /// `json` is a note, text from another app with the formatting it came with.
        PasteRich,
    }

    /// What copying the selection gives: Goby's own format (a note's JSON), Markdown, and plain text.
    struct Copied {
        note: String,
        markdown: String,
        plain: String,
    }

    /// What a list could complete at the caret: `kind` is `widgets`, `stamps`, `operations`, `variables`, `tags`, or empty for nothing. `range` is
    /// what a choice replaces, `query` what's typed after the character or `#`.
    struct CompletionInfo {
        kind: String,
        range: Span,
        query: String,
    }

    /// A row of the widget list: the name it's offered as (its own, or an alias), and its own name.
    struct MacroName {
        offered: String,
        name: String,
    }

    /// A row of math's lists: an operation (what it puts in, and its name, which chooses it), or a variable (its name,
    /// which chooses it, and its value).
    struct ListRow {
        title: String,
        detail: String,
    }

    /// A math line's answer, drawn after the character at `location`.
    struct MathAnswer {
        location: u32,
        text: String,
        error: bool,
    }

    /// What math draws: its answers, and the numbers, names and empty boxes it outlines.
    struct MathInfo {
        answers: Vec<MathAnswer>,
        terms: Vec<Span>,
    }

    /// Changes to a table; `first` and `last` are the rows or columns, `size` points.
    enum TableKind {
        /// Before the one at `first` (or after the last).
        InsertRow,
        InsertColumn,
        RemoveRows,
        RemoveColumns,
        /// The one at `first` ends up at `last`.
        MoveRow,
        MoveColumn,
        /// The most they're wide or tall (-1: the default).
        SetWidths,
        SetHeights,
        /// `first` is how many.
        FreezeRows,
        FreezeColumns,
    }

    struct TableChange {
        kind: TableKind,
        first: u32,
        last: u32,
        size: f64,
    }

    /// A rectangle of cells, its last row and column included.
    struct CellRange {
        top: u32,
        left: u32,
        bottom: u32,
        right: u32,
    }

    /// A cell to draw: a key that's the same while it is, everything it holds as one change into an empty document, and
    /// the file of the image it holds instead (empty: none).
    struct CellView {
        key: String,
        whole: Change,
        image: String,
    }

    /// A table to draw: a key that's the same while it is, its cells row by row, the most each column is wide and row
    /// tall in points (-1: the default), and how many of each are frozen.
    struct TableInfo {
        key: String,
        rows: u32,
        columns: u32,
        cells: Vec<CellView>,
        widths: Vec<f64>,
        heights: Vec<f64>,
        frozen_rows: u32,
        frozen_columns: u32,
    }

    /// What pasting cells did, and how many rows and columns went in.
    struct PastedCells {
        edit: EditResult,
        rows: u32,
        columns: u32,
    }

    /// A widget as it's drawn (`open_note::WidgetDisplay`): its kind (`known` false for one this version doesn't
    /// know), what it shows beside its name, its value, whether that's an error, and which way it looks (empty: none).
    struct WidgetChip {
        location: u32,
        kind: String,
        known: bool,
        detail: String,
        value: String,
        error: bool,
        direction: String,
    }

    /// A folded line (where it starts) and the whole lines it hides.
    struct FoldedLine {
        location: u32,
        hidden: Span,
    }

    /// The lines that can be folded (where they start), and the folded ones with what they hide.
    struct Folds {
        foldable: Vec<u32>,
        folded: Vec<FoldedLine>,
    }

    /// A numbered item's label (`3.`, `c)`…), by where its line starts.
    struct NumberLabel {
        location: u32,
        label: String,
    }

    /// What the person did. `text` is what was typed (`Type`), which takes the formatting `kinds` when `has_kinds`
    /// (otherwise the formatting before it).
    struct Input {
        kind: InputKind,
        text: String,
        kinds: Vec<String>,
        has_kinds: bool,
        json: String,
        /// A position in the text for the inputs that take one (-1: none).
        at: i64,
    }

    /// `auto_pairs`: the straight openers whose pairs close themselves. `smart_quotes`: empty, or the four curly
    /// quotes `"` and `'` become outside code (double opening and closing, single opening and closing).
    struct EditSettings {
        auto_pairs: String,
        smart_quotes: String,
        tab_types_tab: bool,
        /// What starts the list of widgets (one character; empty: `;`).
        widget_char: String,
        /// The device's offset from UTC, in minutes east: stamps copied are written in its time.
        utc_offset_minutes: i32,
        /// Smart checklists, for notes that don't choose themselves.
        smart_checklists: bool,
    }

    /// A smart checklist's Done section: everything from its header's line on, and how many checked items it holds.
    struct DoneSection {
        range: Span,
        count: u32,
    }

    /// A note's own choice about smart checklists.
    enum SmartChoice {
        UseSetting,
        On,
        Off,
    }

    extern "Rust" {
        /// The notes in a folder, as Automerge documents (core/src/library.rs), each key a file under it.
        type Library;
        /// The library in `folder`, every note read, and the note files from before step 7.5 taken in.
        fn open_library(folder: &str) -> Box<Library>;
        /// The notes that couldn't be read when it was opened, which are left as they are.
        fn unreadable(self: &Library) -> Vec<String>;
        fn ids(self: &Library) -> Vec<String>;
        /// The note's JSON (empty: there's none).
        fn note(self: &Library, id: &str) -> String;
        /// Saves a note's JSON into its documents. False when it isn't a note.
        fn save(self: &Library, note: &str) -> bool;
        /// The library's note `id`, open for editing: each edit is written into its documents as it's made.
        fn open(self: &Library, id: &str, settings: &EditSettings) -> Result<Box<NoteEditor>>;

        type NoteEditor;
        /// The note in `file` (its file's JSON, any format version), open for editing.
        fn open_editor(file: &str, settings: &EditSettings) -> Result<Box<NoteEditor>>;
        fn input(self: &mut NoteEditor, input: &Input, selection: &[Span]) -> EditResult;
        fn undo(self: &mut NoteEditor) -> EditResult;
        fn redo(self: &mut NoteEditor) -> EditResult;
        fn can_undo(self: &NoteEditor) -> bool;
        fn can_redo(self: &NoteEditor) -> bool;
        fn break_run(self: &mut NoteEditor);
        /// Makes the note what `file` is: this note as it now is, with changes from elsewhere in it (and everything done
        /// here: save first). Undo still takes back only what was done here. With cursors in the cells of the table at
        /// `table`, gives where those go in `cells` (none: their cells are gone), the selection then at the table.
        fn receive(self: &mut NoteEditor, file: &str, selection: &[Span], table: u32, cells: &[CellCursor]) -> Result<EditResult>;
        /// For the library's editor: takes in what's come into the note's documents from elsewhere since it last did.
        fn catch_up(self: &mut NoteEditor, selection: &[Span], table: u32, cells: &[CellCursor]) -> Result<EditResult>;
        /// Gives what changes in the note for the new settings (smart checklists turned on or off).
        fn set_settings(self: &mut NoteEditor, settings: &EditSettings, selection: &[Span]) -> EditResult;
        fn smart_choice(self: &NoteEditor) -> SmartChoice;
        fn set_smart_choice(self: &mut NoteEditor, choice: SmartChoice, selection: &[Span]) -> EditResult;
        fn done_sections(self: &NoteEditor) -> Vec<DoneSection>;
        /// Where a caret moved from `from` to `at` goes: one can't sit on a Done section's items.
        fn off_done_items(self: &NoteEditor, at: u32, from: u32) -> u32;
        /// The note as its file, to save.
        fn file(self: &NoteEditor) -> String;
        /// Everything to show, as one change into an empty document.
        fn whole(self: &NoteEditor) -> Change;
        /// The note's text, for checking a front end's copy.
        fn text(self: &NoteEditor) -> String;
        /// The formatting a caret at `at` types with.
        fn typing_kinds(self: &NoteEditor, at: u32) -> Vec<String>;
        /// The text style of the line holding `at`, as `SetTextStyle` names them.
        fn text_style(self: &NoteEditor, at: u32) -> String;
        /// Every numbered item's label.
        fn numbering(self: &NoteEditor) -> Vec<NumberLabel>;
        fn folds(self: &NoteEditor) -> Folds;
        fn completion(self: &NoteEditor, at: u32) -> CompletionInfo;
        fn macros(self: &NoteEditor, query: &str, stamps_only: bool) -> Vec<MacroName>;
        /// This note's tags' names, each once.
        fn tag_names(self: &NoteEditor) -> Vec<String>;
        /// What the selections hold, one per line.
        fn copy(self: &NoteEditor, selection: &[Span]) -> Copied;
        /// Cursors that overlap or meet made one: the main one first (as given), then the rest in the text's order.
        fn merge_cursors(cursors: &[Span]) -> Vec<Span>;
        /// Where the note's tables are.
        fn tables(self: &NoteEditor) -> Vec<u32>;
        /// The table at `at` (nothing in it: there's none).
        fn table(self: &NoteEditor, at: u32) -> TableInfo;
        /// An editor of its own for a cell's text, put back with `set_cell` after each edit. (An empty one when there's
        /// no such cell.)
        fn cell_editor(self: &NoteEditor, at: u32, row: u32, column: u32) -> Box<NoteEditor>;
        fn set_cell(self: &mut NoteEditor, at: u32, row: u32, column: u32, cell: &NoteEditor, selection: &[Span]) -> EditResult;
        fn change_table(self: &mut NoteEditor, at: u32, change: &TableChange, selection: &[Span]) -> EditResult;
        fn clear_cells(self: &mut NoteEditor, at: u32, range: CellRange, selection: &[Span]) -> EditResult;
        /// Does `input` (formatting, a text style, checking) to all of each cell's text.
        fn format_cells(self: &mut NoteEditor, at: u32, range: CellRange, input: &Input, selection: &[Span]) -> EditResult;
        /// Drops the empty rows and columns at a table's edges, up to the ones given (-1: none), as no undo step.
        fn prune_table(self: &mut NoteEditor, at: u32, keep_row: i32, keep_column: i32) -> EditResult;
        fn copy_cells(self: &NoteEditor, at: u32, range: CellRange) -> Copied;
        /// What's on the clipboard (Goby's own format, or empty, and text) as cells for `paste_cells`; empty when it
        /// goes into one cell, through its own editor.
        fn clipboard_cells(self: &NoteEditor, note: &str, text: &str) -> String;
        fn paste_cells(self: &mut NoteEditor, at: u32, row: u32, column: u32, cells: &str, selection: &[Span]) -> PastedCells;
        /// The editor for several cursors in a table's cells, kept while they stay in the same ones.
        type CellCursors;
        fn cell_cursors(self: &NoteEditor, at: u32, cursors: &[CellCursor]) -> Box<CellCursors>;
        /// Does `input` at every one of `cursors` (the main one first).
        fn input_at_cells(self: &mut NoteEditor, many: &mut CellCursors, input: &Input, cursors: &[CellCursor], selection: &[Span]) -> CellsEdit;
        /// What the cursors' selections hold, one a line.
        fn copy_at_cells(self: &NoteEditor, many: &CellCursors, cursors: &[CellCursor]) -> Copied;
        /// Every widget as it's drawn, worked out.
        fn widgets(self: &NoteEditor) -> Vec<WidgetChip>;
        fn math(self: &NoteEditor) -> MathInfo;
        fn operations(query: &str) -> Vec<ListRow>;
        fn variables(self: &NoteEditor, at: u32) -> Vec<ListRow>;
        /// Whether `InsertOperation` can put one in place of `selection`.
        fn takes_operation(self: &NoteEditor, selection: Span) -> bool;
        /// Where the variable whose name is selected where it's set is set and used, `selection` first; empty when
        /// that's not what's selected.
        fn variable_uses(self: &NoteEditor, selection: Span) -> Vec<Span>;
    }
}

use ffi::*;

#[allow(dead_code)] // Some of it is only the Win32 app's.
mod files;

pub struct Library {
    core: std::sync::Arc<goby_core::library::NoteLibrary>,
    unreadable: Vec<String>,
}

fn open_library(folder: &str) -> Box<Library> {
    let core = goby_core::library::NoteLibrary::new(std::sync::Arc::new(files::Files::new(folder.into())));
    let unreadable = core.load();
    Box::new(Library { core, unreadable })
}

impl Library {
    fn unreadable(&self) -> Vec<String> { self.unreadable.clone() }
    fn ids(&self) -> Vec<String> { self.core.ids() }
    fn note(&self, id: &str) -> String { self.core.note(id.into()).unwrap_or_default() }
    fn save(&self, note: &str) -> bool { self.core.save(note.into()) }
    fn open(&self, id: &str, settings: &EditSettings) -> Result<Box<NoteEditor>, String> {
        let (editor, bound) = Bound::open(&self.core, id.to_uppercase(), settings.into()).map_err(|e| e.to_string())?;
        Ok(Box::new(NoteEditor { editor, bound: Some(bound) }))
    }
}

pub struct NoteEditor {
    editor: Editor,
    /// The library's editor: what each call does goes into the note's documents.
    bound: Option<Bound>,
}

/// The editor, for one call that changes it; what the call did is written into the note's documents when it's done.
struct Editing<'a> {
    ed: &'a mut Editor,
    bound: Option<&'a Bound>,
}

impl std::ops::Deref for Editing<'_> { type Target = Editor; fn deref(&self) -> &Editor { self.ed } }
impl std::ops::DerefMut for Editing<'_> { fn deref_mut(&mut self) -> &mut Editor { self.ed } }
impl Drop for Editing<'_> {
    fn drop(&mut self) { if let Some(b) = self.bound { b.write(self.ed); } }
}

/// (None: there was no such table.)
pub struct CellCursors(Option<goby_core::editor::CellCursors>);

fn open_editor(file: &str, settings: &EditSettings) -> Result<Box<NoteEditor>, String> {
    let note = goby_core::note::load(file).map_err(|e| e.0)?;
    let mut editor = Editor::new(Content::from_note(note), settings.into());
    editor.conform(&[]);
    Ok(Box::new(NoteEditor { editor, bound: None }))
}

impl NoteEditor {
    fn ed(&mut self) -> Editing<'_> { Editing { ed: &mut self.editor, bound: self.bound.as_ref() } }
    fn input(&mut self, input: &Input, selection: &[Span]) -> EditResult {
        let Some(input) = core_input(input) else { return EditResult { changes: vec![], selection: vec![], beep: false, cells: vec![] } };
        self.ed().input(input, &core_spans(selection)).into()
    }
    fn undo(&mut self) -> EditResult { self.ed().undo().into() }
    fn redo(&mut self) -> EditResult { self.ed().redo().into() }
    fn can_undo(&self) -> bool { self.editor.can_undo() }
    fn can_redo(&self) -> bool { self.editor.can_redo() }
    fn break_run(&mut self) { self.ed().break_run() }
    fn receive(&mut self, file: &str, selection: &[Span], table: u32, cells: &[CellCursor]) -> Result<EditResult, String> {
        let note = goby_core::note::load(file).map_err(|e| e.0)?;
        let cells = core_cursors(cells);
        let edit = self.ed().receive(note, &core_spans(selection), (!cells.is_empty()).then_some((table as usize, &cells[..])));
        // A library's editor takes changes from elsewhere with `catch_up`; given one here, `file` is the library's note now.
        if let Some(b) = &self.bound { b.caught_up(&self.editor, None); }
        Ok(edit.into())
    }
    fn catch_up(&mut self, selection: &[Span], table: u32, cells: &[CellCursor]) -> Result<EditResult, String> {
        let b = self.bound.as_ref().ok_or("not the library's editor")?;
        let cells = core_cursors(cells);
        Ok(b.catch_up(&mut self.editor, &core_spans(selection), (!cells.is_empty()).then_some((table as usize, &cells[..]))).map_err(|e| e.to_string())?.into())
    }
    fn set_settings(&mut self, settings: &EditSettings, selection: &[Span]) -> EditResult {
        self.ed().settings = settings.into();
        self.ed().conform(&core_spans(selection)).into()
    }
    fn smart_choice(&self) -> SmartChoice {
        match self.editor.content.smart_checklists() { Some(true) => SmartChoice::On, Some(false) => SmartChoice::Off, None => SmartChoice::UseSetting }
    }
    fn set_smart_choice(&mut self, choice: SmartChoice, selection: &[Span]) -> EditResult {
        let choice = match choice { SmartChoice::On => Some(true), SmartChoice::Off => Some(false), _ => None };
        self.ed().set_smart_checklists(choice, &core_spans(selection)).into()
    }
    fn done_sections(&self) -> Vec<DoneSection> {
        self.editor.done_sections().into_iter().map(|s| DoneSection {
            range: Span { location: s.range.location as u32, length: s.range.length as u32 }, count: s.count as u32,
        }).collect()
    }
    fn off_done_items(&self, at: u32, from: u32) -> u32 { self.editor.off_done_items(at as usize, from as usize) as u32 }
    fn file(&self) -> String { goby_core::note::save(&self.editor.content.to_note()) }
    fn whole(&self) -> Change { whole(&self.editor.content) }
    fn text(&self) -> String { String::from_utf16_lossy(&self.editor.content.text) }
    fn folds(&self) -> Folds {
        let c = &self.editor.content;
        Folds {
            foldable: self.editor.foldable_lines().into_iter().map(|k| c.start(k) as u32).collect(),
            folded: self.editor.fold_sections().into_iter().map(|s| FoldedLine {
                location: c.start(s.line) as u32, hidden: Span { location: s.hidden.location as u32, length: s.hidden.length as u32 },
            }).collect(),
        }
    }
    fn typing_kinds(&self, at: u32) -> Vec<String> { self.editor.typing_kinds(at as usize) }
    fn text_style(&self, at: u32) -> String { self.editor.text_style(at as usize) }

    /// The note as an `OpenNote`, for what it works out (numbering, widgets): line breaks (U+2028) as spaces, so its
    /// paragraphs are the note's lines.
    /// shortcut: made for the whole note each time it's asked, a millisecond or so in a long one; keep one updated by
    /// each change when it shows in typing.
    fn open_note(&self) -> std::sync::Arc<goby_core::open_note::OpenNote> {
        use goby_core::open_note::{NumberingOptions, OpenNote, ParagraphStyle};
        let c = &self.editor.content;
        let mut styles = Vec::new();
        for k in 0..c.line_count() {
            let Some(style) = c.lines[k].style.as_ref() else { continue };
            let numbering = style.get("start").and_then(|v| v.as_str()).map(|start| NumberingOptions {
                start: start.into(), format: style.get("format").and_then(|f| f.as_object()).map(number_format),
            });
            let ends_lists = c.objects.get(&c.content_start(k)).is_some_and(|o| o.list == "widgets" && o.json.get("kind").and_then(|v| v.as_str()) == Some("end"));
            styles.push(ParagraphStyle { location: c.start(k) as u32, style: c.lines[k].name().into(), level: c.lines[k].heading() as u32,
                done: false, numbering, ends_lists });
        }
        let text: Vec<u16> = c.text.iter().map(|ch| if *ch == 0x2028 { 0x20 } else { *ch }).collect();
        OpenNote::new(String::from_utf16_lossy(&text), styles)
    }

    fn numbering(&self) -> Vec<NumberLabel> {
        let c = &self.editor.content;
        if !c.lines.iter().any(|l| l.name() == "numbered") { return Vec::new(); }
        let defaults = self.editor.settings.numbered_formats.iter().map(number_format).collect();
        self.open_note().numbering(defaults, Vec::new()).into_iter().map(|i| NumberLabel { location: i.location, label: i.label }).collect()
    }

    fn widgets(&self) -> Vec<WidgetChip> {
        use goby_core::open_note::{TableCells, TextSpan, WidgetInput};
        use goby_core::table_paste::CellSpot;
        let c = &self.editor.content;
        let inputs: Vec<WidgetInput> = c.objects.iter().filter(|(_, o)| o.list == "widgets")
            .map(|(at, o)| WidgetInput { location: *at as u32, json: serde_json::Value::Object(o.json.clone()).to_string(), done_folded: c.lines[c.line_of(*at)].folded }).collect();
        if inputs.is_empty() { return Vec::new(); }
        let folded: Vec<TextSpan> = self.editor.fold_sections().iter().map(|s| s.hidden.into()).collect();
        // Cells' text, for sums and counts that look in tables.
        let tables = self.editor.tables().into_iter().filter_map(|at| Some((at, self.editor.table(at)?))).map(|(at, t)| TableCells {
            location: at as u32,
            cells: t.cells.iter().map(|r| r.iter().map(|c| String::from_utf16_lossy(&c.text.text)).collect()).collect(),
            headings: t.cells.iter().enumerate().flat_map(|(r, row)| row.iter().enumerate()
                .filter(|(_, c)| c.style.as_ref().and_then(|s| s.get("style")).and_then(|s| s.as_str()) == Some("heading"))
                .map(move |(c, _)| CellSpot { row: r as u32, column: c as u32 })).collect(),
        }).collect();
        // shortcut: objects' text (for tables of contents) isn't passed yet.
        self.open_note().widgets(inputs, tables, folded, Vec::new()).displays.into_iter().map(|d| WidgetChip {
            location: d.location, kind: d.kind, known: d.known, detail: d.detail, value: d.value, error: d.error,
            direction: d.direction.unwrap_or_default(),
        }).collect()
    }

    fn math(&self) -> MathInfo {
        let m = self.editor.math();
        MathInfo {
            answers: m.answers.into_iter().map(|a| MathAnswer { location: a.location as u32, error: a.text == "err", text: a.text }).collect(),
            terms: spans(m.terms.into_iter().map(|t| t.range).collect()),
        }
    }
    fn variables(&self, at: u32) -> Vec<ListRow> {
        self.editor.variables(at as usize).into_iter().map(|(title, detail)| ListRow { title, detail }).collect()
    }
    fn takes_operation(&self, selection: Span) -> bool { self.editor.takes_operation(core_span(&selection)) }
    fn variable_uses(&self, selection: Span) -> Vec<Span> { spans(self.editor.variable_uses(core_span(&selection))) }

    fn completion(&self, at: u32) -> CompletionInfo {
        match self.editor.completion(at as usize) {
            Some(c) => CompletionInfo {
                kind: c.kind.name().into(),
                range: Span { location: c.range.location as u32, length: c.range.length as u32 }, query: c.query,
            },
            None => CompletionInfo { kind: String::new(), range: Span { location: at, length: 0 }, query: String::new() },
        }
    }

    fn macros(&self, query: &str, stamps_only: bool) -> Vec<MacroName> {
        self.editor.macros(query, stamps_only).into_iter().map(|(offered, name)| MacroName { offered, name }).collect()
    }

    fn tables(&self) -> Vec<u32> { self.editor.tables().into_iter().map(|at| at as u32).collect() }
    fn table(&self, at: u32) -> TableInfo {
        let Some(t) = self.editor.table(at as usize) else {
            return TableInfo { key: String::new(), rows: 0, columns: 0, cells: vec![], widths: vec![], heights: vec![], frozen_rows: 0, frozen_columns: 0 };
        };
        let sizes = |s: &[serde_json::Value]| s.iter().map(|v| v.as_f64().unwrap_or(-1.0)).collect();
        let cells = t.cells.iter().flatten().map(|cell| {
            let c = cell.content();
            let image = cell.image.as_ref().and_then(|i| i.get("file")).and_then(|f| f.as_str()).unwrap_or("").to_string();
            CellView { key: format!("{cell:?}"), whole: whole(&c), image }
        }).collect();
        TableInfo {
            key: serde_json::Value::Object(t.to_json()).to_string(), rows: t.rows() as u32, columns: t.columns() as u32, cells,
            widths: sizes(&t.widths), heights: sizes(&t.heights), frozen_rows: t.frozen_rows as u32, frozen_columns: t.frozen_columns as u32,
        }
    }
    fn cell_editor(&self, at: u32, row: u32, column: u32) -> Box<NoteEditor> {
        let editor = self.editor.cell_editor(at as usize, row as usize, column as usize)
            .unwrap_or_else(|| Editor::new(Content::plain(""), self.editor.settings.clone()));
        Box::new(NoteEditor { editor, bound: None })
    }
    fn table_op(&mut self, at: u32, op: TableOp, selection: &[Span]) -> EditResult {
        self.ed().input(CoreInput::Table { at: at as usize, op }, &core_spans(selection)).into()
    }
    fn set_cell(&mut self, at: u32, row: u32, column: u32, cell: &NoteEditor, selection: &[Span]) -> EditResult {
        self.table_op(at, TableOp::SetCell { row: row as usize, column: column as usize, cell: cell.editor.content.to_note() }, selection)
    }
    fn change_table(&mut self, at: u32, c: &TableChange, selection: &[Span]) -> EditResult {
        let (first, last, size) = (c.first as usize, c.last as usize, (c.size >= 0.0).then_some(c.size));
        let op = match c.kind {
            TableKind::InsertRow => TableOp::InsertRow { at: first },
            TableKind::InsertColumn => TableOp::InsertColumn { at: first },
            TableKind::RemoveRows => TableOp::RemoveRows { first, last },
            TableKind::RemoveColumns => TableOp::RemoveColumns { first, last },
            TableKind::MoveRow => TableOp::MoveRow { from: first, to: last },
            TableKind::MoveColumn => TableOp::MoveColumn { from: first, to: last },
            TableKind::SetWidths => TableOp::SetWidths { first, last, size },
            TableKind::SetHeights => TableOp::SetHeights { first, last, size },
            TableKind::FreezeRows => TableOp::FreezeRows { count: first },
            _ => TableOp::FreezeColumns { count: first },
        };
        self.table_op(at, op, selection)
    }
    fn clear_cells(&mut self, at: u32, range: CellRange, selection: &[Span]) -> EditResult { self.table_op(at, TableOp::Clear { range: core_range(&range) }, selection) }
    fn format_cells(&mut self, at: u32, range: CellRange, input: &Input, selection: &[Span]) -> EditResult {
        let Some(input) = core_input(input) else { return EditResult { changes: vec![], selection: vec![], beep: false, cells: vec![] } };
        self.table_op(at, TableOp::Format { range: core_range(&range), input: Box::new(input) }, selection)
    }
    fn prune_table(&mut self, at: u32, keep_row: i32, keep_column: i32) -> EditResult {
        self.ed().prune_table(at as usize, usize::try_from(keep_row).ok(), usize::try_from(keep_column).ok()).into()
    }
    fn copy_cells(&self, at: u32, range: CellRange) -> Copied {
        let offset = self.editor.settings.utc_offset_minutes;
        let stamp = |s: &serde_json::Map<String, serde_json::Value>| goby_core::editor::markdown::iso_stamp_text_at(s, offset);
        let options = goby_core::editor::markdown::MarkdownOptions {
            note_id: String::new(), widget_char: char::from_u32(self.editor.settings.widget_char as u32).unwrap_or(';'), stamp_text: &stamp, note_title: &|_| None,
        };
        match self.editor.copy_cells(at as usize, core_range(&range), &options) {
            Some(c) => Copied { note: serde_json::Value::Object(c.note).to_string(), markdown: c.markdown, plain: c.plain },
            None => Copied { note: String::new(), markdown: String::new(), plain: String::new() },
        }
    }
    fn clipboard_cells(&self, note: &str, text: &str) -> String {
        self.editor.clipboard_cells(object(note), text).map(|t| serde_json::Value::Object(t).to_string()).unwrap_or_default()
    }
    fn paste_cells(&mut self, at: u32, row: u32, column: u32, cells: &str, selection: &[Span]) -> PastedCells {
        let table = object(cells).unwrap_or_default();
        let size = goby_core::editor::Table::from_json(&table);
        let edit = self.table_op(at, TableOp::Paste { row: row as usize, column: column as usize, table }, selection);
        PastedCells { edit, rows: size.rows() as u32, columns: size.columns() as u32 }
    }

    fn cell_cursors(&self, at: u32, cursors: &[CellCursor]) -> Box<CellCursors> {
        Box::new(CellCursors(self.editor.cell_cursors(at as usize, &core_cursors(cursors))))
    }
    fn input_at_cells(&mut self, many: &mut CellCursors, input: &Input, cursors: &[CellCursor], selection: &[Span]) -> CellsEdit {
        let (Some(many), Some(input)) = (many.0.as_mut(), core_input(input)) else {
            return CellsEdit { edit: Edit::default().into(), cursors: cursors.to_vec() };
        };
        let (edit, after) = self.ed().input_at_cells(many, input, &core_cursors(cursors), &core_spans(selection));
        CellsEdit { edit: edit.into(), cursors: after.iter().map(cell_cursor).collect() }
    }
    fn copy_at_cells(&self, many: &CellCursors, cursors: &[CellCursor]) -> Copied {
        let offset = self.editor.settings.utc_offset_minutes;
        let stamp = |s: &serde_json::Map<String, serde_json::Value>| goby_core::editor::markdown::iso_stamp_text_at(s, offset);
        match many.0.as_ref().map(|m| m.copy(&core_cursors(cursors), &stamp)) {
            Some(c) => Copied { note: serde_json::Value::Object(c.note).to_string(), markdown: c.markdown, plain: c.plain },
            None => Copied { note: String::new(), markdown: String::new(), plain: String::new() },
        }
    }

    fn tag_names(&self) -> Vec<String> { self.editor.tag_names() }

    fn copy(&self, selection: &[Span]) -> Copied {
        let offset = self.editor.settings.utc_offset_minutes;
        let id = self.editor.content.to_note().get("id").and_then(|i| i.as_str()).unwrap_or("").to_string();
        // shortcut: stamps in ISO format, until the stamp format setting reaches Windows.
        let c = self.editor.copy(&core_spans(selection), &id,
            &|s| goby_core::editor::markdown::iso_stamp_text_at(s, offset), &|_| None);
        Copied { note: serde_json::Value::Object(c.note).to_string(), markdown: c.markdown, plain: c.plain }
    }
}

fn number_format(f: &serde_json::Map<String, serde_json::Value>) -> goby_core::open_note::NumberFormat {
    goby_core::open_note::NumberFormat {
        style: f.get("style").and_then(|v| v.as_str()).unwrap_or("numbers").into(),
        punctuation: f.get("punctuation").and_then(|v| v.as_str()).unwrap_or("period").into(),
        background: f.get("background").and_then(|v| v.as_bool()).unwrap_or(true),
        background_color: f.get("backgroundColor").and_then(|v| v.as_i64()).map(|v| v as i32),
    }
}

fn operations(query: &str) -> Vec<ListRow> {
    goby_core::editor::operations(query).into_iter().map(|(t, n)| ListRow { title: t.into(), detail: n.into() }).collect()
}

fn whole(c: &Content) -> Change {
    let all = c.fragment(CoreSpan::new(0, c.text.len()));
    (&CoreChange { at: 0, removed: 0, text: all.text, marks: all.marks, objects: all.objects, lines: c.lines.clone() }).into()
}

fn object(json: &str) -> Option<serde_json::Map<String, serde_json::Value>> { serde_json::from_str::<serde_json::Value>(json).ok()?.as_object().cloned() }

fn core_range(r: &CellRange) -> goby_core::editor::CellRange {
    goby_core::editor::CellRange { rows: (r.top as usize, r.bottom as usize), columns: (r.left as usize, r.right as usize) }
}

fn cell_cursor(c: &goby_core::editor::CellCursor) -> CellCursor {
    CellCursor { row: c.row as u32, column: c.column as u32, location: c.span.location as u32, length: c.span.length as u32 }
}

fn core_cursors(c: &[CellCursor]) -> Vec<goby_core::editor::CellCursor> {
    c.iter().map(|c| goby_core::editor::CellCursor {
        row: c.row as usize, column: c.column as usize, span: CoreSpan::new(c.location as usize, c.length as usize),
    }).collect()
}

fn core_span(s: &Span) -> CoreSpan { CoreSpan::new(s.location as usize, s.length as usize) }

fn core_spans(s: &[Span]) -> Vec<CoreSpan> { s.iter().map(core_span).collect() }

fn merge_cursors(cursors: &[Span]) -> Vec<Span> { spans(goby_core::editor::merged(&core_spans(cursors))) }

fn spans(s: Vec<CoreSpan>) -> Vec<Span> { s.iter().map(|s| Span { location: s.location as u32, length: s.length as u32 }).collect() }

fn core_input(i: &Input) -> Option<CoreInput> {
    let at = usize::try_from(i.at).ok();
    Some(match i.kind {
        InputKind::Type => CoreInput::Type { text: i.text.clone(), kinds: i.has_kinds.then(|| i.kinds.clone()) },
        InputKind::Return => CoreInput::Return,
        InputKind::LineBreak => CoreInput::LineBreak,
        InputKind::Tab => CoreInput::Tab,
        InputKind::Backtab => CoreInput::Backtab,
        InputKind::Backspace => CoreInput::Backspace,
        InputKind::Delete => CoreInput::Delete,
        InputKind::DeleteSelection => CoreInput::DeleteSelection,
        InputKind::Indent => CoreInput::Indent,
        InputKind::Outdent => CoreInput::Outdent,
        InputKind::MoveLinesUp => CoreInput::MoveLinesUp,
        InputKind::MoveLinesDown => CoreInput::MoveLinesDown,
        InputKind::DeleteLines => CoreInput::DeleteLines,
        InputKind::DeleteWordBackward => CoreInput::DeleteWordBackward,
        InputKind::DeleteWordForward => CoreInput::DeleteWordForward,
        InputKind::ToggleFormat => CoreInput::ToggleFormat(i.text.clone()),
        InputKind::ClearFormatting => CoreInput::ClearFormatting,
        InputKind::ToggleCode => CoreInput::ToggleCode,
        InputKind::ToggleCodeBlock => CoreInput::ToggleCodeBlock,
        InputKind::SetHeading => CoreInput::SetHeading(i.text.parse().unwrap_or(0)),
        InputKind::ToggleList => CoreInput::ToggleList(i.text.clone()),
        InputKind::SetTextStyle => CoreInput::SetTextStyle(i.text.clone()),
        InputKind::ToggleChecked => CoreInput::ToggleChecked { nested: false, at },
        InputKind::ToggleCheckedNested => CoreInput::ToggleChecked { nested: true, at },
        InputKind::DeleteDoneItem => CoreInput::DeleteDoneItem { at: at? },
        InputKind::UncheckDone => CoreInput::UncheckDone { at: at? },
        InputKind::DeleteDone => CoreInput::DeleteDone { at: at? },
        InputKind::ToggleFold => CoreInput::ToggleFold { recursive: false },
        InputKind::ToggleFoldRecursive => CoreInput::ToggleFold { recursive: true },
        InputKind::Reveal => CoreInput::Reveal,
        InputKind::Complete => CoreInput::Complete { name: i.text.clone() },
        InputKind::InsertOperation => CoreInput::InsertOperation { name: i.text.clone() },
        InputKind::InsertObject => CoreInput::InsertObject {
            list: i.text.clone(), json: serde_json::from_str::<serde_json::Value>(&i.json).ok().and_then(|j| j.as_object().cloned())?,
        },
        InputKind::Paste => CoreInput::Paste { text: i.text.clone(), plain: false },
        InputKind::PastePlain => CoreInput::Paste { text: i.text.clone(), plain: true },
        InputKind::PasteRich => CoreInput::PasteRich {
            note: serde_json::from_str::<serde_json::Value>(&i.json).ok().and_then(|j| j.as_object().cloned())?,
        },
        InputKind::PasteNote => CoreInput::PasteNote {
            note: serde_json::from_str::<serde_json::Value>(&i.json).ok().and_then(|j| j.as_object().cloned())?,
        },
        _ => return None,
    })
}

impl From<&EditSettings> for Settings {
    fn from(s: &EditSettings) -> Self {
        let q: Vec<u16> = s.smart_quotes.encode_utf16().collect();
        Settings {
            auto_pairs: s.auto_pairs.encode_utf16().collect(),
            smart_quotes: (q.len() == 4).then(|| SmartQuotes { double: (q[0], q[1]), single: (q[2], q[3]) }),
            tab_types_tab: s.tab_types_tab,
            widget_char: { let mut c = s.widget_char.encode_utf16(); match (c.next(), c.next()) { (Some(ch), None) => ch, _ => ';' as u16 } },
            utc_offset_minutes: s.utc_offset_minutes,
            smart_checklists: s.smart_checklists,
            ..Settings::default()
        }
    }
}

fn json(o: &Option<serde_json::Map<String, serde_json::Value>>) -> String {
    o.as_ref().map(|o| serde_json::Value::Object(o.clone()).to_string()).unwrap_or_default()
}

impl From<&CoreChange> for Change {
    fn from(c: &CoreChange) -> Self {
        Change {
            location: c.at as u32,
            length: c.removed as u32,
            text: String::from_utf16_lossy(&c.text),
            marks: c.marks.iter().map(|(k, s)| Mark { kind: k.clone(), location: s.location as u32, length: s.length as u32 }).collect(),
            objects: c.objects.iter().map(|(at, o)| PlacedObject {
                location: *at as u32, list: o.list.clone(), json: serde_json::Value::Object(o.json.clone()).to_string(),
            }).collect(),
            lines: c.lines.iter().map(|l| Line { style: json(&l.style), anchor: json(&l.anchor), folded: l.folded }).collect(),
        }
    }
}

impl From<Edit> for EditResult {
    fn from(e: Edit) -> Self {
        EditResult {
            changes: e.changes.iter().map(Into::into).collect(),
            selection: spans(e.selection),
            beep: e.effects.contains(&Effect::Beep),
            cells: e.cells.iter().map(cell_cursor).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_is_edited_from_cpp_s_side() {
        let file = r#"{"id": "6F9619FF-8B86-D011-B42D-00C04FC964FF", "formatVersion": 2, "text": "one", "styles": [{"line": 0, "style": "bullet"}]}"#;
        let settings = EditSettings { auto_pairs: "([".into(), smart_quotes: String::new(), tab_types_tab: false, widget_char: String::new(), utc_offset_minutes: 0, smart_checklists: false };
        let mut ed = open_editor(file, &settings).unwrap();
        let input = Input { kind: InputKind::Return, text: String::new(), kinds: vec![], has_kinds: false, json: String::new(), at: -1 };
        let e = ed.input(&input, &[Span { location: 3, length: 0 }]);
        assert_eq!(e.selection, vec![Span { location: 4, length: 0 }]);
        assert_eq!(e.changes[0].lines[1].style, r#"{"style":"bullet"}"#);
        assert_eq!(ed.text(), "one\n");
        ed.undo();
        assert_eq!(ed.whole().text, "one");
        let e = ed.receive(&file.replace("one", "zero one"), &[Span { location: 3, length: 0 }], 0, &[]).unwrap();
        assert_eq!((e.changes[0].text.as_str(), e.selection[0].location), ("zero ", 8));
        assert!(ed.receive("{", &[], 0, &[]).is_err());
    }

    #[test]
    fn numbered_items_are_labelled() {
        let file = r#"{"id": "6F9619FF-8B86-D011-B42D-00C04FC964FF", "formatVersion": 2, "text": "a\u2028more\nb\n\tc\nd",
            "styles": [{"line": 0, "style": "numbered"}, {"line": 1, "style": "numbered"}, {"line": 2, "style": "numbered"},
                       {"line": 3, "style": "numbered"}]}"#;
        let ed = open_editor(file, &EditSettings { auto_pairs: String::new(), smart_quotes: String::new(), tab_types_tab: false, widget_char: String::new(), utc_offset_minutes: 0, smart_checklists: false }).unwrap();
        let labels: Vec<(u32, String)> = ed.numbering().into_iter().map(|l| (l.location, l.label)).collect();
        assert_eq!(labels, vec![(0, "1.".into()), (7, "2.".into()), (9, "a.".into()), (12, "3.".into())]);
    }

    #[test]
    fn widgets_show_what_they_work_out() {
        let file = r#"{"id": "6F9619FF-8B86-D011-B42D-00C04FC964FF", "formatVersion": 2, "text": "3\n4\n\uFFFC",
            "widgets": [{"location": 4, "kind": "sum", "direction": "up"}]}"#;
        let ed = open_editor(file, &EditSettings { auto_pairs: String::new(), smart_quotes: String::new(), tab_types_tab: false, widget_char: String::new(), utc_offset_minutes: 0, smart_checklists: false }).unwrap();
        let w = ed.widgets();
        assert_eq!((w[0].kind.as_str(), w[0].value.as_str(), w[0].direction.as_str()), ("sum", "7", "up"));
        assert_eq!(ed.completion(0).kind, "");
    }

    #[test]
    fn a_cell_is_edited_in_an_editor_of_its_own() {
        let file = r#"{"id": "6F9619FF-8B86-D011-B42D-00C04FC964FF", "formatVersion": 2, "text": "\uFFFC\n\uFFFC",
            "tables": [{"location": 0, "cells": [["1", "2"]], "styles": [[{}, {"style": "heading", "level": 1}]]}],
            "widgets": [{"location": 2, "kind": "sum", "direction": "up", "sum": {"ignoreTables": false, "ignoreHeadings": true}}]}"#;
        let mut ed = open_editor(file, &EditSettings { auto_pairs: String::new(), smart_quotes: String::new(), tab_types_tab: false, widget_char: String::new(), utc_offset_minutes: 0, smart_checklists: false }).unwrap();
        assert_eq!((ed.tables(), ed.table(0).columns, ed.table(0).cells[1].whole.text.as_str()), (vec![0], 2, "2"));
        // A heading cell isn't added up by a sum that ignores headings.
        assert_eq!(ed.widgets()[0].value, "1");
        let mut cell = ed.cell_editor(0, 0, 0);
        cell.input(&Input { kind: InputKind::Type, text: "5".into(), kinds: vec![], has_kinds: false, json: String::new(), at: -1 }, &[Span { location: 1, length: 0 }]);
        ed.set_cell(0, 0, 0, &cell, &[Span { location: 0, length: 0 }]);
        assert_eq!((ed.table(0).cells[0].whole.text.as_str(), ed.widgets()[0].value.as_str()), ("15", "15"));
    }

    #[test]
    fn a_library_s_editor_writes_each_edit_into_its_note() {
        let id = "6F9619FF-8B86-D011-B42D-00C04FC964FF";
        let folder = std::env::temp_dir().join(format!("goby-cxx-library-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let file = format!(r#"{{"id": "{id}", "formatVersion": 2, "text": "one", "kept": {{"unknown": true}}}}"#);
        std::fs::write(folder.join(format!("{id}.json")), &file).unwrap();
        let settings = EditSettings { auto_pairs: String::new(), smart_quotes: String::new(), tab_types_tab: false, widget_char: String::new(), utc_offset_minutes: 0, smart_checklists: false };
        {
            let library = open_library(folder.to_str().unwrap());
            assert!(library.unreadable().is_empty());
            // The note file from before is in the documents now, and backed up unchanged.
            assert!(!folder.join(format!("{id}.json")).exists());
            assert_eq!(std::fs::read_to_string(folder.join("json-backup").join(format!("{id}.json"))).unwrap(), file);
            let mut ed = library.open(&id.to_lowercase(), &settings).unwrap();
            ed.input(&Input { kind: InputKind::Type, text: " two".into(), kinds: vec![], has_kinds: false, json: String::new(), at: -1 }, &[Span { location: 3, length: 0 }]);
        }
        let library = open_library(folder.to_str().unwrap());
        assert_eq!(library.ids(), vec![id.to_string()]);
        let note: serde_json::Value = serde_json::from_str(&library.note(id)).unwrap();
        assert_eq!((note["text"].as_str(), &note["kept"]), (Some("one two"), &serde_json::json!({"unknown": true})));
        assert!(library.open("no such note", &settings).is_err());
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
