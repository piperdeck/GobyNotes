//! The editing rules' tests, ported from the Mac's behaviour (specs/initiatives/edit-api.md, "Testing").
//!
//! Notes are written one line per line: a style tag first (`{b}` bullet, `{c}` and `{x}` checklist items, `{q}` quote,
//! `{n}` numbered, `{h1}`…`{h6}` headings, or `⟨…⟩` around any other style's JSON), then the text, tabs and all. `|` is
//! the caret, `«…»` a selection, and `↵` a line break (U+2028). Every check also undoes the input (the note must come
//! back exactly, formatting, objects and lines included), redoes it, and applies its changes to a copy of the note, as
//! a front end would, which must come out the same.

use super::content::{Change, Content, LineData, Placed};
use super::*;
use crate::parse::Span;
use serde_json::{Value as Json, json};

fn tag(data: &LineData) -> String {
    let Some(style) = &data.style else { return String::new() };
    let only = |keys: &[&str]| style.keys().all(|k| keys.contains(&k.as_str()));
    match data.name() {
        "bullet" if only(&["style"]) => "{b}".into(),
        "quote" if only(&["style"]) => "{q}".into(),
        "numbered" if only(&["style"]) => "{n}".into(),
        "checklist" if only(&["style", "checked"]) =>
            if style.get("checked") == Some(&Json::Bool(true)) { "{x}".into() } else { "{c}".into() },
        "heading" if only(&["style", "level"]) => format!("{{h{}}}", data.heading()),
        _ => format!("⟨{}⟩", Json::Object(style.clone())),
    }
}

fn untag(line: &str) -> (Option<Json>, &str) {
    let simple = [("{b}", json!({"style": "bullet"})), ("{q}", json!({"style": "quote"})), ("{n}", json!({"style": "numbered"})),
        ("{c}", json!({"style": "checklist", "checked": false})), ("{x}", json!({"style": "checklist", "checked": true}))];
    for (t, s) in simple { if let Some(rest) = line.strip_prefix(t) { return (Some(s), rest); } }
    for level in 1..=6 {
        if let Some(rest) = line.strip_prefix(&format!("{{h{level}}}")) { return (Some(json!({"style": "heading", "level": level})), rest); }
    }
    if let Some(rest) = line.strip_prefix('⟨') {
        let end = rest.find('⟩').unwrap();
        return (Some(serde_json::from_str(&rest[..end]).unwrap()), &rest[end + '⟩'.len_utf8()..]);
    }
    (None, line)
}

/// A note and its selection from the notation.
fn note(s: &str) -> (Content, Span) {
    let mut text = String::new();
    let mut styles = Vec::new();
    for (k, line) in s.split('\n').enumerate() {
        if k > 0 { text.push('\n'); }
        let (style, rest) = untag(line);
        if let Some(mut style) = style { style["line"] = k.into(); styles.push(style); }
        text.push_str(rest);
    }
    let text = text.replace('↵', "\u{2028}");
    let mut plain = String::new();
    let (mut start, mut end) = (None, None);
    for ch in text.chars() {
        let at = plain.encode_utf16().count();
        match ch { '|' | '«' => start = Some(at), '»' => end = Some(at), _ => plain.push(ch) }
    }
    let start = start.expect("no caret or selection");
    let note = json!({"text": plain, "styles": styles});
    (Content::from_note(note.as_object().unwrap().clone()), Span::new(start, end.map_or(0, |e| e - start)))
}

/// The notation for a note and its selection.
fn show(c: &Content, sel: Span) -> String {
    let mut out = String::new();
    for k in 0..c.line_count() {
        if k > 0 { out.push('\n'); }
        out.push_str(&tag(&c.lines[k]));
        for at in c.start(k)..=c.end(k) {
            if sel.length == 0 && at == sel.location { out.push('|'); }
            if sel.length > 0 && at == sel.location { out.push('«'); }
            if sel.length > 0 && at == sel.end() { out.push('»'); }
            if at < c.end(k) {
                let ch = c.text[at];
                out.push_str(&if ch == 0x2028 { "↵".into() } else { String::from_utf16_lossy(&[ch]) });
            }
        }
    }
    out
}

fn editor(c: Content) -> Editor { Editor::new(c, Settings::default()) }

/// Checks `edit` against a copy of `before` with its changes applied, as a front end applies them.
fn replays(before: &Content, edit: &Edit, after: &Content) {
    let mut copy = before.clone();
    for c in &edit.changes { copy.apply(c); }
    assert_eq!(&copy, after, "the changes, applied in order, don't make the note");
}

/// `input` at `before` gives `after`, and undo and redo take it back and forth exactly.
fn check(before: &str, input: Input, after: &str) { check_with(Settings::default(), before, input, after) }

fn check_with(settings: Settings, before: &str, input: Input, after: &str) {
    let (content, sel) = note(before);
    let mut ed = Editor::new(content.clone(), settings);
    let edit = ed.input(input.clone(), &[sel]);
    assert_eq!(show(&ed.content, edit.selection[0]), after, "{input:?} at {before:?}");
    replays(&content, &edit, &ed.content);
    let done = ed.content.clone();
    while ed.can_undo() {
        let was = ed.content.clone();
        let u = ed.undo();
        replays(&was, &u, &ed.content);
    }
    assert_eq!(ed.content, content, "undo doesn't give back {before:?}");
    while ed.can_redo() { ed.redo(); }
    assert_eq!(ed.content, done, "redo doesn't give back {after:?}");
}

/// Types `keys` one input at a time (each character typed, `⏎` Return, `⌫` Backspace, `⇥` Tab), then checks the
/// result, and that undoing everything gives the note back.
fn typing(before: &str, keys: &str, after: &str) -> Editor {
    let (content, mut sel) = note(before);
    let mut ed = editor(content.clone());
    for k in keys.chars() {
        let input = match k {
            '⏎' => Input::Return,
            '⌫' => Input::Backspace,
            '⇥' => Input::Tab,
            c => Input::Type { text: c.to_string(), kinds: None },
        };
        let edit = ed.input(input, &[sel]);
        sel = edit.selection[0];
    }
    assert_eq!(show(&ed.content, sel), after, "typing {keys:?} at {before:?}");
    let done = ed.content.clone();
    while ed.can_undo() { ed.undo(); }
    assert_eq!(ed.content, content, "undoing {keys:?} doesn't give back {before:?}");
    while ed.can_redo() { ed.redo(); }
    assert_eq!(ed.content, done);
    ed
}

fn ty(s: &str) -> Input { Input::Type { text: s.into(), kinds: None } }

// MARK: The model

#[test]
fn notes_load_and_save_as_they_were() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../format/fixtures/notes");
    let mut checked = 0;
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        if !name.ends_with(".json") || name.ends_with(".saved.json") { continue; }
        let Ok(loaded) = crate::note::load(&std::fs::read_to_string(&path).unwrap()) else { continue };
        let content = Content::from_note(loaded.clone());
        assert_eq!(crate::note::save(&content.to_note()), crate::note::save(&loaded), "{name}");
        checked += 1;
    }
    assert!(checked > 10);
}

#[test]
fn formatting_and_objects_move_with_the_text_and_come_back_on_undo() {
    let note = json!({
        "text": "ab\u{FFFC}cd ef",
        "bold": [[0, 4]],
        "highlights": [[5, 2, "green"]],
        "links": [{"location": 2, "url": "https://x", "title": "x"}],
    });
    let content = Content::from_note(note.as_object().unwrap().clone());
    let mut ed = editor(content.clone());
    // Typing inside bold text is bold; deleting across the link takes it, and undo puts it back.
    let e = ed.input(ty("X"), &[Span::new(1, 0)]);
    assert_eq!(e.selection, vec![Span::new(2, 0)]);
    assert_eq!(ed.content.marks["bold"], vec![Span::new(0, 5)]);
    assert_eq!(ed.content.objects.keys().copied().collect::<Vec<_>>(), vec![3]);
    ed.input(Input::Backspace, &[Span::new(1, 5)]);
    assert_eq!(String::from_utf16_lossy(&ed.content.text), "a ef");
    assert!(ed.content.objects.is_empty());
    assert_eq!(ed.content.marks["bold"], vec![Span::new(0, 1)]);
    assert_eq!(ed.content.marks["highlight-green"], vec![Span::new(1, 2)]);
    while ed.can_undo() { ed.undo(); }
    assert_eq!(ed.content, content);
    assert_eq!(ed.content.objects[&2], Placed { list: "links".into(), json: json!({"url": "https://x", "title": "x"}).as_object().unwrap().clone() });
}

#[test]
fn a_change_that_replaces_lines_says_what_each_line_holds() {
    let (mut c, _) = note("{b}one|\n{h2}two\nthree");
    let inverse = c.apply(&Change { at: 2, removed: 4, text: "X\nY".encode_utf16().collect(), marks: vec![], objects: vec![],
        lines: vec![LineData::default(), LineData::styled(json!({"style": "quote"}))] });
    assert_eq!(show(&c, Span::new(0, 0)), "|onX\n{q}Yo\nthree");
    c.apply(&inverse);
    assert_eq!(show(&c, Span::new(0, 0)), "{b}|one\n{h2}two\nthree");
}

// MARK: Typing and undo

#[test]
fn a_run_of_typing_is_one_undo_step() {
    let (content, _) = note("|");
    let mut ed = editor(content);
    let mut sel = Span::new(0, 0);
    for c in ["h", "i", " ", "t", "h", "e", "r", "e"] { sel = ed.input(ty(c), &[sel]).selection[0]; }
    ed.undo();
    assert_eq!(show(&ed.content, Span::new(0, 0)), "|");
    assert!(!ed.can_undo());
    // A click elsewhere ends the run.
    let mut sel = ed.redo().selection[0];
    sel = ed.input(ty("!"), &[sel]).selection[0];
    ed.input(ty("?"), &[Span::new(0, 0)]);
    let _ = sel;
    ed.undo();
    assert_eq!(String::from_utf16_lossy(&ed.content.text), "hi there!");
    ed.undo();
    assert_eq!(String::from_utf16_lossy(&ed.content.text), "hi there");
}

#[test]
fn typed_text_takes_the_formatting_before_it_or_what_the_front_end_says() {
    let note = json!({"text": "ab\ncd", "bold": [[0, 2]]});
    let mut ed = editor(Content::from_note(note.as_object().unwrap().clone()));
    ed.input(ty("x"), &[Span::new(2, 0)]);
    assert_eq!(ed.content.marks["bold"], vec![Span::new(0, 3)]);
    ed.input(Input::Type { text: "y".into(), kinds: Some(vec!["italic".into()]) }, &[Span::new(3, 0)]);
    assert_eq!(ed.content.marks["bold"], vec![Span::new(0, 3)]);
    assert_eq!(ed.content.marks["italic"], vec![Span::new(3, 1)]);
    // At the start of a line, nothing from the line above.
    ed.input(ty("z"), &[Span::new(5, 0)]);
    assert_eq!(ed.content.marks["bold"], vec![Span::new(0, 3)]);
}

// MARK: Triggers

#[test]
fn markdown_at_the_start_of_a_line_makes_structure() {
    typing("|", "- ", "{b}|");
    typing("|", "* ", "{b}|");
    typing("\t|", "- ", "{b}\t|");
    typing("|", "-[", "{c}|");
    typing("|", "- [ ] ", "{c}|");
    typing("|", "-[] ", "{c}|");
    typing("|", "-[x] ", "{x}|");
    typing("|", "> ", "{q}|");
    typing("|", "# ", "{h1}|");
    typing("|", "### ", "{h3}|");
    typing("|", "####### ", "####### |");
    typing("|", "1. ", "{n}|");
    typing("|", "a) ", "⟨{\"format\":{\"background\":true,\"punctuation\":\"parenthesis\",\"style\":\"lowerLetters\"},\"start\":\"auto\",\"style\":\"numbered\"}⟩|");
    typing("{n}one\n|", "1. ", "{n}one\n⟨{\"start\":\"restart\",\"style\":\"numbered\"}⟩|");
    typing("|text", "- ", "{b}|text");
    // Not in a quote, not past the start, not in code.
    typing("{q}|", "- ", "{q}- |");
    typing("a |", "- ", "a - |");
    typing("```\n|\n```", "- ", "```\n- |\n```");
}

#[test]
fn undo_after_a_trigger_gives_back_what_was_typed() {
    let (content, sel) = note("|");
    let mut ed = editor(content);
    let s = ed.input(ty("-"), &[sel]).selection[0];
    let s = ed.input(ty(" "), &[s]).selection[0];
    assert_eq!(show(&ed.content, s), "{b}|");
    let u = ed.undo();
    assert_eq!(show(&ed.content, u.selection[0]), "- |");
    ed.undo();
    assert_eq!(show(&ed.content, Span::new(0, 0)), "|");
}

// MARK: Return

#[test]
fn return_carries_lists_on_and_ends_them() {
    check("{b}one|", Input::Return, "{b}one\n{b}|");
    check("{x}done|", Input::Return, "{x}done\n{c}|");
    check("{q}said|", Input::Return, "{q}said\n{q}|");
    check("{n}first|", Input::Return, "{n}first\n{n}|");
    check("{b}\tone|", Input::Return, "{b}\tone\n{b}\t|");
    check("{b}o|ne", Input::Return, "{b}o\n{b}|ne");
    check("{b}|", Input::Return, "|");
    check("{b}\t|", Input::Return, "{b}|");
    check("plain|", Input::Return, "plain\n|");
    check("{b}«one»", Input::Return, "{b}\n{b}|");
}

#[test]
fn return_at_a_line_with_nested_lines_starts_the_first_of_them() {
    check("{b}parent|\n{c}\tchild", Input::Return, "{b}parent\n{c}\t|\n{c}\tchild");
    check("{b}parent|\n\tnote", Input::Return, "{b}parent\n\t|\n\tnote");
}

#[test]
fn return_in_a_heading() {
    check("{h2}|Title", Input::Return, "\n{h2}|Title");
    check("{h2}Ti|tle", Input::Return, "{h2}Ti\n|tle");
    check("{h2}Title|", Input::Return, "{h2}Title\n|");
}

#[test]
fn return_in_quotes() {
    check("{q}said\n{q}|", Input::Return, "{q}said\n{q}\n{q}|");
    check("{q}said\n{q}\n{q}|", Input::Return, "{q}said\n\n|");
    check("{q}\t|", Input::Return, "{q}|");
}

#[test]
fn return_after_a_fence_closes_it() {
    check("```|", Input::Return, "```\n|\n```");
    check("\t```swift|", Input::Return, "\t```swift\n\t|\n\t```");
    check("```\n```|", Input::Return, "```\n```\n|");
}

#[test]
fn line_breaks_stay_in_the_line() {
    check("{b}one|", Input::LineBreak, "{b}one↵|");
}

// MARK: Backspace and Delete

#[test]
fn backspace_at_the_start_of_a_line() {
    check("{h1}|Title", Input::Backspace, "|Title");
    check("{b}\t|item", Input::Backspace, "\t|item");
    check("\t|item", Input::Backspace, "|item");
    check("{b}|item", Input::Backspace, "|item");
    check("{b}one\n{c}|two", Input::Backspace, "{b}one\n|two");
    check("{b}one\n|two", Input::Backspace, "{b}one|two");
    // The line above keeps its style, even when it's empty.
    check("{h1}\n{b}|two", Input::Backspace, "{h1}\n|two");
    check("{h1}\n|two", Input::Backspace, "{h1}|two");
}

#[test]
fn backspace_deletes_whole_characters() {
    check("a👍🏽|", Input::Backspace, "a|");
    check("e\u{301}|x", Input::Backspace, "|x");
    check("ab«cd»", Input::Backspace, "ab|");
}

#[test]
fn delete_joins_the_next_line_without_its_indent() {
    check("one|\n\t\ttwo", Input::Delete, "one|two");
    check("{b}one|\n{c}two", Input::Delete, "{b}one|two");
    check("o|ne", Input::Delete, "o|e");
}

#[test]
fn deleting_lines_takes_what_is_nested() {
    check("one\n{b}t|wo\n{b}\tthree\nfour", Input::DeleteLines, "one\n|four");
    check("one\n{b}t|wo", Input::DeleteLines, "one|");
}

// MARK: Indentation

#[test]
fn tab_indents_with_nested_lines() {
    check("{b}o|ne\n{b}\ttwo\nthree", Input::Tab, "{b}\to|ne\n{b}\t\ttwo\nthree");
    check("{b}\to|ne", Input::Backtab, "{b}o|ne");
    check("{b}o|ne", Input::Backtab, "{b}o|ne");
    // A line already deeper than one level under its parent stays put.
    check("|one\n\t\t\tdeep", Input::Tab, "\t|one\n\t\t\tdeep");
    check("«one\ntwo»", Input::Tab, "\t«one\n\ttwo»");
    check_with(Settings { tab_types_tab: true, ..Default::default() }, "a|b", Input::Tab, "a\t|b");
}

#[test]
fn indenting_as_far_as_it_goes_beeps() {
    let (content, sel) = note(&format!("{}|x", "\t".repeat(10)));
    let mut ed = editor(content);
    let e = ed.input(Input::Tab, &[sel]);
    assert_eq!(e.effects, vec![Effect::Beep]);
    assert!(e.changes.is_empty());
}

#[test]
fn a_numbered_item_indented_starts_afresh() {
    check("⟨{\"start\":\"restart\",\"style\":\"numbered\"}⟩o|ne", Input::Tab, "{n}\to|ne");
    check("{n}o|ne", Input::Backtab, "o|ne");
}

#[test]
fn moving_lines_hops_over_nested_lines() {
    check("one\ntw|o", Input::MoveLinesUp, "tw|o\none");
    check("on|e\ntwo", Input::MoveLinesDown, "two\non|e");
    check("{b}a\n{b}\ta1\n{b}b|", Input::MoveLinesUp, "{b}b|\n{b}a\n{b}\ta1");
    check("{b}a|\n{b}\ta1\n{b}b\n{b}\tb1\nc", Input::MoveLinesDown, "{b}b\n{b}\tb1\n{b}a|\n{b}\ta1\nc");
    check("|one", Input::MoveLinesUp, "|one");
}

// MARK: Pairing

#[test]
fn brackets_and_quotes_close_themselves() {
    typing("|", "(", "(|)");
    typing("|", "()", "()|");
    typing("|", "(⌫", "|");
    typing("|x", "(", "(|x");
    typing("don|", "'", "don'|");
    typing("|", "\"", "\"|\"");
    typing("|", "-[", "{c}|");
    check("«word»", ty("("), "(«word»)");
    check("«one\ntwo»", ty("`"), "```\n«one\ntwo»\n```");
}

#[test]
fn smart_quotes_curl_and_pair_outside_code() {
    let settings = Settings { smart_quotes: Some(SmartQuotes { double: (0x201C, 0x201D), single: (0x2018, 0x2019) }), ..Default::default() };
    check_with(settings.clone(), "|", ty("\""), "“|”");
    check_with(settings.clone(), "don|", ty("'"), "don’|");
    check_with(settings.clone(), "`a|`", ty("\""), "`a\"|`");
    let (content, sel) = note("|");
    let mut ed = Editor::new(content, settings);
    let s = ed.input(ty("\""), &[sel]).selection[0];
    let s = ed.input(ty("\""), &[s]).selection[0];
    assert_eq!(show(&ed.content, s), "“”|");
}
