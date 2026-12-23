//! What a keystroke costs the edit API in a long note (run with --release --ignored --nocapture). Budget: 1 ms
//! (specs/old/edit-api.md, "Performance").
use goby_core::editor::content::Content;
use goby_core::editor::{Editor, Input, Settings};
use goby_core::parse::Span;
use std::time::Instant;

#[test]
#[ignore]
fn keystrokes_in_a_long_note() {
    let block = "Heading\nsome **text** with a sum of 12 and 30\n\tbullet item 4\n`code` and more text\nplain line of body text here\n";
    let text = block.repeat(400);
    let mut bold = Vec::new();
    for k in 0..400 { bold.push(serde_json::json!([k * block.encode_utf16().count() + 15, 4])); }
    let styles: Vec<_> = (0..2000).filter(|k| k % 5 == 2).map(|k| serde_json::json!({"line": k, "style": "bullet"})).collect();
    let note = serde_json::json!({"text": text, "bold": bold, "styles": styles});
    let mut ed = Editor::new(Content::from_note(note.as_object().unwrap().clone()), Settings::default());
    let len = ed.content.text.len();
    let middle = ed.content.start(1000) + 8;
    let mut caret = Span::new(middle, 0);
    let rounds = 200;
    let start = Instant::now();
    for k in 0..rounds {
        let input = match k % 20 { 19 => Input::Return, 18 => Input::Backspace, _ => Input::Type { text: "a".into(), kinds: None } };
        caret = ed.input(input, &[caret]).selection[0];
    }
    let each = start.elapsed().as_secs_f64() * 1000.0 / rounds as f64;
    println!("{len} characters: {each:.3} ms a keystroke");
    let start = Instant::now();
    for _ in 0..20 { caret = ed.input(Input::Tab, &[caret]).selection[0]; caret = ed.input(Input::Backtab, &[caret]).selection[0]; }
    println!("indenting: {:.3} ms", start.elapsed().as_secs_f64() * 1000.0 / 40.0);
    let start = Instant::now();
    for _ in 0..20 { caret = ed.input(Input::MoveLinesUp, &[caret]).selection[0]; }
    println!("moving a line: {:.3} ms", start.elapsed().as_secs_f64() * 1000.0 / 20.0);
    // Someone else typing, with two hundred steps to move through each change.
    for k in 0..200 { ed.break_run(); ed.input(Input::Type { text: "b".into(), kinds: None }, &[Span::new(ed.content.start(k * 5 + 1), 0)]); }
    let mut other = Editor::new(Content::from_note(ed.content.to_note()), Settings::default());
    let mut spent = 0.0;
    for k in 0..20 {
        other.input(Input::Type { text: "z".into(), kinds: None }, &[Span::new(k, 0)]);
        let note = other.content.to_note();
        let start = Instant::now();
        caret = ed.receive(note, &[caret], None).selection[0];
        spent += start.elapsed().as_secs_f64() * 1000.0;
    }
    println!("a change from elsewhere: {:.3} ms", spent / 20.0);
    let start = Instant::now();
    while ed.can_undo() { ed.undo(); }
    println!("undoing everything: {:.3} ms", start.elapsed().as_secs_f64() * 1000.0);
}

#[test]
#[ignore]
fn keystrokes_with_smart_checklists() {
    let block = "Heading\nsome text with a sum of 12 and 30\nan item\nanother item\n\tone under it\nplain line of body text here\n";
    let styles: Vec<_> = (0..2400).filter(|k| [2, 3, 4].contains(&(k % 6)))
        .map(|k| serde_json::json!({"line": k, "style": "checklist", "checked": k % 6 == 4})).collect();
    let note = serde_json::json!({"text": block.repeat(400), "styles": styles});
    let mut ed = Editor::new(Content::from_note(note.as_object().unwrap().clone()), Settings { smart_checklists: true, ..Settings::default() });
    ed.conform(&[]);
    assert_eq!(ed.done_sections().len(), 400);
    // An item with a copy, which follows it; then a line of text.
    for (what, line) in [("an item", ed.done_sections()[200].header - 1), ("text", ed.done_sections()[200].last + 1)] {
        let mut caret = Span::new(ed.content.end(line), 0);
        let start = Instant::now();
        for _ in 0..100 { caret = ed.input(Input::Type { text: "a".into(), kinds: None }, &[caret]).selection[0]; }
        println!("{} characters, 400 Done sections: {:.3} ms a keystroke in {what}", ed.content.text.len(), start.elapsed().as_secs_f64() * 10.0);
    }
}

#[test]
#[ignore]
fn keystrokes_in_a_long_math_area() {
    let block = "rate := 12\ntotal := rate * 3 + 4 =\nsome words between the sums\ntotal / 2 =\n";
    let note = serde_json::json!({"text": format!("\u{FFFC}\n{}", block.repeat(600)), "widgets": [{"location": 0, "kind": "math", "direction": "both"}]});
    let mut ed = Editor::new(Content::from_note(note.as_object().unwrap().clone()), Settings::default());
    let mut caret = Span::new(ed.content.end(1200), 0);
    let start = Instant::now();
    for k in 0..100 {
        let c = if k % 5 == 4 { " " } else { "a" };
        caret = ed.input(Input::Type { text: c.into(), kinds: None }, &[caret]).selection[0];
    }
    println!("{} characters of math: {:.3} ms a keystroke", ed.content.text.len(), start.elapsed().as_secs_f64() * 10.0);
    let start = Instant::now();
    for _ in 0..20 { ed.math(); ed.completion(caret.location); }
    println!("  and {:.3} ms for its answers and what's offered", start.elapsed().as_secs_f64() * 50.0);
}

#[test]
#[ignore]
fn keystrokes_in_a_long_checklist_widget() {
    let block = "some text with a sum of 12 and 30\n";
    let list: Vec<String> = (0..200).map(|k| format!("{}item number {k}", if k % 3 == 2 { "\t" } else { "" })).collect();
    let styles: Vec<_> = (0..200).map(|k| serde_json::json!({"line": k, "style": "checklist", "checked": k % 5 == 4})).collect();
    let before = block.repeat(1000);
    let at = before.len();
    let note = serde_json::json!({"text": format!("{before}\u{FFFC}\n{before}"), "widgets": [{"location": at, "kind": "checklist",
        "direction": "down", "content": {"text": list.join("\n"), "styles": styles}}]});
    let mut ed = Editor::new(Content::from_note(note.as_object().unwrap().clone()), Settings::default());
    let mut w = ed.checklist_editor(at).unwrap();
    let mut caret = Span::new(w.content().end(80), 0);
    let start = Instant::now();
    for k in 0..200 {
        let input = match k % 20 { 19 => Input::Return, 18 => Input::Backspace, _ => Input::Type { text: "a".into(), kinds: None } };
        caret = ed.input_at_checklist(&mut w, input, &[caret]).list.selection[0];
    }
    println!("{} characters, a list of 200: {:.3} ms a keystroke", ed.content.text.len(), start.elapsed().as_secs_f64() * 5.0);
}
