//! The editing rules' tests, ported from the Mac's behaviour (specs/old/edit-api.md, "Testing").
//!
//! Notes are written one line per line: a style tag first (`{b}` bullet, `{c}` and `{x}` checklist items, `{q}` quote,
//! `{n}` numbered, `{h1}`…`{h6}` headings, or `⟨…⟩` around any other style's JSON), then `▸` if it's folded, then the
//! text, tabs and all. `|` is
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
pub(super) fn note(s: &str) -> (Content, Span) {
    let mut text = String::new();
    let mut styles = Vec::new();
    let mut collapsed = Vec::new();
    for (k, line) in s.split('\n').enumerate() {
        if k > 0 { text.push('\n'); }
        let (style, rest) = untag(line);
        if let Some(mut style) = style { style["line"] = k.into(); styles.push(style); }
        let rest = match rest.strip_prefix('▸') { Some(r) => { collapsed.push(k); r } None => rest };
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
    let note = json!({"text": plain, "styles": styles, "collapsed": collapsed});
    (Content::from_note(note.as_object().unwrap().clone()), Span::new(start, end.map_or(0, |e| e - start)))
}

/// The notation for a note and its selection.
pub(super) fn show(c: &Content, sel: Span) -> String {
    let mut out = String::new();
    for k in 0..c.line_count() {
        if k > 0 { out.push('\n'); }
        out.push_str(&tag(&c.lines[k]));
        if c.lines[k].folded { out.push('▸'); }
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
pub(super) fn replays(before: &Content, edit: &Edit, after: &Content) {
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
            '⇤' => Input::Backtab,
            '⌦' => Input::Delete,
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

pub(super) fn ty(s: &str) -> Input { Input::Type { text: s.into(), kinds: None } }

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
    typing("|", "-[x] ", "{c}x] |");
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
    // Its indentation goes first, a level at a time and with what's nested under it, then its style.
    check("{b}\t\t|item", Input::Backspace, "{b}\t|item");
    check("{b}\t|item\n{b}\t\tunder", Input::Backspace, "{b}|item\n{b}\tunder");
    check("\t|item", Input::Backspace, "|item");
    check("{q}\t|item", Input::Backspace, "{q}|item");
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

// MARK: The Mac's checks (apps/macos/Sources/GobyChecks: EditorTests, IndentationTests), as they read there

fn smart() -> Settings {
    Settings { smart_quotes: Some(SmartQuotes { double: (0x201C, 0x201D), single: (0x2018, 0x2019) }), ..Default::default() }
}

fn typing_with(settings: Settings, before: &str, keys: &str) -> (Editor, Span) {
    let (content, mut sel) = note(before);
    let mut ed = Editor::new(content, settings);
    for k in keys.chars() {
        let input = match k { '⏎' => Input::Return, '⌫' => Input::Backspace, c => ty(&c.to_string()) };
        sel = ed.input(input, &[sel]).selection[0];
    }
    (ed, sel)
}

#[test]
fn mac_list_shortcuts() {
    typing("|", "* hello", "{b}hello|");
    typing("|", "-[buy milk", "{c}buy milk|");
    typing("|", "- [eggs", "{c}eggs|");
    typing("|", "-[ ] task", "{c}task|");
    typing("|", "-[] task", "{c}task|");
    typing("|", "-[x] done", "{c}x] done|");
    typing("|", "a * b -[c", "a * b -[c|]");
    typing("|", "* -[x", "{c}x|");
    typing("|", "- milk⏎eggs", "{b}milk\n{b}eggs|");
    typing("|", "- [ ] task", "{c}task|");
    typing("|", "- [x] done", "{c}x] done|");
    typing("|", "- a⌫[", "{b}[|]");
}

#[test]
fn mac_return_key() {
    typing("|", "* a⏎b", "{b}a\n{b}b|");
    typing("|", "-[] done⏎next", "{c}done\n{c}next|");
    typing("|", "* a⏎⏎plain", "{b}a\nplain|");
    typing("|", "* a⏎⇥", "{b}a\n{b}\t|");
    typing("{b}a\n{b}\t|", "⏎", "{b}a\n{b}|");
    typing("|", "x⇥⏎y", "\tx\n\ty|");
    check("{b}ab|cd", Input::Return, "{b}ab\n{b}|cd");
    check("{c}a\n{c}|", Input::Return, "{c}a\n|");
    check("{h1}Title|", Input::Return, "{h1}Title\n|");
    check("{q}a|", Input::Return, "{q}a\n{q}|");
    check("{q}|", Input::Return, "|");
    typing("|", "1. a⏎⏎", "{n}a\n|");
    check("{b}A|\n{x}\ta1\nB", Input::Return, "{b}A\n{c}\t|\n{x}\ta1\nB");
    check("Plain|\n\t\tdeep", Input::Return, "Plain\n\t\t|\n\t\tdeep");
    check("{b}A|\nB", Input::Return, "{b}A\n{b}|\nB");
}

#[test]
fn mac_caret_and_deleting() {
    typing("he|llo world", "X", "heX|llo world");
    typing("he|llo world", "X⌫", "he|llo world");
    typing("{b}one\n{b}t|wo", "X", "{b}one\n{b}tX|wo");
    typing("{b}\t|a", "⌫⌫", "|a");
    check("a|\n{b}b", Input::Delete, "a|b");
}

#[test]
fn mac_moving_lines() {
    check("a\nb|b\nc", Input::MoveLinesUp, "b|b\na\nc");
    check("a\nb|b\nc", Input::MoveLinesDown, "a\nc\nb|b");
    check("x\n«a\nb\n»y", Input::MoveLinesUp, "«a\nb\n»x\ny");
    check("|A\n\ta1\n\t\ta2\nB", Input::MoveLinesDown, "B\n|A\n\ta1\n\t\ta2");
    check("A\n\ta1\n|B\nC\n\tc1", Input::MoveLinesUp, "|B\nA\n\ta1\nC\n\tc1");
    check("A\n\ta1\n|B\nC\n\tc1", Input::MoveLinesDown, "A\n\ta1\nC\n\tc1\n|B");
    check("P\n\tp1\n\t\tp1a\n\t|p2", Input::MoveLinesUp, "P\n\t|p2\n\tp1\n\t\tp1a");
    check("P\n\t|p2\n\tp1\n\t\tp1a", Input::MoveLinesDown, "P\n\tp1\n\t\tp1a\n\t|p2");
    // Formatting comes along.
    let note = json!({"text": "x\na\nb\ny", "bold": [[2, 1]]});
    let mut ed = editor(Content::from_note(note.as_object().unwrap().clone()));
    let e = ed.input(Input::MoveLinesUp, &[Span::new(2, 4)]);
    assert_eq!(String::from_utf16_lossy(&ed.content.text), "a\nb\nx\ny");
    assert_eq!(e.selection, vec![Span::new(0, 4)]);
    assert_eq!(ed.content.marks["bold"], vec![Span::new(0, 1)]);
}

#[test]
fn mac_indenting() {
    check("{b}|A\n{b}\ta1\n{b}\t\ta2\n{b}B", Input::Tab, "{b}\t|A\n{b}\t\ta1\n{b}\t\t\ta2\n{b}B");
    check("{b}\t|A\n{b}\t\ta1\n{b}\t\t\ta2\n{b}B", Input::Backtab, "{b}|A\n{b}\ta1\n{b}\t\ta2\n{b}B");
    check("A\n\t|a1\n\t\ta2\n\ta3", Input::Backtab, "A\n|a1\n\ta2\n\ta3");
    let chain: Vec<String> = (0..=10).map(|k| format!("{}a{k}", "\t".repeat(k))).collect();
    let chain = chain.join("\n");
    check(&format!("|{chain}"), Input::Tab, &format!("|{chain}"));
    typing("{b}a|", "⇥", "{b}\ta|");
    typing("{b}a|", "⇥⇥⇤⇤", "{b}a|");
    check("{b}«a\n{b}b\n{b}c»", Input::Tab, "{b}\t«a\n{b}\tb\n{b}\tc»");
    check("he|llo", Input::Tab, "\the|llo");
    check("|A\n\ta1\n\t\t\tdeep\n\t\t\t\tdeeper\n\ta2\n\t\ta2a", Input::Tab,
        "\t|A\n\t\ta1\n\t\t\tdeep\n\t\t\t\tdeeper\n\t\ta2\n\t\t\ta2a");
    check("\t|A\n\t\ta1\n\t\t\tdeep\n\t\t\t\tdeeper\n\t\ta2\n\t\t\ta2a", Input::Backtab,
        "|A\n\ta1\n\t\tdeep\n\t\t\tdeeper\n\ta2\n\t\ta2a");
    let tabs = Settings { tab_types_tab: true, ..Default::default() };
    check_with(tabs.clone(), "a|b", Input::Backtab, "a|b");
    check_with(tabs, "a|b", Input::Indent, "\ta|b");
}

#[test]
fn mac_pairs() {
    typing("|", "f(", "f(|)");
    typing("|", "f(x", "f(x|)");
    typing("|", "(a)", "(a)|");
    typing("|", "(a))", "(a))|");
    typing("|", "don't say \"hi\"", "don't say \"hi\"|");
    typing("|word", "(", "(|word");
    check("hello «world»", ty("\""), "hello \"«world»\"");
    check("hello \"«world»\"", ty("("), "hello \"(«world»)\"");
    typing("|", "a{⌫", "a|");
    let (mut ed, _) = typing_with(Settings::default(), "x |", "[");
    ed.undo();
    assert_eq!(show(&ed.content, Span::new(2, 0)), "x |");
    let (ed, s) = typing_with(Settings { auto_pairs: vec![], ..Default::default() }, "|", "(\"");
    assert_eq!(show(&ed.content, s), "(\"|");
    typing("|", "run `ls`", "run `ls`|");
    check("«a\nb»", ty("`"), "```\n«a\nb»\n```");
}

#[test]
fn mac_smart_quotes() {
    let (ed, s) = typing_with(smart(), "|", "say \"");
    assert_eq!(show(&ed.content, s), "say “|”");
    let (ed, s) = typing_with(smart(), "|", "say \"hi\"");
    assert_eq!(show(&ed.content, s), "say “hi”|");
    // An empty pair goes with one Backspace.
    let (ed, s) = typing_with(smart(), "|", "say \"hi\" \"⌫");
    assert_eq!(show(&ed.content, s), "say “hi” |");
    let (ed, s) = typing_with(smart(), "|", "`x \"");
    assert_eq!(show(&ed.content, s), "`x \"|\"`");
    check_with(smart(), "say “«hi»”", ty("'"), "say “‘«hi»’”");
}

#[test]
fn mac_code_fences() {
    let (mut ed, s) = typing_with(Settings::default(), "|", "```");
    assert_eq!(show(&ed.content, s), "```|");
    let s = ed.input(Input::Return, &[s]).selection[0];
    assert_eq!(show(&ed.content, s), "```\n|\n```");
    let mut s = s;
    for k in "* not a bullet".chars() { s = ed.input(ty(&k.to_string()), &[s]).selection[0]; }
    s = ed.input(Input::Return, &[s]).selection[0];
    s = ed.input(ty("x"), &[s]).selection[0];
    assert_eq!(show(&ed.content, s), "```\n* not a bullet\nx|\n```");
}

// MARK: Phase 3a: formatting, text styles, checking items, deleting words

/// A note from JSON keys beside `text`, with no styles.
fn content_with(text: &str, keys: Json) -> Content {
    let mut note = keys.as_object().unwrap().clone();
    note.insert("text".into(), text.into());
    Content::from_note(note)
}

fn spans(c: &Content, kind: &str) -> Vec<(usize, usize)> {
    c.marks.get(kind).map(|v| v.iter().map(|s| (s.location, s.length)).collect()).unwrap_or_default()
}

fn text(c: &Content) -> String { String::from_utf16_lossy(&c.text) }

#[test]
fn mac_formatting() {
    // boldSelection
    let mut ed = editor(Content::plain("hello world"));
    ed.input(Input::ToggleFormat("bold".into()), &[Span::new(0, 5)]);
    assert_eq!(spans(&ed.content, "bold"), vec![(0, 5)]);
    ed.input(Input::ToggleFormat("bold".into()), &[Span::new(0, 5)]);
    assert!(spans(&ed.content, "bold").is_empty());
    ed.undo();
    assert_eq!(spans(&ed.content, "bold"), vec![(0, 5)]);
    // typingWithItalicOn
    let mut ed = editor(Content::plain("a"));
    ed.input(Input::ToggleFormat("italic".into()), &[Span::new(1, 0)]);
    assert_eq!(ed.typing_kinds(1), vec!["italic".to_string()]);
    let s = ed.input(ty("b"), &[Span::new(1, 0)]).selection[0];
    ed.input(ty("c"), &[s]);
    assert_eq!(spans(&ed.content, "italic"), vec![(1, 2)]);
    // returnEndsBoldAndItalic
    let mut ed = editor(Content::plain(""));
    ed.input(Input::ToggleFormat("bold".into()), &[Span::new(0, 0)]);
    ed.input(Input::ToggleFormat("italic".into()), &[Span::new(0, 0)]);
    let mut s = Span::new(0, 0);
    for k in "* loud".chars() { s = ed.input(ty(&k.to_string()), &[s]).selection[0]; }
    s = ed.input(Input::Return, &[s]).selection[0];
    for k in "quiet".chars() { s = ed.input(ty(&k.to_string()), &[s]).selection[0]; }
    assert_eq!(show(&ed.content, s), "{b}loud\n{b}quiet|");
    assert_eq!(spans(&ed.content, "bold"), vec![(0, 4)]);
    assert_eq!(spans(&ed.content, "italic"), vec![(0, 4)]);
    // boldToggleIgnoresMarkers: a selection with the line's tabs and break counts its text only.
    let mut ed = editor(note("{b}\titem\nx|").0);
    ed.input(Input::ToggleFormat("bold".into()), &[Span::new(1, 4)]);
    ed.input(Input::ToggleFormat("bold".into()), &[Span::new(0, 6)]);
    assert!(spans(&ed.content, "bold").is_empty());
    // A highlight of another colour counts as on: toggling takes it off.
    let mut ed = editor(content_with("hi", json!({"highlights": [[0, 2, "green"]]})));
    ed.input(Input::ToggleFormat("highlight-yellow".into()), &[Span::new(0, 2)]);
    assert!(ed.content.marks.is_empty());
    ed.input(Input::ToggleFormat("highlight-pink".into()), &[Span::new(0, 1)]);
    assert_eq!(spans(&ed.content, "highlight-pink"), vec![(0, 1)]);
}

#[test]
fn mac_bold_and_code() {
    // boldTurnsInlineCodeBackIntoText
    let mut ed = editor(Content::plain("a `code` b"));
    let e = ed.input(Input::ToggleFormat("bold".into()), &[Span::new(0, 10)]);
    assert_eq!(text(&ed.content), "a code b");
    assert_eq!(spans(&ed.content, "bold"), vec![(0, 8)]);
    assert_eq!(e.selection, vec![Span::new(0, 8)]);
    ed.input(Input::ToggleFormat("bold".into()), &[Span::new(0, 8)]);
    assert!(spans(&ed.content, "bold").is_empty());
    let mut ed = editor(Content::plain("a `code` b"));
    ed.input(Input::ToggleFormat("bold".into()), &[Span::new(3, 4)]);
    assert_eq!(text(&ed.content), "a code b");
    assert_eq!(spans(&ed.content, "bold"), vec![(2, 4)]);
    let mut ed = editor(Content::plain("```\nx\n```"));
    assert_eq!(ed.input(Input::ToggleFormat("bold".into()), &[Span::new(4, 1)]).effects, vec![Effect::Beep]);
    // boldWithTheCaretInCodeStepsOutOfIt
    let mut ed = editor(Content::plain("a `code` b"));
    let s = ed.input(Input::ToggleFormat("bold".into()), &[Span::new(7, 0)]).selection[0];
    assert_eq!(s, Span::new(8, 0));
    ed.input(ty("X"), &[s]);
    assert_eq!(text(&ed.content), "a `code`X b");
    assert_eq!(spans(&ed.content, "bold"), vec![(8, 1)]);
    let mut ed = editor(Content::plain("a `code` b"));
    assert_eq!(ed.input(Input::ToggleFormat("bold".into()), &[Span::new(5, 0)]).selection[0], Span::new(8, 0));
    assert_eq!(ed.input(Input::ToggleFormat("italic".into()), &[Span::new(3, 0)]).selection[0], Span::new(2, 0));
    assert_eq!(ed.typing_kinds(2), vec!["italic".to_string()]);
    // codeNeverKeepsFormatting: typing bold into backticks types plain code.
    let mut ed = editor(Content::plain(""));
    ed.input(Input::ToggleFormat("bold".into()), &[Span::new(0, 0)]);
    let s = ed.input(ty("`"), &[Span::new(0, 0)]).selection[0];
    ed.input(ty("z"), &[s]);
    assert_eq!(text(&ed.content), "`z`");
    assert!(spans(&ed.content, "bold").is_empty());
    // codeRemovesBoldAndItalic
    let mut ed = editor(content_with("make this code", json!({"bold": [[0, 14]]})));
    let e = ed.input(Input::ToggleCode, &[Span::new(5, 4)]);
    assert_eq!(text(&ed.content), "make `this` code");
    assert_eq!(spans(&ed.content, "bold"), vec![(0, 5), (11, 5)]);
    assert_eq!(e.selection, vec![Span::new(6, 4)]);
    ed.undo();
    assert_eq!(text(&ed.content), "make this code");
    assert_eq!(spans(&ed.content, "bold"), vec![(0, 14)]);
    // codeToggleUnwraps, codeAbsorbsOverlappingSpans, codeWithCaretInsertsPair, codeIsOffAndDisabledInAFencedBlock
    check("x `«y»` z", Input::ToggleCode, "x «y» z");
    check("x `y|y` z", Input::ToggleCode, "x y|y z");
    check("«a `b` c»", Input::ToggleCode, "`«a b c»`");
    check("«a`b»", Input::ToggleCode, "``«a`b»``");
    let (content, _) = note("x |");
    let mut ed = editor(content);
    let s = ed.input(Input::ToggleCode, &[Span::new(2, 0)]).selection[0];
    assert_eq!(show(&ed.content, s), "x `|`");
    let s = ed.input(ty("`"), &[s]).selection[0];
    assert_eq!(show(&ed.content, s), "x ``|");
    let mut ed = editor(Content::plain("before\n```\nlet x\n```"));
    assert_eq!(ed.input(Input::ToggleCode, &[Span::new(13, 0)]).effects, vec![Effect::Beep]);
    check("«a\nb»", Input::ToggleCode, "```\n«a\nb»\n```");
}

#[test]
fn clear_formatting_keeps_what_it_doesnt_know() {
    let mut ed = editor(content_with("abc", json!({"bold": [[0, 3]], "highlights": [[0, 2, "blue"]]})));
    ed.content.marks.insert("underline".into(), vec![Span::new(0, 3)]);
    ed.input(Input::ClearFormatting, &[Span::new(0, 3)]);
    assert_eq!(ed.content.marks.keys().collect::<Vec<_>>(), vec!["underline"]);
    let mut ed = editor(content_with("ab", json!({"bold": [[0, 2]]})));
    ed.input(Input::ClearFormatting, &[Span::new(2, 0)]);
    ed.input(ty("c"), &[Span::new(2, 0)]);
    assert_eq!(spans(&ed.content, "bold"), vec![(0, 2)]);
}

#[test]
fn mac_headings_and_lists() {
    // headingLevelsApplyAndToggle, headingReplacesListMarker
    check("He|llo\nworld", Input::SetHeading(1), "{h1}He|llo\nworld");
    check("{h1}He|llo\nworld", Input::SetHeading(2), "{h2}He|llo\nworld");
    check("{h2}He|llo\nworld", Input::SetHeading(2), "He|llo\nworld");
    check("{b}it|em", Input::SetHeading(3), "{h3}it|em");
    check("{h3}it|em", Input::SetHeading(0), "it|em");
    check("```\nco|de\n```", Input::SetHeading(1), "```\nco|de\n```");
    // checklistMenuToggles
    check("«a\nb»", Input::ToggleList("checklist".into()), "{c}«a\n{c}b»");
    check("{c}«a\n{c}b»", Input::ToggleList("bullet".into()), "{b}«a\n{b}b»");
    check("{b}«a\n{b}b»", Input::ToggleList("bullet".into()), "«a\nb»");
    check("{x}«a\n{c}b»", Input::ToggleList("checklist".into()), "«a\nb»");
    check("«a\n{b}b»", Input::ToggleList("quote".into()), "{q}«a\n{q}b»");
    check("a|", Input::ToggleList("numbered".into()), "{n}a|");
}

#[test]
fn the_text_style_picker() {
    check("{h2}ti|tle", Input::SetTextStyle("bullet".into()), "{b}ti|tle");
    check("{b}it|em", Input::SetTextStyle("heading1".into()), "{h1}it|em");
    check("{b}«a\n{c}b»", Input::SetTextStyle("codeBlock".into()), "```\n«a\nb»\n```");
    check("x\n```\nco|de\n```\ny", Input::SetTextStyle("body".into()), "x\nco|de\ny");
    check("```\nco|de\n```", Input::SetTextStyle("quote".into()), "{q}co|de");
    check("{q}sa|id", Input::SetTextStyle("body".into()), "sa|id");
    let ed = editor(note("```\nx|\n```").0);
    assert_eq!(ed.text_style(5), "codeBlock");
    assert_eq!(editor(note("{h4}x|").0).text_style(0), "heading4");
}

#[test]
fn mac_checking_items() {
    // toggleCheckedFromMenu
    check("{c}«a\n{c}b»", Input::ToggleChecked { nested: false, at: None }, "{x}«a\n{x}b»");
    check("{x}«a\n{x}b»", Input::ToggleChecked { nested: false, at: None }, "{c}«a\n{c}b»");
    check("{x}«a\n{c}b»", Input::ToggleChecked { nested: false, at: None }, "{x}«a\n{x}b»");
    // toggleCheckedWithChildrenSetsNestedBoxes
    check("{c}|a\n{c}\tb\n{x}\t\tc\n{b}\td\n{c}\t\te\n{c}f\n{c}\tg", Input::ToggleChecked { nested: true, at: None },
        "{x}|a\n{x}\tb\n{x}\t\tc\n{b}\td\n{x}\t\te\n{c}f\n{c}\tg");
    check("{x}a\n{x}\t|b\n{x}\t\tc\n{b}\td\n{x}\t\te\n{c}f\n{c}\tg", Input::ToggleChecked { nested: true, at: None },
        "{x}a\n{c}\t|b\n{c}\t\tc\n{b}\td\n{x}\t\te\n{c}f\n{c}\tg");
    let mut ed = editor(note("pla|in").0);
    assert_eq!(ed.input(Input::ToggleChecked { nested: false, at: None }, &[Span::new(3, 0)]).effects, vec![Effect::Beep]);
}

#[test]
fn deleting_words() {
    check("hello world|", Input::DeleteWordBackward, "hello |");
    check("hello   |", Input::DeleteWordBackward, "|");
    check("one, two|", Input::DeleteWordBackward, "one, |");
    check("a\n|b", Input::DeleteWordBackward, "a|b");
    check("{b}|item", Input::DeleteWordBackward, "|item");
    check("|hello world", Input::DeleteWordForward, "|world");
    check("|   world", Input::DeleteWordForward, "|world");
    check("a|\nb", Input::DeleteWordForward, "a|b");
    check("he«ll»o", Input::DeleteWordBackward, "he|o");
    check("don't|", Input::DeleteWordBackward, "|");
}

// MARK: Phase 3b: folding (the Mac's FoldTests)

/// `input` at `before` gives `after`, applied as a front end applies it; no undo, since folding isn't an undo step.
fn forward(before: &str, input: Input, after: &str) {
    let (content, sel) = note(before);
    let mut ed = editor(content.clone());
    let edit = ed.input(input.clone(), &[sel]);
    assert_eq!(show(&ed.content, edit.selection[0]), after, "{input:?} at {before:?}");
    replays(&content, &edit, &ed.content);
}

fn hidden_of(ed: &Editor) -> Vec<(usize, usize, usize)> {
    ed.fold_sections().iter().map(|s| (s.line, s.hidden.location, s.hidden.length)).collect()
}

#[test]
fn mac_folding_hides() {
    // collapsingHidesNestedLines, onlyParagraphsWithNestedLinesFold
    forward("{b}|A\n{b}\ta1\n{b}\t\ta2\n{b}B", Input::ToggleFold { recursive: false }, "{b}▸|A\n{b}\ta1\n{b}\t\ta2\n{b}B");
    let mut ed = editor(note("{b}|A\n{b}\ta1\n{b}\t\ta2\n{b}B").0);
    ed.input(Input::ToggleFold { recursive: false }, &[Span::new(0, 0)]);
    assert_eq!(hidden_of(&ed), vec![(0, 2, 9)]);
    assert_eq!(ed.foldable_lines(), vec![0, 1]);
    let e = ed.input(Input::ToggleFold { recursive: false }, &[Span::new(0, 0)]);
    assert!(hidden_of(&ed).is_empty() && !e.changes.is_empty() && !ed.can_undo());
    let mut ed = editor(note("{b}|A\n{b}B\n\n\tplain\n").0);
    assert_eq!(ed.input(Input::ToggleFold { recursive: false }, &[Span::new(0, 0)]).effects, vec![Effect::Beep]);
    // headingsHideTheirSection: up to the next heading as high, without the blank line before it.
    let mut ed = editor(note("{h1}|H\ntext\n{h2}Sub\nmore\n\n{h1}Next\nx").0);
    ed.input(Input::ToggleFold { recursive: false }, &[Span::new(0, 0)]);
    assert_eq!(hidden_of(&ed), vec![(0, 2, 14)]);
    ed.input(Input::ToggleFold { recursive: false }, &[Span::new(0, 0)]);
    ed.input(Input::ToggleFold { recursive: false }, &[Span::new(7, 0)]);
    assert_eq!(hidden_of(&ed), vec![(2, 11, 5)]);
    // optionTogglesNestedSectionsToo
    let mut ed = editor(note("{h1}|H\n{b}A\n{b}\ta1\n{b}\t\ta2\n{b}B\n{b}\tb1\n{h1}Next\n{b}C\n{b}\tc1").0);
    ed.input(Input::ToggleFold { recursive: false }, &[Span::new(2, 0)]);
    ed.input(Input::ToggleFold { recursive: true }, &[Span::new(0, 0)]);
    assert_eq!(hidden_of(&ed).iter().map(|s| s.0).collect::<Vec<_>>(), vec![0, 1, 2, 4]);
    ed.input(Input::ToggleFold { recursive: true }, &[Span::new(0, 0)]);
    assert!(hidden_of(&ed).is_empty());
}

#[test]
fn mac_folding_and_the_caret() {
    // collapsingMovesHiddenCaretToParent
    let mut ed = editor(note("{b}A\n{b}\ta1\n{b}B|").0);
    let e = ed.input(Input::ToggleFold { recursive: false }, &[Span::new(0, 0)]);
    assert_eq!(e.selection, vec![Span::new(0, 0)]);
    let mut ed = editor(note("{b}A\n{b}\ta|1\n{b}B").0);
    let e = ed.input(Input::ToggleFold { recursive: false }, &[Span::new(0, 0)]);
    assert_eq!(e.selection, vec![Span::new(0, 0)]);
    // returnAtEndOfCollapsedLineAddsLineAfterSection, returnPastTheEllipsisAddsALineAfterWhatsHidden
    check("{b}▸A|\n{b}\ta1\n{b}B", Input::Return, "{b}▸A\n{b}\ta1\n{b}|\n{b}B");
    check("{b}▸A\n{b}\ta1|\n{b}B", Input::Return, "{b}▸A\n{b}\ta1\n{b}|\n{b}B");
    // typingPastTheEllipsisGoesAtTheEndOfWhatsHidden
    forward("{h1}▸Top\nbody|\n{h1}Next", ty("!"), "{h1}Top\nbody!|\n{h1}Next");
    // Backspace past it, and Delete before it, unfold it too.
    forward("{b}▸A\n{b}\ta1|\n{b}B", Input::Backspace, "{b}A\n{b}\ta|\n{b}B");
    forward("{b}▸A|\n{b}\ta1\n{b}B", Input::Delete, "{b}A|a1\n{b}B");
    // Typing before it works on the line itself, still folded.
    check("{b}▸A|\n{b}\ta1\n{b}B", ty("x"), "{b}▸Ax|\n{b}\ta1\n{b}B");
    // typingIntoCollapsedSectionExpandsIt: what's typed into a section that ends up hidden shows.
    forward("{h1}▸H\ntext\n\n|", ty("x"), "{h1}H\ntext\n\nx|");
    // A fold with nothing left under it stops being one.
    forward("{b}▸A\n{b}«\ta1»\n{b}B", Input::Backspace, "{b}A\n{b}|\n{b}B");
}

#[test]
fn mac_moving_folded_lines() {
    // movingCollapsedLineTakesSection
    check("{b}▸|A\n{b}\ta1\n{b}B", Input::MoveLinesDown, "{b}B\n{b}▸|A\n{b}\ta1");
    check("{b}B\n{b}▸|A\n{b}\ta1", Input::MoveLinesUp, "{b}▸|A\n{b}\ta1\n{b}B");
    check("{h1}▸|H\nbody\nx\n{h1}Next", Input::MoveLinesDown, "{h1}Next\n{h1}▸|H\nbody\nx");
    // movingPastCollapsedSiblingHopsOverIt
    check("{b}|B\n{b}▸A\n{b}\ta1\n", Input::MoveLinesDown, "{b}▸A\n{b}\ta1\n{b}|B\n");
    check("{b}▸A\n{b}\ta1\n{b}|B\n", Input::MoveLinesUp, "{b}|B\n{b}▸A\n{b}\ta1\n");
    check("{h1}▸H\nbody\n{h1}|N", Input::MoveLinesUp, "{h1}|N\n{h1}▸H\nbody");
    // movingIntoCollapsedSectionExpandsIt
    forward("{b}▸A\n{b}\ta1\n{b}B\n{b}\t|m", Input::MoveLinesUp, "{b}A\n{b}\ta1\n{b}\t|m\n{b}B");
}

#[test]
fn undo_unfolds_what_it_changes() {
    let (content, sel) = note("{b}A\n{b}\ta|1\n{b}B");
    let mut ed = editor(content);
    ed.input(ty("!"), &[sel]);
    ed.input(Input::ToggleFold { recursive: false }, &[Span::new(0, 0)]);
    assert_eq!(hidden_of(&ed).len(), 1);
    ed.undo();
    assert!(hidden_of(&ed).is_empty());
    assert_eq!(text(&ed.content), "A\n\ta1\nB");
    // A caret put back just past a section's ⋯ isn't hidden: the section stays folded.
    let (content, sel) = note("{b}▸A\n{b}\ta1|\n{b}B");
    let mut ed = editor(content);
    ed.input(Input::Return, &[sel]);
    ed.undo();
    assert_eq!(hidden_of(&ed).len(), 1);
}

#[test]
fn reveal_unfolds_what_hides_the_selection() {
    let mut ed = editor(note("{h1}▸H\n{h2}▸Sub\nbody|\n{h1}N").0);
    ed.input(Input::Reveal, &[Span::new(8, 2)]);
    assert!(hidden_of(&ed).is_empty());
}

// MARK: Phase 3c: objects

/// Each object: where it is, its list, and its kind or name.
fn objs(c: &Content) -> Vec<(usize, String, String)> {
    c.objects.iter().map(|(at, o)| {
        let what = o.json.get("kind").or(o.json.get("name")).and_then(|v| v.as_str()).unwrap_or("").to_string();
        (*at, o.list.clone(), what)
    }).collect()
}

#[test]
fn typed_names_make_widgets_tables_and_numbered_items() {
    let ed = typing("|", ";sum ", "\u{FFFC}\n|");
    assert_eq!(objs(&ed.content), vec![(0, "widgets".into(), "sum".into())]);
    assert_eq!(ed.content.objects[&0].json.get("direction").and_then(|d| d.as_str()), Some("both"));
    let ed = typing("|", ";paste ", "\u{FFFC}\n|");
    assert_eq!(ed.content.objects[&0].json.get("direction").and_then(|d| d.as_str()), Some("down"));
    let ed = typing("|", ";table ", "\u{FFFC}\n|");
    assert_eq!(objs(&ed.content), vec![(0, "tables".into(), "".into())]);
    typing("|", ";numlist ", "{n}|");
    // The next line, when empty, is used rather than making another.
    let ed = typing("|\n\nafter", ";toc ", "\u{FFFC}\n|\nafter");
    assert_eq!(objs(&ed.content), vec![(0, "widgets".into(), "toc".into())]);
    // Not mid-line, not in code, not with another character, and not a name that isn't one.
    typing("a |", ";sum ", "a ;sum |");
    typing("```\n|\n```", ";sum ", "```\n;sum |\n```");
    typing("|", ":sum ", ":sum |");
    typing("|", ";nope ", ";nope |");
    // Undo gives back what was typed.
    let (content, sel) = note("|");
    let mut ed = editor(content);
    let mut s = sel;
    for k in ";sum ".chars() { s = ed.input(ty(&k.to_string()), &[s]).selection[0]; }
    ed.undo();
    assert_eq!(text(&ed.content), ";sum");
    // Another widget character, and an alias.
    let settings = Settings { widget_char: '/' as u16, widget_aliases: vec![("total".into(), "sum".into())], ..Default::default() };
    let (content, mut s) = note("|");
    let mut ed = Editor::new(content, settings);
    for k in "/total ".chars() { s = ed.input(ty(&k.to_string()), &[s]).selection[0]; }
    assert_eq!(objs(&ed.content), vec![(0, "widgets".into(), "sum".into())]);
}

#[test]
fn stamps_are_typed_where_a_word_starts() {
    let ed = typing("Due |", ";today ", "Due \u{FFFC} |");
    assert_eq!(objs(&ed.content), vec![(4, "stamps".into(), "today".into())]);
    assert!(ed.content.objects[&4].json.get("date").and_then(|d| d.as_str()).is_some_and(|d| d.ends_with('Z')));
    typing("{b}|", ";now ", "{b}\u{FFFC} |");
    typing("x|", ";now ", "x;now |");
    let ed = typing("|", ";now ", "\u{FFFC} |");
    assert_eq!(objs(&ed.content), vec![(0, "stamps".into(), "now".into())]);
}

#[test]
fn the_list_completes_what_is_typed() {
    let ed = editor(note(";su|").0);
    let c = ed.completion(3).unwrap();
    assert_eq!((c.kind, c.range, c.query.as_str()), (CompletionKind::Widgets, Span::new(0, 3), "su"));
    assert_eq!(ed.macros("t", false).iter().map(|m| m.1.as_str()).collect::<Vec<_>>(), vec!["table", "toc", "today"]);
    assert_eq!(ed.macros("", true).len(), 2);
    let ed = editor(note("see ;to|").0);
    assert_eq!(ed.completion(7).unwrap().kind, CompletionKind::Stamps);
    let ed = editor(note("a #pl|").0);
    let c = ed.completion(5).unwrap();
    assert_eq!((c.kind, c.range, c.query.as_str()), (CompletionKind::Tags, Span::new(2, 3), "pl"));
    assert!(editor(note("a#pl|").0).completion(4).is_none());
    assert!(editor(note("`#pl|`").0).completion(4).is_none());
    assert!(editor(note("#pl|x").0).completion(3).is_none());
    // Choosing.
    check(";su|", Input::Complete { name: "sum".into() }, "\u{FFFC}\n|");
    check("a #pl|", Input::Complete { name: "plans".into() }, "a \u{FFFC}|");
    let mut ed = editor(note("a #pl|").0);
    ed.input(Input::Complete { name: "plans".into() }, &[Span::new(5, 0)]);
    assert_eq!(objs(&ed.content), vec![(2, "tags".into(), "plans".into())]);
    assert_eq!(ed.tag_names(), vec!["plans".to_string()]);
    // Undo straight after choosing a tag gives back the typed text.
    ed.undo();
    assert_eq!(text(&ed.content), "a #pl");
    let mut ed = editor(note("#4|").0);
    assert_eq!(ed.input(Input::Complete { name: "42".into() }, &[Span::new(2, 0)]).effects, vec![Effect::Beep]);
}

#[test]
fn dashes_and_return_make_a_rule() {
    check("---|", Input::Return, "\u{FFFC}\n|");
    check("***|\nnext", Input::Return, "\u{FFFC}\n|\nnext");
    check("--|", Input::Return, "--\n|");
    check("{b}---|", Input::Return, "{b}---\n{b}|");
    check("```\n---|\n```", Input::Return, "```\n---\n|\n```");
}

#[test]
fn objects_on_lines_of_their_own() {
    let image = || json!({"file": "a.png", "alignment": "left"}).as_object().unwrap().clone();
    check("ab|cd", Input::InsertObject { list: "images".into(), json: image() }, "ab\n\u{FFFC}\n|cd");
    check("|", Input::InsertObject { list: "images".into(), json: image() }, "\u{FFFC}\n|");
    check("x\n|", Input::InsertObject { list: "images".into(), json: image() }, "x\n\u{FFFC}\n|");
    check("see |", Input::InsertObject { list: "links".into(), json: json!({"url": "https://x", "title": "x"}).as_object().unwrap().clone() }, "see \u{FFFC}|");
    // Typing right after a widget starts a line; right before one, pushes it down.
    let (content, _) = note("|");
    let mut ed = editor(content);
    let mut s = Span::new(0, 0);
    for k in ";sum ".chars() { s = ed.input(ty(&k.to_string()), &[s]).selection[0]; }
    let s = ed.input(ty("a"), &[Span::new(1, 0)]).selection[0];
    assert_eq!(show(&ed.content, s), "\u{FFFC}\na|\n");
    let s = ed.input(ty("b"), &[Span::new(0, 0)]).selection[0];
    assert_eq!(show(&ed.content, s), "b|\n\u{FFFC}\na\n");
    // Backspace at a line after a widget selects the widget.
    let e = ed.input(Input::Backspace, &[Span::new(4, 0)]);
    assert_eq!(e.selection, vec![Span::new(2, 1)]);
    assert!(e.changes.is_empty());
}

// MARK: Phase 3d: Markdown

#[test]
fn markdown_export_matches_every_fixture() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../format/fixtures/notes");
    let mut checked = 0;
    let mut failed = Vec::new();
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        let Some(base) = name.strip_suffix(".json").filter(|b| !b.ends_with(".saved")) else { continue };
        let Ok(expected) = std::fs::read_to_string(dir.join(format!("{base}.expected.md"))) else { continue };
        let note = crate::note::load(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let id = note.get("id").and_then(|i| i.as_str()).unwrap_or("").to_string();
        let content = Content::from_note(note);
        let options = super::markdown::MarkdownOptions {
            note_id: id, widget_char: ':', stamp_text: &super::markdown::iso_stamp_text, note_title: &|_| None,
        };
        let got = super::markdown::export(&content, &options);
        if got != expected { failed.push(format!("{base}:\n--- expected\n{expected}--- got\n{got}")); }
        checked += 1;
    }
    assert!(checked > 10);
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

fn paste(s: &str) -> Input { Input::Paste { text: s.into(), plain: false } }

#[test]
fn mac_pasting_markdown() {
    // markdownListsBecomeMarkers
    check("|", paste("- a\n  - b\n    * c\n- [ ] d\n* [x] e\nplain - text"), "{b}a\n{b}\tb\n{b}\t\tc\n{c}d\n{x}e\nplain - text|");
    // pastedMarkdownQuotesBecomeQuoteLines
    check("|", paste("> a\n>b\n> > c\n>\n  > d\n```\n> code\n```\nx > y"), "{q}a\n{q}b\n{q}\tc\n{q}\n{q}\td\n```\n> code\n```\nx > y|");
    // pasteIntoListItemStripsDuplicateMarker, pasteMidLineKeepsFirstLineLiteral
    check("{b}|", paste("- one\n- two"), "{b}one\n{b}two|");
    check("x |", paste("- one"), "x - one|");
    // Headings, numbered items, rules and widget names, tables, highlights, links, stamps.
    check("|", paste("# Title\n1. first\n---\n:sum\n;count ↑"), "{h1}Title\n{n}first\n\u{FFFC}\n\u{FFFC}\n\u{FFFC}|");
    let mut ed = editor(note("|").0);
    ed.input(paste("see ==this== and [Goby](https://gobynotes.app) on [2026-11-19 14:30]\n| a | b |\n| --- | --- |\n| 1 | 2 |"), &[Span::new(0, 0)]);
    assert_eq!(text(&ed.content), "see this and \u{FFFC} on \u{FFFC}\n\u{FFFC}");
    assert_eq!(spans(&ed.content, "highlight-yellow"), vec![(4, 4)]);
    assert_eq!(objs(&ed.content), vec![(13, "links".into(), "".into()), (18, "stamps".into(), "now".into()), (20, "tables".into(), "".into())]);
    assert_eq!(ed.content.objects[&18].json["date"], json!("2026-11-19T14:30:00Z"));
    assert_eq!(ed.content.objects[&20].json["cells"], json!([["a", "b"], ["1", "2"]]));
    // A lone web address becomes a chip; not in code.
    let mut ed = editor(note("|").0);
    ed.input(paste(" https://example.com/x \n"), &[Span::new(0, 0)]);
    assert_eq!(objs(&ed.content), vec![(0, "links".into(), "".into())]);
    check("`a|`", paste("https://example.com"), "`ahttps://example.com|`");
    check("```\n|\n```", paste("- x"), "```\n- x|\n```");
}

#[test]
fn mac_pasted_lines_take_the_lines_level() {
    check("{b}\t\tx|", paste("\n\t\tone\n\t\t\ttwo\n\t\tthree"), "{b}\t\tx\n\t\tone\n\t\t\ttwo\n\t\tthree|");
    check("|\tP\nQ", paste("\t\tone\n\t\t\ttwo\n"), "\tone\n\t\ttwo\n|\tP\nQ");
    check("x|", paste("\t\ta\n\n\t\t\tb"), "xa\n\n\tb|");
}

#[test]
fn mac_plain_paste_is_exactly_the_text() {
    let mut ed = editor(note("x|").0);
    ed.input(Input::ToggleFormat("bold".into()), &[Span::new(1, 0)]);
    ed.input(Input::Paste { text: "see https://example.com ==now== #tag\n- item".into(), plain: true }, &[Span::new(1, 0)]);
    assert_eq!(text(&ed.content), "xsee https://example.com ==now== #tag\n- item");
    assert!(ed.content.marks.is_empty() && ed.content.objects.is_empty());
    // Plain text picks up the typing formatting otherwise.
    let mut ed = editor(note("x|").0);
    ed.input(Input::ToggleFormat("bold".into()), &[Span::new(1, 0)]);
    ed.input(paste("yz"), &[Span::new(1, 0)]);
    assert_eq!(spans(&ed.content, "bold"), vec![(1, 2)]);
}

fn copy(ed: &Editor, sel: Span) -> Copied { ed.copy(&[sel], "6F9619FF-8B86-D011-B42D-00C04FC964FF", &super::markdown::iso_stamp_text, &|_| None) }

#[test]
fn mac_copying() {
    // copyIsMarkdown
    let (content, _) = note("Trip\n{x}book cabin\n{c}call sam\n{b}\tbring map|");
    let ed = editor(content);
    let all = Span::new(0, ed.content.text.len());
    assert_eq!(copy(&ed, all).markdown, "Trip\n- [x] book cabin\n- [ ] call sam\n\t- bring map");
    assert_eq!(copy(&ed, Span::new(10, 4)).markdown, "cabi");
    // Pasting the Markdown back gives the same note.
    let mut back = editor(Content::plain(""));
    back.input(paste(&copy(&ed, all).markdown), &[Span::new(0, 0)]);
    assert_eq!(show(&back.content, Span::new(0, 0)), show(&ed.content, Span::new(0, 0)));
    // copyAndPasteRoundTrips for quotes.
    let (content, _) = note("{q}said\n{q}\tnested|");
    let ed = editor(content);
    let md = copy(&ed, Span::new(0, ed.content.text.len())).markdown;
    assert_eq!(md, "> said\n> > nested");
    let mut back = editor(Content::plain(""));
    back.input(paste(&md), &[Span::new(0, 0)]);
    assert_eq!(show(&back.content, Span::new(0, 0)), "{q}|said\n{q}\tnested");
    // plainCopy: no Markdown for styles or formatting.
    let mut ed = editor(note("{b}one\ntwo|").0);
    ed.input(Input::ToggleFormat("bold".into()), &[Span::new(0, 3)]);
    let c = copy(&ed, Span::new(0, 7));
    assert_eq!((c.plain.as_str(), c.markdown.as_str()), ("one\ntwo", "- **one**\ntwo"));
    // Goby's own format keeps everything, and pastes back as it was.
    let ed = editor(Content::from_note(json!({"text": "bold \u{FFFC}", "bold": [[0, 4]], "tags": [{"location": 5, "name": "x"}]}).as_object().unwrap().clone()));
    let c = copy(&ed, Span::new(0, 6));
    assert_eq!(c.markdown, "**bold** #x");
    let mut back = editor(Content::plain("> "));
    back.input(Input::PasteNote { note: c.note }, &[Span::new(2, 0)]);
    assert_eq!(text(&back.content), "> bold \u{FFFC}");
    assert_eq!(spans(&back.content, "bold"), vec![(2, 4)]);
    assert_eq!(objs(&back.content), vec![(7, "tags".into(), "x".into())]);
}

// MARK: Smart checklists (the Mac's `SmartChecklistTests`)

/// An editor with smart checklists on, which checks every step: its changes replayed, undone and redone.
struct Smart { ed: Editor, sel: Span }

impl Smart {
    /// Lines written `[ ] a`, `\t[x] b` or plain, put in order as a note is when it's opened.
    fn new(lines: &[&str]) -> Smart { Smart::with(lines, true) }

    fn with(lines: &[&str], on: bool) -> Smart {
        let mut text = Vec::new();
        let mut styles = Vec::new();
        for (k, l) in lines.iter().enumerate() {
            let body = l.trim_start_matches('\t');
            let tabs = &l[..l.len() - body.len()];
            let item = body.strip_prefix("[ ] ").map(|b| (b, false)).or(body.strip_prefix("[x] ").map(|b| (b, true)));
            if let Some((_, checked)) = item { styles.push(json!({"line": k, "style": "checklist", "checked": checked})); }
            text.push(format!("{tabs}{}", item.map_or(body, |i| i.0)));
        }
        let note = json!({"text": text.join("\n"), "styles": styles, "createdAt": "2026-12-16T12:00:00Z", "modifiedAt": "2026-12-16T12:00:00Z"});
        let mut ed = Editor::new(Content::from_note(note.as_object().unwrap().clone()), Settings { smart_checklists: on, ..Settings::default() });
        ed.conform(&[]);
        Smart { ed, sel: Span::new(0, 0) }
    }

    /// Each line, a Done header written `Done` and a copy `[~] ` with the text it shows.
    fn lines(&self) -> Vec<String> {
        let c = &self.ed.content;
        (0..c.line_count()).map(|k| {
            let body = String::from_utf16_lossy(&c.text[c.content_start(k)..c.end(k)]);
            let mark = c.objects.get(&c.content_start(k)).filter(|o| o.list == "checklist");
            let checked = c.lines[k].style.as_ref().is_some_and(|s| s.get("checked") == Some(&Json::Bool(true)));
            let shown = match mark {
                Some(o) if o.json["kind"] == "done" => "Done".into(),
                Some(o) => format!("[~] {}", o.json["text"].as_str().unwrap()),
                None if c.lines[k].is_checkbox() => format!("[{}] {body}", if checked { "x" } else { " " }),
                None => body,
            };
            "\t".repeat(c.indent(k)) + &shown
        }).collect()
    }

    #[track_caller]
    fn is(&self, lines: &[&str]) { assert_eq!(self.lines(), lines); }

    fn start(&self, line: usize) -> usize { self.ed.content.start(line) }
    fn end(&self, line: usize) -> usize { self.ed.content.end(line) }
    fn at(&mut self, at: usize) -> &mut Smart { self.sel = Span::new(at, 0); self }
    fn select(&mut self, at: usize, length: usize) -> &mut Smart { self.sel = Span::new(at, length); self }

    #[track_caller]
    fn input(&mut self, input: Input) -> &mut Smart {
        let before = self.ed.content.clone();
        let steps = self.ed.undo.len();
        let edit = self.ed.input(input, &[self.sel]);
        replays(&before, &edit, &self.ed.content);
        self.sel = edit.selection[0];
        let after = self.ed.content.clone();
        if self.ed.undo.len() > steps {
            while self.ed.undo.len() > steps { self.ed.undo(); }
            assert_eq!(self.ed.content.to_note(), before.to_note(), "undo");
            while self.ed.can_redo() { self.ed.redo(); }
            assert_eq!(self.ed.content.to_note(), after.to_note(), "redo");
        }
        self
    }

    /// Clicks line `n`'s box, the caret staying where it is.
    #[track_caller]
    fn check(&mut self, n: usize) -> &mut Smart {
        let at = Some(self.start(n));
        self.input(Input::ToggleChecked { nested: false, at })
    }

    #[track_caller]
    fn types(&mut self, s: &str) -> &mut Smart { for ch in s.chars() { self.input(ty(&ch.to_string())); } self }

    fn ids(&self, list: &str) -> Vec<String> {
        let note = self.ed.content.to_note();
        note.get(list).and_then(Json::as_array).into_iter().flatten().filter_map(|o| o.get("id")?.as_str().map(String::from)).collect()
    }
}

#[test]
fn checking_moves_an_item_to_a_folded_done_section() {
    let mut e = Smart::new(&["[ ] eggs", "[ ] milk", "[ ] flour"]);
    e.is(&["[ ] eggs", "[ ] milk", "[ ] flour"]);
    e.at(4).check(0).is(&["[ ] milk", "[ ] flour", "Done", "[x] eggs", ""]);
    assert!(e.ed.content.lines[2].folded);
    assert_eq!(e.ed.done_sections(), vec![DoneSection { header: 2, last: 3, range: Span::new(e.start(2), 7), count: 1 }]);
    assert!(e.sel.location < e.start(2));
    e.ed.undo();
    e.is(&["[ ] eggs", "[ ] milk", "[ ] flour"]);
    // A caret on another line stays on it.
    let mut e = Smart::new(&["[ ] a", "[ ] bcd"]);
    e.at(4).check(0).is(&["[ ] bcd", "Done", "[x] a", ""]);
    assert_eq!(e.sel, Span::new(2, 0));
    // Later items go to the end.
    let mut e = Smart::new(&["[ ] a", "[ ] b", "[ ] c"]);
    e.check(1).check(0).is(&["[ ] c", "Done", "[x] b", "[x] a", ""]);
    // With it off, they stay put.
    Smart::with(&["[ ] a", "[ ] b"], false).check(0).is(&["[x] a", "[ ] b"]);
    // The note's own choice can turn them off, not on.
    let mut e = Smart::with(&["[x] a", "[ ] b"], false);
    e.ed.set_smart_checklists(Some(true), &[]);
    e.is(&["[x] a", "[ ] b"]);
    let mut e = Smart::new(&["[x] a", "[ ] b"]);
    e.ed.set_smart_checklists(Some(false), &[]);
    e.is(&["[ ] b", "[x] a", ""]);
}

#[test]
fn checking_takes_what_is_nested_and_leaves_copies_of_parents() {
    Smart::new(&["[ ] a", "\t[ ] a1", "\t\tnote", "\t[ ] a2", "[ ] b"]).check(0)
        .is(&["[ ] b", "Done", "[x] a", "\t[x] a1", "\t\tnote", "\t[x] a2", ""]);
    let mut e = Smart::new(&["[ ] a", "\t[ ] a1", "\t[ ] a2", "[ ] b"]);
    e.check(1).is(&["[ ] a", "\t[ ] a2", "[ ] b", "Done", "[~] a", "\t[x] a1", ""]);
    e.check(1).is(&["[ ] a", "[ ] b", "Done", "[~] a", "\t[x] a1", "\t[x] a2", ""]);
    // The copy follows its item, in the same run of typing.
    let steps = e.ed.undo.len();
    let end = e.end(0);
    e.at(end);
    for ch in "pple".chars() { let edit = e.ed.input(ty(&ch.to_string()), &[e.sel]); e.sel = edit.selection[0]; }
    e.is(&["[ ] apple", "[ ] b", "Done", "[~] apple", "\t[x] a1", "\t[x] a2", ""]);
    assert_eq!((e.sel, e.ed.undo.len()), (Span::new(5, 0), steps + 1));
    // Checking the item itself takes over the copy.
    e.check(0).is(&["[ ] b", "Done", "[x] apple", "\t[x] a1", "\t[x] a2", ""]);
    // Checking a copy checks its item.
    let mut e = Smart::new(&["[ ] a", "\t[ ] a1", "\t[ ] a2", "[ ] b"]);
    e.check(1).check(4).is(&["[ ] b", "Done", "[x] a", "\t[x] a1", "\t[x] a2", ""]);
}

#[test]
fn unchecking_moves_an_item_back() {
    let mut e = Smart::new(&["[ ] a", "\t[ ] a1", "\t[ ] a2", "[ ] b", "[ ] c"]);
    e.check(3).check(1).is(&["[ ] a", "\t[ ] a2", "[ ] c", "Done", "[x] b", "[~] a", "\t[x] a1", ""]);
    e.check(4).is(&["[ ] a", "\t[ ] a2", "[ ] c", "[ ] b", "Done", "[~] a", "\t[x] a1", ""]);
    e.check(6).is(&["[ ] a", "\t[ ] a2", "\t[ ] a1", "[ ] c", "[ ] b", ""]);
    assert!(e.ids("styles").is_empty());
    // One under a checked item unchecks that too.
    let mut e = Smart::new(&["[ ] a", "\t[ ] a1", "\t[ ] a2", "[ ] b"]);
    e.check(0).check(3).is(&["[ ] b", "[ ] a", "\t[ ] a1", "Done", "[~] a", "\t[x] a2", ""]);
}

#[test]
fn a_done_section_is_only_read_and_unchecked() {
    let mut e = Smart::new(&["[ ] a", "[ ] b", "[ ] c"]);
    e.check(0).check(0);
    let at = Span::new(e.start(1), 0);
    e.ed.input(Input::ToggleFold { recursive: false }, &[at]);
    let before = e.lines();
    let inside = e.start(3);
    let body = Input::SetTextStyle("body".into());
    for input in [ty("z"), Input::Backspace, Input::Tab, Input::Return, Input::DeleteLines, body.clone(), paste("- q\n")] {
        for sel in [Span::new(inside, 1), Span::new(inside, 0), Span::new(1, inside - 1)] {
            e.sel = sel;
            e.input(input.clone());
            assert_eq!(e.lines(), before, "{input:?} at {sel:?}");
        }
    }
    // Nor can the header be joined to the line above it, or typed at.
    let (header, above) = (e.start(1), e.end(0));
    e.at(header).input(Input::Backspace).input(ty("z")).input(Input::LineBreak);
    e.at(header + 1).input(ty("z")).input(Input::Delete);
    e.at(above).input(Input::Delete);
    assert_eq!(e.lines(), before);
    // It's copied, and goes with the lines around it.
    let copied = e.ed.copy(&[Span::new(e.start(2), 1)], "6F9619FF-8B86-D011-B42D-00C04FC964FF", &super::markdown::iso_stamp_text, &|_| None);
    assert_eq!(copied.markdown, "- [x] a");
    let all = e.ed.content.text.len();
    e.select(0, all).input(Input::ToggleFormat("bold".into()));
    assert_eq!(e.lines(), before);
    e.select(0, all).input(Input::Backspace);
    assert!(e.ed.content.text.is_empty());
}

#[test]
fn the_done_menu_and_delete_button() {
    let mut e = Smart::new(&["[ ] a", "\t[ ] a1", "[ ] b", "[ ] c"]);
    e.check(1).check(1);
    let shut = ["[ ] a", "[ ] c", "Done", "[~] a", "\t[x] a1", "[x] b", ""];
    e.is(&shut);
    let at = e.start(2);
    e.input(Input::UncheckDone { at }).is(&["[ ] a", "\t[ ] a1", "[ ] c", "[ ] b", ""]);
    e.check(1).check(2).is(&shut);
    let at = e.start(2);
    e.input(Input::DeleteDone { at }).is(&["[ ] a", "[ ] c", ""]);
    assert!(e.ids("checklist").is_empty() && e.ids("styles").is_empty());
    // An item's own button, with what's under it.
    let mut e = Smart::new(&["[ ] a", "\t[ ] a1", "[ ] b", "[ ] c"]);
    e.check(0).check(0).is(&["[ ] c", "Done", "[x] a", "\t[x] a1", "[x] b", ""]);
    let at = e.start(2);
    e.input(Input::DeleteDoneItem { at }).is(&["[ ] c", "Done", "[x] b", ""]);
    let at = e.start(2);
    e.input(Input::DeleteDoneItem { at }).is(&["[ ] c", ""]);
}

#[test]
fn groups_split_and_meet() {
    // The second half of a split group keeps the Done section.
    let mut e = Smart::new(&["[ ] a", "[ ] b", "[ ] c"]);
    e.check(2).is(&["[ ] a", "[ ] b", "Done", "[x] c", ""]);
    e.at(1).input(Input::Return).input(Input::SetTextStyle("body".into())).types("no");
    e.is(&["[ ] a", "no", "[ ] b", "Done", "[x] c", ""]);
    e.check(0).is(&["Done", "[x] a", "no", "[ ] b", "Done", "[x] c", ""]);
    // Groups that meet share one, and one undo parts them again, folded as they were.
    let mut e = Smart::new(&["[ ] a", "[ ] b", "", "[ ] c", "[ ] d"]);
    e.check(0).check(5).is(&["[ ] b", "Done", "[x] a", "", "[ ] c", "Done", "[x] d", ""]);
    let (at, folds) = (e.start(3), e.ed.fold_sections());
    e.select(at, 1).input(Input::Backspace).is(&["[ ] b", "[ ] c", "Done", "[x] a", "[x] d", ""]);
    e.ed.undo();
    e.is(&["[ ] b", "Done", "[x] a", "", "[ ] c", "Done", "[x] d", ""]);
    assert_eq!(e.ed.fold_sections(), folds);
    // Items under plain text have their own, indented.
    Smart::new(&["Shopping", "\t[ ] eggs", "\t[ ] milk", "Chores", "\t[ ] sweep"]).check(1)
        .is(&["Shopping", "\t[ ] milk", "\tDone", "\t[x] eggs", "Chores", "\t[ ] sweep"]);
}

#[test]
fn moving_lines_keeps_the_done_section_with_its_group() {
    let grouped = ["top", "[ ] a", "[ ] b", "Done", "[x] c", "after"];
    let mut e = Smart::new(&["top", "[ ] a", "[ ] b", "[ ] c", "after"]);
    e.check(3).is(&grouped);
    let at = e.start(2);
    e.at(at).input(Input::MoveLinesDown).is(&["top", "[ ] a", "Done", "[x] c", "after", "[ ] b"]);
    e.input(Input::MoveLinesUp).is(&grouped);
    assert_eq!(e.sel.location, e.start(2));
    // A nested item can't move into the Done section, and with nothing below there's nowhere out to go.
    let mut f = Smart::new(&["[ ] a", "\t[ ] a1", "[ ] b", "after"]);
    f.check(2);
    let at = f.start(1);
    f.at(at).input(Input::MoveLinesDown).is(&["[ ] a", "\t[ ] a1", "Done", "[x] b", "after"]);
    let mut g = Smart::new(&["[ ] a", "[ ] b", "[ ] c"]);
    g.check(2);
    let at = g.start(1);
    g.at(at).input(Input::MoveLinesDown).is(&["[ ] a", "[ ] b", "Done", "[x] c", ""]);
    // A line below hops over the whole group, and the whole group brings its Done section.
    let at = e.start(5);
    e.at(at).input(Input::MoveLinesUp).is(&["top", "after", "[ ] a", "[ ] b", "Done", "[x] c", ""]);
    let (a, b) = (e.start(2), e.start(4));
    e.select(a, b - a).input(Input::MoveLinesUp).is(&["top", "[ ] a", "[ ] b", "Done", "[x] c", "after", ""]);
    // A Done section on its own moves, folded or not.
    for folded in [true, false] {
        let mut e = Smart::new(&["top", "[ ] a", "after"]);
        e.check(1).is(&["top", "Done", "[x] a", "after"]);
        if !folded { let at = Span::new(e.start(1), 0); e.ed.input(Input::ToggleFold { recursive: false }, &[at]); }
        let at = e.start(3);
        e.at(at).input(Input::MoveLinesUp).is(&["top", "after", "Done", "[x] a", ""]);
        let at = e.start(2);
        e.at(at).input(Input::MoveLinesUp).is(&["top", "Done", "[x] a", "after", ""]);
    }
}

#[test]
fn turning_smart_checklists_off_and_on() {
    let mut e = Smart::new(&["[ ] a", "\t[ ] a1", "\t[ ] a2", "[ ] b", "[ ] c"]);
    let shut = ["[ ] a", "\t[ ] a2", "[ ] c", "Done", "[~] a", "\t[x] a1", "[x] b", ""];
    e.check(1).check(2).is(&shut);
    // Saved and loaded, still linked.
    let note = e.ed.content.to_note();
    let mut f = Smart { ed: Editor::new(Content::from_note(note.clone()), e.ed.settings.clone()), sel: Span::new(0, 0) };
    assert!(f.ed.conform(&[]).changes.is_empty());
    f.check(4).is(&["[ ] c", "Done", "[x] a", "\t[x] a1", "\t[x] a2", "[x] b", ""]);
    e.ed.settings.smart_checklists = false;
    e.ed.conform(&[]);
    e.is(&["[ ] a", "\t[ ] a2", "\t[x] a1", "[ ] c", "[x] b", ""]);
    assert!(e.ids("checklist").is_empty() && e.ids("styles").is_empty() && !e.ed.can_undo());
    e.ed.settings.smart_checklists = true;
    e.ed.conform(&[]);
    e.is(&shut);
    Smart::new(&["[x] a", "[ ] b", "[ ] c", "\t[x] c1"]).is(&["[ ] b", "[ ] c", "Done", "[x] a", "[~] c", "\t[x] c1", ""]);
}

#[test]
fn pasted_copies_get_ids_of_their_own() {
    let mut e = Smart::new(&["[ ] a", "\t[ ] a1", "\t[ ] a2"]);
    e.check(1);
    let all = e.ed.content.text.len();
    let note = copy(&e.ed, Span::new(0, all)).note;
    e.at(all).input(Input::PasteNote { note });
    let (items, copies): (std::collections::BTreeSet<_>, std::collections::BTreeSet<_>) =
        (e.ids("styles").into_iter().collect(), e.ids("checklist").into_iter().collect());
    assert_eq!(items.len(), 2);
    assert_eq!(items, copies);
}

#[test]
fn around_a_done_section() {
    // Backspace at the end of the header deletes the section.
    let mut e = Smart::new(&["[ ] a", "[ ] b", "after"]);
    e.check(1).is(&["[ ] a", "Done", "[x] b", "after"]);
    let at = e.end(1);
    e.at(at).input(Input::Backspace).is(&["[ ] a", "after"]);
    assert_eq!(e.sel.location, 1);
    // On the empty line after it, that line goes; the note's last line stays.
    let mut e = Smart::new(&["[ ] a", "[ ] b", "", "after"]);
    let at = e.check(1).start(3);
    e.at(at).input(Input::Backspace).is(&["[ ] a", "Done", "[x] b", "after"]);
    assert_eq!(e.sel.location, e.end(1));
    let mut e = Smart::new(&["[ ] a", "[ ] b"]);
    let at = e.check(1).start(3);
    e.at(at).input(Input::Backspace).is(&["[ ] a", "Done", "[x] b", ""]);
    assert_eq!(e.sel.location, e.end(1));
    // Return at the end of the header starts a line below the section; at its start, one above it.
    let mut e = Smart::new(&["[ ] a", "[ ] b", "", "after"]);
    let at = e.check(0).end(1);
    e.at(at).input(Input::Return).types("x").is(&["[ ] b", "Done", "[x] a", "x", "", "after"]);
    assert!(e.ed.content.lines[1].folded);
    let at = e.start(1);
    e.at(at).input(Input::Return).is(&["[ ] b", "", "Done", "[x] a", "x", "", "after"]);
    assert!(e.ed.content.lines[2].folded);
    // Typing below a section that ends the note.
    let mut e = Smart::new(&["[ ] eggs", "[ ] milk"]);
    let at = e.check(0).start(3);
    e.at(at).types("xy").is(&["[ ] milk", "Done", "[x] eggs", "xy"]);
    assert_eq!(e.sel.location, at + 2);
    // Indenting the line after it keeps it out.
    let mut e = Smart::new(&["[ ] a", "[ ] b", "after"]);
    let at = e.check(0).start(3) + 2;
    e.at(at).input(Input::Tab).is(&["[ ] b", "Done", "[x] a", "", "\tafter"]);
    assert_eq!(e.sel.location, e.start(4) + 3);
    assert!(e.ed.content.lines[1].folded);
    // Pasted checked items go there, the caret after the section.
    let mut e = Smart::new(&["[ ] a", "", "b"]);
    e.at(2).input(paste("- [x] c")).is(&["[ ] a", "Done", "[x] c", "b"]);
    assert_eq!(e.sel.location, e.start(3));
    let mut e = Smart::new(&[""]);
    e.input(paste("- [ ] a\n- [x] b")).is(&["[ ] a", "Done", "[x] b", ""]);
    assert_eq!(e.sel.location, e.start(3));
}

#[test]
fn the_caret_stays_off_done_items() {
    let mut e = Smart::new(&["[ ] a", "[ ] b", "[ ] c", "after"]);
    e.check(1).check(1).is(&["[ ] a", "Done", "[x] b", "[x] c", "after"]);
    let header_end = e.end(1);
    assert_eq!(e.ed.off_done_items(e.start(3), header_end), e.start(4));
    assert_eq!(e.ed.off_done_items(e.start(2), e.start(4)), header_end);
    for at in [0, header_end, e.start(4)] { assert_eq!(e.ed.off_done_items(at, 1), at); }
}

// MARK: Several cursors (the Mac's `MultiCursorTests` and `Bugs8Tests`)

/// An editor with several cursors, the last given the main one, as clicks add them.
struct Many { ed: Editor, at: Vec<Span> }

fn carets(at: &[usize]) -> Vec<(usize, usize)> { at.iter().map(|a| (*a, 0)).collect() }

impl Many {
    /// A note in the notation's line tags, without a caret.
    fn new(lines: &str, at: &[(usize, usize)]) -> Many {
        let ed = editor(note(&format!("{lines}|")).0);
        Many { ed, at: at.iter().rev().map(|(a, n)| Span::new(*a, *n)).collect() }
    }

    #[track_caller]
    fn input(&mut self, input: Input) -> &mut Many {
        let before = self.ed.content.clone();
        let edit = self.ed.input(input, &self.at);
        replays(&before, &edit, &self.ed.content);
        self.at = edit.selection;
        self
    }

    #[track_caller]
    fn types(&mut self, s: &str) -> &mut Many { for ch in s.chars() { self.input(ty(&ch.to_string())); } self }

    /// The note, its lines tagged, and its cursors in the text's order.
    #[track_caller]
    fn is(&mut self, lines: &str, at: &[(usize, usize)]) -> &mut Many {
        assert_eq!(show(&self.ed.content, Span::new(usize::MAX, 0)), lines);
        let mut mine: Vec<(usize, usize)> = self.at.iter().map(|s| (s.location, s.length)).collect();
        mine.sort();
        assert_eq!(mine, at);
        self
    }

    /// Undoes `steps` steps, which must give the note back exactly, then does them again.
    #[track_caller]
    fn undoes(&mut self, steps: usize, lines: &str, at: &[(usize, usize)]) -> &mut Many {
        let (done, cursors) = (self.ed.content.clone(), self.at.clone());
        assert_eq!(self.ed.undo.len(), steps);
        for _ in 0..steps { self.at = self.ed.undo().selection; }
        self.is(lines, at);
        for _ in 0..steps { self.at = self.ed.redo().selection; }
        assert_eq!(self.ed.content, done);
        assert_eq!(self.at, cursors);
        self
    }
}

#[test]
fn mac_typing_and_deleting_at_every_cursor() {
    let at = carets(&[3, 7, 13]);
    let mut e = Many::new("one\ntwo\nthree", &at);
    e.types("!?").is("one!?\ntwo!?\nthree!?", &carets(&[5, 11, 19]));
    assert_eq!(e.at[0], Span::new(19, 0));
    e.undoes(1, "one\ntwo\nthree", &at);
    Many::new("cat dog cat", &[(0, 3), (8, 3)]).types("cow").is("cow dog cow", &carets(&[3, 11]));
    // Selections that touch each other.
    Many::new("abcd", &[(0, 2), (2, 2)]).types("x").is("xx", &carets(&[1, 2]));
    let mut e = Many::new("abc\ndef", &carets(&[2, 6]));
    e.input(Input::Backspace).is("ac\ndf", &carets(&[1, 4]));
    e.input(Input::Backspace).input(Input::Delete).is("\n", &carets(&[0, 1]));
    e.undoes(1, "abc\ndef", &carets(&[2, 6]));
    // Deletions that overlap happen once, and cursors that meet become one.
    Many::new("ab", &carets(&[1, 2])).input(Input::DeleteWordBackward).is("", &carets(&[0]));
    Many::new("hello x", &carets(&[0, 2])).input(Input::DeleteWordForward).is("x", &carets(&[0]));
    Many::new("{b}a\n{b}b", &carets(&[0, 2])).input(Input::Backspace).is("a\nb", &carets(&[0, 2]));
    // Cut leaves carets be.
    let mut e = Many::new("alpha beta gamma", &[(0, 5), (7, 0), (11, 5)]);
    e.input(Input::DeleteSelection).is(" beta ", &carets(&[0, 2, 6]));
    e.undoes(1, "alpha beta gamma", &[(0, 5), (7, 0), (11, 5)]);
}

#[test]
fn mac_return_tab_and_lists_at_every_cursor() {
    let mut e = Many::new("{b}a\n{b}b", &carets(&[1, 3]));
    e.input(Input::Return).is("{b}a\n{b}\n{b}b\n{b}", &carets(&[2, 5]));
    e.input(Input::Tab).is("{b}a\n{b}\t\n{b}b\n{b}\t", &carets(&[3, 7]));
    e.input(Input::Backtab).is("{b}a\n{b}\n{b}b\n{b}", &carets(&[2, 5]));
    e.undoes(3, "{b}a\n{b}b", &carets(&[1, 3]));
    // Two cursors on a line indent it once.
    Many::new("abc\nd", &carets(&[1, 2, 4])).input(Input::Tab).is("\tabc\n\td", &carets(&[2, 3, 6]));
    Many::new("one\ntwo\nthree", &[(0, 1), (8, 1)]).input(Input::ToggleList("checklist".into())).is("{c}one\ntwo\n{c}three", &[(0, 1), (8, 1)]);
    // Lines that don't all have it get it.
    Many::new("{h1}one\ntwo", &carets(&[0, 4])).input(Input::SetHeading(1)).is("{h1}one\n{h1}two", &carets(&[0, 4]))
        .input(Input::SetHeading(1)).is("one\ntwo", &carets(&[0, 4]));
    Many::new("{c}a\n{x}b", &carets(&[0, 2])).input(Input::ToggleChecked { nested: false, at: None }).is("{x}a\n{x}b", &carets(&[0, 2]));
}

#[test]
fn lists_start_at_every_cursor() {
    let mut e = Many::new("a\nb", &carets(&[0, 2]));
    e.types("- ").is("{b}a\n{b}b", &carets(&[0, 2]));
    e.undoes(2, "a\nb", &carets(&[0, 2]));
    e.types("[").is("{c}a\n{c}b", &carets(&[0, 2]));
    e.types("x]").is("{c}x]a\n{c}x]b", &carets(&[2, 6]));
    // Where only one starts a list, the other just types.
    Many::new("a\nb", &carets(&[1, 2])).types("# ").is("a# \n{h1}b", &carets(&[3, 4]));
    // The list of widgets stays out of the way.
    Many::new("a\n", &carets(&[1, 2])).types(" ;sum ").is("a ;sum \n ;sum ", &carets(&[7, 14]));
}

#[test]
fn mac_pairs_at_every_cursor() {
    let mut e = Many::new("one two three", &[(0, 3), (8, 5)]);
    e.types("(").is("(one) two (three)", &[(1, 3), (11, 5)]);
    e.undoes(1, "one two three", &[(0, 3), (8, 5)]);
    Many::new("one two three", &[(0, 3), (7, 0)]).types("`").is("`one` two` three", &[(1, 3), (10, 0)]);
    Many::new("one two ", &[(0, 3), (8, 0)]).types("(").is("(one) two ()", &[(1, 3), (11, 0)]);
    let mut e = Many::new("one two three", &[(0, 3), (8, 5)]);
    e.ed.settings.auto_pairs.clear();
    e.types("(").is("( two (", &carets(&[1, 7]));
    let mut e = Many::new("a\nb", &carets(&[1, 3]));
    e.types("(x)").is("a(x)\nb(x)", &carets(&[4, 9]));
    e.types(" [").is("a(x) []\nb(x) []", &carets(&[6, 14]));
    e.input(Input::Backspace).is("a(x) \nb(x) ", &carets(&[5, 11]));
}

#[test]
fn mac_formatting_at_every_cursor() {
    let mut e = Many::new("one two three", &[(0, 3), (8, 5)]);
    let bold = || Input::ToggleFormat("bold".into());
    e.input(bold());
    assert_eq!(spans(&e.ed.content, "bold"), vec![(0, 3), (8, 5)]);
    assert_eq!(e.at.len(), 2);
    e.input(Input::ToggleFormat("italic".into())).input(bold());
    assert!(spans(&e.ed.content, "bold").is_empty());
    e.input(Input::ClearFormatting);
    assert!(spans(&e.ed.content, "italic").is_empty());
    // Turning it on takes the backticks off code at each, the others moving with it.
    let mut e = Many::new("`ab` `cd`", &[(1, 2), (6, 2)]);
    e.input(bold()).is("ab cd", &[(0, 2), (3, 2)]);
    assert_eq!(spans(&e.ed.content, "bold"), vec![(0, 2), (3, 2)]);
    // Every caret types as the main one does.
    let mut e = Many::new("aaa bbb", &carets(&[3, 7]));
    e.input(bold()).types("X").is("aaaX bbbX", &carets(&[4, 9]));
    assert_eq!(spans(&e.ed.content, "bold"), vec![(3, 1), (8, 1)]);
    let mut e = Many { ed: editor(content_with("aaa bbb", json!({"bold": [[4, 3]]}))), at: vec![Span::new(3, 0), Span::new(7, 0)] };
    e.types("Y").is("aaaY bbbY", &carets(&[4, 9]));
    assert_eq!(spans(&e.ed.content, "bold"), vec![(5, 3)]);
    // Code.
    let mut e = Many::new("one two three", &[(0, 3), (8, 5)]);
    e.input(Input::ToggleCode).is("`one` two `three`", &[(1, 3), (11, 5)]);
    e.input(Input::ToggleCode).is("one two three", &[(0, 3), (8, 5)]);
    Many::new("ab cd", &carets(&[2, 5])).input(Input::ToggleCode).is("ab`` cd``", &carets(&[3, 8]));
    // What's code already stays so when the rest isn't.
    Many::new("`ab` cd", &[(1, 2), (5, 2)]).input(Input::ToggleCode).is("`ab` `cd`", &[(1, 2), (6, 2)]);
}

#[test]
fn mac_copy_and_paste_at_every_cursor() {
    let ed = editor(note("|alpha beta\n{b}gamma").0);
    let copied = ed.copy(&[Span::new(11, 5), Span::new(7, 0), Span::new(0, 5)], "6F9619FF-8B86-D011-B42D-00C04FC964FF", &super::markdown::iso_stamp_text, &|_| None);
    assert_eq!((copied.plain.as_str(), copied.markdown.as_str()), ("alpha\ngamma", "alpha\n- gamma"));
    let mut e = Many::new("a\nb\nc", &carets(&[1, 3, 5]));
    e.input(paste("1\n2")).is("a1\nb2\nc", &carets(&[2, 5, 7]));
    e.undoes(1, "a\nb\nc", &carets(&[1, 3, 5]));
    Many::new("a\nb", &carets(&[1, 3])).input(paste("1\n2\n3\n4\n")).is("a1\nb2\n3\n4", &carets(&[2, 9]));
    Many::new("a\nb", &carets(&[1, 3])).input(paste("xy")).is("axy\nbxy", &carets(&[3, 7]));
    // Goby's own format, each line with its style.
    Many::new("\nx\n", &carets(&[0, 3])).input(Input::PasteNote { note: copied.note }).is("alpha\nx\n{b}gamma", &carets(&[5, 13]));
    // A table or an image goes in at the main cursor only.
    let mut e = Many::new("a\nb", &carets(&[1, 3]));
    e.input(paste("---\n"));
    assert_eq!(e.ed.content.objects.len(), 1);
    assert!(text(&e.ed.content).starts_with("a\nb"));
}

#[test]
fn several_cursors_and_done_sections() {
    let mut s = Smart::new(&["[ ] a", "[ ] b", "[x] c", "after"]);
    s.is(&["[ ] a", "[ ] b", "Done", "[x] c", "after"]);
    let steps = s.ed.undo.len();
    let at = [Span::new(s.end(4), 0), Span::new(s.end(0), 0)];
    let edit = s.ed.input(ty("!"), &at);
    s.is(&["[ ] a!", "[ ] b", "Done", "[x] c", "after!"]);
    assert_eq!(edit.selection, vec![Span::new(s.end(4), 0), Span::new(s.end(0), 0)]);
    // Checking both puts both away, as one step.
    let at = [Span::new(s.start(1), 0), Span::new(s.start(0), 0)];
    s.ed.input(Input::ToggleChecked { nested: false, at: None }, &at);
    s.is(&["Done", "[x] c", "[x] a!", "[x] b", "after!"]);
    assert_eq!(s.ed.undo.len(), steps + 2);
    // One cursor that may not type stops them all.
    let before = s.lines();
    let at = [Span::new(s.end(4), 0), Span::new(s.start(2), 0)];
    s.ed.input(ty("!"), &at);
    assert_eq!(s.lines(), before);
}

#[test]
fn cursors_that_meet_become_one() {
    let s = |a, n| Span::new(a, n);
    assert_eq!(merged(&[s(9, 0), s(1, 0), s(5, 0)]), vec![s(9, 0), s(1, 0), s(5, 0)]);
    assert_eq!(merged(&[s(5, 0), s(5, 0), s(1, 0)]), vec![s(5, 0), s(1, 0)]);
    assert_eq!(merged(&[s(1, 0), s(0, 3), s(2, 4)]), vec![s(0, 6)]);
    assert_eq!(merged(&[s(0, 3), s(3, 0), s(4, 2), s(6, 2)]), vec![s(0, 3), s(4, 2), s(6, 2)]);
}

// MARK: Math (the Mac's `MathHelperTests`, and the `:=` checks of `Bugs7Tests` and `WidgetEditorTests`)

/// A note with each `;math` and `;end` line a widget, its selection where `|` or `«…»` is.
struct Maths { ed: Editor, sel: Span }

impl Maths {
    fn new(s: &str) -> Maths {
        let (c, sel) = note(&s.replace(";math", "\u{FFFC}").replace(";end", "\u{FFFB}"));
        let text = text(&c);
        let at = text.encode_utf16().enumerate().filter_map(|(i, u)| match u {
            0xFFFC => Some(json!({"location": i, "kind": "math", "direction": "both"})),
            0xFFFB => Some(json!({"location": i, "kind": "end", "direction": "down"})),
            _ => None,
        }).collect::<Vec<_>>();
        Maths { ed: editor(content_with(&text.replace('\u{FFFB}', "\u{FFFC}"), json!({"widgets": at}))), sel }
    }

    #[track_caller]
    fn input(&mut self, input: Input) -> &mut Maths {
        let before = self.ed.content.clone();
        let edit = self.ed.input(input, &[self.sel]);
        replays(&before, &edit, &self.ed.content);
        self.sel = edit.selection[0];
        self
    }

    #[track_caller]
    fn types(&mut self, s: &str) -> &mut Maths { for ch in s.chars() { self.input(ty(&ch.to_string())); } self }

    /// The text after the first line, with the selection.
    #[track_caller]
    fn is(&mut self, s: &str) -> &mut Maths { assert_eq!(show(&self.ed.content, self.sel).split_once('\n').unwrap().1, s); self }

    fn answers(&self) -> Vec<String> { self.ed.math().answers.into_iter().map(|a| a.text).collect() }
    fn offers(&self) -> Option<(CompletionKind, Vec<String>)> {
        let c = self.ed.completion(self.sel.location)?;
        Some((c.kind, match c.kind {
            CompletionKind::Operations => operations(&c.query).into_iter().map(|o| o.1.to_string()).collect(),
            _ => self.ed.variables(self.sel.location).into_iter().map(|v| v.0).collect(),
        }))
    }
    #[track_caller]
    fn chooses(&mut self, name: &str) -> &mut Maths { self.input(Input::Complete { name: name.into() }) }
}

#[test]
fn mac_colon_equals_puts_in_a_box_for_each_name() {
    let mut e = Maths::new(";math\n|");
    e.types("width, height :=").is("width, height := «□», □");
    // A comma before the next value goes on to it, and the space after it is there already.
    e.types("3, ").is("width, height := 3, «□»");
    e.types("4").is("width, height := 3, 4|");
    assert_eq!(e.ed.variables(0), vec![]);
    assert_eq!(e.ed.math().variables.len(), 2);
    assert_eq!(e.ed.undo.len(), 1, "one run of typing");
    e.ed.undo();
    e.is("");
    // Not with more on the line after it, nor with no name before it, nor outside a math area.
    Maths::new(";math\nx :| 5").types("=").is("x :=| 5");
    Maths::new(";math\n:|").types("=").is(":=|");
    Maths::new("a\nx :|").types("=").is("x :=|");
}

#[test]
fn mac_commas_among_the_names_keep_the_values_in_step() {
    let mut e = Maths::new(";math\na|, b := 1, 2");
    e.types(",").is("a, «□», b := 1, □, 2");
    e.types(" c").is("a, c|, b := 1, □, 2");
    Maths::new(";math\na,| c, b := 1, □, 2").input(Input::Backspace).is("a| c, b := 1, 2");
    // With both values filled in, both stay, and the line says so.
    let mut e = Maths::new(";math\na c,| b := 1, 2");
    e.input(Input::Backspace).is("a c| b := 1, 2");
    assert_eq!(e.answers(), ["err"]);
    let mut e = Maths::new(";math\nx := 1|");
    e.types(", 2").is("x := 1, 2|");
    assert_eq!(e.answers(), ["err"]);
    // An empty box among the names goes with its comma and its value's box.
    let mut e = Maths::new(";math\nx| := 1");
    e.types(",").is("x, «□» := 1, □");
    e.input(Input::Backspace).is("x| := 1");
    e.ed.undo();
    assert!(text(&e.ed.content).ends_with("x, □ := 1, □"));
    Maths::new(";math\na|, b := □, 2").input(Input::Delete).is("a| b := 2");
    // Fewer values than names, or none yet, is no trouble.
    for line in ["a,| b :=", "a, b,| c := 1", "a, b,| c :=", "«a, b», c := 1"] {
        Maths::new(&format!(";math\n{line}")).input(Input::Backspace);
        Maths::new(&format!(";math\n{line}")).input(Input::DeleteSelection).types(",");
    }
}

#[test]
fn mac_tab_goes_between_the_numbers() {
    let mut e = Maths::new(";math\n«width», height := 3, 4");
    e.input(Input::Tab).is("width, «height» := 3, 4").input(Input::Tab).is("width, height := «3», 4");
    e.input(Input::Backtab).input(Input::Backtab).input(Input::Backtab).is("width, height := 3, «4»");
    e.input(Input::Tab).is("«width», height := 3, 4");
    assert!(!e.ed.can_undo());
    // While there are boxes, it only goes to them.
    Maths::new(";math\n1 + |2 + □ =\n□ =").input(Input::Tab).is("1 + 2 + «□» =\n□ =").input(Input::Tab).is("1 + 2 + □ =\n«□» =");
    // Elsewhere it indents.
    Maths::new(";math\n2 + 2 =\nwords|").input(Input::Tab).is("2 + 2 =\n\twords|");
    Maths::new("a\n1 + |2 =").input(Input::Tab).is("\t1 + |2 =");
}

#[test]
fn mac_at_offers_operations() {
    let mut e = Maths::new("outside\n;math\n|");
    let all = e.types("@").offers().unwrap();
    assert_eq!((all.0, all.1.len()), (CompletionKind::Operations, 21));
    assert_eq!(e.types("sq").offers().unwrap().1, ["Square", "Square root"]);
    assert_eq!(e.types("x").offers(), None);
    assert_eq!(operations("root"), [("sqrt(□)", "Square root")]);
    // Not outside a math area, nor in an email address, nor at several cursors.
    assert_eq!(Maths::new("outside|\n;end\n;math\n").types(" @").offers(), None);
    assert_eq!(Maths::new(";math\n|").types("me@").offers(), None);

    let mut e = Maths::new(";math\n|");
    e.types("@").chooses("Add").is("«□» + □ =");
    assert!(e.answers().is_empty());
    e.types("3").input(Input::Tab).is("3 + «□» =").types("4").is("3 + 4| =");
    assert_eq!(e.answers(), ["7"]);
    e.input(Input::Tab).is("«3» + 4 =");
    // A number before it takes the first box; one undo gives back what was typed.
    let mut e = Maths::new(";math\n|");
    e.types("12 @plu").chooses("Add").is("12 + «□» =");
    e.ed.undo();
    assert!(text(&e.ed.content).ends_with("12 @plu"));
    let mut e = Maths::new(";math\n|");
    e.types("5 @fact").chooses("Factorial").is("5!| =");
    assert_eq!(e.answers(), ["120"]);
    Maths::new(";math\nx := 2 @sqrt|").chooses("Square root").is("x := 2 × sqrt(«□»)");
    Maths::new(";math\n2 × @|").chooses("Add").is("2 × («□» + □) =");
}

#[test]
fn mac_operations_keep_their_place_in_the_expression() {
    for (name, line, made) in [
        ("Square root", "«9» =", "sqrt(9)| ="),
        ("Add", "«□» ^ 2 =", "(«□» + □) ^ 2 ="), ("Add", "«4» ^ 2 =", "(4 + «□») ^ 2 ="),
        ("Square root", "«□» ^ 2 =", "sqrt(«□») ^ 2 ="), ("Factorial", "«□» ^ 2 =", "«□»! ^ 2 ="),
        ("Add", "10 − «□» =", "10 − («□» + □) ="), ("Multiply", "10 − «□» =", "10 − «□» × □ ="),
        ("Add", "10 + «□» =", "10 + «□» + □ ="), ("Multiply", "8 ÷ «□» =", "8 ÷ («□» × □) ="),
        ("Subtract", "2 × «□» + 1 =", "2 × («□» − □) + 1 ="), ("Add", "«□»! =", "(«□» + □)! ="),
        ("Add", "x = «□» × 3", "x = («□» + □) × 3"), ("Add", "(«□») × 3 =", "(«□» + □) × 3 ="),
        ("Add", "sqrt(«□») =", "sqrt(«□» + □) ="), ("Add", "|", "«□» + □ ="),
    ] {
        Maths::new(&format!(";math\n{line}")).input(Input::InsertOperation { name: name.into() }).is(made);
    }
    let mut e = Maths::new("plain\n«9»");
    assert!(!e.ed.takes_operation(e.sel));
    e.input(Input::InsertOperation { name: "Add".into() }).is("«9»");
}

#[test]
fn mac_variables_are_offered() {
    let mut e = Maths::new(";math\ncarrots := 4\nCarrot price := 2.5\n|");
    assert_eq!(e.types("car").offers().unwrap(), (CompletionKind::Variables, vec!["carrots".into(), "Carrot price".into()]));
    e.types("rot p");
    assert_eq!(e.ed.variables(e.sel.location), vec![("Carrot price".to_string(), "2.5".to_string())]);
    e.chooses("Carrot price").types(" * 2 =");
    assert_eq!(e.answers(), ["5"]);
    e.is("carrots := 4\nCarrot price := 2.5\nCarrot price * 2 =|");
    // Only those set on earlier lines of the area, and not a name that's typed whole.
    assert_eq!(Maths::new("total := 3\n;end\n;math\nx := 1\nto|").offers(), None);
    assert_eq!(Maths::new(";math\nx := 1\nx|").offers(), None);
    assert_eq!(Maths::new(";math\nx|\nxylophone := 1").offers(), None);
}

#[test]
fn mac_renaming_a_variable_everywhere() {
    let mut e = Maths::new(";math\n«rate» := 5\nunit price := 2\ntotal := rate * unit price =\nrate := rate + 1\nrate + 1 =\n;end\nrate := 9\nrate =");
    let uses = e.ed.variable_uses(e.sel);
    assert_eq!((uses.len(), uses[0]), (5, e.sel));
    let edit = e.ed.input(ty("r"), &uses);
    assert_eq!(edit.selection.len(), 5);
    assert!(text(&e.ed.content).starts_with("\u{FFFC}\nr := 5\nunit price := 2\ntotal := r * unit price =\nr := r + 1\nr + 1 =\n"));
    assert!(text(&e.ed.content).ends_with("rate := 9\nrate ="));
    // Part of a name, or a use of it, doesn't.
    for line in ["unit «price» := 2\nunit price * 2 =", "unit price := 2\n«unit price» * 2 ="] {
        let e = Maths::new(&format!(";math\n{line}"));
        assert!(e.ed.variable_uses(e.sel).is_empty());
    }
    let e = Maths::new(";math\n«unit price» := 2\nunit price * 2 =");
    assert_eq!(e.ed.variable_uses(e.sel).len(), 2);
}

// MARK: Tables (the Mac's `TableContentTests` and the parts of `TableEditorTests` and `TableFormattingTests` that aren't its view)

/// A note that's `above`, a table, `below`, and the table's place.
fn with_table(table: Json) -> (Editor, usize) {
    let mut t = table.as_object().unwrap().clone();
    t.insert("location".into(), 6.into());
    (editor(content_with("above\n\u{FFFC}\nbelow", json!({"tables": [t]}))), 6)
}

fn cells(ed: &Editor, at: usize) -> Vec<Vec<String>> {
    ed.table(at).unwrap().cells.iter().map(|r| r.iter().map(|c| String::from_utf16_lossy(&c.text.text)).collect()).collect()
}

#[track_caller]
fn table_op(ed: &mut Editor, at: usize, op: TableOp) {
    let before = ed.content.clone();
    let edit = ed.input(Input::Table { at, op }, &[Span::new(0, 0)]);
    replays(&before, &edit, &ed.content);
    assert_eq!(edit.selection, vec![Span::new(0, 0)]);
}

/// Types in a cell as a front end does: in an editor of its own, put back after each key.
#[track_caller]
fn type_in(ed: &mut Editor, at: usize, row: usize, column: usize, keys: &str) -> Editor {
    let mut cell = ed.cell_editor(at, row, column).unwrap();
    let mut sel = Span::new(0, cell.content.text.len());
    for ch in keys.chars() {
        let input = match ch { '⌫' => Input::Backspace, '↵' => Input::LineBreak, '⏎' => Input::Return, '⇥' => Input::Tab, ch => ty(&ch.to_string()) };
        sel = cell.input(input, &[sel]).selection[0];
        table_op(ed, at, TableOp::SetCell { row, column, cell: cell.content.to_note() });
    }
    cell
}

fn range(r0: usize, c0: usize, r1: usize, c1: usize) -> CellRange { CellRange { rows: (r0, r1), columns: (c0, c1) } }

#[test]
fn mac_tables_change_as_a_whole() {
    let (mut ed, at) = with_table(json!({"cells": [["a", "b"], ["c"]], "frozenRows": 1, "frozenColumns": 9, "columnWidths": [80, null], "future": 1}));
    let first = ed.content.clone();
    assert_eq!(cells(&ed, at), [["a", "b"], ["c", ""]]);
    table_op(&mut ed, at, TableOp::InsertRow { at: 0 });
    assert_eq!((cells(&ed, at).len(), ed.table(at).unwrap().frozen_rows), (3, 2));
    table_op(&mut ed, at, TableOp::RemoveRows { first: 0, last: 0 });
    table_op(&mut ed, at, TableOp::InsertColumn { at: 2 });
    table_op(&mut ed, at, TableOp::MoveColumn { from: 0, to: 2 });
    assert_eq!(cells(&ed, at), [["b", "", "a"], ["", "", "c"]]);
    assert_eq!(ed.table(at).unwrap().widths, [Json::Null, Json::Null, json!(80)]);
    table_op(&mut ed, at, TableOp::MoveRow { from: 1, to: 0 });
    table_op(&mut ed, at, TableOp::RemoveColumns { first: 1, last: 1 });
    assert_eq!(cells(&ed, at), [["", "c"], ["b", "a"]]);
    table_op(&mut ed, at, TableOp::SetHeights { first: 0, last: 1, size: Some(40.0) });
    table_op(&mut ed, at, TableOp::FreezeRows { count: 5 });
    table_op(&mut ed, at, TableOp::Clear { range: range(0, 0, 0, 9) });
    assert_eq!(cells(&ed, at), [["", ""], ["b", "a"]]);
    // One always stays.
    table_op(&mut ed, at, TableOp::RemoveRows { first: 0, last: 9 });
    table_op(&mut ed, at, TableOp::RemoveColumns { first: 0, last: 9 });
    assert_eq!(cells(&ed, at).len() * cells(&ed, at)[0].len(), 1);
    assert_eq!(ed.content.to_note()["tables"][0]["future"], 1);
    // Each a step of the note's undo.
    while ed.can_undo() { ed.undo(); }
    assert_eq!(ed.content.to_note()["tables"], first.to_note()["tables"]);
}

#[test]
fn a_cells_edit_is_one_undo_step() {
    let (mut ed, at) = with_table(json!({"cells": [["a", "b"]]}));
    type_in(&mut ed, at, 0, 0, "one (two");
    assert_eq!(cells(&ed, at), [["one (two)", "b"]]);
    ed.break_run();
    type_in(&mut ed, at, 0, 1, "x↵y⏎⇥z");
    assert_eq!(cells(&ed, at), [["one (two)", "x\u{2028}yz"]]);
    assert_eq!(ed.undo.len(), 2);
    ed.undo();
    assert_eq!(cells(&ed, at), [["one (two)", "b"]]);
    ed.undo();
    assert_eq!(cells(&ed, at), [["a", "b"]]);
    // Empty edges go when the cursor leaves them, as no step of their own.
    let (mut ed, at) = with_table(json!({"cells": [["a", "", ""], ["", "", ""], ["", "", ""]]}));
    ed.prune_table(at, Some(1), None);
    assert_eq!(cells(&ed, at), [["a"], [""]]);
    ed.prune_table(at, None, None);
    assert_eq!(cells(&ed, at), [["a"]]);
    assert!(!ed.can_undo());
    let (mut ed, at) = with_table(json!({"cells": [["a", "", "b"], ["", "", ""], ["c", "", ""], ["", "", ""]]}));
    ed.prune_table(at, None, None);
    assert_eq!(cells(&ed, at), [["a", "", "b"], ["", "", ""], ["c", "", ""]]);
}

#[test]
fn a_cells_line_has_its_own_rules() {
    let typed = |keys: &str| { let (mut ed, at) = with_table(json!({"cells": [[""]]})); type_in(&mut ed, at, 0, 0, keys); ed.table(at).unwrap().cells[0][0].clone() };
    let of = |c: &Cell| (String::from_utf16_lossy(&c.text.text), c.style.clone().map(Json::Object).unwrap_or(Json::Null));
    assert_eq!(of(&typed("# Title")), ("Title".into(), json!({"style": "heading", "level": 1})));
    assert_eq!(of(&typed("-[milk")), ("milk".into(), json!({"style": "checklist", "checked": false})));
    assert_eq!(of(&typed("> said")), ("said".into(), json!({"style": "quote"})));
    assert_eq!(of(&typed("# ⌫")), ("".into(), Json::Null));
    // Other triggers stay as typed, and nothing makes a second line.
    for keys in ["- a", "* a", "1. a", "#tag ", "```"] { assert_eq!(of(&typed(keys)), (keys.into(), Json::Null)); }
    assert_eq!(of(&typed(";sum ")), (";sum ".into(), Json::Null));
    let stamp = typed(";today ");
    assert_eq!(stamp.text.objects[0].1.list, "stamps");
    let paste_widget = typed(";paste ");
    assert_eq!((paste_widget.text.text.len(), paste_widget.text.objects[0].1.json["kind"].as_str()), (1, Some("paste")));
    // Commands a cell has no use for do nothing; those it has work.
    let (ed, at) = with_table(json!({"cells": [["a b"]]}));
    let mut cell = ed.cell_editor(at, 0, 0).unwrap();
    for input in [Input::Return, Input::Tab, Input::Indent, Input::MoveLinesUp, Input::DeleteLines, Input::ToggleCodeBlock,
        Input::ToggleList("bullet".into()), Input::SetTextStyle("numbered".into()), ty("x\ny")] {
        cell.input(input, &[Span::new(0, 0)]);
        assert_eq!(cell.content.line_count(), 1);
        assert!(!cell.content.lines[0].has_marker());
    }
    let mut cell = ed.cell_editor(at, 0, 0).unwrap();
    cell.input(Input::ToggleCode, &[Span::new(0, 3)]);
    cell.input(Input::SetTextStyle("checklist".into()), &[Span::new(0, 0)]);
    cell.input(Input::ToggleChecked { nested: false, at: None }, &[Span::new(0, 0)]);
    assert_eq!(of(&Cell::of(&cell.content)), ("`a b`".into(), json!({"style": "checklist", "checked": true})));
}

#[test]
fn pasting_into_and_out_of_cells() {
    let (ed, at) = with_table(json!({"cells": [["a", "b"], ["c", "d"]], "formatting": [[{"bold": [[0, 1]]}, {}], [{}, {}]]}));
    let put = |input: Input| { let mut c = ed.cell_editor(at, 0, 1).unwrap(); let n = c.content.text.len(); c.input(input, &[Span::new(0, n)]); Cell::of(&c.content) };
    let c = put(paste("[x] see [site](https://a.b)\nand more\t!"));
    assert_eq!(String::from_utf16_lossy(&c.text.text), "see \u{FFFC}\u{2028}and more !");
    assert_eq!((c.style.unwrap()["checked"].clone(), c.text.objects[0].1.json["title"].clone()), (json!(true), json!("site")));
    let c = put(Input::Paste { text: "[x] a\nb".into(), plain: true });
    assert_eq!((String::from_utf16_lossy(&c.text.text), c.style), ("[x] a\u{2028}b".into(), None));
    // Lines copied from a note: what a cell can't hold, as its text.
    let from = content_with("\u{FFFC} x", json!({"tags": [{"location": 0, "name": "plan"}], "bold": [[2, 1]], "styles": [{"line": 0, "style": "bullet"}]}));
    let c = put(Input::PasteNote { note: from.to_note() });
    assert_eq!((String::from_utf16_lossy(&c.text.text), c.style, c.text.marks), ("#plan x".into(), None, vec![("bold".to_string(), Span::new(6, 1))]));
    // Cells copied: as a table, and as tab-separated text.
    let options = super::markdown::MarkdownOptions { note_id: String::new(), widget_char: ';', stamp_text: &super::markdown::iso_stamp_text, note_title: &|_| None };
    let copied = ed.copy_cells(at, range(0, 0, 1, 1), &options).unwrap();
    assert_eq!(copied.plain, "a\tb\nc\td");
    // Put in at a cell, adding rows and columns.
    let (mut other, at2) = with_table(json!({"cells": [["1", "2"]]}));
    let clip = other.clipboard_cells(Some(copied.note), &copied.plain).unwrap();
    table_op(&mut other, at2, TableOp::Paste { row: 0, column: 1, table: clip });
    assert_eq!(cells(&other, at2), [["1", "a", "b"], ["", "c", "d"]]);
    assert_eq!(other.table(at2).unwrap().cells[0][1].text.marks, vec![("bold".to_string(), Span::new(0, 1))]);
    // Text with tabs or lines, or a Markdown table, is cells; one cell's worth isn't.
    let grid = |s: &str| ed.clipboard_cells(None, s).map(|t| t["cells"].clone());
    assert_eq!(grid("1\t2\r\n3\n"), Some(json!([["1", "2"], ["3", ""]])));
    assert_eq!(grid("| a | b |\n| --- | --- |\n| c | d |"), Some(json!([["a", "b"], ["c", "d"]])));
    assert_eq!(grid("one line\n"), None);
    let one = ed.copy_cells(at, range(0, 0, 0, 0), &options).unwrap();
    assert_eq!(ed.clipboard_cells(Some(one.note.clone()), &one.plain), None);
    assert_eq!(put(Input::PasteNote { note: one.note }).text.marks.len(), 1);
}

#[test]
fn rich_text_is_read_as_markdown_too() {
    let rich = |text: &str, extra: Json| Input::PasteRich { note: content_with(text, extra).to_note() };
    let (content, sel) = note("|");
    let mut ed = editor(content);
    ed.input(rich("# Trip\n- [ ] pack ==now==\n\u{FFFC}!", json!({"bold": [[2, 4], [13, 4]], "links": [{"location": 26, "url": "https://a.b", "title": "x"}]})), &[sel]);
    let n = ed.content.to_note();
    assert_eq!(n["text"], "Trip\npack now\n\u{FFFC}!");
    assert_eq!((&n["bold"], &n["highlights"]), (&json!([[0, 4], [5, 4]]), &json!([[10, 3, "yellow"]])));
    assert_eq!(n["styles"][1]["style"], "checklist");
    assert_eq!(n["links"][0]["location"], 14);
    // Into code, it's just its text.
    let (content, sel) = note("```\n|\n```");
    let mut ed = editor(content);
    ed.input(rich("- a", json!({"bold": [[0, 3]]})), &[sel]);
    assert_eq!((String::from_utf16_lossy(&ed.content.text), ed.content.lines[1].style.clone()), ("```\n- a\n```".into(), None));
    assert!(ed.content.marks.values().all(Vec::is_empty));
    // Links in a Markdown table's cells, and lines shared out among cursors.
    let mut ed = editor(note("|").0);
    ed.input(paste("| [site](https://a.b) and [more](https://c.d) | b |\n| --- | --- |\n| c | d |"), &[Span::new(0, 0)]);
    let cell = &ed.table(0).unwrap().cells[0][0];
    assert_eq!((String::from_utf16_lossy(&cell.text.text), cell.text.objects.len()), ("\u{FFFC} and \u{FFFC}".into(), 2));
    assert_eq!(cell.text.objects[1].1.json["title"], "more");
    let mut ed = editor(note("|").0);
    ed.input(paste("| :paste ↑ | :sum |\n| --- | --- |"), &[Span::new(0, 0)]);
    let cells = &ed.table(0).unwrap().cells[0];
    assert_eq!((&cells[0].text.objects[0].1.json["direction"], String::from_utf16_lossy(&cells[1].text.text)), (&json!("up"), ":sum".into()));
    let mut ed = editor(content_with("a\nb", json!({})));
    ed.input(rich("1\n2", json!({"italic": [[2, 1]]})), &[Span::new(1, 0), Span::new(3, 0)]);
    let n = ed.content.to_note();
    assert_eq!((&n["text"], &n["italic"]), (&json!("a1\nb2"), &json!([[4, 1]])));
}

#[test]
fn mac_formatting_several_cells() {
    let (mut ed, at) = with_table(json!({"cells": [["ab", "cd", ""], ["e", "f", "g"]], "formatting": [[{"bold": [[0, 2]]}, {}, {}], [{}, {}, {}]]}));
    let bold = |ed: &Editor| ed.table(at).unwrap().cells.iter().flatten().filter(|c| !c.text.marks.is_empty()).count();
    let format = |input: Input| TableOp::Format { range: range(0, 0, 0, 2), input: Box::new(input) };
    table_op(&mut ed, at, format(Input::ToggleFormat("bold".into())));
    assert_eq!(bold(&ed), 2);
    table_op(&mut ed, at, format(Input::ToggleFormat("bold".into())));
    assert_eq!(bold(&ed), 0);
    // A cell that's all code stays it, unless they all are.
    table_op(&mut ed, at, TableOp::Format { range: range(0, 0, 0, 0), input: Box::new(Input::ToggleCode) });
    for n in [1, 0] {
        table_op(&mut ed, at, format(Input::ToggleFormat("bold".into())));
        assert_eq!((bold(&ed), &*cells(&ed, at)[0][0]), (n, "`ab`"));
    }
    table_op(&mut ed, at, format(Input::ToggleCode));
    assert_eq!(cells(&ed, at)[0], ["`ab`", "`cd`", ""]);
    table_op(&mut ed, at, format(Input::ToggleCode));
    table_op(&mut ed, at, format(Input::SetTextStyle("checklist".into())));
    table_op(&mut ed, at, format(Input::ToggleChecked { nested: false, at: None }));
    let styles = |ed: &Editor| ed.table(at).unwrap().cells[0].iter().map(|c| c.style.clone().unwrap()["checked"].clone()).collect::<Vec<_>>();
    assert_eq!(styles(&ed), [true, true, true]);
    ed.undo();
    assert_eq!(styles(&ed), [false, false, false]);
}

#[test]
fn styled_cells_in_markdown() {
    let md = "| [x] done | **Total** |\n| --- | --- |\n| [ ] a \\| b | said |\n";
    let (ed, _) = with_table(json!({"cells": [["done", "Total"], ["a | b", "said"]],
        "styles": [[{"style": "checklist", "checked": true}, {"style": "heading", "level": 2}], [{"style": "checklist", "checked": false}, {"style": "quote"}]]}));
    let out = copy(&ed, Span::new(6, 2)).markdown;
    assert_eq!(out, md);
    let mut back = editor(note("|").0);
    back.input(paste(&out), &[Span::new(0, 0)]);
    let t = back.table(0).unwrap();
    assert_eq!(t.cells[0][0].style.clone().unwrap()["checked"], true);
    assert_eq!(String::from_utf16_lossy(&t.cells[1][0].text.text), "a | b");
}

// MARK: Several cursors in a table (the Mac's `TableMultiCursorTests` that aren't its view)

struct ManyCells { ed: Editor, at: usize, many: CellCursors, cursors: Vec<CellCursor> }

impl ManyCells {
    /// The last of `places` (row, column, location, length) is the main cursor.
    fn new(cells: Json, places: &[(usize, usize, usize, usize)]) -> ManyCells {
        let (ed, at) = with_table(json!({"cells": cells}));
        let cursors: Vec<CellCursor> = places.iter().rev().map(|&(row, column, a, n)| CellCursor { row, column, span: Span::new(a, n) }).collect();
        let many = ed.cell_cursors(at, &cursors).unwrap();
        ManyCells { ed, at, many, cursors }
    }

    #[track_caller]
    fn input(&mut self, input: Input) -> &mut ManyCells {
        let before = self.ed.content.clone();
        let (edit, cursors) = self.ed.input_at_cells(&mut self.many, input, &self.cursors, &[Span::new(0, 0)]);
        replays(&before, &edit, &self.ed.content);
        self.cursors = cursors;
        self
    }

    #[track_caller]
    fn is(&mut self, expected: Json, places: &[(usize, usize, usize, usize)]) -> &mut ManyCells {
        assert_eq!(json!(cells(&self.ed, self.at)), expected);
        let mut mine: Vec<_> = self.cursors.iter().map(|c| (c.row, c.column, c.span.location, c.span.length)).collect();
        mine.sort();
        assert_eq!(mine, places);
        self
    }
}

#[test]
fn mac_typing_and_deleting_at_several_cells() {
    let start = [(0, 0, 3, 0), (0, 1, 0, 0), (1, 0, 5, 0), (1, 0, 2, 0)];
    let mut e = ManyCells::new(json!([["one", "two"], ["three", "four"]]), &start);
    e.input(ty("!")).input(ty("?")).is(json!([["one!?", "!?two"], ["th!?ree!?", "four"]]), &[(0, 0, 5, 0), (0, 1, 2, 0), (1, 0, 4, 0), (1, 0, 9, 0)]);
    assert_eq!((e.cursors[0].row, e.cursors[0].span), (1, Span::new(4, 0)));
    // One undo takes back the typing and puts the cursors back; redo does it again.
    assert_eq!(e.ed.undo.len(), 1);
    e.cursors = e.ed.undo().cells;
    e.is(json!([["one", "two"], ["three", "four"]]), &[(0, 0, 3, 0), (0, 1, 0, 0), (1, 0, 2, 0), (1, 0, 5, 0)]);
    assert_eq!(e.ed.redo().cells[0].span, Span::new(4, 0));
    // A caret at the start (or end) of its text has nothing to take; cells never join.
    let mut e = ManyCells::new(json!([["one", "two"], ["three", ""]]), &[(0, 0, 3, 0), (0, 1, 0, 0), (1, 0, 5, 0)]);
    e.input(Input::Backspace).is(json!([["on", "two"], ["thre", ""]]), &[(0, 0, 2, 0), (0, 1, 0, 0), (1, 0, 4, 0)]);
    e.input(Input::Delete).is(json!([["on", "wo"], ["thre", ""]]), &[(0, 0, 2, 0), (0, 1, 0, 0), (1, 0, 4, 0)]);
    e.input(Input::DeleteWordBackward).is(json!([["", "wo"], ["", ""]]), &[(0, 0, 0, 0), (0, 1, 0, 0), (1, 0, 0, 0)]);
    assert_eq!(e.ed.undo.len(), 1);
    // Typing after deleting is a step of its own.
    e.input(ty("x"));
    assert_eq!(e.ed.undo.len(), 2);
    let mut e = ManyCells::new(json!([["ab", "cd"]]), &[(0, 0, 1, 0), (0, 1, 1, 0)]);
    e.input(Input::LineBreak).is(json!([["a\u{2028}b", "c\u{2028}d"]]), &[(0, 0, 2, 0), (0, 1, 2, 0)]);
}

#[test]
fn several_cells_take_what_a_note_does() {
    // Pairs, styles and formatting, at every cursor.
    let mut e = ManyCells::new(json!([["", "x y"], ["```", "```"]]), &[(0, 0, 0, 0), (0, 1, 0, 3), (1, 0, 3, 0), (1, 1, 3, 0)]);
    e.input(ty("(")).is(json!([["()", "(x y)"], ["```()", "```()"]]), &[(0, 0, 1, 0), (0, 1, 1, 3), (1, 0, 4, 0), (1, 1, 4, 0)]);
    e.input(Input::SetTextStyle("checklist".into()));
    e.input(Input::ToggleChecked { nested: false, at: None });
    assert!(e.ed.table(e.at).unwrap().cells.iter().flatten().all(|c| c.style.as_ref().unwrap()["checked"] == true));
    let mut e = ManyCells::new(json!([["", ""]]), &[(0, 0, 0, 0), (0, 1, 0, 0)]);
    for ch in "-[a".chars() { e.input(ty(&ch.to_string())); }
    e.is(json!([["a", "a"]]), &[(0, 0, 1, 0), (0, 1, 1, 0)]);
    // Copied one a line; pasted lines, or cells, shared out.
    let e = ManyCells::new(json!([["one", "two", "three"]]), &[(0, 0, 0, 3), (0, 2, 0, 2)]);
    assert_eq!(e.many.copy(&e.cursors, &super::markdown::iso_stamp_text).plain, "one\nth");
    let mut e = ManyCells::new(json!([["one", "two", "three"]]), &[(0, 0, 0, 0), (0, 1, 0, 0), (0, 2, 0, 0)]);
    // (With lines to spare, the last cursor's go in as they would at it alone: over its cell and those below.)
    e.input(paste("A\nB\nC\nD\tE\n")).is(json!([["Aone", "Btwo", "C", ""], ["", "", "D", "E"]]), &[(0, 0, 1, 0), (0, 1, 1, 0), (1, 2, 1, 0)]);
    e.input(ty("x")).is(json!([["Axone", "Bxtwo", "C", ""], ["", "", "Dx", "E"]]), &[(0, 0, 2, 0), (0, 1, 2, 0), (1, 2, 2, 0)]);
    assert_eq!(e.ed.undo.len(), 2);
    e.ed.undo();
    e.cursors = e.ed.undo().cells;
    e.is(json!([["one", "two", "three"]]), &[(0, 0, 0, 0), (0, 1, 0, 0), (0, 2, 0, 0)]);
    let mut e = ManyCells::new(json!([["one"], ["two"]]), &[(0, 0, 0, 0), (0, 0, 3, 0)]);
    e.input(paste("A\nB\n[x] C")).is(json!([["AoneB"], ["C"]]), &[(0, 0, 1, 0), (0, 0, 5, 0)]);
    assert_eq!(e.ed.table(e.at).unwrap().cells[1][0].style.as_ref().unwrap()["checked"], true);
    let mut e = ManyCells::new(json!([["a", "b"]]), &[(0, 0, 1, 0), (0, 1, 1, 0)]);
    e.input(Input::PasteRich { note: content_with("1\n==2==\n3\n4", json!({"bold": [[0, 1]]})).to_note() }).is(json!([["a1", "2"], ["", "3"], ["", "4"]]), &[(0, 0, 2, 0), (2, 1, 1, 0)]);
    let t = e.ed.table(e.at).unwrap();
    assert_eq!((t.cells[0][0].text.marks.clone(), t.cells[0][1].text.marks.clone()), (vec![("bold".to_string(), Span::new(1, 1))], vec![("highlight-yellow".to_string(), Span::new(0, 1))]));
    // What's pasted at one cursor, as cells.
    let cells = |text: &str, rich| e.ed.pasted_cells(content_with(text, json!({})).to_note(), rich).map(|t| t["cells"].clone());
    assert_eq!(cells("a\tb\nc\n\n", true), Some(json!([["a", "b"], ["c", ""]])));
    assert_eq!(cells("a\tb", false), None);
    assert_eq!(cells("| [x](https://a.b) | b |\n|---|---|", true), Some(json!([["\u{FFFC}", "b"]])));
    assert_eq!(cells("one\n", true), None);
    let (from, at) = with_table(json!({"cells": [["1", "2"], ["3", "4"]]}));
    let options = super::markdown::MarkdownOptions { note_id: String::new(), widget_char: ';', stamp_text: &super::markdown::iso_stamp_text, note_title: &|_| None };
    let note = from.copy_cells(at, range(0, 0, 0, 1), &options).unwrap().note;
    let mut e = ManyCells::new(json!([["a", "b"]]), &[(0, 0, 1, 0), (0, 1, 1, 0)]);
    e.input(Input::PasteNote { note }).is(json!([["a1", "b2"]]), &[(0, 0, 2, 0), (0, 1, 2, 0)]);
    let mut e = ManyCells::new(json!([["a", "b"]]), &[(0, 0, 1, 0), (0, 1, 1, 0)]);
    e.input(Input::PasteNote { note: content_with("1\n2\n3", json!({"bold": [[0, 1]]})).to_note() }).is(json!([["a1", "2"], ["", "3"]]), &[(0, 0, 2, 0), (1, 1, 1, 0)]);
}

// MARK: Changes from elsewhere

/// What changes carry (the rest of a note, its colour and the like, comes apart from them).
fn held(c: &Content) -> (&Vec<u16>, &std::collections::BTreeMap<String, Vec<Span>>, &std::collections::BTreeMap<usize, Placed>, &Vec<LineData>) {
    (&c.text, &c.marks, &c.objects, &c.lines)
}

/// `replays`, for what `receive` gives.
#[track_caller]
fn replays_held(before: &Content, edit: &Edit, after: &Content) {
    let mut copy = before.clone();
    for c in &edit.changes { copy.apply(c); }
    assert_eq!(held(&copy), held(after), "the changes, applied in order, don't make the note");
}

/// `after` (in the notation) comes from elsewhere, with where the selection should go.
#[track_caller]
fn receives(ed: &mut Editor, sel: Span, after: &str) -> Span {
    let (content, expected) = note(after);
    let before = ed.content.clone();
    let edit = ed.receive(content.to_note(), &[sel], None);
    assert_eq!(show(&ed.content, edit.selection[0]), show(&content, expected));
    replays_held(&before, &edit, &ed.content);
    edit.selection[0]
}

#[track_caller]
fn undoes(ed: &mut Editor, after: &str) {
    let sel = ed.undo().selection[0];
    assert_eq!(show(&ed.content, sel), after);
}

#[test]
fn undo_takes_back_only_my_own_edits() {
    let (content, sel) = note("one|\ntwo");
    let mut ed = editor(content);
    let sel = ed.input(ty("!"), &[sel]).selection[0];
    // Below it, above it, and on its line either side.
    let sel = receives(&mut ed, sel, "one!|\ntwo and more");
    let sel = receives(&mut ed, sel, "zero\none!|\ntwo and more");
    let sel = receives(&mut ed, sel, "zero\nnot one!| at all\ntwo and more");
    // A run of typing carries on through them.
    let sel = ed.input(ty("?"), &[sel]).selection[0];
    assert_eq!(show(&ed.content, sel), "zero\nnot one!?| at all\ntwo and more");
    undoes(&mut ed, "zero\nnot one| at all\ntwo and more");
    assert!(!ed.can_undo());
    // What's undone moves too.
    receives(&mut ed, Span::new(0, 0), "|0\nnot one at all\ntwo");
    let sel = ed.redo().selection[0];
    assert_eq!(show(&ed.content, sel), "0\nnot one!?| at all\ntwo");
    undoes(&mut ed, "0\nnot one| at all\ntwo");
}

#[test]
fn a_step_whose_text_someone_changed_goes_with_those_under_it() {
    let (content, _) = note("|one\ntwo\nthree");
    let mut ed = editor(content);
    ed.input(ty("A"), &[Span::new(0, 0)]);
    ed.input(ty("bcd"), &[Span::new(8, 0)]);
    ed.input(ty("E"), &[Span::new(17, 0)]);
    assert_eq!(ed.undo.len(), 3);
    receives(&mut ed, Span::new(0, 0), "|Aone\ntwobXcd\nthreeE");
    undoes(&mut ed, "Aone\ntwobXcd\nthree|");
    assert!(!ed.can_undo());
    assert!(ed.can_redo());
}

#[test]
fn carets_and_selections_stay_with_their_text() {
    let at = |before: &str, after: &str| { let (c, sel) = note(before); receives(&mut editor(c), sel, after); };
    at("alpha «beta» gamma", "alpha «bexta» gamma");
    at("alpha «beta» gamma", "alpha x«beta»y gamma");
    at("ab|", "ab|cd");
    at("one\n|two", "one\nnew\n|two");
    at("one|\ntwo", "one|\nnew\ntwo");
    at("one\ntwo\nth|ree", "one\nth|ree");
    at("one\ntw|o", "one|");
    // Someone's own other device folding a section: the caret goes to the folded line.
    at("{h1}Title\nsome |text\n{h1}More", "{h1}▸Title|\nsome text\n{h1}More");
}

#[test]
fn line_styles_from_elsewhere() {
    // Mine on a line, with a line put in above it, and the line typed in.
    let (content, sel) = note("one\ntw|o");
    let mut ed = editor(content);
    ed.input(Input::SetHeading(1), &[sel]);
    receives(&mut ed, sel, "one\n{b}new\n{h1}tw|o!");
    undoes(&mut ed, "one\n{b}new\ntw|o!");
    ed.redo();
    // Theirs on a line I typed in stays when I undo; on the same line's style as mine, mine can't be undone.
    ed.input(ty("x"), &[Span::new(3, 0)]);
    receives(&mut ed, Span::new(0, 0), "|{q}onex\n{b}new\n{h1}two!".trim_start_matches('|').replacen("one", "|one", 1).as_str());
    undoes(&mut ed, "{q}one|\n{b}new\n{h1}two!");
    receives(&mut ed, Span::new(0, 0), "{q}|one\n{b}new\n{h2}two!");
    assert!(!ed.can_undo());
}

#[test]
fn formatting_and_objects_from_elsewhere() {
    let before = json!({"text": "bold plain\u{FFFC}", "bold": [[0, 4]], "tags": [{"location": 10, "name": "a"}]});
    let mut ed = editor(Content::from_note(before.as_object().unwrap().clone()));
    ed.input(ty("!"), &[Span::new(5, 0)]);
    let after = json!({"text": "bold !plain\u{FFFC}", "bold": [[0, 2]], "highlights": [[8, 2, "green"]], "color": "blue",
        "tags": [{"location": 11, "name": "b"}]});
    let after = Content::from_note(after.as_object().unwrap().clone());
    let was = ed.content.clone();
    let edit = ed.receive(after.to_note(), &[Span::new(6, 0)], None);
    assert_eq!(ed.content.to_note(), after.to_note());
    assert_eq!(edit.selection, vec![Span::new(6, 0)]);
    replays_held(&was, &edit, &after);
    ed.undo();
    assert_eq!(String::from_utf16_lossy(&ed.content.text), "bold plain\u{FFFC}");
    assert_eq!(ed.content.marks["highlight-green"], vec![Span::new(7, 2)]);
}

#[test]
fn checklists_arent_tidied_again() {
    // What another device checked and put away comes as it left it; with nothing put in order here either.
    let mut ed = Editor::new(note("{c}a|\n{c}b").0, Settings { smart_checklists: true, ..Default::default() });
    let mut other = Editor::new(ed.content.clone(), ed.settings.clone());
    other.input(Input::ToggleChecked { nested: false, at: Some(0) }, &[Span::new(3, 0)]);
    ed.receive(other.content.to_note(), &[Span::new(3, 0)], None);
    assert_eq!(held(&ed.content), held(&other.content));
    assert!(!ed.can_undo());
    let (c, sel) = note("{x}a|\n{c}b");
    ed.receive(c.to_note(), &[sel], None);
    assert_eq!(show(&ed.content, sel), "{x}a|\n{c}b");
}

#[test]
fn tables_from_elsewhere() {
    let mut e = ManyCells::new(json!([["one", "two"], ["three", "four"]]), &[(1, 1, 4, 0)]);
    let (at, table) = (e.at, |ed: &Editor, at: usize, op: TableOp| {
        let mut other = editor(ed.content.clone());
        other.input(Input::Table { at, op }, &[Span::new(0, 0)]);
        other.content.to_note()
    });
    let cell = |s: &str| Content::plain(s).to_note();
    e.input(ty("!"));
    // Another cell: mine is undone, theirs stays.
    let theirs = table(&e.ed, at, TableOp::SetCell { row: 0, column: 0, cell: cell("1") });
    let edit = e.ed.receive(theirs, &[Span::new(0, 0)], Some((at, &e.cursors)));
    assert_eq!(edit.cells, e.cursors);
    assert_eq!(edit.selection, vec![Span::new(at, 0)]);
    e.ed.undo();
    assert_eq!(cells(&e.ed, at), [["1", "two"], ["three", "four"]]);
    e.ed.redo();
    assert_eq!(cells(&e.ed, at), [["1", "two"], ["three", "four!"]]);
    // My cell: its caret stays with its text, and my edit can't be undone.
    let theirs = table(&e.ed, at, TableOp::SetCell { row: 1, column: 1, cell: cell("now four!") });
    let edit = e.ed.receive(theirs, &[Span::new(0, 0)], Some((at, &e.cursors)));
    assert_eq!(edit.cells, vec![CellCursor { row: 1, column: 1, span: Span::new(9, 0) }]);
    assert!(!e.ed.can_undo());
    // A row above it, then its row gone.
    let theirs = table(&e.ed, at, TableOp::InsertRow { at: 0 });
    let edit = e.ed.receive(theirs, &[Span::new(0, 0)], Some((at, &edit.cells)));
    assert_eq!(edit.cells, vec![CellCursor { row: 2, column: 1, span: Span::new(9, 0) }]);
    let theirs = table(&e.ed, at, TableOp::RemoveRows { first: 2, last: 2 });
    assert!(e.ed.receive(theirs, &[Span::new(0, 0)], Some((at, &edit.cells))).cells.is_empty());
    // The table gone.
    assert!(e.ed.receive(cell("x"), &[Span::new(0, 0)], Some((at, &e.cursors))).cells.is_empty());
}

/// Two editors of one note do anything at all, and what one does reaches the other: every step left to undo or redo has
/// to fit the note exactly as it then is.
#[test]
fn steps_fit_whatever_comes_from_elsewhere() {
    let mut seed = 7u64;
    let mut next = |n: usize| { seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); ((seed >> 33) as usize) % n.max(1) };
    let start = json!({"text": "Title\none two\n\u{FFFC}\n\nthree\n\tfour\nfive", "bold": [[2, 6]], "styles": [{"line": 0, "style": "heading", "level": 1},
        {"line": 4, "style": "bullet"}, {"line": 5, "style": "checklist", "checked": false}], "tables": [{"location": 14, "cells": [["a", "b"], ["c", "d"]]}]});
    let start = Content::from_note(start.as_object().unwrap().clone());
    let same = |a: &Change, b: &Change| {
        // (Put in an empty note, so that marks that touch are one.)
        let made = |c: &Change| { let mut all = Content::plain(""); all.apply(&Change { at: 0, removed: 0, ..c.clone() }); all };
        assert_eq!((a.at, a.removed), (b.at, b.removed));
        assert_eq!(held(&made(a)), held(&made(b)), "a step doesn't fit");
    };
    let (mut kept, mut dropped) = (0, 0);
    for round in 0..500 {
        // Every change goes into documents too (`Editor::check_documents`): for the first 10 rounds, which is enough (each costs about 0.2 s in a debug build).
        super::CHECK_DOCUMENTS.set(round < 10);
        let mut ed = editor(start.clone());
        for _ in 0..next(4) + 2 {
            let mut act = |ed: &mut Editor| {
                let len = ed.content.text.len();
                let a = next(len + 1);
                let sel = Span::new(a, if next(3) == 0 { next((len - a).min(6) + 1) } else { 0 });
                let tables = ed.tables();
                let input = match next(14) {
                    0 | 1 => ty("x"),
                    2 => ty("hey"),
                    3 | 4 => Input::Return,
                    5 | 6 => Input::Backspace,
                    7 => Input::SetHeading(next(3)),
                    8 => Input::ToggleList("bullet".into()),
                    9 => Input::ToggleFormat("bold".into()),
                    10 => Input::MoveLinesUp,
                    11 => Input::DeleteLines,
                    12 if !tables.is_empty() => Input::Table { at: tables[0], op: TableOp::SetCell { row: next(2), column: next(2), cell: Content::plain(["", "p", "q"][next(3)]).to_note() } },
                    13 if !tables.is_empty() => Input::Table { at: tables[0], op: TableOp::InsertRow { at: next(3) } },
                    _ => Input::Tab,
                };
                ed.input(input, &[sel]);
            };
            for _ in 0..3 { act(&mut ed); }
            let mut other = editor(ed.content.clone());
            for _ in 0..2 { act(&mut other); }
            if round % 2 == 0 { ed.undo(); other = editor(ed.content.clone()); act(&mut other); }
            let steps = ed.undo.len() + ed.redo.len();
            let before = ed.content.clone();
            let edit = ed.receive(other.content.to_note(), &[Span::new(0, 0)], None);
            assert_eq!(held(&ed.content), held(&other.content));
            replays_held(&before, &edit, &ed.content);
            kept += ed.undo.len() + ed.redo.len();
            dropped += steps - ed.undo.len() - ed.redo.len();
            let mut c = ed.content.clone();
            for made in ed.undo.iter().rev().flat_map(|s| s.changes.iter().rev()) {
                assert_eq!(c.line_of(made.change.at), made.line);
                same(&c.apply(&made.inverse), &made.change);
            }
            let mut c = ed.content.clone();
            for made in ed.redo.iter().rev().flat_map(|s| &s.changes) { same(&c.apply(&made.change), &made.inverse); }
        }
    }
    println!("{kept} steps kept, {dropped} dropped");
    assert!(kept > dropped);
}

// MARK: Edits the view made itself

#[test]
fn a_recorded_edit_is_undone_like_any_other() {
    let (start, sel) = note("teh cat|");
    let mut ed = editor(start.clone());
    let change = |at: usize, removed: usize, text: &str| Change { at, removed, text: text.encode_utf16().collect(), marks: vec![], objects: vec![], lines: vec![LineData::default()] };
    ed.record(change(0, 3, "the"), &[sel], &[sel], Recorded::Step, None);
    ed.record(change(4, 3, "dog"), &[sel], &[sel], Recorded::Joined, None);
    ed.record(change(7, 0, "!"), &[sel], &[Span::new(8, 0)], Recorded::Unrecorded, None);
    assert_eq!((String::from_utf16_lossy(&ed.content.text).as_str(), ed.undo_count()), ("the dog!", 1));
    ed.undo();
    assert_eq!(String::from_utf16_lossy(&ed.content.text), "teh cat!");
    // What follows from one does: a checked item is put away.
    let (start, sel) = note("{c}a\n{c}b|");
    let mut ed = Editor::new(start.clone(), Settings { smart_checklists: true, ..Default::default() });
    let mut checked = change(0, 0, "");
    checked.lines = vec![LineData::styled(json!({"style": "checklist", "checked": true}))];
    ed.record(checked.clone(), &[sel], &[sel], Recorded::Step, None);
    let edit = ed.settle(&[sel]);
    let mut view = start.clone();
    view.apply(&checked);
    replays(&view, &edit, &ed.content);
    assert_eq!(ed.done_sections().len(), 1);
    ed.undo();
    assert_eq!(ed.content, start);
}

#[test]
fn a_recorded_edit_goes_in_as_only_what_changed() {
    // A word put in a checklist item, reported as the rest of the line and its end: what's written is the word alone,
    // so the line's end (its block in the note's documents) stays the one it was.
    let (start, sel) = note("{c}first item|\n{c}second");
    let mut ed = editor(start.clone());
    let mut coarse = ed.content.fragment(Span::new(4, 7));
    coarse.text = "QQt item\n".encode_utf16().collect();
    let lines = ed.content.lines_touched(4, 13);
    let change = Change { at: 4, removed: 7, text: coarse.text, marks: vec![], objects: vec![], lines };
    let mut want = ed.content.clone();
    want.apply(&change);
    ed.take_journal();
    ed.record(change, &[sel], &[sel], Recorded::Step, None);
    assert_eq!(ed.content, want);
    let journal = ed.take_journal();
    assert_eq!(journal.changes.iter().map(|c| (c.at, c.removed, String::from_utf16_lossy(&c.text))).collect::<Vec<_>>(),
               vec![(4, 0, "QQ".to_string())]);
}

/// A tag's `#name` shown for each, in the note and its checklist widgets.
fn tagged(c: &Content) -> String {
    let tag = |o: &Json| (o["location"].as_u64().unwrap(), format!("#{}", o["name"].as_str().unwrap()));
    let n = Json::Object(c.to_note());
    let spell = |n: &Json| {
        let names: std::collections::BTreeMap<u64, String> = n["tags"].as_array().into_iter().flatten().map(tag).collect();
        n["text"].as_str().unwrap_or("").encode_utf16().enumerate().map(|(at, u)| names.get(&(at as u64)).cloned().unwrap_or(String::from_utf16_lossy(&[u]))).collect::<String>()
    };
    let lists = n["widgets"].as_array().into_iter().flatten().map(|w| format!("[{}]", spell(&w["content"]))).collect::<Vec<_>>();
    lists.iter().fold(spell(&n), |s, l| s.replacen('\u{FFFC}', l, 1))
}

#[test]
fn tags_are_added_renamed_and_deleted_across_a_note() {
    let tag = |at: usize, name: &str| json!({"location": at, "name": name});
    let run = |text: &str, keys: Json, op: TagOp, sel: Span, after: &str, at: Span| {
        let before = content_with(text, keys);
        let mut ed = Editor::new(before.clone(), Settings::default());
        let edit = ed.input(Input::Tags(op.clone()), &[sel]);
        assert_eq!((tagged(&ed.content).as_str(), edit.selection[0]), (after, at), "{op:?} in {text:?}");
        replays(&before, &edit, &ed.content);
        if edit.changes.is_empty() { assert!(!ed.can_undo()); return; }
        ed.undo();
        assert_eq!(ed.content, before, "one undo takes it all back");
        assert!(!ed.can_undo());
    };
    let at = |a| Span::new(a, 0);
    let add = |n: &str| TagOp::Add(n.into());
    let rename = |o: &str, n: &str| TagOp::Rename { old: o.into(), new: n.into() };
    let delete = |n: &str| TagOp::Delete(n.into());
    // Added after the first line's tags, or on a line of its own above, which keeps the old first line's style.
    run("\u{FFFC} a\nb", json!({"tags": [tag(0, "x")]}), add("y"), at(3), "#x#y a\nb", at(4));
    run("a\nb", json!({"styles": [{"line": 0, "style": "bullet"}]}), add("y"), at(1), "#y\na\nb", at(3));
    run("", json!({}), add("y"), at(0), "#y", at(1));
    run("\u{FFFC} a", json!({"tags": [tag(0, "Home")]}), add("home"), at(1), "#Home a", at(1));
    // Renamed everywhere, whatever its case, the caret staying; and gone where the note has the new one.
    run("a \u{FFFC}\n\u{FFFC}", json!({"tags": [tag(2, "Old"), tag(4, "old")], "bold": [[0, 3]]}), rename("old", "new"), at(2), "a #new\n#new", at(2));
    run("\u{FFFC}", json!({"tags": [tag(0, "old")]}), rename("old", "Old"), at(0), "#Old", at(0));
    run("\u{FFFC} \u{FFFC} a", json!({"tags": [tag(0, "old"), tag(2, "new")]}), rename("old", "New"), at(5), "#new a", at(3));
    // Deleted with a space beside it, and its line if that was all.
    run("a \u{FFFC} b", json!({"tags": [tag(2, "x")]}), delete("X"), at(5), "a b", at(3));
    run("a \u{FFFC}", json!({"tags": [tag(2, "x")]}), delete("x"), at(3), "a", at(1));
    run("(\u{FFFC})", json!({"tags": [tag(1, "x")]}), delete("x"), at(0), "()", at(0));
    run("\u{FFFC}\nb", json!({"tags": [tag(0, "x")], "styles": [{"line": 1, "style": "bullet"}]}), delete("x"), at(3), "b", at(1));
    run("a\n\t\u{FFFC} \u{FFFC}", json!({"tags": [tag(3, "x"), tag(5, "X")]}), delete("x"), at(0), "a", at(0));
    run("\u{FFFC}", json!({"tags": [tag(0, "x")]}), delete("x"), at(1), "", at(0));
    run("a", json!({}), delete("x"), at(1), "a", at(1));
    // In a checklist widget too, Done or not, where an item that was only the tag stays.
    let list = json!({"kind": "checklist", "location": 2, "content": {"text": "\u{FFFC}\nb \u{FFFC}", "tags": [tag(0, "x"), tag(4, "x")],
        "styles": [{"line": 0, "style": "checklist", "checked": true}, {"line": 1, "style": "checklist", "checked": false}]}});
    let keys = json!({"widgets": [list], "tags": [tag(4, "x")]});
    run("a\n\u{FFFC}\n\u{FFFC} c", keys.clone(), rename("x", "y"), at(0), "a\n[#y\nb #y]\n#y c", at(0));
    run("a\n\u{FFFC}\n\u{FFFC} c", keys.clone(), delete("x"), at(0), "a\n[\nb]\nc", at(0));
    run("a\n\u{FFFC}\n\u{FFFC} c", keys, add("x"), at(0), "a\n[#x\nb #x]\n#x c", at(0));
    for (text, name) in [("#to-buy", Some("to-buy")), (" café ", Some("café")), ("a b", None), ("12", None), ("", None), ("a#b", None)] { assert_eq!(tag_name(text).as_deref(), name, "{text:?}"); }
}
