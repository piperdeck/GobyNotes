//! The checks of how a note's page looks: code.
//!   checks_page [NAME]      the checks, or the ones with NAME in their name
//!   checks_page shots DIR   pictures
//!   checks_page speed       typing in a long code block, in milliseconds a key
use goby_core::editor::Input;
use goby_win32::syntax::{self, Kind, Part};
use goby_win32::{draw::*, prefs, window};
use serde_json::json;
use std::rc::Rc;
use std::time::{Duration, Instant};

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
    w.borrow_mut().view.act(Input::Type { text: "2".into(), kinds: vec![] })?;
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

fn shots(g: &Rc<Gfx>, dir: &str) -> Done {
    std::fs::create_dir_all(dir)?;
    let code = "// Adds up what's there\nfn sum(all: &[u32]) -> u32 {\n\tlet mut out = 0;\n\tfor n in all { out += n; } // a long comment, which goes on past the end of its line\n\tprintln!(\"{out}\");\n\tout\n}\n";
    read("rust", code)?;
    for dark in [false, true] {
        let w = note(json!({"text": format!("Some `inline code` here\n```rust\n{code}```\nThe end\n\u{FFFC}"), "tables": [{"location": 27 + wide(code).len() + 20, "cells": [["a `b c` d", "two"]]}]}), g, dark)?;
        save(g, &w.borrow_mut().picture()?, &format!(r"{dir}\code-{}.png", if dark { "dark" } else { "light" }))?;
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
        w.borrow_mut().view.act(Input::Type { text: "x".into(), kinds: vec![] })?;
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
    checks_kit::run(&g, "Goby-checks-page", &[("code_is_read", code_is_read), ("blocks_have_their_looks", blocks_have_their_looks)]);
    Ok(())
}
