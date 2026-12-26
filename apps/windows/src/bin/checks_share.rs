//! The checks of what goes to other apps and comes from them: the clipboard, and exported files.
//!   checks_share [NAME]     the checks, or the ones with NAME in their name
use goby_win32::export::{self, Format};
use goby_win32::{clip, draw::*, prefs, window};
use serde_json::json;
use std::rc::Rc;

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
    same!(made.iter().map(|p| p.file_name().unwrap().to_string_lossy().to_string()).collect::<Vec<_>>(), ["Todo 1.md", "Todo 2.md"], "beside what was there");
    same!(std::fs::read_to_string(&made[0])?, format!("# Todo\n- [ ] call [Todo](goby://note/{B})\n"), "Markdown");
    same!(std::fs::read_to_string(to.join("Todo.md"))?, "old", "what was there");
    // HTML, with the person's own styles, made if there are none.
    let css = f.path.join("styles").join("mine.css");
    prefs::set("exportStylesheet", css.to_string_lossy().as_ref().into());
    prefs::set("sansFont", "Arial".into());
    let page = export::write_all(g, &f.library, &ids[..1], Format::Html, &to)?;
    let page = std::fs::read_to_string(&page[0])?;
    for part in ["<!DOCTYPE html>\n<html lang=\"", "--note-color: #E2F6D3;", "--font-sans: \"Arial\", ", "Goby PDF stylesheet", "<title>Todo</title>", "<h1 id=\"todo\">Todo</h1>", "<li class=\"task\">"] { yes!(page.contains(part), "no {part}"); }
    yes!(css.is_file(), "no stylesheet was made");
    std::fs::write(&css, "/* mine */")?;
    yes!(export::styles()[1] == "/* mine */", "the person's own isn't used");
    same!(export::written(g, &f.library, "33333333-3333-4333-8333-333333333333", Format::Text, &[]), None, "a note that isn't there");
    yes!(goby_win32::files::Files::new(f.path.clone()).folder(A).is_dir(), "where a note's files are");
    Ok(())
}

fn main() -> Done {
    let g = window::start()?;
    checks_kit::run(&g, "Goby-checks-share", &[("copies_have_their_formatting", copies_have_their_formatting), ("what_other_apps_copy", what_other_apps_copy), ("notes_are_exported", notes_are_exported)]);
    Ok(())
}
