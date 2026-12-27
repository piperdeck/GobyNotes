//! The checks of images: their files, how they show, and sizing, cropping, copying and pasting them.
//!   checks_images [NAME]    the checks, or the ones with NAME in their name
//!   checks_images shots DIR pictures
use goby_win32::image_view::ImageAct;
use goby_win32::window::Command;
use goby_win32::{clip, draw::*, export, image_clip, images, window};
use serde_json::json;
use std::rc::Rc;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[path = "../checks_kit.rs"]
#[macro_use]
mod checks_kit;
use checks_kit::*;

/// A BMP, red but for its right half, which is blue.
fn bmp(w: u32, h: u32) -> Vec<u8> {
    let row = (w * 3).div_ceil(4) * 4;
    let mut b = b"BM".to_vec();
    for n in [54 + row * h, 0, 54, 40, w, h, 1 | 24 << 16, 0, row * h, 0, 0, 0, 0] { b.extend(n.to_le_bytes()); }
    for _ in 0..h { let mut line: Vec<u8> = (0..w).flat_map(|x| if x < w / 2 { [0, 0, 255] } else { [255, 0, 0] }).collect(); line.resize(row as usize, 0); b.extend(line); }
    b
}
fn image(file: &str, more: serde_json::Value) -> serde_json::Value { let mut i = json!({"location": 0, "file": file, "alignment": "left"}); for (k, v) in more.as_object().unwrap() { i[k] = v.clone(); } i }
fn drag(w: Window, from: (f32, f32), to: (f32, f32)) { send(w, WM_LBUTTONDOWN, from); send(w, WM_MOUSEMOVE, ((from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0)); send(w, WM_MOUSEMOVE, to); send(w, WM_LBUTTONUP, to); }
/// The color at a place in the window, in points.
fn at(seen: &[u8], (x, y): (f32, f32)) -> [u8; 3] { let k = (y as usize * 460 + x as usize) * 4; seen[k..k + 3].try_into().unwrap() }
const RED: [u8; 3] = [0, 0, 255];
const BLUE: [u8; 3] = [255, 0, 0];
/// The note as it looks once its images are decoded.
fn seen(w: Window, g: &Rc<Gfx>) -> std::result::Result<Vec<u8>, Box<dyn std::error::Error>> {
    let draw = || { let mut w = w.borrow_mut(); picture(g, 460.0, 640.0, 1.0, |t| window::draw(&mut w.view, t)).map(|p| p.1) };
    draw()?;
    std::thread::sleep(std::time::Duration::from_millis(400));
    Ok(draw()?)
}
fn place(w: Window, at: usize) -> std::result::Result<windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F, String> { w.borrow().view.image_place(at).ok_or(format!("no image at {at}")) }

fn files_are_kept_as_they_are(g: &Rc<Gfx>) -> Done {
    let f = Folder::new("image-files", &[]);
    let file = images::add(g, &bmp(40, 20)).ok_or("not added")?;
    yes!(file.len() == 36 && file.ends_with(".png"), "a BMP becomes a PNG: {file}");
    let bytes = images::read(&file).ok_or("not there")?;
    same!(images::add(g, &bytes).as_deref(), Some(&file[..]), "the same again");
    same!((images::points(&file), images::first_frames(&bytes).map(|d| (d.0, d.1, d.2.len()))), ((40.0, 20.0), Some((40, 20, 1))), "its size");
    for name in ["../../secret.png", "a\\b.png", ".png", "C:x.png"] { same!(images::path(name), None, "a name that leads elsewhere"); }
    // Only what no note uses goes, and nothing that isn't Goby's.
    let other = images::add(g, &bmp(10, 10)).ok_or("not added")?;
    std::fs::write(f.path.join("Images").join("mine.png"), "x")?;
    f.library.save(full(A, json!({"text": "\u{FFFC}", "images": [image(&file, json!({}))]})).to_string());
    images::tidy(&f.library);
    same!((images::path(&file).unwrap().is_file(), images::path(&other).unwrap().is_file(), images::path("mine.png").unwrap().is_file()), (true, false, true), "what's left");
    Ok(())
}

fn they_show_and_change_size(g: &Rc<Gfx>) -> Done {
    let _f = Folder::new("image-size", &[]);
    let file = images::add(g, &bmp(200, 100)).ok_or("not added")?;
    let w = note(json!({"text": "a\n\u{FFFC}\nb", "images": [image(&file, json!({"location": 2, "maxWidth": 200}))]}), g, false)?;
    let r = place(w, 2)?;
    same!((r.right - r.left, r.bottom - r.top), (200.0, 100.0), "its size");
    let look = seen(w, g)?;
    same!((at(&look, (r.left + 50.0, r.top + 50.0)), at(&look, (r.right - 50.0, r.top + 50.0))), (RED, BLUE), "drawn");
    // A click selects it, and its right edge makes it wider.
    click(w, middle(r));
    same!(w.borrow().view.spans().iter().map(|s| (s.location, s.length)).collect::<Vec<_>>(), [(2, 1)], "selected");
    drag(w, (r.right - 1.0, r.top + 50.0), (r.right + 59.0, r.top + 50.0));
    same!(json_of(w, 2)["maxWidth"], json!(260.0), "dragged wider");
    let r = place(w, 2)?;
    same!((r.right - r.left, r.bottom - r.top), (260.0, 130.0), "keeps its shape");
    w.borrow_mut().command(Command::Undo)?;
    same!(json_of(w, 2)["maxWidth"], json!(200), "one step to undo");
    // On the right, its left edge does.
    click(w, middle(place(w, 2)?));
    w.borrow_mut().command(Command::Image(ImageAct::Align("right")))?;
    let r = place(w, 2)?;
    drag(w, (r.left + 1.0, r.top + 50.0), (r.left + 41.0, r.top + 50.0));
    same!(json_of(w, 2)["maxWidth"], json!(160.0), "dragged narrower");
    same!(place(w, 2)?.right, r.right, "its right edge stays");
    w.borrow_mut().command(Command::Image(ImageAct::Fill))?;
    let r = place(w, 2)?;
    yes!(json_of(w, 2).get("maxWidth").is_none() && r.right - r.left > 380.0, "fills the line: {} {} {:?}", r.right - r.left, json_of(w, 2), w.borrow().view.spans().iter().map(|s| (s.location, s.length)).collect::<Vec<_>>());
    // One that isn't there has a stand-in, and can go.
    let w = note(json!({"text": "\u{FFFC}", "images": [image("0123.png", json!({}))]}), g, false)?;
    seen(w, g)?;
    click(w, middle(place(w, 0)?));
    w.borrow_mut().view.key(VK_DELETE, &Default::default())?;
    same!(w.borrow().view.ed.content.to_note()["text"], json!(""), "deleted");
    Ok(())
}

fn cropping_keeps_a_part(g: &Rc<Gfx>) -> Done {
    let _f = Folder::new("image-crop", &[]);
    let file = images::add(g, &bmp(200, 100)).ok_or("not added")?;
    let w = note(json!({"text": "\u{FFFC}\nb", "images": [image(&file, json!({"maxWidth": 200}))]}), g, false)?;
    let r = place(w, 0)?;
    click(w, middle(r));
    // Escape leaves it as it was.
    w.borrow_mut().command(Command::Image(ImageAct::Crop))?;
    yes!(w.borrow().view.cropper().is_some(), "not cropping");
    seen(w, g)?;
    drag(w, (r.right - 1.0, r.top + 50.0), (r.right - 101.0, r.top + 50.0));
    w.borrow_mut().view.key(VK_ESCAPE, &Default::default())?;
    yes!(w.borrow().view.cropper().is_none() && json_of(w, 0).get("crop").is_none(), "cancelled: {}", json_of(w, 0));
    // Enter keeps it, at the same scale.
    w.borrow_mut().command(Command::Image(ImageAct::Crop))?;
    drag(w, (r.right - 1.0, r.top + 50.0), (r.right - 101.0, r.top + 50.0));
    w.borrow_mut().view.key(VK_RETURN, &Default::default())?;
    let i = json_of(w, 0);
    same!((i["crop"]["width"].as_f64(), i["maxWidth"].as_f64()), (Some(0.5), Some(100.0)), "cropped");
    let now = place(w, 0)?;
    same!((now.right - now.left, now.bottom - now.top), (100.0, 100.0), "its size now");
    let look = seen(w, g)?;
    same!((at(&look, (now.left + 5.0, now.top + 50.0)), at(&look, (now.right - 5.0, now.top + 50.0))), (RED, RED), "only the red half");
    // Given to other apps, only that; removed, all of it again.
    let given = images::given(g, i.as_object().unwrap(), false).ok_or("not given")?;
    same!((given.1, images::first_frames(&given.0).map(|d| (d.0, d.1))), ("png", Some((100, 100))), "the part as a PNG");
    w.borrow_mut().command(Command::Image(ImageAct::Uncrop))?;
    same!((json_of(w, 0).get("crop").is_none(), json_of(w, 0)["maxWidth"].as_f64()), (true, Some(200.0)), "whole again");
    // Something else done finishes it first.
    w.borrow_mut().command(Command::Image(ImageAct::Crop))?;
    drag(w, (r.left + 1.0, r.top + 50.0), (r.left + 51.0, r.top + 50.0));
    w.borrow_mut().command(Command::Image(ImageAct::Align("center")))?;
    let i = json_of(w, 0);
    same!((i["crop"]["x"].as_f64(), i["alignment"].as_str()), (Some(0.25), Some("center")), "both done");
    Ok(())
}

fn they_are_copied_and_pasted(g: &Rc<Gfx>) -> Done {
    let f = Folder::new("image-clip", &[]);
    let file = images::add(g, &bmp(40, 20)).ok_or("not added")?;
    let from = note(json!({"text": "\u{FFFC}\nb", "images": [image(&file, json!({"maxWidth": 40}))]}), g, false)?;
    let h = from.borrow().handle;
    from.borrow_mut().view.set_cursors(&[(0, 1)])?;
    from.borrow_mut().command(Command::Copy)?;
    yes!(clip::get(h).html.is_some_and(|t| t.contains("data:image/png;base64,")), "not in the HTML");
    let held = image_clip::copied(h);
    same!(held.len(), 1, "for other apps");
    same!(Some(&held[0]), images::read(&file).as_ref(), "as it was added");
    // Into a note, with its settings.
    let to = note(json!({"text": "x"}), g, false)?;
    to.borrow_mut().view.set_cursors(&[(1, 1)])?;
    to.borrow_mut().command(Command::Paste)?;
    let n = to.borrow().view.ed.content.to_note();
    same!((n["images"][0]["file"].as_str(), n["images"][0]["maxWidth"].as_f64()), (Some(&file[..]), Some(40.0)), "pasted");
    // From another app: a bitmap alone, then files, then text with a picture of it.
    let dib = bmp(30, 30)[14..].to_vec();
    clip::put_all(h, None, None, "", &[(8, dib.clone())])?;
    let to = note(json!({"text": ""}), g, false)?;
    to.borrow_mut().command(Command::Paste)?;
    let n = to.borrow().view.ed.content.to_note();
    same!((n["images"].as_array().map(Vec::len), n["images"][0]["maxWidth"].as_f64()), (Some(1), Some(30.0)), "a bitmap: {}", json!(n));
    let paths = [("one.bmp", bmp(20, 20)), ("two.bmp", bmp(24, 20)), ("not.txt", b"hello".to_vec())].map(|(name, b)| { let p = f.path.join(name); std::fs::write(&p, b).unwrap(); p });
    same!(image_clip::of_files(&paths).len(), 2, "the files that are images");
    clip::put_all(h, None, None, "words", &[(8, dib)])?;
    let to = note(json!({"text": ""}), g, false)?;
    to.borrow_mut().command(Command::Paste)?;
    same!(to.borrow().view.ed.content.to_note()["text"], json!("words"), "text with a picture");
    // Several go on lines of their own.
    let both = [file.clone(), images::add(g, &bmp(24, 20)).ok_or("not added")?];
    let to = note(json!({"text": ""}), g, false)?;
    to.borrow_mut().view.insert_images(&both)?;
    let n = to.borrow().view.ed.content.to_note();
    yes!(n["images"].as_array().is_some_and(|i| i.len() == 2) && n["text"].as_str().unwrap().starts_with("\u{FFFC}\n\u{FFFC}"), "two: {}", json!(n));
    // And in what's exported.
    f.library.save(full(A, json!({"text": "\u{FFFC}", "images": [image(&file, json!({}))]})).to_string());
    yes!(export::written(g, &f.library, A, export::Format::Html, &[]).is_some_and(|t| t.contains("data:image/png;base64,")), "not in the page");
    if !checks_kit::has_desktop() { return Ok(()); }
    let (page, to) = (export::written(g, &f.library, A, export::Format::Pdf, &[]).ok_or("no page")?, f.path.join("image.pdf"));
    export::print(&page, &to, false)?;
    let pdf = std::fs::read(&to)?;
    yes!([&b"/Subtype /Image"[..], b"/Subtype/Image"].iter().any(|t| pdf.windows(t.len()).any(|w| w == *t)), "not in the PDF");
    Ok(())
}

fn w_cell(w: Window, row: usize, column: usize) -> std::result::Result<windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F, String> { w.borrow().view.cell_rect(0, row, column).ok_or("no cell".into()) }
fn tables_and_checklists_hold_them(g: &Rc<Gfx>) -> Done {
    let _f = Folder::new("image-cells", &[]);
    let file = images::add(g, &bmp(200, 100)).ok_or("not added")?;
    let w = note(json!({"text": "\u{FFFC}", "tables": [{"location": 0, "cells": [["", "b"], ["c", "d"]]}]}), g, false)?;
    let r = w_cell(w, 0, 0)?;
    click(w, middle(r));
    let cell = w.borrow().view.active();
    w.borrow_mut().view.insert_images(&[file.clone()])?;
    yes!(json_of(w, 0)["images"][0].is_object(), "nothing in its cell: {cell:?} {}", json_of(w, 0));
    same!(json_of(w, 0)["images"][0]["file"].as_str(), Some(&file[..]), "in its cell");
    let r = w_cell(w, 0, 0)?;
    yes!(((r.right - r.left) / (r.bottom - r.top) - 2.0).abs() < 0.1, "fills it: {r:?}");
    click(w, middle(w_cell(w, 1, 1)?));
    let look = seen(w, g)?;
    same!((at(&look, (r.left + 20.0, r.top + 30.0)), at(&look, (r.right - 20.0, r.top + 30.0))), (RED, BLUE), "drawn");
    // The crop moves over it, and what's kept fills the column.
    click(w, middle(r));
    w.borrow_mut().command(Command::Image(ImageAct::Crop))?;
    yes!(w.borrow().view.cropper().is_some(), "not cropping in a cell");
    let half = (r.right - r.left) / 2.0;
    drag(w, (r.right - 1.0, r.top + 30.0), (r.right - 1.0 - half, r.top + 30.0));
    w.borrow_mut().view.key(VK_RETURN, &Default::default())?;
    let crop = json_of(w, 0)["images"][0]["crop"]["width"].as_f64().unwrap_or(0.0);
    yes!((crop - 0.5).abs() < 0.01, "cropped in a cell: {}", json_of(w, 0));
    // In a checklist.
    let list = json!({"location": 0, "kind": "checklist", "direction": "down", "content": {"text": "one\n\u{FFFC}", "styles": [{"line": 0, "style": "checklist", "checked": false}, {"line": 1, "style": "checklist", "checked": false}], "images": [image(&file, json!({"location": 4, "maxWidth": 100}))]}});
    let w = note(json!({"text": "\u{FFFC}\nafter", "widgets": [list]}), g, false)?;
    seen(w, g)?;
    let inner = { let w = w.borrow(); let v = w.view.list_at(0).ok_or("no checklist")?; let at = *v.ed.content.objects.keys().next().ok_or("no image in the list")?; (at, v.image_place(at).ok_or("no place in the list")?) };
    drag(w, (inner.1.right - 1.0, inner.1.top + 20.0), (inner.1.right + 49.0, inner.1.top + 20.0));
    let wide = { let w = w.borrow(); w.view.list_at(0).unwrap().ed.content.objects[&inner.0].json["maxWidth"].as_f64() };
    same!(wide, Some(150.0), "made wider in a checklist");
    Ok(())
}

/// Pictures to look at.
fn shots(g: &Rc<Gfx>, dir: &str) -> Done {
    std::fs::create_dir_all(dir)?;
    let _f = Folder::new("image-shots", &[]);
    let file = images::add(g, &bmp(300, 180)).ok_or("not added")?;
    let items = [0, 1, 2].map(|l| json!({"line": l, "style": "checklist", "checked": false}));
    let list = json!({"location": 24, "kind": "checklist", "direction": "down", "content": {"text": "one\n\u{FFFC}\ntwo", "styles": items, "images": [image(&file, json!({"location": 4, "maxWidth": 90}))]}});
    let n = json!({"text": "Some text above\n\u{FFFC}\nafter\n\u{FFFC}\n\u{FFFC}\nThe end", "images": [image(&file, json!({"location": 16, "maxWidth": 200, "alignment": "center"}))], "widgets": [list],
        "tables": [{"location": 26, "cells": [["", "b"], ["c", "d"]], "images": [{"row": 0, "column": 0, "file": file}], "columnWidths": [120, 60]}]});
    for (name, dark, crop) in [("images", false, None), ("images-dark", true, None), ("images-crop", false, Some(16)), ("images-crop-dark", true, Some(16))] {
        let w = note(n.clone(), g, dark)?;
        seen(w, g)?;
        w.borrow_mut().view.set_cursors(&[(16, 17)])?;
        if let Some(at) = crop {
            let r = place(w, at)?;
            w.borrow_mut().command(Command::Image(ImageAct::Crop))?;
            drag(w, (r.right - 1.0, r.top + 50.0), (r.right - 61.0, r.top + 50.0));
        }
        seen(w, g)?;
        save(g, &w.borrow_mut().picture()?, &format!(r"{dir}\{name}.png"))?;
    }
    Ok(())
}

/// What a `:paste` writes when it's pictures that were copied, and where a screen reader finds one.
fn paste_widgets_write_images(g: &Rc<Gfx>) -> Done {
    let _f = Folder::new("image-paste", &[]);
    let file = images::add(g, &bmp(40, 20)).ok_or("not added")?;
    let w = note(json!({"text": "x\n\u{FFFC}", "widgets": [{"location": 2, "kind": "paste"}]}), g, false)?;
    let item = goby_win32::clip::Held::default().item(|| vec![file.clone(), file.clone()]).ok_or("nothing to write")?;
    same!(w.borrow_mut().view.write_copied(item, true)?, Some(true), "written");
    let note = w.borrow().view.ed.content.to_note();
    same!((note["text"].as_str(), note["images"][1]["file"].as_str()), (Some("x\n\u{FFFC}\n\u{FFFC}\n\u{FFFC}"), Some(&file[..])), "each on its line");
    let place = w.borrow().view.image_place(2).ok_or("no place")?;
    yes!(place.right - place.left == 40.0 && place.bottom - place.top == 20.0, "it's at {place:?}");
    Ok(())
}

fn main() -> Done {
    let g = window::start()?;
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let [what, dir] = &args[..] && what == "shots" { return shots(&g, dir); }
    checks_kit::run(&g, "Goby-checks-images", &[("files_are_kept_as_they_are", files_are_kept_as_they_are), ("they_show_and_change_size", they_show_and_change_size), ("cropping_keeps_a_part", cropping_keeps_a_part), ("they_are_copied_and_pasted", they_are_copied_and_pasted), ("tables_and_checklists_hold_them", tables_and_checklists_hold_them), ("paste_widgets_write_images", paste_widgets_write_images)]);
    Ok(())
}
