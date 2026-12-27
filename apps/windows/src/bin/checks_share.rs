//! The checks of what goes to other apps and comes from them: the clipboard, and exported files.
//!   checks_share [NAME]     the checks, or the ones with NAME in their name
use goby_win32::export::{self, Format};
use goby_win32::{clip, draw::*, prefs, window};
use serde_json::json;
use std::rc::Rc;
use windows::Win32::UI::WindowsAndMessaging::DestroyWindow;

#[path = "../checks_kit.rs"]
#[macro_use]
mod checks_kit;
use checks_kit::*;

/// Pastes what's on the clipboard, and gives back the note.
fn paste(w: Window) -> std::result::Result<serde_json::Value, Box<dyn std::error::Error>> { w.borrow_mut().command(window::Command::Paste)?; Ok(w.borrow().view.ed.content.to_note().into()) }

fn copies_have_their_formatting(g: &Rc<Gfx>) -> Done {
    let w = note(json!({"text": "A bold word\nnext\n", "bold": [[2, 4]], "highlights": [[7, 4, "pink"]], "styles": [{"line": 1, "style": "bullet"}]}), g, false)?;
    let h = w.borrow().handle;
    w.borrow_mut().view.set_cursors(&[(0, 11)])?;
    w.borrow_mut().command(window::Command::Copy)?;
    let held = clip::get(h);
    same!(held.html.as_deref(), Some("A <strong>bold</strong> <mark class=\"pink\" style=\"background-color:#FFD3E2\">word</mark>"), "a line's text");
    same!((held.text.as_deref(), held.note.is_some()), (Some("A **bold** ==word=="), true), "with it");
    w.borrow_mut().view.set_cursors(&[(0, 17)])?;
    w.borrow_mut().command(window::Command::Copy)?;
    let rich = clip::get(h).html.unwrap_or_default();
    yes!(rich.contains("<ul class=\"list\">\n<li class=\"bullet\">next</li>") && rich.starts_with("<p>A <strong>"), "two lines: {rich}");
    // Back from another app that only kept that.
    clip::put_all(h, None, Some(&rich), "A bold word\n• next", &[])?;
    let to = note(json!({"text": ""}), g, false)?;
    let n = paste(to)?;
    same!((&n["text"], &n["bold"], &n["highlights"], &n["styles"][0]["style"]), (&json!("A bold word\nnext"), &json!([[2, 4]]), &json!([[7, 4, "pink"]]), &json!("bullet")), "pasted back");
    to.borrow_mut().view.undo()?;
    let n = to.borrow().view.ed.content.to_note();
    same!((&n["text"], &n["bold"]), (&json!("A bold word\n• next"), &json!([])), "undone once, as it was copied");
    to.borrow_mut().view.undo()?;
    same!(to.borrow().view.ed.content.to_note()["text"], json!(""), "undone twice");
    done(w); done(to);
    Ok(())
}

fn what_other_apps_copy(g: &Rc<Gfx>) -> Done {
    let w = note(json!({"text": ""}), g, false)?;
    let h = w.borrow().handle;
    // A page's words, with accents, an emoji and a link.
    clip::put_all(h, None, Some("<h1>Où 😀</h1><p>see <a href=\"https://a.example/b\">this</a></p>"), "Où 😀\nsee this", &[])?;
    let n = paste(w)?;
    same!((&n["text"], &n["styles"][0]["level"], &n["links"][0]["title"]), (&json!("Où 😀\nsee \u{FFFC}"), &json!(1), &json!("this")), "a page's");
    // Nothing but text in other clothes is only text; and an address is a link to itself.
    for (rich, text, wanted) in [("<div>- a</div>", "- a", json!("a")), ("<a href=\"https://a.example\">A title</a>", "https://a.example", json!("\u{FFFC}"))] {
        let w = note(json!({"text": ""}), g, false)?;
        clip::put_all(h, None, Some(rich), text, &[])?;
        same!(paste(w)?["text"], wanted, "{rich}");
        done(w);
    }
    // In code, and as Plain Paste, it's the text.
    let code = note(json!({"text": "```\n\n```"}), g, false)?;
    code.borrow_mut().view.set_cursors(&[(4, 4)])?;
    clip::put_all(h, None, Some("<b>x</b> = 1"), "x = 1", &[])?;
    let n = paste(code)?;
    same!((&n["text"], &n["bold"]), (&json!("```\nx = 1\n```"), &json!([])), "in code");
    // A spreadsheet's cells go into a table's, and make one elsewhere.
    let cells = "<table><tr><td>1</td><td><b>2</b></td></tr><tr><td>3</td><td>4</td></tr></table>";
    let table = note(json!({"text": "\u{FFFC}\n", "tables": [{"location": 0, "cells": [["a", "b"], ["c", "d"]]}]}), g, false)?;
    table.borrow_mut().view.edit_cell(0, 0, 1)?;
    clip::put_all(h, None, Some(cells), "1\t2\n3\t4", &[])?;
    let n = paste(table)?;
    same!(n["tables"][0]["cells"], json!([["a", "1", "2"], ["c", "3", "4"]]), "over a table's cells");
    let n = { let w = note(json!({"text": ""}), g, false)?; let n = paste(w)?; done(w); n };
    same!(n["tables"][0]["cells"], json!([["1", "2"], ["3", "4"]]), "as a table");
    done(w); done(code); done(table);
    Ok(())
}

fn notes_are_exported(g: &Rc<Gfx>) -> Done {
    let named = |all: &[(&str, &str)]| export::names(&all.iter().map(|(t, i)| (t.to_string(), i.to_string())).collect::<Vec<_>>(), "md", &["Shopping.md".into()]);
    same!(named(&[("shopping", "1"), ("Shopping", "2"), ("", "3"), ("a/b: c?", "4"), ("..x. ", "5"), ("nul", "6"), ("COM1.x", "7")]), ["shopping 1.md", "Shopping 2.md", "3.md", "a-b- c-.md", "x.md", "nul_.md", "COM1.x_.md"], "names");
    let f = Folder::new("export", &[
        full(A, json!({"text": "Todo\ncall \u{FFFC}\n", "color": "mint", "styles": [{"line": 0, "style": "heading", "level": 1}, {"line": 1, "style": "checklist"}], "links": [{"location": 10, "url": format!("goby://note/{B}"), "title": ""}]})),
        full(B, json!({"text": "Todo\n", "customTitle": "Todo"}))]);
    let to = f.path.join("out");
    std::fs::create_dir_all(&to)?;
    std::fs::write(to.join("Todo.md"), "old")?;
    let ids = [A.to_string(), B.to_string()];
    let made = export::write_all(g, &f.library, &ids, Format::Markdown, &to)?;
    same!(made.iter().map(|p| p.0.file_name().unwrap().to_string_lossy().to_string()).collect::<Vec<_>>(), ["Todo 1.md", "Todo 2.md"], "beside what was there");
    same!(std::fs::read_to_string(&made[0].0)?, format!("# Todo\n- [ ] call [Todo](goby://note/{B})\n"), "Markdown");
    same!(std::fs::read_to_string(to.join("Todo.md"))?, "old", "what was there");
    // HTML, with the person's own styles, made if there are none.
    let css = f.path.join("styles").join("mine.css");
    prefs::set("exportStylesheet", css.to_string_lossy().as_ref().into());
    prefs::set("sansFont", "Arial".into());
    let page = export::write_all(g, &f.library, &ids[..1], Format::Html, &to)?;
    let page = std::fs::read_to_string(&page[0].0)?;
    for part in ["<!DOCTYPE html>\n<html lang=\"", "--note-color: #E2F6D3;", "--font-sans: \"Arial\", ", "Goby PDF stylesheet", "<title>Todo</title>", "<h1 id=\"todo\">Todo</h1>", "<li class=\"task\">"] { yes!(page.contains(part), "no {part}"); }
    yes!(css.is_file(), "no stylesheet was made");
    std::fs::write(&css, "/* mine */")?;
    yes!(export::styles()[1] == "/* mine */", "the person's own isn't used");
    same!(export::written(g, &f.library, "33333333-3333-4333-8333-333333333333", Format::Text, &[]), None, "a note that isn't there");
    yes!(goby_win32::files::Files::new(f.path.clone()).folder(A).is_dir(), "where a note's files are");
    Ok(())
}

fn a_note_is_a_pdf(g: &Rc<Gfx>) -> Done {
    if !checks_kit::has_desktop() { return Ok(()); }
    let f = Folder::new("pdf", &[full(A, json!({"text": "Tödo\nsecond"}))]);
    let to = f.path.join("a #1 % note.pdf");
    let page = export::written(g, &f.library, A, Format::Pdf, &[]).ok_or("no HTML")?;
    export::print(&page, &to, false)?;
    let made = std::fs::read(&to)?;
    yes!(made.starts_with(b"%PDF") && made.len() > 2000, "{} bytes", made.len());
    yes!(export::print(&page, &to, false).is_err(), "over a file that was there");
    export::print(&page, &to, true)?;
    Ok(())
}

/// A `:paste` in the text and one in a table, with the caret in the note and in a cell.
fn copies_are_written_down(g: &Rc<Gfx>) -> Done {
    let widget = |at: u32| json!({"location": at, "kind": "paste", "direction": "down"});
    let table = json!({"location": 6, "cells": [["a", "b"], ["\u{FFFC}", "c"]], "widgets": [{"row": 1, "column": 0, "location": 0, "kind": "paste", "direction": "down"}]});
    let w = note(json!({"text": "\u{FFFC}\nend\n\u{FFFC}", "widgets": [widget(0)], "tables": [table]}), g, false)?;
    let copied = |t: &str| clip::Held { text: Some(t.into()), ..Default::default() }.item(Vec::new).unwrap();
    let text = || String::from_utf16_lossy(&w.borrow().view.ed.content.text);
    same!(w.borrow().view.ed.paste_widgets(), 2, "how many there are");
    w.borrow().view.select(3, 5)?;
    same!(w.borrow_mut().view.write_copied(copied("one"), true)?, Some(true), "written");
    same!((text(), w.borrow().view.selected().location), ("one\n\u{FFFC}\nend\n\u{FFFC}".to_string(), 7), "in the text");
    let at = 10;
    w.borrow_mut().view.edit_cell(at, 2, 1)?;
    same!(w.borrow_mut().view.write_copied(copied("two"), false)?, Some(true), "written");
    let at = at + 4;
    same!(w.borrow().view.active(), Some((3, 1)), "the cell that's edited");
    let cell = |r: usize| String::from_utf16_lossy(&w.borrow().view.ed.table(at).unwrap().cells[r][0].text.text);
    same!((cell(1), cell(2), cell(3)), ("one".to_string(), "two".to_string(), "\u{FFFC}".to_string()), "in the table");
    same!(w.borrow_mut().view.write_copied(copied(" \r\n"), false)?, Some(false), "nothing but space");
    w.borrow_mut().view.delete_paste_widgets()?;
    same!(w.borrow().view.ed.paste_widgets(), 0, "deleted");
    w.borrow_mut().view.undo()?;
    same!(w.borrow().view.ed.paste_widgets(), 2, "and back");
    w.borrow_mut().view.read_only = true;
    same!(w.borrow_mut().view.write_copied(copied("no"), false)?, Some(false), "in a note to look at");
    unsafe { let _ = DestroyWindow(w.borrow().handle); }
    Ok(())
}

/// Chips, tables and cells, as a screen reader goes through them.
fn a_screen_reader_finds_what_isnt_text(g: &Rc<Gfx>) -> Done {
    use windows::Win32::UI::Accessibility::*;
    use windows::core::Interface;
    let table = json!({"location": 3, "cells": [["a", "b"], ["c", "d"]]});
    let w = note(json!({"text": "x\u{FFFC}\n\u{FFFC}", "tags": [{"location": 1, "name": "home"}], "tables": [table]}), g, false)?;
    let root: IRawElementProviderFragment = w.borrow().view.automation()?.cast()?;
    let name = |f: &IRawElementProviderFragment| -> std::result::Result<String, Box<dyn std::error::Error>> { Ok(unsafe { f.cast::<IRawElementProviderSimple>()?.GetPropertyValue(UIA_NamePropertyId)? }.to_string()) };
    unsafe {
        let table = root.Navigate(NavigateDirection_LastChild)?;
        same!(name(&table)?, "Table, 2 rows, 2 columns", "the last");
        let chip = table.Navigate(NavigateDirection_PreviousSibling)?;
        same!(name(&chip)?, "#home", "the one before");
        same!(name(&chip.Navigate(NavigateDirection_PreviousSibling)?)?, "Close", "and the bar before that");
        let grid: IGridProvider = table.cast()?;
        let cell: IRawElementProviderFragment = grid.GetItem(1, 0)?.cast()?;
        same!((grid.RowCount()?, name(&cell)?, name(&cell.Navigate(NavigateDirection_NextSibling)?)?), (2, "c".to_string(), "d".to_string()), "cells");
        let (r, all) = (cell.BoundingRectangle()?, table.BoundingRectangle()?);
        yes!(r.width > 0.0 && r.left >= all.left - 1.0 && r.top > all.top && r.top + r.height <= all.top + all.height + 1.0, "{r:?} in {all:?}");
        cell.SetFocus()?;
        same!(w.borrow().view.active(), Some((1, 0)), "the cell gone to");
        let _ = DestroyWindow(w.borrow().handle);
    }
    Ok(())
}

fn main() -> Done {
    let g = window::start()?;
    checks_kit::run(&g, "Goby-checks-share", &[("copies_have_their_formatting", copies_have_their_formatting), ("what_other_apps_copy", what_other_apps_copy), ("notes_are_exported", notes_are_exported), ("a_note_is_a_pdf", a_note_is_a_pdf),
        ("copies_are_written_down", copies_are_written_down), ("a_screen_reader_finds_what_isnt_text", a_screen_reader_finds_what_isnt_text)]);
    Ok(())
}
