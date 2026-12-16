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
        /// `json` is Stickler's own format, a note holding what was copied (`Copied::note`).
        PasteNote,
    }

    /// What copying the selection gives: Stickler's own format (a note's JSON), Markdown, and plain text.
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
        type NoteEditor;
        /// The note in `file` (its file's JSON, any format version), open for editing.
        fn open_editor(file: &str, settings: &EditSettings) -> Result<Box<NoteEditor>>;
        fn input(self: &mut NoteEditor, input: &Input, selection: &[Span]) -> EditResult;
        fn undo(self: &mut NoteEditor) -> EditResult;
        fn redo(self: &mut NoteEditor) -> EditResult;
        fn can_undo(self: &NoteEditor) -> bool;
        fn can_redo(self: &NoteEditor) -> bool;
        fn break_run(self: &mut NoteEditor);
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

pub struct NoteEditor {
    editor: Editor,
}

fn open_editor(file: &str, settings: &EditSettings) -> Result<Box<NoteEditor>, String> {
    let note = stickler_core::note::load(file).map_err(|e| e.0)?;
    let mut editor = Editor::new(Content::from_note(note), settings.into());
    editor.conform(&[]);
    Ok(Box::new(NoteEditor { editor }))
}

impl NoteEditor {
    fn input(&mut self, input: &Input, selection: &[Span]) -> EditResult {
        let Some(input) = core_input(input) else { return EditResult { changes: vec![], selection: vec![], beep: false } };
        self.editor.input(input, &core_spans(selection)).into()
    }
    fn undo(&mut self) -> EditResult { self.editor.undo().into() }
    fn redo(&mut self) -> EditResult { self.editor.redo().into() }
    fn can_undo(&self) -> bool { self.editor.can_undo() }
    fn can_redo(&self) -> bool { self.editor.can_redo() }
    fn break_run(&mut self) { self.editor.break_run() }
    fn set_settings(&mut self, settings: &EditSettings, selection: &[Span]) -> EditResult {
        self.editor.settings = settings.into();
        self.editor.conform(&core_spans(selection)).into()
    }
    fn smart_choice(&self) -> SmartChoice {
        match self.editor.content.smart_checklists() { Some(true) => SmartChoice::On, Some(false) => SmartChoice::Off, None => SmartChoice::UseSetting }
    }
    fn set_smart_choice(&mut self, choice: SmartChoice, selection: &[Span]) -> EditResult {
        let choice = match choice { SmartChoice::On => Some(true), SmartChoice::Off => Some(false), _ => None };
        self.editor.set_smart_checklists(choice, &core_spans(selection)).into()
    }
    fn done_sections(&self) -> Vec<DoneSection> {
        self.editor.done_sections().into_iter().map(|s| DoneSection {
            range: Span { location: s.range.location as u32, length: s.range.length as u32 }, count: s.count as u32,
        }).collect()
    }
    fn off_done_items(&self, at: u32, from: u32) -> u32 { self.editor.off_done_items(at as usize, from as usize) as u32 }
    fn file(&self) -> String { stickler_core::note::save(&self.editor.content.to_note()) }
    fn whole(&self) -> Change {
        let c = &self.editor.content;
        let all = c.fragment(CoreSpan::new(0, c.text.len()));
        (&CoreChange { at: 0, removed: 0, text: all.text, marks: all.marks, objects: all.objects, lines: c.lines.clone() }).into()
    }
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
    fn open_note(&self) -> std::sync::Arc<stickler_core::open_note::OpenNote> {
        use stickler_core::open_note::{NumberingOptions, OpenNote, ParagraphStyle};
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
        use stickler_core::open_note::{TextSpan, WidgetInput};
        let c = &self.editor.content;
        let inputs: Vec<WidgetInput> = c.objects.iter().filter(|(_, o)| o.list == "widgets")
            .map(|(at, o)| WidgetInput { location: *at as u32, json: serde_json::Value::Object(o.json.clone()).to_string() }).collect();
        if inputs.is_empty() { return Vec::new(); }
        let folded: Vec<TextSpan> = self.editor.fold_sections().iter().map(|s| s.hidden.into()).collect();
        // shortcut: tables' cells and objects' text (for tables of contents) aren't passed yet: tables are step 3h.
        self.open_note().widgets(inputs, Vec::new(), folded, Vec::new()).displays.into_iter().map(|d| WidgetChip {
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

    fn tag_names(&self) -> Vec<String> { self.editor.tag_names() }

    fn copy(&self, selection: &[Span]) -> Copied {
        let offset = self.editor.settings.utc_offset_minutes;
        let id = self.editor.content.to_note().get("id").and_then(|i| i.as_str()).unwrap_or("").to_string();
        // shortcut: stamps in ISO format, until the stamp format setting reaches Windows.
        let c = self.editor.copy(&core_spans(selection), &id,
            &|s| stickler_core::editor::markdown::iso_stamp_text_at(s, offset), &|_| None);
        Copied { note: serde_json::Value::Object(c.note).to_string(), markdown: c.markdown, plain: c.plain }
    }
}

fn number_format(f: &serde_json::Map<String, serde_json::Value>) -> stickler_core::open_note::NumberFormat {
    stickler_core::open_note::NumberFormat {
        style: f.get("style").and_then(|v| v.as_str()).unwrap_or("numbers").into(),
        punctuation: f.get("punctuation").and_then(|v| v.as_str()).unwrap_or("period").into(),
        background: f.get("background").and_then(|v| v.as_bool()).unwrap_or(true),
        background_color: f.get("backgroundColor").and_then(|v| v.as_i64()).map(|v| v as i32),
    }
}

fn operations(query: &str) -> Vec<ListRow> {
    stickler_core::editor::operations(query).into_iter().map(|(t, n)| ListRow { title: t.into(), detail: n.into() }).collect()
}

fn core_span(s: &Span) -> CoreSpan { CoreSpan::new(s.location as usize, s.length as usize) }

fn core_spans(s: &[Span]) -> Vec<CoreSpan> { s.iter().map(core_span).collect() }

fn merge_cursors(cursors: &[Span]) -> Vec<Span> { spans(stickler_core::editor::merged(&core_spans(cursors))) }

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
}
