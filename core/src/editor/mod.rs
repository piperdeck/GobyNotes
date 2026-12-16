//! The edit API (specs/initiatives/edit-api.md): a note's content, owned by the core while it's open, the editing rules
//! that decide what each input does to it, and undo. A front end sends an `Input` with its selection and applies the
//! `Edit` that comes back; nothing else changes its text.
//!
//! The rules are ports of the Mac's (`NoteTextView` and its extensions), one module per feature, tried in the Mac's
//! order. Each takes the content and the selection and makes changes through `Editor::change`, which records them for
//! undo. Phase 1 acts at the main selection only; several cursors come in phase 3.

pub mod content;
pub use folding::FoldSection;
mod checklists;
mod editing;
mod folding;
mod formatting;
#[cfg(not(target_arch = "wasm32"))]
pub mod ffi;
mod indentation;
mod lists;
pub mod markdown;
mod objects;
pub use objects::{Completion, CompletionKind, MACROS};
mod pairing;
mod paste;
mod smart_checklists;
pub use smart_checklists::DoneSection;
pub use paste::Copied;
mod triggers;
#[cfg(test)]
mod tests;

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
    /// Smart checklists, for notes that don't say themselves (`Editor::smart_checklists`).
    pub smart_checklists: bool,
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
            smart_checklists: false,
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
    /// Deletes the checked item on the line holding `at`, in a smart checklist's Done section, with what's under it.
    DeleteDoneItem { at: usize },
    /// Unchecks everything in the Done section holding `at`.
    UncheckDone { at: usize },
    /// Deletes the Done section holding `at`.
    DeleteDone { at: usize },
    /// Folds or unfolds the line holding the caret; `recursive`, every foldable line inside it too.
    ToggleFold { recursive: bool },
    /// Unfolds whatever hides the selection (following a link to a heading inside a folded section).
    Reveal,
    /// Chooses `name` from the list at the caret (`Editor::completion`): a widget, table, numbered item or stamp by
    /// its name or an alias, or a tag's name.
    Complete { name: String },
    /// Puts an object (its list, `links`, `images`, `stamps`, `widgets`…, and its JSON without `location`) in place of
    /// the selection.
    InsertObject { list: String, json: Note },
    /// Pastes text: Markdown made structure, or with `plain`, exactly as it is (Plain Paste).
    Paste { text: String, plain: bool },
    /// Pastes Stickler's own format, a note holding what was copied (`Editor::copy`): everything kept.
    PasteNote { note: Note },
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
}

/// Which run of inputs a step belongs to: a run of typing, or of deleting, is undone together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Run { Alone, Typing, Deleting }

/// One undo step: its changes, the changes that undo them (in the order to apply them), and the selection either side.
#[derive(Debug, Clone)]
struct Step {
    forward: Vec<Change>,
    inverse: Vec<Change>,
    before: Vec<Span>,
    after: Vec<Span>,
    run: Run,
}

pub struct Editor {
    pub content: Content,
    pub settings: Settings,
    /// Closers put in by pairing, which typing the closer steps over.
    closers: BTreeSet<usize>,
    /// Where a bullet made by typing `- ` left the caret: `[` typed there makes it a checklist item.
    dash_bullet: Option<usize>,
    /// The formatting what's typed at a caret gets, when it's been set there (Ctrl+B with nothing selected).
    typing: Option<(usize, Vec<String>)>,
    undo: Vec<Step>,
    redo: Vec<Step>,
    /// The last step can't be added to (undo, redo, or the front end said so).
    run_broken: bool,
    // The input being worked out:
    output: Vec<Change>,
    pending: Vec<(Change, Change)>,
    step_before: Vec<Span>,
    effects: Vec<Effect>,
    /// The Done sections, which the input's changes may only leave be or take whole, and whether one didn't.
    guarded: Vec<Span>,
    refused: bool,
}

impl Editor {
    pub fn new(content: Content, settings: Settings) -> Editor {
        Editor {
            content, settings, closers: BTreeSet::new(), dash_bullet: None, typing: None, undo: Vec::new(), redo: Vec::new(),
            run_broken: false, output: Vec::new(), pending: Vec::new(), step_before: Vec::new(), effects: Vec::new(),
            guarded: Vec::new(), refused: false,
        }
    }

    /// Does what `input` does at `selection` (the main selection first).
    pub fn input(&mut self, input: Input, selection: &[Span]) -> Edit {
        let len = self.content.text.len();
        let clamp = |s: &Span| { let a = s.location.min(len); Span::new(a, s.length.min(len - a)) };
        let selection: Vec<Span> = selection.iter().map(clamp).collect();
        let Some(&sel) = selection.first() else { return Edit::default() };
        self.step_before = selection.clone();
        let dash_bullet = self.dash_bullet.take();
        let typing = self.typing.take().filter(|(at, _)| sel.length == 0 && *at == sel.location).map(|(_, k)| k);
        let smart = self.smart_checklists();
        if smart {
            let sections = self.done_sections();
            if self.refuses(&input, sel, &sections) { return Edit { selection, ..Default::default() }; }
            self.guarded = sections.into_iter().map(|s| s.range).collect();
        }
        let folds = match &input {
            Input::ToggleFold { .. } | Input::Reveal => None,
            input => self.at_folds(input, sel),
        };
        let done = if folds.is_some() { folds } else { match input {
            Input::Type { text, kinds } => self.type_text(&text, kinds.or(typing), sel, dash_bullet),
            Input::Return => self.newline(sel),
            Input::LineBreak => {
                let caret = self.insert(sel, &[content::LINE_BREAK], None, LineData::default());
                Some((Span::new(caret, 0), Run::Typing))
            }
            Input::Tab if self.settings.tab_types_tab => {
                let caret = self.insert(sel, &[content::TAB], None, LineData::default());
                Some((Span::new(caret, 0), Run::Typing))
            }
            Input::Backtab if self.settings.tab_types_tab => None,
            Input::Tab | Input::Indent => self.shift_indent(sel, 1),
            Input::Backtab | Input::Outdent => self.shift_indent(sel, -1),
            Input::Backspace => self.delete_backward(sel),
            Input::Delete => self.delete_forward(sel),
            Input::MoveLinesUp => self.move_lines(sel, true),
            Input::MoveLinesDown => self.move_lines(sel, false),
            Input::DeleteLines => self.delete_lines(sel),
            Input::DeleteWordBackward => self.delete_word(sel, false),
            Input::DeleteWordForward => self.delete_word(sel, true),
            Input::ToggleFormat(kind) => self.toggle_format(&kind, sel, typing),
            Input::ClearFormatting => self.clear_formatting(sel, typing),
            Input::ToggleCode => self.toggle_code(sel),
            Input::ToggleCodeBlock => self.toggle_code_block(sel),
            Input::SetHeading(level) => self.set_heading(level.min(6), sel),
            Input::ToggleList(kind) => self.toggle_list(&kind, sel),
            Input::SetTextStyle(style) => self.set_text_style(&style, sel),
            Input::ToggleChecked { nested, at } => self.toggle_checked(sel, nested, at.map(|a| a.min(len))),
            Input::DeleteDoneItem { at } => self.delete_done_item(at, sel),
            Input::UncheckDone { at } => self.uncheck_done(at, sel),
            Input::DeleteDone { at } => self.delete_done(at, sel),
            Input::ToggleFold { recursive } => self.toggle_fold(sel, recursive),
            Input::Reveal => { self.reveal(&[sel.location, sel.end()]); Some((sel, Run::Alone)) }
            Input::Complete { name } => self.complete(&name, sel),
            Input::InsertObject { list, json } => self.insert_object(&list, json, sel),
            Input::Paste { text, plain } => {
                let kinds = typing.clone().unwrap_or_else(|| self.kinds_before(sel.location));
                let offset = self.settings.utc_offset_minutes;
                self.paste_text(&text, plain, sel, kinds, offset)
            }
            Input::PasteNote { note } => self.paste_note(note, sel),
        } };
        self.guarded.clear();
        if std::mem::take(&mut self.refused) {
            // A Done section can't be cut into: what the input did is taken back.
            for (_, inverse) in std::mem::take(&mut self.pending).iter().rev() { self.apply(inverse); }
            return Edit { changes: std::mem::take(&mut self.output), selection, effects: Vec::new() };
        }
        let edited = !self.pending.is_empty();
        // Putting the checklists in order is part of the edit's own step.
        let done = done.map(|(after, run)| (if smart && edited { self.tidy(after) } else { after }, run));
        let selection = match done {
            Some((after, run)) => { self.commit(run, vec![after]); vec![after] }
            None => selection,
        };
        if edited {
            self.drop_stale_folds();
            // What an edit leaves hidden (typing into a folded heading's section) is shown.
            let at: Vec<usize> = selection.iter().flat_map(|s| [s.location, s.end()]).collect();
            self.reveal(&at);
        }
        Edit { changes: std::mem::take(&mut self.output), selection, effects: std::mem::take(&mut self.effects) }
    }

    /// The formatting a caret at `at` types with: what was set there, or the formatting before it.
    pub fn typing_kinds(&self, at: usize) -> Vec<String> {
        match &self.typing { Some((t, kinds)) if *t == at => kinds.clone(), _ => self.kinds_before(at.min(self.content.text.len())) }
    }

    pub fn can_undo(&self) -> bool { !self.undo.is_empty() }
    pub fn can_redo(&self) -> bool { !self.redo.is_empty() }

    /// Takes back the last step, putting the selection back as it was before it.
    pub fn undo(&mut self) -> Edit {
        let Some(step) = self.undo.pop() else { return Edit::default() };
        for c in &step.inverse { self.apply(c); }
        self.run_broken = true;
        let selection = step.before.clone();
        self.reveal_changes(&step.inverse, &selection);
        self.redo.push(step);
        Edit { changes: std::mem::take(&mut self.output), selection, effects: Vec::new() }
    }

    pub fn redo(&mut self) -> Edit {
        let Some(step) = self.redo.pop() else { return Edit::default() };
        for c in &step.forward { self.apply(c); }
        self.run_broken = true;
        let selection = step.after.clone();
        self.reveal_changes(&step.forward, &selection);
        self.undo.push(step);
        Edit { changes: std::mem::take(&mut self.output), selection, effects: Vec::new() }
    }

    /// Unfolds what hides the selection undo or redo puts back, which is where its edit was, so it can be seen (a caret
    /// past a section's ⋯ isn't hidden).
    fn reveal_changes(&mut self, _changes: &[Change], selection: &[Span]) {
        let at: Vec<usize> = selection.iter().flat_map(|s| [s.location, s.end()]).collect();
        self.reveal_where(&at, true);
    }

    /// Ends the run of typing or deleting, so the next input starts a step of its own (the front end calls it after a
    /// pause, or when the caret is moved and back again).
    pub fn break_run(&mut self) { self.run_broken = true; }

    // MARK: For the rules

    /// Applies `c`, recording it for the front end and for undo.
    fn change(&mut self, c: Change) {
        self.guard(&c);
        let inverse = self.apply(&c);
        self.pending.push((c, inverse));
    }

    fn apply(&mut self, c: &Change) -> Change {
        let inverse = self.content.apply(c);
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
        let before = std::mem::replace(&mut self.step_before, after.clone());
        if pending.is_empty() {
            // Stepping over a closer moves the caret without a change, and the run of typing carries on past it.
            if run != Run::Alone && let Some(last) = self.undo.last_mut() && last.run == run && last.after == before {
                last.after = after;
            }
            return;
        }
        self.redo.clear();
        let (forward, mut inverse): (Vec<Change>, Vec<Change>) = pending.into_iter().unzip();
        inverse.reverse();
        if run != Run::Alone && !self.run_broken
            && let Some(last) = self.undo.last_mut()
            && last.run == run && last.after == before {
            last.forward.extend(forward);
            inverse.append(&mut last.inverse);
            last.inverse = inverse;
            last.after = after;
            return;
        }
        self.run_broken = false;
        self.undo.push(Step { forward, inverse, before, after, run });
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
