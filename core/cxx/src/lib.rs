//! The core for C++, through `cxx` (specs/initiatives/edit-api.md, "Bindings"): the edit API's `NoteEditor` with the
//! same records UniFFI gives Swift and Kotlin (`stickler_core::editor::ffi`), flattened where `cxx` needs it: no
//! `Option` (an empty string is none) and no enums with data (an input is a kind and its fields). Text is UTF-8 here;
//! positions are UTF-16, as everywhere in Stickler. Kept in step with the core by hand, as the front end needs more.

use stickler_core::editor::content::{Change as CoreChange, Content};
use stickler_core::editor::{Edit, Editor, Effect, Input as CoreInput, Settings, SmartQuotes};
use stickler_core::parse::Span as CoreSpan;

#[cxx::bridge(namespace = "stickler")]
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
    }

    enum InputKind {
        Type,
        Return,
        LineBreak,
        Tab,
        Backtab,
        Backspace,
        Delete,
        Indent,
        Outdent,
        MoveLinesUp,
        MoveLinesDown,
        DeleteLines,
    }

    /// What the person did. `text` is what was typed (`Type`), which takes the formatting `kinds` when `has_kinds`
    /// (otherwise the formatting before it).
    struct Input {
        kind: InputKind,
        text: String,
        kinds: Vec<String>,
        has_kinds: bool,
    }

    /// `auto_pairs`: the straight openers whose pairs close themselves. `smart_quotes`: empty, or the four curly
    /// quotes `"` and `'` become outside code (double opening and closing, single opening and closing).
    struct EditSettings {
        auto_pairs: String,
        smart_quotes: String,
        tab_types_tab: bool,
    }

    extern "Rust" {
        type NoteEditor;
        /// The note in `file` (its file's JSON, any format version), open for editing.
        fn open_editor(file: &str, settings: &EditSettings) -> Result<Box<NoteEditor>>;
        fn input(self: &mut NoteEditor, input: &Input, selection: &[Span]) -> EditResult;
        fn undo(self: &mut NoteEditor) -> EditResult;
        fn redo(self: &mut NoteEditor) -> EditResult;
        fn can_undo(self: &NoteEditor) -> bool;
        fn can_redo(self: &NoteEditor) -> bool;
        fn break_run(self: &mut NoteEditor);
        fn set_settings(self: &mut NoteEditor, settings: &EditSettings);
        /// The note as its file, to save.
        fn file(self: &NoteEditor) -> String;
        /// Everything to show, as one change into an empty document.
        fn whole(self: &NoteEditor) -> Change;
        /// The note's text, for checking a front end's copy.
        fn text(self: &NoteEditor) -> String;
    }
}

use ffi::*;

pub struct NoteEditor {
    editor: Editor,
}

fn open_editor(file: &str, settings: &EditSettings) -> Result<Box<NoteEditor>, String> {
    let note = stickler_core::note::load(file).map_err(|e| e.0)?;
    Ok(Box::new(NoteEditor { editor: Editor::new(Content::from_note(note), settings.into()) }))
}

impl NoteEditor {
    fn input(&mut self, input: &Input, selection: &[Span]) -> EditResult {
        let selection: Vec<CoreSpan> = selection.iter().map(|s| CoreSpan::new(s.location as usize, s.length as usize)).collect();
        let Some(input) = core_input(input) else { return EditResult { changes: vec![], selection: vec![], beep: false } };
        self.editor.input(input, &selection).into()
    }
    fn undo(&mut self) -> EditResult { self.editor.undo().into() }
    fn redo(&mut self) -> EditResult { self.editor.redo().into() }
    fn can_undo(&self) -> bool { self.editor.can_undo() }
    fn can_redo(&self) -> bool { self.editor.can_redo() }
    fn break_run(&mut self) { self.editor.break_run() }
    fn set_settings(&mut self, settings: &EditSettings) { self.editor.settings = settings.into(); }
    fn file(&self) -> String { stickler_core::note::save(&self.editor.content.to_note()) }
    fn whole(&self) -> Change {
        let c = &self.editor.content;
        let all = c.fragment(CoreSpan::new(0, c.text.len()));
        (&CoreChange { at: 0, removed: 0, text: all.text, marks: all.marks, objects: all.objects, lines: c.lines.clone() }).into()
    }
    fn text(&self) -> String { String::from_utf16_lossy(&self.editor.content.text) }
}

fn core_input(i: &Input) -> Option<CoreInput> {
    Some(match i.kind {
        InputKind::Type => CoreInput::Type { text: i.text.clone(), kinds: i.has_kinds.then(|| i.kinds.clone()) },
        InputKind::Return => CoreInput::Return,
        InputKind::LineBreak => CoreInput::LineBreak,
        InputKind::Tab => CoreInput::Tab,
        InputKind::Backtab => CoreInput::Backtab,
        InputKind::Backspace => CoreInput::Backspace,
        InputKind::Delete => CoreInput::Delete,
        InputKind::Indent => CoreInput::Indent,
        InputKind::Outdent => CoreInput::Outdent,
        InputKind::MoveLinesUp => CoreInput::MoveLinesUp,
        InputKind::MoveLinesDown => CoreInput::MoveLinesDown,
        InputKind::DeleteLines => CoreInput::DeleteLines,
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
            selection: e.selection.iter().map(|s| Span { location: s.location as u32, length: s.length as u32 }).collect(),
            beep: e.effects.contains(&Effect::Beep),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_is_edited_from_cpp_s_side() {
        let file = r#"{"id": "6F9619FF-8B86-D011-B42D-00C04FC964FF", "formatVersion": 2, "text": "one", "styles": [{"line": 0, "style": "bullet"}]}"#;
        let settings = EditSettings { auto_pairs: "([".into(), smart_quotes: String::new(), tab_types_tab: false };
        let mut ed = open_editor(file, &settings).unwrap();
        let input = Input { kind: InputKind::Return, text: String::new(), kinds: vec![], has_kinds: false };
        let e = ed.input(&input, &[Span { location: 3, length: 0 }]);
        assert_eq!(e.selection, vec![Span { location: 4, length: 0 }]);
        assert_eq!(e.changes[0].lines[1].style, r#"{"style":"bullet"}"#);
        assert_eq!(ed.text(), "one\n");
        ed.undo();
        assert_eq!(ed.whole().text, "one");
    }
}
