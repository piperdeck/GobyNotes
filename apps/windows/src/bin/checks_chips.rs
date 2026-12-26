//! The checks of what clicking a chip does, and of the forms about what's in a note.
//!   checks_chips [NAME]     the checks, or the ones with NAME in their name
//!   checks_chips shots DIR  pictures
use goby_core::editor::Editor;
use goby_core::editor::content::Content;
use goby_win32::chips::Clicked;
use goby_win32::form::{self, Form, Spot, settle};
use goby_win32::{draw::*, options, prefs, stamps, view::Mods, window::{self, NoteWindow}};
use serde_json::{Value as Json, json};
use std::cell::RefCell;
use std::rc::Rc;
use windows::Win32::Foundation::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

#[path = "../checks_kit.rs"]
mod checks_kit;
use checks_kit::picture;

type Done = std::result::Result<(), Box<dyn std::error::Error>>;
type Window = &'static RefCell<NoteWindow>;
const NONE: Mods = Mods { ctrl: false, shift: false, alt: false };

macro_rules! same { ($got:expr, $wanted:expr, $($what:tt)+) => { match (&$got, &$wanted) { (got, wanted) => if got != wanted { return Err(format!("{}: got {got:?}, wanted {wanted:?}", format!($($what)+)).into()); } } } }
macro_rules! yes { ($ok:expr, $($what:tt)+) => { if !$ok { return Err(format!($($what)+).into()); } } }

fn note(mut note: Json, g: &Rc<Gfx>, dark: bool) -> std::result::Result<Window, Box<dyn std::error::Error>> {
    note["id"] = json!("6F9619FF-8B86-D011-B42D-00C04FC964FF");
    note["formatVersion"] = json!(2);
    let ed = Editor::new(Content::from_note(goby_core::note::load(&note.to_string()).map_err(|e| e.0)?), prefs::editor());
    Ok(NoteWindow::hidden(ed, None, g.clone(), Some(dark), (460.0, 640.0))?)
}
fn part(id: &str) -> Spot { Spot::Part(id.into()) }
fn send(w: Window, message: u32, (x, y): (f32, f32)) {
    let (handle, s) = { let w = w.borrow(); (w.handle, w.view.scale) };
    let l = ((y * s) as i32 as u32) << 16 | ((x * s) as i32 as u32 & 0xFFFF);
    unsafe { SendMessageW(handle, message, None, Some(LPARAM(l as isize))); }
}
fn click(w: Window, at: (f32, f32)) { send(w, WM_LBUTTONDOWN, at); send(w, WM_LBUTTONUP, at); }
fn middle(r: windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F) -> (f32, f32) { ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0) }
/// The small form that's open, if there is one.
fn shown() -> Option<Rc<RefCell<Form>>> { unsafe { FindWindowW(w!("GobyForm"), None) }.ok().and_then(form::of) }
fn close(f: Rc<RefCell<Form>>, kept: bool) { let h = f.borrow().handle; if kept { unsafe { SendMessageW(h, WM_CLOSE, None, None); } } else { f.borrow_mut().key(VK_ESCAPE, &NONE); settle(&f); } }
fn json_of(w: Window, at: usize) -> Json { Json::Object(w.borrow().view.ed.content.objects[&at].json.clone()) }
fn done(w: Window) { let h = w.borrow().handle; unsafe { let _ = DestroyWindow(h); } }

const NUMBERS: &str = "1 apple\n2 pears\n\u{FFFC}\nafter";

fn a_sums_options_and_arrow(g: &Rc<Gfx>) -> Done {
    let w = note(json!({"text": NUMBERS, "widgets": [{"location": 16, "kind": "sum", "direction": "up", "future": true}]}), g, false)?;
    let r = w.borrow().view.chip_place(16).ok_or("no chip")?;
    // Its arrow turns it; the rest of it opens its options.
    click(w, (r.right - 9.0, middle(r).1));
    same!(json_of(w, 16)["direction"], json!("down"), "its arrow, clicked");
    yes!(shown().is_none(), "its arrow opened a form");
    let r = w.borrow().view.chip_place(16).unwrap();
    click(w, (r.left + 10.0, middle(r).1));
    let f = shown().ok_or("no form")?;
    { let mut f = f.borrow_mut(); f.choose("direction", 0); f.invoke(&part("ignoreHeadings")); }
    settle(&f);
    { let mut f = f.borrow_mut(); f.choose("endOfLine", 1); }
    settle(&f);
    let now = json_of(w, 16);
    same!((&now["direction"], &now["sum"]["ignoreHeadings"], &now["sum"]["endOfLine"], &now["future"]), (&json!("both"), &json!(true), &json!(true), &json!(true)), "its options");
    close(f, true);
    yes!(shown().is_none() && !w.borrow().view.asked_object().is_some(), "it's still open");
    for _ in 0..3 { w.borrow_mut().view.undo()?; }
    same!(json_of(w, 16)["direction"], json!("down"), "undone, a step each");
    done(w);
    Ok(())
}

fn a_counts_pattern_waits(g: &Rc<Gfx>) -> Done {
    let w = note(json!({"text": NUMBERS, "widgets": [{"location": 16, "kind": "count", "direction": "both", "count": {"mode": "regex", "pattern": "a"}}]}), g, false)?;
    let ask = |w: Window| -> std::result::Result<Rc<RefCell<Form>>, Box<dyn std::error::Error>> { w.borrow_mut().view.ask_about(Some(16)); Ok(options::open(w, false)?.ok_or("no form")?) };
    let f = ask(w)?;
    f.borrow_mut().fill("pattern", "[0-9");
    settle(&f);
    same!((&json_of(w, 16)["count"]["pattern"], f.borrow().typed("pattern")), (&json!("a"), Some("[0-9".into())), "while it's typed");
    f.borrow_mut().fill("pattern", "[0-9]");
    f.borrow_mut().key(VK_RETURN, &NONE);
    settle(&f);
    same!(json_of(w, 16)["count"]["pattern"], json!("[0-9]"), "with Enter");
    let f = ask(w)?;
    f.borrow_mut().fill("pattern", "zzz");
    settle(&f);
    close(f, false);
    same!(json_of(w, 16)["count"]["pattern"], json!("[0-9]"), "left with Esc");
    let f = ask(w)?;
    f.borrow_mut().choose("mode", 2);
    settle(&f);
    yes!(f.borrow().part("blankLines").is_some() && f.borrow().part("pattern").is_none(), "a mode's own options");
    close(f, true);
    done(w);
    Ok(())
}

fn a_stamp_is_changed(g: &Rc<Gfx>) -> Done {
    let start = stamps::made((2026, 12, 25), (14, 30)).ok_or("no date")?;
    let w = note(json!({"text": "On \u{FFFC} then", "stamps": [{"location": 3, "kind": "now", "date": start}]}), g, false)?;
    let r = w.borrow().view.chip_place(3).ok_or("no chip")?;
    click(w, middle(r));
    let f = shown().ok_or("no form")?;
    let on = |key| { f.borrow_mut().key(key, &NONE); settle(&f); };
    let day = |w: Window| stamps::parts(json_of(w, 3)["date"].as_str().unwrap()).unwrap();
    f.borrow_mut().focus_on(Some(part("day")));
    on(VK_RIGHT); on(VK_DOWN);
    same!(day(w), ((2027, 1, 2), (14, 30)), "the arrows, over the year's end");
    on(VK_PRIOR);
    same!(day(w).0, (2026, 12, 2), "a month back");
    f.borrow_mut().fill("time", "9:05 pm");
    settle(&f);
    same!(day(w).1, (14, 30), "while a time's typed");
    f.borrow_mut().choose("kind", 1);
    settle(&f);
    same!((day(w).1, &json_of(w, 3)["kind"]), ((21, 5), &json!("today")), "the time is kept, and it's a day now");
    yes!(f.borrow().part("time").is_none(), "a day shows a time");
    f.borrow_mut().invoke(&part("now"));
    settle(&f);
    same!(day(w).0, stamps::today(), "Today");
    close(f, true);
    done(w);
    Ok(())
}

fn calendars_and_times(_: &Rc<Gfx>) -> Done {
    same!((stamps::moved((2028, 2, 28), 1), stamps::moved((2026, 3, 1), -1), stamps::month(2026, 12, 1), stamps::month(2026, 1, -1)), ((2028, 2, 29), (2026, 2, 28), (2027, 1), (2025, 12)), "days and months");
    for (y, m) in [(2026, 2), (2026, 8), (2028, 2), (2026, 11)] {
        let first = stamps::first_shown(y, m);
        let on = (0..7).map(|n| stamps::moved(first, n)).any(|d| d == (y, m, 1));
        yes!(on, "{y}-{m} starts with {first:?}");
    }
    same!(["14:30", "2:30 PM", "2pm", "12 am", "9.05"].map(stamps::read_time), [Some((14, 30)), Some((14, 30)), Some((14, 0)), Some((0, 0)), Some((9, 5))], "times");
    same!(["", "25:00", "13 pm", "noon", "1:75", "5 x"].map(stamps::read_time), [None; 6], "what isn't one");
    for t in [(0, 5), (12, 0), (23, 59)] { same!(stamps::read_time(&stamps::time_of(t)), Some(t), "as it's shown"); }
    Ok(())
}

fn a_numbered_lists_look(g: &Rc<Gfx>) -> Done {
    let item = |line: u32| json!({"line": line, "style": "numbered", "start": "auto", "future": line});
    let w = note(json!({"text": "a\nb\nbody\nc", "styles": [item(0), item(1), item(3)]}), g, false)?;
    let r = w.borrow().view.number_place(1).ok_or("no number")?;
    same!(w.borrow().view.clickable(middle(r).0, middle(r).1), Some(Clicked::Number(1)), "a number");
    click(w, middle(r));
    let f = shown().ok_or("no form")?;
    f.borrow_mut().choose("style", 2); settle(&f);
    f.borrow_mut().choose("punctuation", 2); settle(&f);
    f.borrow_mut().choose("backgroundColor", 3); settle(&f);
    let labels = |w: Window| { let w = w.borrow(); [0, 1, 3].map(|k| w.view.numbers[&k].label.clone()) };
    same!(labels(w), ["(i)", "(ii)", "1."], "one list's look");
    { let w = w.borrow(); let s = w.view.ed.content.lines[1].style.clone().unwrap(); same!((&s["format"]["backgroundColor"], &s["future"]), (&json!(2), &json!(1)), "its color, and what isn't known"); }
    close(f, true);
    w.borrow_mut().view.ask_about(Some(9));
    let f = options::open(w, true)?.ok_or("no form")?;
    f.borrow_mut().choose("sequence", 0); settle(&f);
    same!(labels(w), ["(i)", "(ii)", "(iii)"], "carried on");
    f.borrow_mut().choose("sequence", 1); settle(&f);
    same!(labels(w)[2], "1.".to_string(), "and started over");
    close(f, true);
    done(w);
    Ok(())
}

fn a_table_of_contents(g: &Rc<Gfx>) -> Done {
    let body = "body\n".repeat(60);
    let text = format!("\u{FFFC}\nFirst\n{body}Second \u{FFFC}\n{body}Third\n{body}");
    let n = |s: &str| text[..text.find(s).unwrap()].encode_utf16().count();
    let heading = |line: usize, level: u32| json!({"line": line, "style": "heading", "level": level});
    let w = note(json!({"text": text, "styles": [heading(1, 1), heading(62, 2), heading(123, 1)], "widgets": [{"location": 0, "kind": "toc", "direction": "both"}], "tags": [{"location": n("Second") + 7, "name": "home"}]}), g, false)?;
    same!(w.borrow().view.headings.iter().map(|h| h.text.clone()).collect::<Vec<_>>(), ["First", "Second #home", "Third"], "what it lists");
    let r = w.borrow().view.chip_place(0).ok_or("no chip")?;
    let size = w.borrow().view.look.size;
    yes!(r.bottom - r.top > size * 3.5, "it isn't as high as its headings: {r:?}");
    click(w, (middle(r).0, middle(r).1));
    let (at, top) = { let w = w.borrow(); (w.view.ends().1, w.view.point(n("Second")).ok_or("out of sight")?.1) };
    yes!(at == n("Second") && top < 120.0, "it went to {at}, at {top}");
    done(w);
    Ok(())
}

/// Dragging from a chip selects; the right button selects the chip; a chip in a cell is clicked straight away.
fn other_ways_to_a_chip(g: &Rc<Gfx>) -> Done {
    let stamp = json!({"location": 3, "kind": "today", "date": "2026-12-25T17:00:00Z"});
    let w = note(json!({"text": "On \u{FFFC} then it went on\n\u{FFFC}\n", "stamps": [stamp], "tables": [{"location": 21, "cells": [["\u{FFFC}", "b"]], "stamps": [{"row": 0, "column": 0, "location": 0, "kind": "today", "date": "2026-12-25T17:00:00Z"}]}]}), g, false)?;
    let text = w.borrow().view.ed.content.text.clone();
    same!(text[21], 0xFFFC, "where the table is");
    let r = w.borrow().view.chip_place(3).ok_or("no chip")?;
    send(w, WM_LBUTTONDOWN, (r.left + 2.0, middle(r).1)); send(w, WM_MOUSEMOVE, (r.right + 40.0, middle(r).1)); send(w, WM_LBUTTONUP, (r.right + 40.0, middle(r).1));
    yes!(shown().is_none() && w.borrow().view.selected().length > 1, "dragging from it selected {:?}", w.borrow().view.selected());
    w.borrow_mut().view.right_down(r.right + 80.0, middle(r).1)?;
    w.borrow_mut().view.right_down(middle(r).0, middle(r).1)?;
    { let w = w.borrow(); same!((w.view.selected().location, w.view.selected().length, w.view.chip_here().map(|c| c.0)), (3, 1, Some(3)), "the right button"); }
    w.borrow_mut().view.edit_cell(21, 0, 0)?;
    { let mut w = w.borrow_mut(); let mut to = None; picture(g, 460.0, 640.0, 1.0, |t| { to = Some(()); window::draw(&mut w.view, t) })?; yes!(to.is_some(), "not drawn"); }
    let cell = w.borrow().view.cell_of(21, 0, 0).ok_or("no cell")?;
    w.borrow_mut().view.leave_table()?;
    click(w, (cell.left + 14.0, middle(cell).1));
    let f = shown().ok_or("no form for a cell's stamp")?;
    f.borrow_mut().focus_on(Some(part("day")));
    f.borrow_mut().key(VK_RIGHT, &NONE); settle(&f);
    let kept = w.borrow().view.ed.content.to_note();
    same!(stamps::parts(kept["tables"][0]["stamps"][0]["date"].as_str().unwrap_or("")).map(|p| p.0), stamps::parts("2026-12-26T17:00:00Z").map(|p| p.0), "the cell's stamp");
    close(f, true);
    done(w);
    Ok(())
}

fn shots(g: &Rc<Gfx>, dir: &str) -> Done {
    std::fs::create_dir_all(dir)?;
    let date = stamps::made((2026, 12, 17), (14, 30)).unwrap();
    let numbered = |line: u32, format: Json| json!({"line": line, "style": "numbered", "start": "auto", "format": format});
    let look = |style: &str, punctuation: &str, color: Json| { let mut f = json!({"style": style, "punctuation": punctuation, "background": !color.is_null()}); if color.is_i64() { f["backgroundColor"] = color; } f };
    let text = "\u{FFFC}\nGroceries\n12 apples and 3 pears\none\ntwo\nAt home\nthree\nfour\n\u{FFFC}\n\u{FFFC} \u{FFFC}\n\u{FFFC}";
    let at: Vec<usize> = text.encode_utf16().enumerate().filter(|(_, c)| *c == 0xFFFC).map(|(n, _)| n).collect();
    for dark in [false, true] {
        let shade = if dark { "dark" } else { "light" };
        let w = note(json!({"text": text, "widgets": [{"location": at[0], "kind": "toc", "direction": "both"}, {"location": at[1], "kind": "sum", "direction": "up"}, {"location": at[4], "kind": "count", "direction": "up", "count": {"mode": "regex", "pattern": "[0-9]+"}}],
            "stamps": [{"location": at[2], "kind": "now", "date": date}], "tags": [{"location": at[3], "name": "home"}],
            "styles": [{"line": 1, "style": "heading", "level": 1}, numbered(3, look("numbers", "circle", json!(1))), numbered(4, look("numbers", "circle", json!(1))), {"line": 5, "style": "heading", "level": 2}, numbered(6, look("upperRoman", "parenthesis", json!(null))), numbered(7, look("upperRoman", "parenthesis", json!(null)))]}), g, dark)?;
        { let mut w = w.borrow_mut(); let r = w.view.chip_place(at[1]).ok_or("no sum")?; w.view.moved(r.left + 5.0, middle(r).1, &NONE)?; save(g, &w.picture()?, &format!(r"{dir}\chips-{shade}.png"))?; }
        for (name, place, numbers) in [("sum", at[1], false), ("count", at[4], false), ("stamp", at[2], false), ("numbers", 36, true)] {
            let place = if numbers { w.borrow().view.ed.content.start(3) } else { place };
            w.borrow_mut().view.ask_about(Some(place));
            let f = options::open(w, numbers)?.ok_or("no form")?;
            let (wide, high) = { let mut f = f.borrow_mut(); f.focus_on(None); let mut r = RECT::default(); unsafe { GetClientRect(f.handle, &mut r)?; } (r.right as f32 / f.scale, f.high) };
            let scale = f.borrow().scale;
            save(g, &picture(g, wide, high, scale, |to| f.borrow().draw(to, true))?.0, &format!(r"{dir}\options-{name}-{shade}.png"))?;
            close(f, true);
        }
        done(w);
    }
    Ok(())
}

fn main() -> Done {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let g = window::start()?;
    if let [what, dir] = &args[..] && what == "shots" { return shots(&g, dir); }
    checks_kit::run(&g, "Goby-checks-chips", &[
        ("a_sums_options_and_arrow", a_sums_options_and_arrow), ("a_counts_pattern_waits", a_counts_pattern_waits), ("a_stamp_is_changed", a_stamp_is_changed), ("calendars_and_times", calendars_and_times),
        ("a_numbered_lists_look", a_numbered_lists_look), ("a_table_of_contents", a_table_of_contents), ("other_ways_to_a_chip", other_ways_to_a_chip),
    ]);
    Ok(())
}
