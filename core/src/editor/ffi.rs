//! The edit API through UniFFI (Swift, Kotlin): `NoteEditor`, a note open for editing, with plain records for its
//! inputs and edits (specs/initiatives/edit-api.md, "The wire"). The `cxx` bridge for Qt carries the same records.

use super::content::{Change, Content, LineData, Placed};
use super::{Edit, Editor, Effect, Input, Settings, SmartQuotes};
use crate::CoreError;
use crate::open_note::{NumberFormat, TextSpan};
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
    /// Deletes the checked item on the line holding `at`, in a Done section, with what's under it.
    DeleteDoneItem { at: u32 },
    /// Unchecks everything in the Done section holding `at`.
    UncheckDone { at: u32 },
    /// Deletes the Done section holding `at`.
    DeleteDone { at: u32 },
    ToggleFold { recursive: bool },
    Reveal,
    Complete { name: String },
    /// One of math's operations, by its name, in place of the selection (which goes in its first box).
    InsertOperation { name: String },
    /// `json` is the object's JSON without `location`.
    InsertObject { list: String, json: String },
    Paste { text: String, plain: bool },
    /// `note` is Stickler's own format, as `NoteEditor::copy` gives it.
    PasteNote { note: String },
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
    /// Smart checklists, for notes that don't choose themselves.
    pub smart_checklists: bool,
}

/// A smart checklist's Done section: where its header's line starts, everything it takes up, and how many checked
/// items it holds.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct DoneSectionInfo {
    pub header: u32,
    pub range: TextSpan,
    pub count: u32,
}

/// What a list could complete at the caret.
#[derive(Debug, Clone, uniffi::Record)]
pub struct CompletionInfo {
    pub kind: String,
    pub range: TextSpan,
    pub query: String,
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
}

/// Cursors that overlap or meet made one: the main one first (as given), then the rest in the text's order.
#[uniffi::export]
pub fn merge_cursors(cursors: Vec<TextSpan>) -> Vec<TextSpan> { super::merged(&spans(&cursors)).into_iter().map(Into::into).collect() }

/// A note open for editing: the core holds its content, and the front end applies what each input changes.
#[derive(uniffi::Object)]
pub struct NoteEditor {
    editor: Mutex<Editor>,
}

#[uniffi::export]
impl NoteEditor {
    /// The note in `file` (its file's JSON, any format version), open for editing.
    #[uniffi::constructor]
    pub fn new(file: String, settings: EditSettings) -> Result<Arc<Self>, CoreError> {
        let note = crate::note::load(&file).map_err(|e| CoreError::NotANote(e.0))?;
        let mut editor = Editor::new(Content::from_note(note), settings.into());
        editor.conform(&[]);
        Ok(Arc::new(NoteEditor { editor: Mutex::new(editor) }))
    }

    pub fn input(&self, input: EditInput, selection: Vec<TextSpan>) -> EditResult {
        self.editor.lock().unwrap().input(input.into(), &spans(&selection)).into()
    }

    pub fn undo(&self) -> EditResult { self.editor.lock().unwrap().undo().into() }
    pub fn redo(&self) -> EditResult { self.editor.lock().unwrap().redo().into() }
    pub fn can_undo(&self) -> bool { self.editor.lock().unwrap().can_undo() }
    pub fn can_redo(&self) -> bool { self.editor.lock().unwrap().can_redo() }
    /// Ends the run of typing or deleting, so the next input is undone on its own.
    pub fn break_run(&self) { self.editor.lock().unwrap().break_run() }
    /// The formatting a caret at `at` types with.
    pub fn typing_kinds(&self, at: u32) -> Vec<String> { self.editor.lock().unwrap().typing_kinds(at as usize) }
    /// The text style of the line holding `at`, as `SetTextStyle` names them.
    pub fn text_style(&self, at: u32) -> String { self.editor.lock().unwrap().text_style(at as usize) }
    /// What a list could complete at a caret at `at`: `widgets`, `stamps`, `operations` (math's), `variables` or `tags`, what a choice replaces, and what's
    /// typed after the character or `#`.
    pub fn completion(&self, at: u32) -> Option<CompletionInfo> {
        let c = self.editor.lock().unwrap().completion(at as usize)?;
        Some(CompletionInfo { kind: c.kind.name().into(), range: c.range.into(), query: c.query })
    }
    /// The widget list's rows for `query`: (the name offered, its own name).
    pub fn macros(&self, query: String, stamps_only: bool) -> Vec<WidgetAlias> {
        self.editor.lock().unwrap().macros(&query, stamps_only).into_iter().map(|(alias, name)| WidgetAlias { alias, name }).collect()
    }
    /// The rows for `operations` (what each puts in, with `□` for each number, and its name, which chooses it).
    pub fn operations(&self, query: String) -> Vec<ListRow> { super::operations(&query).into_iter().map(|(t, n)| ListRow { title: t.into(), detail: n.into() }).collect() }
    /// The rows for `variables` at a caret at `at` (each name, which chooses it, and its value).
    pub fn variables(&self, at: u32) -> Vec<ListRow> {
        self.editor.lock().unwrap().variables(at as usize).into_iter().map(|(title, detail)| ListRow { title, detail }).collect()
    }
    /// Whether `InsertOperation` can put one in place of `selection`.
    pub fn takes_operation(&self, selection: TextSpan) -> bool { self.editor.lock().unwrap().takes_operation(spans(&[selection])[0]) }
    /// Where the variable whose name is selected where it's set is set and used, `selection` first; empty when that's not
    /// what's selected. A cursor at each renames it.
    pub fn variable_uses(&self, selection: TextSpan) -> Vec<TextSpan> {
        self.editor.lock().unwrap().variable_uses(spans(&[selection])[0]).into_iter().map(Into::into).collect()
    }
    /// What math draws: its answers, and the numbers, names and empty boxes it outlines.
    pub fn math(&self) -> MathInfo {
        let m = self.editor.lock().unwrap().math();
        MathInfo {
            answers: m.answers.into_iter().map(|a| MathAnswer { location: a.location as u32, error: a.text == "err", text: a.text }).collect(),
            terms: m.terms.into_iter().map(|t| t.range.into()).collect(),
        }
    }
    pub fn tag_names(&self) -> Vec<String> { self.editor.lock().unwrap().tag_names() }
    /// Gives what changes in the note for the new settings (smart checklists turned on or off).
    pub fn set_settings(&self, settings: EditSettings, selection: Vec<TextSpan>) -> EditResult {
        let mut ed = self.editor.lock().unwrap();
        ed.settings = settings.into();
        ed.conform(&spans(&selection)).into()
    }
    /// Whether this note uses smart checklists, by its own choice or the setting.
    pub fn smart_checklists(&self) -> bool { self.editor.lock().unwrap().smart_checklists() }
    /// Turns them on or off for this note (none: the setting decides).
    pub fn set_smart_checklists(&self, choice: Option<bool>, selection: Vec<TextSpan>) -> EditResult {
        self.editor.lock().unwrap().set_smart_checklists(choice, &spans(&selection)).into()
    }
    pub fn done_sections(&self) -> Vec<DoneSectionInfo> {
        let ed = self.editor.lock().unwrap();
        ed.done_sections().into_iter().map(|s| DoneSectionInfo { header: s.range.location as u32, range: s.range.into(), count: s.count as u32 }).collect()
    }
    /// Where a caret moved from `from` to `at` goes: one can't sit on a Done section's items.
    pub fn off_done_items(&self, at: u32, from: u32) -> u32 { self.editor.lock().unwrap().off_done_items(at as usize, from as usize) as u32 }

    /// The note as its file, to save.
    pub fn file(&self) -> String { crate::note::save(&self.editor.lock().unwrap().content.to_note()) }

    /// Everything the front end shows, as one change from an empty note: what it applies to start.
    pub fn whole(&self) -> TextChange {
        let ed = self.editor.lock().unwrap();
        let c = &ed.content;
        let all = c.fragment(Span::new(0, c.text.len()));
        let lines = (0..c.line_count()).map(|k| c.lines[k].clone()).collect();
        (&Change { at: 0, removed: 0, text: all.text, marks: all.marks, objects: all.objects, lines }).into()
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
            smart_checklists: s.smart_checklists,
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
            EditInput::DeleteDoneItem { at } => Input::DeleteDoneItem { at: at as usize },
            EditInput::UncheckDone { at } => Input::UncheckDone { at: at as usize },
            EditInput::DeleteDone { at } => Input::DeleteDone { at: at as usize },
            EditInput::ToggleFold { recursive } => Input::ToggleFold { recursive },
            EditInput::Reveal => Input::Reveal,
            EditInput::Complete { name } => Input::Complete { name },
            EditInput::InsertOperation { name } => Input::InsertOperation { name },
            EditInput::Paste { text, plain } => Input::Paste { text, plain },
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

impl From<Edit> for EditResult {
    fn from(e: Edit) -> Self {
        EditResult {
            changes: e.changes.iter().map(Into::into).collect(),
            selection: e.selection.into_iter().map(Into::into).collect(),
            effects: e.effects.into_iter().map(|e| match e { Effect::Beep => EditEffect::Beep }).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_is_edited_through_the_ffi() {
        let file = r#"{"id": "6F9619FF-8B86-D011-B42D-00C04FC964FF", "formatVersion": 2, "text": "one", "styles": [{"line": 0, "style": "bullet"}]}"#;
        let settings = EditSettings { auto_pairs: vec!["(".into()], smart_quotes: None, tab_types_tab: false, numbered_formats: vec![],
            widget_char: String::new(), widget_aliases: vec![], smart_checklists: false };
        let ed = NoteEditor::new(file.into(), settings).unwrap();
        let e = ed.input(EditInput::Return, vec![TextSpan { location: 3, length: 0 }]);
        assert_eq!(e.selection, vec![TextSpan { location: 4, length: 0 }]);
        assert_eq!(e.changes[0].text, "\n");
        assert_eq!(e.changes[0].lines[1].style.as_deref(), Some(r#"{"style":"bullet"}"#));
        assert!(ed.file().contains("\"text\" : \"one\\n\""));
        ed.undo();
        assert!(ed.file().contains("\"text\" : \"one\""));
        assert_eq!(ed.whole().lines.len(), 1);
    }
}
