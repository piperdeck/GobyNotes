//! What a keystroke costs the edit API in a long note (run with --release --ignored --nocapture). Budget: 1 ms
//! (specs/initiatives/edit-api.md, "Performance").
use stickler_core::editor::content::Content;
use stickler_core::editor::{Editor, Input, Settings};
use stickler_core::parse::Span;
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
    let start = Instant::now();
    while ed.can_undo() { ed.undo(); }
    println!("undoing everything: {:.3} ms", start.elapsed().as_secs_f64() * 1000.0);
}
