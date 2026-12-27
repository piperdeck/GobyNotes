//! The edit API (specs/old/edit-api.md): a note's content, owned by the core while it's open, the editing rules
//! that decide what each input does to it, and undo. A front end sends an `Input` with its selection and applies the
//! `Edit` that comes back; nothing else changes its text.
//!
//! The rules are ports of the Mac's (`NoteTextView` and its extensions), one module per feature, tried in the Mac's
//! order. Each takes the content and the selection and makes changes through `Editor::change`, which records them for
//! undo. At several cursors, each rule runs at every one (`cursors.rs`).

pub mod content;
pub use folding::FoldSection;
mod checklist_widget;
pub use checklist_widget::{ChecklistEdit, ChecklistEditor, ChecklistOp, DoneRows, whole_items};
pub(crate) use checklist_widget::{list_lines, opened_note};
mod checklists;
mod convert;
pub(crate) use convert::converted;
mod cursors;
pub use cursors::merged;
mod editing;
mod folding;
mod formatting;
#[cfg(not(target_arch = "wasm32"))]
pub mod ffi;
mod indentation;
mod lists;
pub mod markdown;
mod math;
pub use math::operations;
mod objects;
pub mod headings;
#[cfg(not(target_arch = "wasm32"))]
pub mod html;
pub mod html_in;
mod options;
pub use objects::{Completion, CompletionKind, MACROS};
mod pairing;
mod paste;
pub mod paste_widget;
mod tables;
mod tags;
pub use tags::{TagOp, tag_name};
pub use tables::{Cell, CellCursor, CellCursors, CellRange, Table, TableOp};
pub use paste::Copied;
mod received;
mod recorded;
pub use recorded::Recorded;
mod triggers;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod checklist_widget_tests;

use crate::note::Note;
use crate::parse::Span;
use content::{Change, Content, LineData};
use std::collections::BTreeSet;

/// What the rules read from the app's settings (format/Settings.md, specs/features/settings.md).
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    /// The openers whose pairs close themselves, as their straight characters: `(`, `[`, `{`, `<`, `"`, `'`, `` ` ``.
    pub auto_pairs: Vec<u16>,
    /// Curly quotes for typed `"` and `'` outside code, for the language the platform has: (opening, closing).
    pub smart_quotes: Option<SmartQuotes>,
    /// Tab types a tab character, rather than indenting.
    pub tab_types_tab: bool,
    /// The default format of a numbered list at each indent (deeper indents take turns), as `format` JSON
    /// (format/NoteFormat.md, "Widget", `numlist`).
    pub numbered_formats: Vec<Note>,
    /// What starts the list of widgets, tables, numbered items and stamps (`;` unless chosen otherwise).
    pub widget_char: u16,
    /// Other names for what's in that list: (alias, name), in the settings' order.
    pub widget_aliases: Vec<(String, String)>,
    /// The device's offset from UTC, in minutes east, for pasted stamp text without a zone.
    pub utc_offset_minutes: i32,
    /// Giving lines the checklist style, or pasting them, makes a checklist widget of them.
    pub auto_checklist_widgets: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SmartQuotes {
    pub double: (u16, u16),
    pub single: (u16, u16),
}

impl Default for Settings {
    fn default() -> Self {
        let format = |style: &str| serde_json::json!({"style": style, "punctuation": "period", "background": true})
            .as_object().cloned().unwrap();
        Settings {
            auto_pairs: "([{<\"'`".encode_utf16().collect(),
            smart_quotes: None,
            tab_types_tab: false,
            numbered_formats: vec![format("numbers"), format("lowerLetters"), format("lowerRoman")],
            widget_char: ';' as u16,
            widget_aliases: Vec::new(),
            utc_offset_minutes: 0,
            auto_checklist_widgets: false,
        }
    }
}

/// What the person did.
#[derive(Debug, Clone, PartialEq)]
pub enum Input {
    /// Typed text, an input method's finished text, an autocorrection: replaces the selection. `kinds` is the
    /// formatting the text gets when the front end has set it (with nothing selected); otherwise it takes the
    /// formatting of the character before it on its line.
    Type { text: String, kinds: Option<Vec<String>> },
    Return,
    /// ⇧⏎: a line break that doesn't end the line.
    LineBreak,
    Tab,
    Backtab,
    Backspace,
    /// Forward delete.
    Delete,
    /// Deletes what's selected, and nothing at a caret (Cut).
    DeleteSelection,
    Indent,
    Outdent,
    MoveLinesUp,
    MoveLinesDown,
    /// Deletes the lines the selection touches with everything nested under them.
    DeleteLines,
    /// Deletes back to the start of the word before the caret (with the spaces after it), or the selection.
    DeleteWordBackward,
    /// Deletes the word after the caret and the spaces after it, or the selection.
    DeleteWordForward,
    /// Turns a formatting kind on for the selection, or off if all of its text outside code has it; with nothing
    /// selected, for what's typed next. A highlight of any colour counts as `highlight-<color>` being on.
    ToggleFormat(String),
    /// Highlights the selection, or what's typed next, in this color, whatever color it has; none, takes highlights off.
    SetHighlight(Option<String>),
    /// Takes bold, italic, strikethrough and highlights off the selection, or off what's typed next.
    ClearFormatting,
    /// Makes the selection inline code, or code text again; across lines, a code block.
    ToggleCode,
    /// Puts the selected lines in a fenced code block, or takes the block's fences off.
    ToggleCodeBlock,
    /// Makes the selected lines headings of this level (0: body text); the level they all have already makes them
    /// body text.
    SetHeading(usize),
    /// Gives the selected lines this marker (`bullet`, `checklist`, `quote`, `numbered`), or takes it off if they all
    /// have it.
    ToggleList(String),
    /// The text style picker: `body`, `heading1`…`heading6`, `bullet`, `numbered`, `checklist`, `quote` or `codeBlock`.
    SetTextStyle(String),
    /// Checks the selected checklist items, or unchecks them if none is unchecked; `nested`, the items nested under
    /// them too. With `at`, the item on the line holding it (clicked), leaving the selection where it is.
    ToggleChecked { nested: bool, at: Option<usize> },
    /// Folds or unfolds the line holding the caret; `recursive`, every foldable line inside it too.
    ToggleFold { recursive: bool },
    /// Unfolds whatever hides the selection (following a link to a heading inside a folded section).
    Reveal,
    /// Chooses `name` from the list at the caret (`Editor::completion`): a widget, table, numbered item or stamp by
    /// its name or an alias, or a tag's name.
    Complete { name: String },
    /// Puts one of math's operations (by its name) in place of the selection, which goes in its first box.
    InsertOperation { name: String },
    /// Puts an object (its list, `links`, `images`, `stamps`, `widgets`…, and its JSON without `location`) in place of
    /// the selection.
    InsertObject { list: String, json: Note },
    /// Break Out to New Note: what's selected, at every cursor, goes, and `link` (to the note it went to) takes the main
    /// one's place. Nothing with nothing selected.
    BreakOut { link: Note },
    /// What's selected, dragged to `to`: it's there, and unless it's a copy, no longer here. Nothing within itself.
    Drag { to: usize, copy: bool },
    /// Gives the object at `at` this JSON, in place of what it had (a widget's options, a link's title). What it is stays
    /// the same, and so does the selection.
    SetObject { at: usize, json: Note },
    /// Gives lines these styles, each by where its line starts (a numbered list's look), leaving the selection.
    SetStyles(Vec<(usize, Note)>),
    /// Lets links go to the heading at `at` by this ID, unless it has one already. Undo leaves it.
    SetAnchor { at: usize, id: String },
    /// Fills in what a page is called and its icon (base64 PNG), in the links to it that lack them. Undo leaves it.
    SetLinkPage { url: String, title: Option<String>, icon: Option<String> },
    /// Pastes text: Markdown made structure, or with `plain`, exactly as it is (Plain Paste).
    Paste { text: String, plain: bool },
    /// Pastes Goby's own format, a note holding what was copied (`Editor::copy`): everything kept.
    PasteNote { note: Note },
    /// Text from another app with the formatting it came with (a note of nothing but text, marks and, where the app has
    /// read them already, links and stamps): its Markdown is made structure, as `Paste`'s is.
    /// `plain` is what undoing just the formatting leaves, for a front end that has made links and stamps in `note` already
    /// (none: `note`'s text).
    PasteRich { note: Note, plain: Option<Note> },
    /// Changes the table at `at`.
    Table { at: usize, op: TableOp },
    /// Makes the selected checklist lines, and what's nested under them, a checklist widget: with nothing selected, the
    /// whole list the caret is in.
    MakeChecklist,
    /// Puts the items of the checklist widget at `at` back as ordinary lines.
    DissolveChecklist { at: usize },
    /// Changes the checklist widget at `at`.
    Checklist { at: usize, op: ChecklistOp },
    /// Adds a tag to the note, or renames or deletes one everywhere in it.
    Tags(TagOp),
}

/// Something for the front end to do besides changing its text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    /// Nothing could be done (indenting past the deepest level, moving the first line up).
    Beep,
}

/// What an input did: the changes to apply, in order, each in the coordinates the one before left; the selection
/// afterwards; and anything else to do. No changes and no effects: the input did nothing.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Edit {
    pub changes: Vec<Change>,
    pub selection: Vec<Span>,
    pub effects: Vec<Effect>,
    /// Where the cursors in the table at the selection go (the main one first), when undo or redo puts several back, or
    /// a change from elsewhere moved them (`Editor::receive`). In a checklist widget, a cursor's row and column are 0, and
    /// its span is in the list's text (`ChecklistEditor`); an input that makes a widget gives where the caret goes in it.
    pub cells: Vec<CellCursor>,
}

/// Which run of inputs a step belongs to: a run of typing, or of deleting, is undone together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Run { Alone, Typing, Deleting, /** A table's cell edited in an editor of its own. */ Cell }

/// A change that was made: what undoes it, and the line it starts in.
#[derive(Debug, Clone, PartialEq)]
struct Made {
    change: Change,
    inverse: Change,
    line: usize,
}

/// One undo step: its changes, in the order they were made, and the selection either side.
#[derive(Debug, Clone)]
struct Step {
    changes: Vec<Made>,
    before: Vec<Span>,
    after: Vec<Span>,
    run: Run,
    /// The cursors in a table's cells either side, for an edit made at several.
    cells: Option<(Vec<CellCursor>, Vec<CellCursor>)>,
}

pub struct Editor {
    pub content: Content,
    pub settings: Settings,
    /// This is a table cell's own editor (`cell_editor`): its text is one line.
    is_cell: bool,
    /// This is a checklist widget's own editor (`checklist_editor`): it holds items, and what's nested under them.
    is_checklist: bool,
    /// This is a copy that pastes as plain text, to find what undoing a paste's formatting leaves (`with_plain_paste`).
    pastes_plain: bool,
    /// What math works out (`math`), kept until a change.
    worked_out: std::cell::RefCell<Option<crate::widgets::Results>>,
    /// The checklist widgets read since the last change, by where they are: an edit in one reads it several times.
    lists: std::cell::RefCell<std::collections::BTreeMap<usize, Content>>,
    /// Closers put in by pairing, which typing the closer steps over.
    closers: BTreeSet<usize>,
    /// Where bullets made by typing `- ` left their carets: `[` typed there makes one a checklist item.
    dash_bullets: Vec<usize>,
    /// The IDs of the anchors made here (`Input::SetAnchor`), which undo and redo leave.
    anchored: Vec<String>,
    /// The formatting what's typed at a caret gets, when it's been set there (Ctrl+B with nothing selected).
    typing: Option<(usize, Vec<String>)>,
    undo: Vec<Step>,
    redo: Vec<Step>,
    /// The last step can't be added to (undo, redo, or the front end said so).
    run_broken: bool,
    // The input being worked out:
    output: Vec<Change>,
    pending: Vec<Made>,
    step_before: Vec<Span>,
    effects: Vec<Effect>,
    /// The input is acting at several cursors: what it types is one step, ended by the first list it starts, with the
    /// carets `held`. `trigger_changes` is how many changes the last of those made.
    several: bool,
    held: Option<Vec<Span>>,
    trigger_changes: usize,
    /// What the next step's `cells` are.
    cell_cursors: Option<(Vec<CellCursor>, Vec<CellCursor>)>,
    /// Where the cursors go in the checklist widget the input made, at the selection.
    entering: Vec<CellCursor>,
    /// Every change made here since the journal was last taken, for the note's documents (`take_journal`). Changes
    /// from elsewhere (`receive`) aren't in it: they came from the documents.
    journal: Journal,
    receiving: bool,
    /// Tests write every change into a pair of documents as it's made (`check_documents`).
    #[cfg(test)]
    documents: Option<(automerge::Automerge, automerge::Automerge)>,
}

/// What an editor did to its note since the journal was last taken.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Journal {
    /// The changes to its text, in order.
    pub changes: Vec<Change>,
    /// The note changed (its text, or keys beside it): write it.
    pub changed: bool,
    /// It started again with a note of its own (`load`): write it whole.
    pub whole: bool,
}

#[cfg(test)]
thread_local! {
    /// Off for the rest of a test that makes many thousands of editors, once it's checked enough of them.
    pub(crate) static CHECK_DOCUMENTS: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}

#[cfg(test)]
impl Editor {
    /// The text before a change, the documents made from the note the first time.
    fn check_documents_before(&mut self) -> (Vec<u16>, Option<serde_json::Value>) {
        if self.documents.is_none() {
            let (mut s, mut p) = (crate::sync::new_shared_document(), crate::sync::new_personal_document());
            crate::sync::save(&self.content.to_note(), &mut s, &mut p, true, "", 0).expect("the note goes into documents");
            self.documents = Some((s.document().clone(), p.document().clone()));
        }
        (self.content.text.clone(), self.content.to_note().get("collapsed").cloned())
    }

    /// Every change, written into the documents as its splice, leaves their text exactly the editor's, before the rest
    /// of the note is written; and the documents then read as the note.
    fn check_documents(&mut self, (before, folded): (Vec<u16>, Option<serde_json::Value>), c: &Change) {
        let note = self.content.to_note();
        let folds = note.get("collapsed") != folded.as_ref();
        let (s, p) = self.documents.as_mut().unwrap();
        let splice = crate::sync::Splice { at: c.at, removed: c.removed, text: &c.text };
        crate::sync::save_edit(&note, &before, &[splice], folds, s, p, true, "", 0).expect("the change goes into the documents");
        let read = crate::sync::read(&*s, Some(&*p), Some(&note)).expect("the documents read");
        assert_eq!(read.get("text"), note.get("text"), "the documents' text after {c:?}");
        // And everything else: writing the whole note into them now finds nothing left to write.
        use automerge::transaction::Transactable;
        let (mut s2, mut p2) = (s.fork(), p.fork());
        let (mut ts, mut tp) = (s2.transaction(), p2.transaction());
        crate::sync::apply(&note, &mut ts, &mut tp, true).expect("the note goes into the documents");
        assert_eq!((ts.pending_ops(), tp.pending_ops()), (0, 0), "the edit left something unwritten after {c:?}: {note:?}");
    }
}

impl Editor {
    pub fn new(content: Content, settings: Settings) -> Editor {
        Editor {
            content, settings, is_cell: false, is_checklist: false, pastes_plain: false, worked_out: Default::default(), lists: Default::default(), closers: BTreeSet::new(), dash_bullets: Vec::new(), anchored: Vec::new(), typing: None, undo: Vec::new(), redo: Vec::new(),
            run_broken: false, output: Vec::new(), pending: Vec::new(), step_before: Vec::new(), effects: Vec::new(),
            several: false, held: None, trigger_changes: 0, cell_cursors: None, entering: Vec::new(),
            journal: Journal::default(), receiving: false,
            #[cfg(test)]
            documents: None,
        }
    }

    /// What's been done here since the last time, for the note's documents.
    pub fn take_journal(&mut self) -> Journal { std::mem::take(&mut self.journal) }

    /// Does what `input` does at `selection` (the main selection first).
    pub fn input(&mut self, input: Input, selection: &[Span]) -> Edit {
        let plain = self.with_plain_paste(&input).map(|(mut ed, input)| { ed.input(input, selection); ed });
        let edit = self.do_input(input, selection);
        if let Some(plain) = plain && !edit.changes.is_empty() { self.split_paste(plain); }
        edit
    }

    fn do_input(&mut self, input: Input, selection: &[Span]) -> Edit {
        let input = if self.is_cell {
            let Some(input) = self.cell_input(input) else { return Edit { selection: selection.to_vec(), ..Default::default() } };
            input
        } else { input };
        let len = self.content.text.len();
        let clamp = |s: &Span| { let a = s.location.min(len); Span::new(a, s.length.min(len - a)) };
        let selection = merged(&selection.iter().map(clamp).collect::<Vec<_>>());
        let Some(&sel) = selection.first() else { return Edit::default() };
        let input = if input == Input::Backspace && self.outdents(&selection) { Input::Outdent } else { input };
        // What's about one place only goes back to the main cursor.
        let selection = if matches!(input, Input::MoveLinesUp | Input::MoveLinesDown | Input::DeleteLines | Input::ToggleCodeBlock | Input::Complete { .. } | Input::InsertOperation { .. })
            || matches!(&input, Input::SetTextStyle(to) if to == "codeBlock" || self.text_style(sel.location) == "codeBlock") { vec![sel] } else { selection };
        self.step_before = selection.clone();
        let dashes = std::mem::take(&mut self.dash_bullets);
        let typing = self.typing.take().filter(|(at, _)| sel.length == 0 && *at == sel.location).map(|(_, k)| k);
        let makes_widgets = self.settings.auto_checklist_widgets && !self.is_cell && !self.is_checklist
            && matches!(input, Input::Type { .. } | Input::ToggleList(_) | Input::SetTextStyle(_) | Input::Paste { plain: false, .. } | Input::PasteNote { .. } | Input::PasteRich { .. });
        let merges_widgets = !self.is_cell && !self.is_checklist
            && !matches!(input, Input::Checklist { .. } | Input::DissolveChecklist { .. } | Input::ToggleFold { .. } | Input::Table { .. } | Input::Reveal);
        let deletes = matches!(input, Input::Delete | Input::DeleteSelection | Input::Backspace | Input::DeleteLines | Input::DeleteWordForward | Input::DeleteWordBackward);
        // Tab goes between the numbers of a math area.
        let term = match (&input, &selection[..]) {
            (Input::Tab | Input::Backtab, [sel]) => self.next_math_term(*sel, input == Input::Tab),
            _ => None,
        };
        let done = match input {
            Input::Tab | Input::Backtab if term.is_some() => term.map(|t| (vec![t], Run::Alone)),
            // Those about lines or formatting take every selection together.
            Input::Tab | Input::Backtab if self.settings.tab_types_tab => self.at_cursors(input, selection.clone(), typing, &dashes),
            Input::Tab | Input::Indent => { self.unfold_at(&input, &selection); self.shift_indent(&selection, 1) }
            Input::Backtab | Input::Outdent => { self.unfold_at(&input, &selection); self.shift_indent(&selection, -1) }
            Input::ToggleFormat(ref kind) => { self.unfold_at(&input, &selection); self.toggle_format(kind, None, &selection, typing) }
            Input::SetHighlight(ref color) => { self.unfold_at(&input, &selection); self.toggle_format(&format!("highlight-{}", color.as_deref().unwrap_or("yellow")), Some(color.is_some()), &selection, typing) }
            Input::ClearFormatting => { self.unfold_at(&input, &selection); self.clear_formatting(&selection, typing) }
            Input::SetHeading(level) => { self.unfold_at(&input, &selection); self.set_heading(level.min(6), &selection) }
            Input::ToggleList(ref kind) => { self.unfold_at(&input, &selection); self.toggle_list(kind, &selection) }
            Input::SetTextStyle(ref style) => { self.unfold_at(&input, &selection); self.set_text_style(style, &selection) }
            Input::ToggleChecked { nested, at } => { self.unfold_at(&input, &selection); self.toggle_checked(&selection, nested, at.map(|a| a.min(len))) }
            Input::Drag { to, copy } => { self.unfold_at(&input, &selection); self.drag(&selection, to.min(len), copy) }
            Input::Table { at, op } => self.change_table(at, op).map(|run| (selection.clone(), run)),
            Input::MakeChecklist => self.make_checklist(&selection),
            Input::DissolveChecklist { at } => self.dissolve_checklist(at),
            Input::Checklist { at, op } => self.change_checklist(at, op).map(|run| (selection.clone(), run)),
            Input::Tags(op) => self.change_tags(op, &selection),
            Input::SetObject { at, json } => self.set_object(at, json).then(|| (selection.clone(), Run::Alone)),
            Input::SetStyles(styles) => self.set_styles(styles).then(|| (selection.clone(), Run::Alone)),
            Input::SetAnchor { at, id } => { self.set_anchor(at, id); Some((selection.clone(), Run::Alone)) }
            Input::SetLinkPage { url, title, icon } => { self.set_link_page(&url, title.as_deref(), icon.as_deref()); Some((selection.clone(), Run::Alone)) }
            Input::Reveal => { self.reveal(&selection.iter().flat_map(|s| [s.location, s.end()]).collect::<Vec<_>>()); Some((selection.clone(), Run::Alone)) }
            input => self.at_cursors(input, selection.clone(), typing, &dashes),
        };
        let edited = !self.pending.is_empty();
        let done = done.map(|(after, run)| (merged(&after), run))
            .map(|(after, run)| (if makes_widgets { self.widgets_of_new_items(after) } else { after }, run));
        let done = done.map(|(after, run)| (if merges_widgets && edited { self.merge_checklists(after) } else { after }, run));
        let mut done = done;
        if deletes && edited && let Some((after, _)) = &mut done { self.enter_after_deleting(after); }
        let cells = std::mem::take(&mut self.entering);
        if !cells.is_empty() { self.cell_cursors = Some((Vec::new(), cells.clone())); }
        let selection = match done {
            Some((after, run)) => { self.commit(run, after.clone()); after }
            None => selection,
        };
        if edited {
            self.drop_stale_folds();
            // What an edit leaves hidden (typing into a folded heading's section) is shown.
            let at: Vec<usize> = selection.iter().flat_map(|s| [s.location, s.end()]).collect();
            self.reveal(&at);
        }
        Edit { changes: std::mem::take(&mut self.output), selection, effects: std::mem::take(&mut self.effects), cells }
    }

    fn at_cursors(&mut self, input: Input, selection: Vec<Span>, typing: Option<Vec<String>>, dashes: &[usize]) -> Option<(Vec<Span>, Run)> {
        let [sel] = selection[..] else { return self.at_each(input, selection, typing, dashes) };
        self.act(input, sel, typing, dashes.contains(&sel.location).then_some(sel.location)).map(|(after, run)| (vec![after], run))
    }

    fn unfold_at(&mut self, input: &Input, selection: &[Span]) { for s in selection { self.at_folds(input, *s); } }

    /// Does an input that acts where the cursor is, at one.
    fn act(&mut self, input: Input, sel: Span, typing: Option<Vec<String>>, dash_bullet: Option<usize>) -> Option<(Span, Run)> {
        let folds = if matches!(input, Input::ToggleFold { .. }) { None } else { self.at_folds(&input, sel) };
        if folds.is_some() { return folds; }
        match input {
            Input::Type { text, kinds } => self.type_text(&text, kinds.or(typing), sel, dash_bullet),
            Input::Return => self.newline(sel),
            Input::LineBreak => {
                let caret = self.insert(sel, &[content::LINE_BREAK], None, LineData::default());
                Some((Span::new(caret, 0), Run::Typing))
            }
            // (Indenting isn't done at one cursor at a time: this is the setting for typing tabs.)
            Input::Tab => {
                let caret = self.insert(sel, &[content::TAB], None, LineData::default());
                Some((Span::new(caret, 0), Run::Typing))
            }
            Input::Backspace => self.delete_backward(sel),
            Input::DeleteSelection if sel.length == 0 => None,
            Input::Delete | Input::DeleteSelection => self.delete_forward(sel),
            Input::MoveLinesUp => self.move_lines(sel, true),
            Input::MoveLinesDown => self.move_lines(sel, false),
            Input::DeleteLines => self.delete_lines(sel),
            Input::DeleteWordBackward => self.delete_word(sel, false),
            Input::DeleteWordForward => self.delete_word(sel, true),
            Input::ToggleCode => self.toggle_code(sel),
            Input::ToggleCodeBlock => self.toggle_code_block(sel),
            Input::ToggleFold { recursive } => self.toggle_fold(sel, recursive),
            Input::Complete { name } => self.complete(&name, sel),
            Input::InsertOperation { name } => self.insert_operation(&name, sel, true),
            Input::InsertObject { list, json } => self.insert_object(&list, json, sel),
            Input::BreakOut { link } => if sel.length > 0 { self.insert_object("links", link, sel) } else { None },
            Input::Paste { text, plain } => {
                let kinds = typing.unwrap_or_else(|| self.kinds_before(sel.location));
                self.paste_text(&text, plain, sel, kinds)
            }
            Input::PasteNote { note } => self.paste_note(note, sel),
            Input::PasteRich { note, .. } => self.paste_rich(note, sel),
            // The rest take every selection together (`input`).
            _ => None,
        }
    }

    /// The formatting a caret at `at` types with: what was set there, or the formatting before it.
    pub fn typing_kinds(&self, at: usize) -> Vec<String> {
        match &self.typing { Some((t, kinds)) if *t == at => kinds.clone(), _ => self.kinds_before(at.min(self.content.text.len())) }
    }

    pub fn can_undo(&self) -> bool { !self.undo.is_empty() }
    pub fn can_redo(&self) -> bool { !self.redo.is_empty() }
    /// How many steps can be undone (a front end that names them keeps the names by this).
    pub fn undo_count(&self) -> usize { self.undo.len() }

    /// Takes back the last step, putting the selection back as it was before it.
    pub fn undo(&mut self) -> Edit {
        let Some(step) = self.undo.pop() else { return Edit::default() };
        self.keeping_anchors(|ed| for made in step.changes.iter().rev() { ed.apply(&made.inverse); });
        self.run_broken = true;
        let selection = step.before.clone();
        self.reveal_changes(&selection);
        let cells = step.cells.as_ref().map(|c| c.0.clone()).unwrap_or_default();
        self.redo.push(step);
        Edit { changes: std::mem::take(&mut self.output), selection, cells, ..Default::default() }
    }

    pub fn redo(&mut self) -> Edit {
        let Some(step) = self.redo.pop() else { return Edit::default() };
        self.keeping_anchors(|ed| for made in &step.changes { ed.apply(&made.change); });
        self.run_broken = true;
        let selection = step.after.clone();
        self.reveal_changes(&selection);
        let cells = step.cells.as_ref().map(|c| c.1.clone()).unwrap_or_default();
        self.undo.push(step);
        Edit { changes: std::mem::take(&mut self.output), selection, cells, ..Default::default() }
    }

    /// Unfolds what hides the selection undo or redo puts back, which is where its edit was, so it can be seen (a caret
    /// past a section's ⋯ isn't hidden).
    fn reveal_changes(&mut self, selection: &[Span]) {
        let at: Vec<usize> = selection.iter().flat_map(|s| [s.location, s.end()]).collect();
        self.reveal_where(&at, true);
    }

    /// Ends the run of typing or deleting, so the next input starts a step of its own (the front end calls it after a
    /// pause, or when the caret is moved and back again).
    pub fn break_run(&mut self) { self.run_broken = true; }

    // MARK: For the rules

    /// Applies `c`, recording it for the front end and for undo.
    fn change(&mut self, c: Change) {
        let made = self.make(c);
        self.pending.push(made);
    }

    fn make(&mut self, change: Change) -> Made {
        let line = self.content.line_of(change.at);
        let inverse = self.apply(&change);
        Made { change, inverse, line }
    }

    fn apply(&mut self, c: &Change) -> Change {
        #[cfg(test)]
        let before = (!self.receiving && CHECK_DOCUMENTS.get()).then(|| self.check_documents_before());
        let inverse = self.content.apply(c);
        if !self.receiving {
            self.journal.changes.push(c.clone());
            self.journal.changed = true;
            #[cfg(test)]
            if let Some(before) = before { self.check_documents(before, c); }
        }
        *self.worked_out.borrow_mut() = None;
        self.lists.borrow_mut().clear();
        let end = c.at + c.removed;
        self.closers = std::mem::take(&mut self.closers).into_iter()
            .filter(|p| *p < c.at || *p >= end).map(|p| c.map(p)).collect();
        self.output.push(c.clone());
        inverse
    }

    /// Ends the step the changes since the last one make, joining it to the step before when both are the same run
    /// and nothing happened between them. `after` is the selection it leaves.
    fn commit(&mut self, run: Run, after: Vec<Span>) {
        let pending = std::mem::take(&mut self.pending);
        let cells = self.cell_cursors.take();
        let before = std::mem::replace(&mut self.step_before, after.clone());
        if pending.is_empty() {
            // Stepping over a closer moves the caret without a change, and the run of typing carries on past it.
            if run != Run::Alone && let Some(last) = self.undo.last_mut() && last.run == run && last.after == before {
                last.after = after;
            }
            return;
        }
        self.redo.clear();
        if run != Run::Alone && !self.run_broken
            && let Some(last) = self.undo.last_mut()
            && last.run == run && last.after == before {
            last.changes.extend(pending);
            last.after = after;
            if let (Some(last), Some((_, after))) = (last.cells.as_mut(), cells) { last.1 = after; }
            return;
        }
        self.run_broken = false;
        self.undo.push(Step { changes: pending, before, after, run, cells });
    }

    /// Replaces `sel` with `text`, which takes `kinds` (or, if none, the formatting before it on its line). The line
    /// `sel` starts in keeps its data, and lines the text makes get `new_line`'s. Gives the caret after it.
    fn insert(&mut self, sel: Span, text: &[u16], kinds: Option<Vec<String>>, new_line: LineData) -> usize {
        let kinds = kinds.unwrap_or_else(|| self.kinds_before(sel.location));
        let marks = if text.is_empty() { Vec::new() } else { kinds.into_iter().map(|k| (k, Span::new(0, text.len()))).collect() };
        let added = text.iter().filter(|c| **c == content::NEWLINE).count();
        let mut lines = vec![self.content.lines[self.content.line_of(sel.location)].clone()];
        lines.extend(std::iter::repeat_n(new_line, added));
        self.change(Change { at: sel.location, removed: sel.length, text: text.to_vec(), marks, objects: Vec::new(), lines });
        sel.location + text.len()
    }

    /// The formatting typed text takes at `at`: the character before's, on the same line.
    fn kinds_before(&self, at: usize) -> Vec<String> {
        if at == 0 || self.content.text[at - 1] == content::NEWLINE { return Vec::new(); }
        self.content.kinds_at(at - 1)
    }

    fn delete(&mut self, range: Span) {
        if range.length > 0 { self.insert(range, &[], Some(Vec::new()), LineData::default()); }
    }

    /// Gives line `line` the data `data`.
    fn set_line(&mut self, line: usize, data: LineData) {
        if self.content.lines[line] == data { return; }
        let at = self.content.start(line);
        self.change(Change { at, removed: 0, text: Vec::new(), marks: Vec::new(), objects: Vec::new(), lines: vec![data] });
    }

    /// Gives line `line` the style `style` (JSON), keeping its anchor and fold.
    fn set_style(&mut self, line: usize, style: Option<serde_json::Value>) {
        let mut data = self.content.lines[line].clone();
        data.style = style.and_then(|s| s.as_object().cloned());
        self.set_line(line, data);
    }

    fn beep(&mut self) { self.effects.push(Effect::Beep); }
}

/// A style's JSON.
fn style(name: &str) -> serde_json::Value { serde_json::json!({"style": name}) }
