//! The checks of a note's page: code, sticky headings, reader layout, breaking out.
//!   checks_page [NAME]      the checks, or the ones with NAME in their name
//!   checks_page shots DIR   pictures
//!   checks_page speed       typing in a long code block, in milliseconds a key
use goby_core::editor::Input;
use goby_win32::syntax::{self, Kind, Part};
use goby_win32::{draw::*, prefs, window};
use serde_json::json;
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::RECT;
use windows::Win32::UI::WindowsAndMessaging::*;

#[path = "../checks_kit.rs"]
#[macro_use]
mod checks_kit;
use checks_kit::*;

fn wide(text: &str) -> Vec<u16> { text.encode_utf16().collect() }
/// What some code comes to, once it's been read.
fn read(language: &str, code: &str) -> std::result::Result<Vec<Part>, String> {
    let end = Instant::now() + Duration::from_secs(20);
    while Instant::now() < end { if let Some(p) = syntax::parts(language, &wide(code)) { return Ok(p.to_vec()); } std::thread::sleep(Duration::from_millis(5)); }
    Err("the code was never read".into())
}
fn kind_at(parts: &[Part], code: &str, what: &str) -> Option<Kind> { let at = wide(&code[..code.find(what).unwrap()]).len(); parts.iter().find(|p| p.0 <= at && p.1 > at).map(|p| p.2) }

fn code_is_read(_: &Rc<Gfx>) -> Done {
    same!(syntax::flattened(&[(0, 10, "string"), (2, 6, "subst"), (3, 4, "number"), (12, 14, "keyword")]), [(0, 2, Kind::Text), (2, 3, Kind::Text), (3, 4, Kind::Number), (4, 6, Kind::Text), (6, 10, Kind::Text), (12, 14, Kind::Keyword)], "runs inside others");
    let code = "// é 😀 note\nfn add(a: u32) -> u32 { let s = \"x\"; a + 12 }";
    let p = read("rust", code)?;
    for (what, kind) in [("note", Kind::Comment), ("fn", Kind::Keyword), ("add", Kind::Function), ("u32", Kind::Type), ("\"x\"", Kind::Text), ("12", Kind::Number)] { same!(kind_at(&p, code, what), Some(kind), "{what} in Rust"); }
    // The languages whose names are found with what this engine hasn't got.
    for (language, code, what) in [("py", "def größe(x):\n    return 1", "größe"), ("swift", "func naïve() { }", "naïve"), ("JS", "const a = 1", "const"), ("haskell", "f x = x + 1 -- hi", "1"), ("html", "<b>x</b>", "b>"), ("c", "int x;", "int"), ("json", "{\"a\": true}", "true")] {
        yes!(kind_at(&read(language, code)?, code, what).is_some(), "{language} has no colors");
    }
    same!(read("nonsense", "let x = 1")?, [], "a language that isn't one");
    Ok(())
}

fn blocks_have_their_looks(g: &Rc<Gfx>) -> Done {
    let text = "Hi `x y` there\n```rust\nlet a = 1;\n\tb\n```\nend";
    let w = note(json!({"text": text}), g, false)?;
    let at = |what: &str| wide(&text[..text.find(what).unwrap()]).len();
    let font = |w: Window, at: usize| -> std::result::Result<(String, i32), Box<dyn std::error::Error>> { let w = w.borrow(); let f = unsafe { w.view.doc.Range(at as i32, at as i32 + 1)?.GetFont()? }; Ok(unsafe { (f.GetName()?.to_string(), f.GetForeColor()?) }) };
    let look = w.borrow().view.look;
    for (what, code) in [("Hi", false), ("x y", true), ("there", false), ("let", true), ("b\n", true), ("end", false)] { same!(font(w, at(what))?.0 == look.code, code, "{what}'s font"); }
    read("rust", "let a = 1;\n\tb\n")?;
    w.borrow_mut().view.recolor()?;
    let ink = |c: Rgb| ((c & 0xFF) << 16 | c & 0xFF00 | c >> 16) as i32;
    same!(font(w, at("let"))?.1, ink(look.code(Kind::Keyword)), "a keyword's color");
    // What's typed keeps the colors it's beside, until it's been read again.
    w.borrow_mut().view.set_cursors(&[(at("1;") + 1, at("1;") + 1)])?;
    w.borrow_mut().view.act(Input::Type { text: "2".into(), kinds: None })?;
    same!(font(w, at("let"))?.1, ink(look.code(Kind::Keyword)), "while it's read");
    // Without its first fence, it's text again.
    let from = at("```rust");
    w.borrow_mut().view.set_cursors(&[(from, from + 8)])?;
    w.borrow_mut().view.act(Input::Backspace)?;
    let now = w.borrow().view.ed.content.text.clone();
    let place = String::from_utf16(&now)?.find("let").unwrap();
    same!(font(w, place)?, (look.face.to_string(), ink(look.ink())), "text again");
    w.borrow_mut().view.undo()?;
    same!(font(w, at("let"))?.0, look.code, "undone");
    // Room for numbers, if the setting's on.
    let left = |w: Window| w.borrow().view.point(at("let")).unwrap().0 - w.borrow().view.point(0).unwrap().0;
    yes!(left(w) > 25.0, "no room for numbers: {}", left(w));
    prefs::set("codeLineNumbers", false.into());
    w.borrow_mut().view.paint_with(Look { numbered: prefs::on("codeLineNumbers"), ..look })?;
    yes!(left(w) < 10.0, "room for no numbers: {}", left(w));
    prefs::set("codeLineNumbers", true.into());
    Ok(())
}

fn size(w: Window, wide: i32, high: i32) -> Done {
    let (h, s) = { let w = w.borrow(); (w.handle, w.view.scale) };
    unsafe { SetWindowPos(h, None, 0, 0, (wide as f32 * s) as i32, (high as f32 * s) as i32, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE)?; }
    Ok(())
}
/// The headings stuck: each one's line, and how far down the note's top it is.
fn stuck(w: Window) -> Vec<(usize, i32)> { let mut w = w.borrow_mut(); let _ = w.picture(); let top = w.view.page().top; w.view.stuck().iter().map(|s| (s.line, (s.top - top).round() as i32)).collect() }
/// Lines 0 (a level 1 heading), 10 (level 2), 20 (level 2), 30 (level 1), with text between, and a table under the last.
fn headed() -> serde_json::Value {
    let text = (0..80).map(|n| match n { 0 | 10 | 20 | 30 => format!("Heading {n}"), 35 => "\u{FFFC}".into(), _ => format!("line {n}") }).collect::<Vec<_>>().join("\n");
    let at = |n: usize| wide(&text.split('\n').take(n).map(|l| format!("{l}\n")).collect::<String>()).len();
    let line = |n: usize, level: usize| json!({"line": n, "style": "heading", "level": level});
    json!({"text": text, "styles": [line(0, 1), line(10, 2), line(20, 2), line(30, 1)], "tables": [{"location": at(35), "frozenRows": 1, "cells": (0..30).map(|r| json!([format!("row {r}"), "b"])).collect::<Vec<_>>()}]})
}

/// Going to a heading stops at the note's end, so it can be scrolled back from.
fn headings_near_the_end_are_gone_to(g: &Rc<Gfx>) -> Done {
    for (lines, fits) in [(12, true), (80, false)] {
        let text = (0..lines).map(|n| if n == lines - 3 { "Last".into() } else { format!("line {n}") }).collect::<Vec<_>>().join("\n");
        let w = note(json!({"text": text, "styles": [{"line": lines - 3, "style": "heading", "level": 1}]}), g, false)?;
        size(w, 460, 500)?;
        w.borrow_mut().go_to_heading("last");
        let _ = w.borrow_mut().picture()?;
        let w = w.borrow();
        let (v, b) = (&w.view, w.view.bounds());
        let (head, end) = (v.top(v.ed.content.start(lines - 3)).unwrap(), v.bottom(v.ed.content.text.len()).unwrap());
        yes!(head >= b.top && end <= b.bottom + 1.0, "{lines} lines: the heading's at {head} and the end at {end}, in {b:?}");
        if fits { same!(v.scrolled().0, 0.0, "a note that fits, scrolled"); } else { yes!(end >= b.bottom - 40.0, "the end's at {end}, above the foot at {}", b.bottom); }
        v.scroll_by(-10000.0);
        same!(v.scrolled().0, 0.0, "back at the top");
    }
    Ok(())
}

fn headings_stick(g: &Rc<Gfx>) -> Done {
    let w = note(headed(), g, false)?;
    size(w, 460, 400)?;
    let levels: Vec<usize> = { let w = w.borrow(); [0, 10, 20, 30].iter().map(|k| w.view.ed.content.lines[*k].heading()).collect() };
    same!(levels, [1, 2, 2, 1], "the note's headings");
    same!(stuck(w), [], "at the note's top");
    let to = |line: usize, more: f32| { let w = w.borrow(); let v = &w.view; let y = v.top(v.ed.content.start(line)).unwrap() - v.page().top; v.scroll_by(y + more); };
    to(5, 0.0);
    same!(stuck(w), [(0, 0)], "in the first section");
    to(15, 0.0);
    let two = stuck(w);
    yes!(two.len() == 2 && two[0] == (0, 0) && two[1].0 == 10 && two[1].1 > 10, "one under another: {two:?}");
    // The next section's heading pushes the one before it up.
    to(20, -(two[1].1 as f32) - 6.0);
    let pushed = stuck(w);
    yes!(pushed.len() == 2 && pushed[0] == (0, 0) && pushed[1].0 == 10 && pushed[1].1 < two[1].1, "pushed up: {pushed:?}, after {two:?}");
    to(30, -10.0);
    let all = stuck(w);
    yes!(all.iter().all(|s| s.0 < 30) && all[0].1 < 0, "the first, on its way out: {all:?}");
    // A table's frozen rows go under them.
    to(35, 150.0);
    same!(stuck(w).iter().map(|s| s.0).collect::<Vec<_>>(), [30], "over the table");
    let (cell, foot) = { let w = w.borrow(); let v = &w.view; let at = *v.ed.content.objects.keys().next().unwrap(); (v.cell_rect(at, 0, 0).unwrap().top, v.stuck().last().map(|s| s.top + s.height).unwrap()) };
    yes!(cell >= foot, "the frozen row is at {cell}, over the heading's end at {foot}");
    // A click on one does nothing but at its chevron, which folds it where it is.
    to(15, 0.0);
    let (was, page) = { let _ = stuck(w); let w = w.borrow(); (w.view.ends(), w.view.page()) };
    click(w, (page.left + 30.0, page.top + 8.0));
    let now = w.borrow().view.ends();
    same!((now, stuck(w)), (was, two.clone()), "a click on it");
    click(w, (page.left - 9.0, page.top + two[1].1 as f32 + 8.0));
    let y = { let w = w.borrow(); let v = &w.view; (v.ed.content.lines[10].folded, v.top(v.ed.content.start(10)).unwrap() - v.page().top) };
    yes!(y.0 && (y.1 - two[1].1 as f32).abs() <= 8.0, "folded in place: {y:?}, was at {}", two[1].1);
    same!(stuck(w), [(0, 0)], "a folded one doesn't");
    // The caret isn't left under them.
    w.borrow_mut().view.toggle_fold(10, false)?;
    to(18, 0.0);
    let at = { let w = w.borrow(); w.view.ed.content.start(16) };
    w.borrow_mut().view.set_cursors(&[(at, at)])?;
    w.borrow().view.show_caret();
    let _ = stuck(w);
    let (caret, foot) = { let w = w.borrow(); (w.view.top(at).unwrap(), w.view.stuck().last().map_or(0.0, |s| s.top + s.height)) };
    yes!(caret >= foot - 1.0, "the caret's at {caret}, under headings to {foot}");
    prefs::set("stickyHeadings", json!(false));
    window::settle();
    let look = w.borrow().view.look;
    w.borrow_mut().view.paint_with(Look { sticks: prefs::on("stickyHeadings"), ..look })?;
    same!(stuck(w), [], "turned off");
    Ok(())
}

fn wide_notes_have_a_column(g: &Rc<Gfx>) -> Done {
    let mut n = headed();
    n["tables"][0]["cells"] = json!([(0..12).map(|c| format!("a wide column {c}")).collect::<Vec<_>>()]);
    let w = note(n, g, false)?;
    let column = || { let w = w.borrow(); let b = w.view.shared.area.get(); ((b.right - b.left) as f32 / w.view.scale, w.view.contents_place().is_some()) };
    size(w, 600, 500)?;
    let narrow = column();
    yes!(narrow.0 > 500.0 && !narrow.1, "a narrow note is filled: {narrow:?}");
    size(w, 1300, 500)?;
    let wide = column();
    yes!((wide.0 - 680.0).abs() <= 1.0 && wide.1, "a wide one has a column, and its headings beside it: {wide:?}, {} headings, the column at {}, the page {:?}", w.borrow().view.headings.len(), w.borrow().view.shared.area.get().left, w.borrow().view.page());
    // The table's as wide as the note lets it be, in its middle.
    let (left, right, page) = { let w = w.borrow(); let v = &w.view; let at = *v.ed.content.objects.keys().next().unwrap(); let x = v.table_place(at).unwrap().0; (x, x + v.tables[&at].room(), v.page()) };
    yes!(right - left > 700.0 && ((left - page.left) - (page.right - right)).abs() <= 2.0, "the table's from {left} to {right}, in {} to {}", page.left, page.right);
    // Choosing a heading goes to it.
    let r = w.borrow().view.contents_place().unwrap();
    click(w, (r.left + 20.0, r.top + 22.0 * 3.0 + 8.0));
    let (line, now) = { let w = w.borrow(); (w.view.ed.content.line_of(w.view.ends().1), w.view.heading_at_middle()) };
    same!((line, now), (30, Some(3)), "the heading clicked, and the one marked");
    w.borrow_mut().command(window::Command::Contents)?;
    yes!(w.borrow().kept.no_contents && !column().1, "hidden in this note");
    prefs::set("readerLayout", json!(false));
    size(w, 950, 500)?;
    yes!({ let p = w.borrow().view.page(); (column().0 - (p.right - p.left)).abs() < 40.0 && column().0 > 800.0 }, "turned off: {:?}", column());
    Ok(())
}

fn breaking_out_makes_a_note(g: &Rc<Gfx>) -> Done {
    let f = Folder::new("break-out", &[json!({"id": A, "formatVersion": 2, "text": "keep one two three", "bold": [[13, 5]], "color": "blue"})]);
    let w = f.open(g, A, false)?;
    w.borrow_mut().command(window::Command::BreakOut)?;
    same!(f.library.ids().len(), 1, "with nothing selected");
    w.borrow_mut().view.set_cursors(&[(13, 18), (5, 8)])?;
    w.borrow_mut().command(window::Command::BreakOut)?;
    let id = f.library.ids().into_iter().find(|id| id != A).ok_or("no note was made")?;
    let made: serde_json::Value = serde_json::from_str(&f.library.note(id.clone()).ok_or("it isn't there")?)?;
    same!((&made["text"], &made["color"], &made["bold"]), (&json!("one\nthree"), &json!("yellow"), &json!([[4, 5]])), "the new note");
    let c = json!(w.borrow().view.ed.content.to_note());
    yes!(c["links"].is_array(), "no link: {c}");
    same!((&c["text"], &c["links"][0]["url"]), (&json!("keep  two \u{FFFC}"), &json!(goby_core::link_targets::address(&id, None))), "the one it came from");
    w.borrow_mut().view.undo()?;
    same!((&w.borrow().view.ed.content.to_note()["text"], f.library.ids().len()), (&json!("keep one two three"), 2), "undone: the new one stays");
    done(w);
    Ok(())
}

fn words_are_spelled(g: &Rc<Gfx>) -> Done {
    use goby_win32::spell;
    let text = "This is teh note\nSee https://exampel.com and `teh code`\n```\nteh block\n```\nfine";
    let w = note(json!({"text": text}), g, false)?;
    let end = Instant::now() + Duration::from_secs(20);
    let first = loop {
        let all = w.borrow().view.misspelled(0);
        if !all.is_empty() || Instant::now() > end { break all; }
        std::thread::sleep(Duration::from_millis(20));
    };
    same!(first.iter().map(|s| (s.location, s.length)).collect::<Vec<_>>(), [(8, 3)], "the word that's wrong");
    for k in 1..4 { let _ = w.borrow().view.misspelled(k); }
    std::thread::sleep(Duration::from_millis(500));
    for k in 1..4 { same!(w.borrow().view.misspelled(k).len(), 0, "line {k}, which is code and an address"); }
    yes!(spell::suggestions("teh").contains(&"the".to_string()), "suggested: {:?}", spell::suggestions("teh"));
    w.borrow_mut().view.set_cursors(&[(9, 9)])?;
    let (at, word) = w.borrow().view.misspelled_here().ok_or("the menu has nothing to spell")?;
    same!(word, "teh", "the word");
    w.borrow_mut().command(window::Command::Respell(at, "the".into()))?;
    yes!(String::from_utf16_lossy(&w.borrow().view.ed.content.text).starts_with("This is the note\n"), "put right");
    Ok(())
}

fn text_is_dragged(g: &Rc<Gfx>) -> Done {
    use goby_win32::drag::{self, Carried};
    use windows::Win32::System::Com::IDataObject;
    use windows::Win32::System::Ole::*;
    let text = |w: Window| String::from_utf16_lossy(&w.borrow().view.ed.content.text);
    let place = |w: Window, at: usize| { let w = w.borrow(); let (v, s) = (&w.view, w.view.boxes(at, at + 1)); let _ = v; (s[0].left + 1.0, (s[0].top + s[0].bottom) / 2.0) };
    let (one, two) = (note(json!({"text": "one two three\nfour"}), g, false)?, note(json!({"text": "other note"}), g, false)?);
    // Pressing on what's selected and moving starts it; letting go puts the caret there.
    one.borrow_mut().view.set_cursors(&[(0, 4)])?;
    let from = place(one, 1);
    one.borrow_mut().view.down(from.0, from.1, 1, &NONE)?;
    same!(one.borrow().view.ends(), (0, 4), "still selected");
    one.borrow_mut().view.up(from.0, from.1, &NONE)?;
    let e = one.borrow().view.ends();
    yes!(e.0 == e.1 && e.0 <= 2, "clicked: {e:?}");
    one.borrow_mut().view.set_cursors(&[(0, 4)])?;
    one.borrow_mut().view.down(from.0, from.1, 1, &NONE)?;
    one.borrow_mut().view.moved(from.0 + 20.0, from.1, &NONE)?;
    same!(one.borrow_mut().view.ask.take(), Some(window::Ask::Drag), "dragged");
    // Within the note, it moves, in one step.
    let data = |all: &str| -> IDataObject { Carried(goby_win32::clip::formats(Some(&json!({"text": all, "bold": [[0, 3]]}).to_string()), None, all, vec![])).into() };
    let handle = one.borrow().handle;
    let (x, y) = place(one, 8);
    let went = drag::as_if_dragged(handle, || drag::dropped(&mut one.borrow_mut(), &data("one "), x, y, false));
    same!((went.0?, went.1, text(one).as_str()), (DROPEFFECT_MOVE, false, "two one three\nfour"), "moved");
    one.borrow_mut().view.undo()?;
    same!(text(one), "one two three\nfour", "undone");
    // Into another, it's taken from the first; with Ctrl it's copied, as from another app.
    let (x, y) = place(two, 6);
    let went = drag::as_if_dragged(handle, || drag::dropped(&mut two.borrow_mut(), &data("one "), x, y, false));
    same!((went.0?, went.1, text(two).as_str()), (DROPEFFECT_MOVE, true, "other one note"), "into another note");
    same!(two.borrow().view.ed.content.to_note()["bold"], json!([[6, 3]]), "with its formatting");
    let went = drag::as_if_dragged(handle, || drag::dropped(&mut two.borrow_mut(), &data("one "), x, y, true));
    same!((went.0?, went.1), (DROPEFFECT_COPY, false), "a copy");
    same!(drag::over(&mut two.borrow_mut(), None, x, y, false), DROPEFFECT_NONE, "nothing it takes");
    same!(drag::over(&mut two.borrow_mut(), Some(true), x, y, false), DROPEFFECT_COPY, "an image");
    yes!(two.borrow().view.dropping.is_some_and(|p| p.line.is_some()), "goes between lines");
    // Never into a note that's only to look at: what's dragged would be taken from where it was, and lost.
    two.borrow_mut().view.read_only = true;
    let before = text(two);
    let went = drag::as_if_dragged(handle, || drag::dropped(&mut two.borrow_mut(), &data("one "), x, y, false));
    same!((went.0?, went.1, text(two)), (DROPEFFECT_NONE, false, before), "into a note to look at");
    yes!(two.borrow().view.breaks_out().is_none(), "nor does it break out");
    Ok(())
}

fn scales_and_contrast_change(g: &Rc<Gfx>) -> Done {
    use goby_win32::theme::{Contrast, PRETEND};
    let n = json!({"text": "# not a heading ⭐ and some text that goes on past the end of its line\n\u{FFFC}\n\u{FFFC}\nend", "widgets": [{"location": 70, "kind": "checklist", "content": {"text": "one\ntwo", "styles": [{"line": 0, "style": "checklist", "id": "a"}, {"line": 1, "style": "checklist", "id": "b"}]}}], "tables": [{"location": 72, "cells": [["a", "b"]]}]});
    let w = note(n.clone(), g, false)?;
    let where_ = |w: Window| { let w = w.borrow(); let v = &w.view; let c = &v.ed.content; (0..c.line_count()).map(|k| v.top(c.start(k)).unwrap() - v.page().top).collect::<Vec<_>>() };
    let was = where_(w);
    // Twice the scale, in twice the room, everything's where it was.
    let area = w.borrow().view.shared.area.get();
    let double = |r: RECT| RECT { left: r.left * 2, top: r.top * 2, right: r.right * 2, bottom: r.bottom * 2 };
    let scale = w.borrow().view.scale;
    w.borrow_mut().view.place(double(area))?;
    w.borrow_mut().view.rescale(scale * 2.0)?;
    let now = where_(w);
    yes!(was.iter().zip(&now).all(|(a, b)| (a - b).abs() <= 3.0), "at twice the scale, lines are at {now:?}, not {was:?}");
    w.borrow_mut().view.rescale(scale)?;
    w.borrow_mut().view.place(area)?;
    same!(where_(w), was, "and back");
    PRETEND.set(Some(Contrast { paper: 0, ink: 0xFFFF00, chosen: 0x00FFFF, link: 0x00FF00 }));
    let look = Look::new("coral", 14.0, false);
    let theme = goby_win32::theme::Theme::new(false);
    PRETEND.set(None);
    same!((look.paper, look.ink(), look.faint(), look.dark), (0, 0xFFFF00, 0xFFFF00, true), "a note's colors");
    same!((theme.solid(), theme.ink, theme.dark), (0, 0xFFFF00, true), "a window's");
    same!(Look::new("coral", 14.0, false).paper, 0xFAAFA8, "without it");
    Ok(())
}

fn shots(g: &Rc<Gfx>, dir: &str) -> Done {
    std::fs::create_dir_all(dir)?;
    let code = "// Adds up what's there\nfn sum(all: &[u32]) -> u32 {\n\tlet mut out = 0;\n\tfor n in all { out += n; } // a long comment, which goes on past the end of its line\n\tprintln!(\"{out}\");\n\tout\n}\n";
    read("rust", code)?;
    for dark in [false, true] {
        let w = note(json!({"text": format!("Some `inline code` here\n```rust\n{code}```\nThe end\n\u{FFFC}"), "tables": [{"location": 27 + wide(code).len() + 20, "cells": [["a `b c` d", "two"]]}]}), g, dark)?;
        save(g, &w.borrow_mut().picture()?, &format!(r"{dir}\code-{}.png", if dark { "dark" } else { "light" }))?;
        let w = note(json!({"text": "A star ⭐, a tick ✅ and ⚡\n# ✅\nTeh wrod is worng", "bold": []}), g, dark)?;
        let end = Instant::now() + Duration::from_secs(5);
        while Instant::now() < end && w.borrow().view.misspelled(2).is_empty() { std::thread::sleep(Duration::from_millis(20)); }
        save(g, &w.borrow_mut().picture()?, &format!(r"{dir}\emoji-{}.png", if dark { "dark" } else { "light" }))?;
        let w = note(headed(), g, dark)?;
        size(w, 1200, 460)?;
        { let w = w.borrow(); let v = &w.view; v.scroll_by(v.top(v.ed.content.start(14)).unwrap() - v.page().top); }
        save(g, &w.borrow_mut().picture()?, &format!(r"{dir}\reader-{}.png", if dark { "dark" } else { "light" }))?;
    }
    Ok(())
}
fn speed(g: &Rc<Gfx>) -> Done {
    let code: String = (0..400).map(|n| format!("    let value_{n} = compute({n}, \"text\"); // {n}\n")).collect();
    let w = note(json!({"text": format!("a\n```rust\n{code}```\nend")}), g, false)?;
    let clock = Instant::now();
    read("rust", &code)?;
    println!("reading {} characters: {:.1} ms", code.len(), clock.elapsed().as_secs_f64() * 1000.0);
    w.borrow_mut().view.recolor()?;
    w.borrow_mut().view.set_cursors(&[(9000, 9000)])?;
    let mut all = vec![];
    for _ in 0..60 {
        let clock = Instant::now();
        w.borrow_mut().view.act(Input::Type { text: "x".into(), kinds: None })?;
        all.push(clock.elapsed().as_secs_f64() * 1000.0);
        std::thread::sleep(Duration::from_millis(30));
        w.borrow_mut().view.recolor()?;
    }
    all.sort_by(f64::total_cmp);
    println!("a key: median {:.1} ms, worst {:.1} ms", all[30], all[59]);
    Ok(())
}

fn main() -> Done {
    let g = window::start()?;
    match &std::env::args().skip(1).collect::<Vec<_>>()[..] { [what, dir] if what == "shots" => return shots(&g, dir), [what] if what == "speed" => return speed(&g), _ => {} }
    checks_kit::run(&g, "Goby-checks-page", &[("code_is_read", code_is_read), ("blocks_have_their_looks", blocks_have_their_looks), ("headings_stick", headings_stick), ("headings_near_the_end_are_gone_to", headings_near_the_end_are_gone_to), ("wide_notes_have_a_column", wide_notes_have_a_column), ("breaking_out_makes_a_note", breaking_out_makes_a_note), ("words_are_spelled", words_are_spelled), ("text_is_dragged", text_is_dragged), ("scales_and_contrast_change", scales_and_contrast_change)]);
    Ok(())
}
