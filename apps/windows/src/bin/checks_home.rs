//! The All Notes trial's checks (apps/windows/trial/README.md, "All Notes, in Win32").
//!   checks_home [NAME]     the checks, or the ones with NAME in their name
//!   checks_home perf LOG   the speed with 2,000 notes, in a window (needs a desktop)
//!   checks_home shots DIR  pictures, on a plain colour where Mica would be
//!   checks_home live LOG   real keys, the mouse and a screen reader's view (needs a desktop: takes both for some
//!                          seconds), with pictures of the screen beside LOG
use goby_core::library::{LibraryHost, NoteLibrary};
use goby_win32::{draw::*, files::Files, home::*, prefs, samples, view::Mods, window};

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

type Done = std::result::Result<(), Box<dyn std::error::Error>>;
const NONE: Mods = Mods { ctrl: false, shift: false, alt: false };
const CTRL: Mods = Mods { ctrl: true, ..NONE };
const SHIFT: Mods = Mods { shift: true, ..NONE };

macro_rules! same { ($got:expr, $wanted:expr, $($what:tt)+) => { match (&$got, &$wanted) { (got, wanted) => if got != wanted { return Err(format!("{}: got {got:?}, wanted {wanted:?}", format!($($what)+)).into()); } } } }
macro_rules! yes { ($ok:expr, $($what:tt)+) => { if !$ok { return Err(format!($($what)+).into()); } } }

/// A library in a folder of its own, gone afterwards.
struct Folder(PathBuf, Arc<NoteLibrary>);
impl Folder {
    fn new(name: &str, notes: Vec<String>) -> Folder {
        let path = std::env::temp_dir().join(format!("goby-home-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        let library = NoteLibrary::new(Arc::new(Files::new(path.clone())));
        library.load();
        for n in notes { assert!(library.save(n), "a sample note isn't a note"); }
        Folder(path, library)
    }
}
impl Drop for Folder { fn drop(&mut self) { self.1.ids(); let _ = std::fs::remove_dir_all(&self.0); } }

fn id(n: usize) -> String { format!("00000000-0000-4000-8000-{n:012}") }
fn note(n: usize, text: &str, extra: &str) -> String { format!(r#"{{"id":"{}","formatVersion":2,"text":"{text}","createdAt":"2026-01-{:02}T00:00:00Z","modifiedAt":"2026-02-{:02}T00:00:00Z"{extra}}}"#, id(n), 28 - n, n) }
fn tagged(names: &[&str]) -> String { format!(r#","tags":[{}]"#, names.iter().enumerate().map(|(k, n)| format!(r#"{{"location":{k},"name":"{n}"}}"#)).collect::<Vec<_>>().join(",")) }
/// Six, none open: 2 is starred, 5 archived, 6 trashed.
const SHUT: &str = r#","closed":true"#;
fn few() -> Vec<String> {
    vec![
        note(1, "￼ apples", &(tagged(&["Garden"]) + SHUT)), note(2, "pears", r#","starred":true,"closed":true"#), note(3, "￼￼ café plums", &(tagged(&["garden", "home"]) + SHUT)),
        note(4, "figs", SHUT), note(5, "￼ old", &(tagged(&["home"]) + r#","archivedAt":"2026-02-05T00:00:00Z""#)), note(6, "gone", &format!(r#","trashedAt":"{}""#, now())),
    ]
}
fn home(f: &Folder, g: &Rc<Gfx>, dark: bool) -> std::result::Result<Home, Box<dyn std::error::Error>> { Ok(Home::new(f.1.clone(), g.clone(), HWND::default(), (980.0, 640.0), 1.0, Some(dark))?) }
fn numbers(h: &Home) -> Vec<usize> { h.shown.iter().map(|s| s[24..].parse().unwrap()).collect() }
fn chosen(h: &Home) -> Vec<usize> { h.chosen.iter().map(|s| s[24..].parse().unwrap()).collect() }
fn middle(r: D2D_RECT_F) -> (f32, f32) { ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0) }
fn click(h: &mut Home, part: Part, m: &Mods) -> Done { let (x, y) = middle(h.place_of(&part).ok_or(format!("no {part:?}"))?); h.press(x, y, m); h.released(x, y); Ok(()) }

fn starred_come_first_then_the_newest(g: &Rc<Gfx>) -> Done {
    let f = Folder::new("order", few());
    let h = &mut home(&f, g, false)?;
    same!(numbers(h), [2, 4, 3, 1], "by when they changed");
    yes!(h.rect_of(1).top - h.rect_of(0).bottom > h.rect_of(2).top - h.rect_of(1).bottom + 10.0, "a gap after the starred one");
    h.sort = Sort::Made; h.show();
    same!(numbers(h), [2, 1, 3, 4], "by when they were made");
    click(h, Part::Place(Place::Archive), &NONE)?;
    same!(numbers(h), [5], "archive");
    click(h, Part::Place(Place::Trash), &NONE)?;
    same!(numbers(h), [6], "trash");
    Ok(())
}
fn tags_and_search_narrow(g: &Rc<Gfx>) -> Done {
    let f = Folder::new("tags", few());
    let h = &mut home(&f, g, false)?;
    let tags = |h: &Home| h.tags.iter().map(|t| (t.0.to_lowercase(), t.1)).collect::<Vec<_>>();
    same!(tags(h), [("garden".to_string(), 2), ("home".into(), 1)], "tags, ignoring case");
    let garden = Part::Tag(h.tags[0].0.clone());
    click(h, garden.clone(), &NONE)?;
    same!(numbers(h), [3, 1], "with the tag");
    same!(h.tags.len(), 2, "tags stay when one's chosen");
    h.search("plums");
    same!(numbers(h), [3], "and the search");
    h.search("figs");
    same!((numbers(h), tags(h)), (vec![], vec![("garden".to_string(), 0)]), "none, with the tag still there to let go of");
    click(h, garden, &NONE)?;
    same!(numbers(h), [4], "the tag let go of");
    h.search("CAFE");
    same!(numbers(h), [3], "case and accents don't matter");
    h.search("#gard");
    same!(numbers(h), [3, 1], "a tag's start");
    Ok(())
}
fn tags_go_in_order(g: &Rc<Gfx>) -> Done {
    let many: Vec<String> = (0..30).map(|k| format!("t{k:02}")).collect();
    let f = Folder::new("sorted", vec![note(1, "￼￼", &tagged(&["zoo", "ant"])), note(2, "￼", &tagged(&["Zoo"])), note(3, "￼", &tagged(&["bee"]))]);
    let h = &mut home(&f, g, false)?;
    let names = |h: &Home| h.tags.iter().map(|t| t.0.clone()).collect::<Vec<_>>().join(" ");
    same!(names(h), "Zoo ant bee", "the most used first, spelled as last used");
    h.sort_tags(TagSort::Name); same!(names(h), "ant bee Zoo", "by name");
    h.sort_tags(TagSort::Recent); same!(names(h), "bee Zoo ant", "by when they were last used");
    // Dragged: by hand from then on.
    let (x, y) = middle(h.place_of(&Part::Tag("bee".into())).unwrap());
    let end = h.place_of(&Part::Tag("ant".into())).unwrap().bottom;
    h.press(x, y, &NONE); h.moved(x, y + 20.0); h.moved(x, end); h.released(x, end);
    same!((names(h), h.tag_sort, h.tag.clone()), ("Zoo ant bee".to_string(), TagSort::Hand, None), "dragged to the end, not chosen");
    h.move_tag("bee", 1); same!(names(h), "Zoo bee ant", "between two");
    h.rename_tag("zoo", "yak"); same!(names(h), "yak bee ant", "renamed, it keeps its place");
    // More than fit: scrolled to, and only what shows is there to press.
    let all: Vec<&str> = many.iter().map(String::as_str).collect();
    f.1.save(note(4, &"￼".repeat(30), &tagged(&all)));
    h.reload(&[id(4)]);
    let last = Part::Tag(h.tags.last().unwrap().0.clone());
    yes!(h.place_of(&last).unwrap().top > 640.0, "the last is out of sight");
    h.focus_on(last.clone());
    let (x, y) = middle(h.place_of(&last).unwrap());
    same!(h.hit(x, y), Some(last.clone()), "scrolled to");
    same!(h.hit(30.0, 100.0), Some(Part::Place(Place::Trash)), "the places stay where they are");
    click(h, last.clone(), &NONE)?;
    same!(numbers(h), [4], "and pressed");
    Ok(())
}
fn a_tag_changes_in_every_note(g: &Rc<Gfx>) -> Done {
    let f = Folder::new("retag", few());
    let read = |n: usize| -> serde_json::Value { serde_json::from_str(&f.1.note(id(n)).unwrap()).unwrap() };
    let tags = |n: usize| f.1.summary(id(n)).unwrap().tags.join(" ");
    let it = Home::hidden(f.1.clone(), g.clone(), Some(false), (980.0, 640.0))?;
    open_note(it, id(3));
    let w = window::of(it.borrow().open_notes()[0]).ok_or("no window")?;
    let mut h = it.borrow_mut();
    h.pick("Garden");
    h.ask_for(Asking::Rename("Garden".into()))?;
    same!(h.focused(), Part::Name, "the name's asked for");
    let typed = |h: &Home, t: &str| h.prompt.as_ref().unwrap().field.set(t);
    typed(&h, "two words"); h.answer_prompt(true);
    yes!(h.prompt.is_some() && tags(1) == "Garden", "that can't be a tag");
    typed(&h, " #Plants "); h.answer_prompt(true);
    same!((h.prompt.is_some(), tags(1), tags(3), h.tag.clone()), (false, "Plants".into(), "Plants home".into(), Some("Plants".into())), "renamed in both notes, open or not, and still the one chosen");
    yes!(read(1)["modifiedAt"].as_str().unwrap() > "2026-03" && read(4)["modifiedAt"] == "2026-02-04T00:00:00Z", "only what changed has a new date");
    w.borrow_mut().view.undo()?;
    same!(tags(3), "garden home", "undone in the open note's window");
    w.borrow_mut().view.redo()?;
    h.reload(&[id(3)]);
    // The archive's too, and one the note already has.
    h.rename_tag("home", "plants");
    same!((tags(3), tags(5)), ("Plants".into(), "Plants".into()), "two made one, spelled as it was");
    h.delete_tag("plants");
    same!((tags(1), tags(3), tags(5), h.tags.len(), h.tag.clone()), (String::new(), String::new(), String::new(), 0, None), "deleted");
    same!(read(1)["text"], "apples", "with the space after it");
    h.search(""); h.chosen = [id(1), id(4)].into();
    h.command(Command::Tag);
    typed(&h, "fruit"); h.answer_prompt(true);
    same!((tags(1), tags(4), read(4)["text"].clone()), ("fruit".into(), "fruit".into(), "￼\nfigs".into()), "added on a line of its own");
    let (n, all) = (w.borrow().handle, h.handle);
    drop(h);
    unsafe { let _ = DestroyWindow(n); let _ = DestroyWindow(all); }
    Ok(())
}
fn stamps_colors_and_the_trash(g: &Rc<Gfx>) -> Done {
    let stamp = |d: &str| format!(r#","stamps":[{{"location":0,"kind":"today","date":"{d}T00:00:00Z"}}]"#);
    let mut notes = few();
    notes.push(note(7, "￼", &stamp("2026-05-01")));
    notes.push(note(8, "￼", &format!(r#","widgets":[{{"location":0,"kind":"checklist","content":{{"text":"￼","styles":[{{"line":0,"style":"checklist"}}]{}}}}}]"#, stamp("2026-06-01"))));
    notes.push(note(9, "long gone", r#","trashedAt":"2026-01-01T00:00:00Z""#));
    let f = Folder::new("stamps", notes);
    let h = &mut home(&f, g, false)?;
    h.sort = Sort::Stamp; h.show();
    same!(numbers(h), [2, 8, 7, 4, 3, 1], "the latest stamp first, in a checklist too; those without one last");
    h.chosen = [id(1), id(4)].into();
    h.command(Command::Color("mint"));
    for n in [1, 4] { yes!(f.1.note(id(n)).unwrap().contains(r#""color":"mint""#), "note {n}'s colour"); }
    h.purge();
    same!((f.1.note(id(9)).is_none(), f.1.note(id(6)).is_some()), (true, true), "30 days in the trash, and it's gone");
    h.go(Place::Trash);
    same!(h.commands().iter().map(|c| c.0).collect::<Vec<_>>(), [Command::Empty], "with nothing chosen");
    h.command(Command::Empty);
    same!((h.ask.take(), f.1.note(id(6)).is_some()), (Some(Ask::Empty), true), "it's asked about first");
    h.empty_trash();
    same!((f.1.ids().len(), h.commands().len()), (7, 0), "only the trash was emptied");
    Ok(())
}
fn all_notes_looks_as_it_was(g: &Rc<Gfx>) -> Done {
    let f = Folder::new("kept", few());
    let place = |h: &Home| { let mut r = RECT::default(); unsafe { let _ = GetWindowRect(h.handle, &mut r); } (r.left, r.top, r.right, r.bottom) };
    let one = Home::hidden(f.1.clone(), g.clone(), Some(false), (980.0, 640.0))?;
    let (at, handle) = { let handle = one.borrow().handle; unsafe { SetWindowPos(handle, None, 40, 30, 800, 500, SWP_NOZORDER | SWP_NOACTIVATE)?; } (place(&one.borrow()), handle) };
    { let mut h = one.borrow_mut(); h.stays = true; h.invoke(&Part::Layout); h.sort = Sort::Made; h.move_tag("home", 0); }
    let two = Home::hidden(f.1.clone(), g.clone(), Some(false), (980.0, 640.0))?;
    restore(two);
    let h = two.borrow();
    same!((place(&h), h.grid, h.sort, h.tag_sort, h.tags[0].0.clone()), (at, true, Sort::Made, TagSort::Hand, "home".to_string()), "its place, layout and orders");
    unsafe { let _ = DestroyWindow(handle); let _ = DestroyWindow(h.handle); }
    Ok(())
}
fn the_search_box_edits(g: &Rc<Gfx>) -> Done {
    let f = Folder::new("box", few());
    let h = &mut home(&f, g, false)?;
    yes!(h.key(VK_F, &CTRL), "Ctrl+F");
    same!(h.focus, Part::Search, "the focus");
    for c in "fogs".encode_utf16() { h.field.send(WM_CHAR, c as usize, 0); }
    h.field.send(WM_KEYDOWN, VK_LEFT.0 as usize, 0); h.field.send(WM_KEYDOWN, VK_LEFT.0 as usize, 0);
    h.field.send(WM_KEYDOWN, VK_BACK.0 as usize, 0);
    h.field.send(WM_CHAR, 'i' as usize, 0);
    same!(h.field.text(), "figs", "typed, and put right in the middle");
    h.field.send(WM_UNDO, 0, 0);
    yes!(h.field.text() != "figs", "undo is the box's own");
    yes!(h.key(VK_ESCAPE, &NONE), "Esc");
    same!((h.field.text(), h.focus.clone()), (String::new(), Part::List), "Esc empties it");
    Ok(())
}
fn notes_are_chosen_as_in_explorer(g: &Rc<Gfx>) -> Done {
    let f = Folder::new("choose", (1..=12).map(|n| note(n, "x", "")).collect());
    let h = &mut home(&f, g, false)?; // 12 down to 1
    click(h, Part::Note(id(11)), &NONE)?;
    click(h, Part::Note(id(9)), &SHIFT)?;
    same!(chosen(h), [9, 10, 11], "Shift");
    click(h, Part::Note(id(10)), &CTRL)?;
    same!(chosen(h), [9, 11], "Ctrl takes one out");
    click(h, Part::Note(id(9)), &NONE)?;
    same!(chosen(h), [9], "one of several clicked is the one");
    h.key(VK_DOWN, &NONE); h.key(VK_DOWN, &SHIFT);
    same!(chosen(h), [7, 8], "the arrows, with Shift");
    h.key(VK_UP, &CTRL);
    same!((chosen(h), h.lead.clone()), (vec![7, 8], Some(id(8))), "Ctrl moves only the focus");
    h.key(VK_END, &NONE);
    same!((chosen(h), h.visible().contains(&11)), (vec![1], true), "End, scrolled to");
    h.key(VK_A, &CTRL);
    same!(h.chosen.len(), 12, "Ctrl+A");
    h.invoke(&Part::Layout);
    h.key(VK_HOME, &NONE); h.key(VK_RIGHT, &NONE);
    let from = h.rect_of(1);
    h.key(VK_DOWN, &NONE);
    let to = h.place_of(&h.focused()).ok_or("the focus is on screen")?;
    yes!(to.left == from.left && to.top > from.top, "down goes straight down in a grid");
    Ok(())
}
fn everything_has_the_keyboard(g: &Rc<Gfx>) -> Done {
    let f = Folder::new("tab", few());
    let h = &mut home(&f, g, false)?;
    let mut seen = vec![];
    for _ in 0..8 { h.key(VK_TAB, &NONE); seen.push(h.focus.clone()); }
    same!(seen, [Part::Settings, Part::Place(Place::Active), Part::TagSort, Part::Search, Part::Sort, Part::Layout, Part::New, Part::List], "Tab");
    h.key(VK_TAB, &SHIFT);
    same!(h.focus, Part::New, "Shift+Tab");
    h.focus_on(Part::Place(Place::Active));
    for _ in 0..3 { h.key(VK_DOWN, &NONE); }
    h.key(VK_SPACE, &NONE);
    same!((numbers(h), h.by_keyboard), (vec![3, 1], true), "a tag, with the arrows and Space");
    Ok(())
}
fn notes_change_state_and_keep_it(g: &Rc<Gfx>) -> Done {
    let f = Folder::new("state", few());
    let h = &mut home(&f, g, false)?;
    click(h, Part::Note(id(1)), &NONE)?;
    h.command(Command::Star);
    same!(numbers(h), [2, 1, 4, 3], "starred");
    h.key(VK_DELETE, &NONE);
    same!((numbers(h), chosen(h)), (vec![2, 4, 3], vec![4]), "trashed, and the next has the focus");
    // Dragged onto the archive.
    click(h, Part::Note(id(3)), &CTRL)?;
    let (x, y) = middle(h.place_of(&Part::Note(id(4))).unwrap());
    h.press(x, y, &NONE); h.moved(x - 30.0, y);
    let (x, y) = middle(h.place_of(&Part::Place(Place::Archive)).unwrap());
    h.moved(x, y); h.released(x, y);
    same!(numbers(h), [2], "dragged away");
    h.go(Place::Archive);
    same!(numbers(h), [5, 4, 3], "to the archive");
    h.go(Place::Trash);
    h.chosen = [id(1), id(6)].into();
    h.command(Command::Delete);
    same!((h.ask.take(), h.count(Place::Trash)), (Some(Ask::Delete), 2), "it asks before deleting");
    h.chosen = [id(6)].into();
    h.delete();
    h.chosen = [id(1)].into();
    h.command(Command::PutBack);
    same!(h.count(Place::Trash), 0, "the trash is empty");
    // As another library reads the folder.
    f.1.ids();
    let again = NoteLibrary::new(Arc::new(Files::new(f.0.clone())));
    again.load();
    let h2 = Home::new(again, g.clone(), HWND::default(), (900.0, 600.0), 1.0, Some(false))?;
    same!((numbers(&h2), h2.count(Place::Archive), h2.item(&id(6)).is_none(), h2.item(&id(1)).unwrap().starred), (vec![2, 4, 3, 1].into_iter().filter(|n| *n < 3).collect::<Vec<_>>(), 3, true, false), "kept (trashing unstarred it)");
    Ok(())
}
fn a_new_note_is_made_and_opened(g: &Rc<Gfx>) -> Done {
    let f = Folder::new("new", few());
    let h = &mut home(&f, g, false)?;
    h.go(Place::Trash);
    h.key(VK_N, &CTRL);
    let id = h.lead.clone().ok_or("it has the focus")?;
    same!((h.place, h.ask.take(), h.shown[1] == id), (Place::Active, Some(Ask::Open(vec![id.clone()])), true), "first after the starred one, and opening");
    Ok(())
}
/// Every pixel, blue first.
fn picture(g: &Gfx, h: &mut Home, w: f32, high: f32) -> std::result::Result<(IWICBitmap, Vec<u8>), Box<dyn std::error::Error>> {
    let (pw, ph) = ((w * h.scale) as u32, (high * h.scale) as u32);
    unsafe {
        let made = g.wic.CreateBitmap(pw, ph, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad)?;
        let how = D2D1_RENDER_TARGET_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0, ..Default::default() };
        let to = g.d2d.CreateWicBitmapRenderTarget(&made, &how)?;
        while !h.draw(&to, true)? {}
        let mut bytes = vec![0u8; (pw * ph * 4) as usize];
        made.CopyPixels(std::ptr::null(), pw * 4, &mut bytes)?;
        Ok((made, bytes))
    }
}
fn cards_look_like_their_notes(g: &Rc<Gfx>) -> Done { cards(g, HWND::default()) }
/// `window`: any, for the screen's own scale (over SSH it's always 100%).
fn cards(g: &Rc<Gfx>, window: HWND) -> Done {
    let words = "words ".repeat(20_000);
    let f = Folder::new("cards", vec![note(1, "Mint", r#","color":"mint","styles":[{"line":0,"style":"heading","level":1}]"#), note(2, "", r#","color":"coral""#), note(3, &words, ""),
        note(4, r"one\n\nthree", r#","color":"chalk","styles":[{"line":0,"style":"bullet"},{"line":2,"style":"bullet"}]"#), note(5, "🍡🍡🍡", r#","color":"chalk""#)]);
    let h = &mut Home::new(f.1.clone(), g.clone(), window, (980.0, 640.0), 1.0, Some(false))?;
    h.grid = true;
    let clock = Instant::now();
    let (_, bytes) = picture(g, h, 980.0, 640.0)?;
    yes!(clock.elapsed().as_millis() < 400, "a very long note's card took {:?}", clock.elapsed());
    let ink = |n: usize, paper: u32| -> (usize, usize) {
        let r = h.place_of(&Part::Note(id(n))).unwrap();
        let (mut on, mut dark) = (0, 0);
        for y in r.top as usize + 10..r.bottom as usize - 30 { for x in r.left as usize + 10..r.right as usize - 10 {
            let p = &bytes[(y * 980 + x) * 4..][..3];
            if p[0] as u32 | (p[1] as u32) << 8 | (p[2] as u32) << 16 == paper { on += 1; } else if p[1] < 90 { dark += 1; }
        } }
        (on, dark)
    };
    let (mint, coral, long) = (ink(1, 0xE2F6D3), ink(2, 0xFAAFA8), ink(3, 0xFFF29E));
    yes!(mint.0 > 10_000 && mint.1 > 80 && mint.1 < 2_000, "the heading, on mint: {mint:?}");
    yes!(coral.0 > 10_000 && coral.1 == 0, "nothing, on coral: {coral:?}");
    yes!(long.1 > 1_000, "full of text: {long:?}");
    let r = h.place_of(&Part::Note(id(5))).unwrap();
    let bright = (r.top as usize + 6..r.top as usize + 60).flat_map(|y| (r.left as usize + 6..r.left as usize + 80).map(move |x| (y * 980 + x) * 4)).filter(|p| { let p = &bytes[*p..][..3]; p.iter().max().unwrap() - p.iter().min().unwrap() > 60 }).count();
    yes!(bright > 30, "emoji in colour: {bright}");
    // A bullet and its text are RichEdit's and Goby's own drawing: beside each other, line by line.
    let r = h.place_of(&Part::Note(id(4))).unwrap();
    let rows = |from: f32, to: f32| (r.top as usize + 6..r.bottom as usize - 30).filter(|y| ((r.left + from) as usize..(r.left + to) as usize).any(|x| bytes[(y * 980 + x) * 4 + 1] < 110)).collect::<Vec<_>>();
    let (dots, text) = (rows(12.0, 27.0), rows(31.0, 90.0));
    let (last, gap) = (*dots.last().ok_or("no bullets")?, dots.last().unwrap() - dots[0]);
    yes!(gap > 20 && text.iter().any(|y| y.abs_diff(last) < 3), "the last bullet, at {last}, has its text beside it: {text:?}");
    Ok(())
}
struct Random(u64);
impl Random { fn below(&mut self, n: usize) -> usize { self.0 ^= self.0 << 13; self.0 ^= self.0 >> 7; self.0 ^= self.0 << 17; (self.0 % n.max(1) as u64) as usize } }

fn anything_done_agrees_with_the_library(g: &Rc<Gfx>) -> Done {
    let f = Folder::new("random", samples::notes(60));
    let h = &mut home(&f, g, false)?;
    let mut random = Random(7);
    let keys = [VK_UP, VK_DOWN, VK_LEFT, VK_RIGHT, VK_HOME, VK_END, VK_PRIOR, VK_NEXT, VK_DELETE, VK_SPACE, VK_TAB, VK_RETURN, VK_ESCAPE, VK_A];
    for step in 0..2_000 {
        let m = &[NONE, NONE, NONE, CTRL, SHIFT, Mods { ctrl: true, shift: true, alt: false }][random.below(6)];
        let (x, y) = (random.below(980) as f32, random.below(640) as f32);
        let what = match random.below(12) {
            0..=3 => { let k = keys[random.below(keys.len())]; h.key(k, m); format!("{k:?}") }
            4 | 5 => { h.press(x, y, m); h.released(x, y); format!("a click at {x}, {y}") }
            6 => { h.press(x, y, m); h.moved(x + 9.0, y); let (x, y) = (random.below(208) as f32, random.below(130) as f32); h.moved(x, y); h.released(x, y); "a drag".into() }
            7 => { let q = ["", "", "a", "#ho", "the 9:40", "京都", "zzz"][random.below(7)]; h.search(q); format!("searching {q:?}") }
            8 => { h.scroll_to(random.below(5_000) as f32); "scrolling".into() }
            9 => { let c = h.commands(); if !c.is_empty() { h.command(c[random.below(c.len())].0); } "a command".into() }
            10 => { h.resize((640.0 + random.below(800) as f32, 360.0 + random.below(600) as f32))?; "a new size".into() }
            _ => { h.go(Place::ALL[random.below(3)]); "another place".into() }
        };
        if h.ask.take() == Some(Ask::Delete) && step % 3 == 0 { h.delete(); }
        if let Some(p) = &h.prompt { p.field.set(["home", "new", "no good"][random.below(3)]); h.answer_prompt(true); h.answer_prompt(false); }
        // What the library has, worked out afresh.
        let mut wanted = std::collections::BTreeSet::new();
        for id in f.1.ids() {
            let n: serde_json::Value = serde_json::from_str(&f.1.note(id.clone()).unwrap())?;
            let place = if n.get("trashedAt").is_some() { Place::Trash } else if n.get("archivedAt").is_some() { Place::Archive } else { Place::Active };
            let s = f.1.summary(id.clone()).unwrap();
            if place == h.place && h.tag.as_ref().is_none_or(|t| s.tags.iter().any(|x| x.eq_ignore_ascii_case(t))) { wanted.insert(id); }
        }
        if !h.query.is_empty() { wanted = f.1.search(h.query.split_whitespace().map(String::from).collect(), Some(wanted.into_iter().collect())).into_iter().collect(); }
        same!(h.shown.iter().cloned().collect::<std::collections::BTreeSet<_>>(), wanted, "step {step}, after {what}: what shows");
        same!(h.shown.len(), wanted.len(), "step {step}: each once");
        yes!(h.chosen.iter().all(|c| wanted.contains(c)), "step {step}, after {what}: something chosen doesn't show");
        yes!(h.lead.as_ref().is_none_or(|l| wanted.contains(l)), "step {step}, after {what}: the focus is on a note that doesn't show");
        for n in h.visible() { let r = h.rect_of(n); let (x, y) = middle(r); if y > 56.0 { same!(h.hit(x, y), if h.hit(x, y).is_none() { None } else { Some(Part::Note(h.shown[n].clone())) }, "step {step}: where a note is"); } }
    }
    Ok(())
}

fn shots(g: &Rc<Gfx>, dir: &str) -> Done {
    std::fs::create_dir_all(dir)?;
    let f = Folder::new("shots", samples::notes(40));
    for dark in [false, true] {
        let mut h = Home::new(f.1.clone(), g.clone(), HWND::default(), (980.0, 640.0), 2.0, Some(dark))?;
        h.ask_for(Asking::Rename(h.tags[0].0.clone()))?;
        save(g, &picture(g, &mut h, 980.0, 640.0)?.0, &format!(r"{dir}\drawn-rename-{}.png", if dark { "dark" } else { "light" }))?;
        for grid in [false, true] {
            let mut h = Home::new(f.1.clone(), g.clone(), HWND::default(), (980.0, 640.0), 2.0, Some(dark))?;
            h.grid = grid;
            let (a, b) = (h.shown[1].clone(), h.shown[2].clone());
            h.choose(&a, false, false); h.choose(&b, false, true);
            save(g, &picture(g, &mut h, 980.0, 640.0)?.0, &format!(r"{dir}\drawn-{}-{}.png", if grid { "grid" } else { "list" }, if dark { "dark" } else { "light" }))?;
        }
    }
    Ok(())
}

/// In a window, as that's what draws with the graphics card.
fn perf(g: &Rc<Gfx>, out: &mut Vec<String>) -> Done {
    let ms = |c: Instant| c.elapsed().as_secs_f64() * 1000.0;
    let f = Folder::new("perf", samples::notes(2_000));
    f.1.ids();
    let library = NoteLibrary::new(Arc::new(Files::new(f.0.clone())));
    let clock = Instant::now();
    library.load();
    out.push(format!("2,000 notes: the core loads them in {:.0} ms", ms(clock)));
    let clock = Instant::now();
    let it = Home::open(library, g.clone(), Some(false), (1200.0, 800.0))?;
    let h = &mut *it.borrow_mut();
    h.paint()?;
    let shown = ms(clock);
    out.push(format!("{}on screen {shown:.0} ms later (500 allowed)", if shown > 500.0 { "FAIL  " } else { "" }));
    let mut tell = |what: &str, mut t: Vec<f64>, most: f64| {
        t.sort_by(f64::total_cmp);
        let n = t.len();
        out.push(format!("{}{what:<40} median {:.1} ms, 95% {:.1}, worst {:.1} ({most} allowed)", if t[n / 2] > most { "FAIL  " } else { "" }, t[n / 2], t[n * 95 / 100], t[n - 1]));
    };
    let mut t = vec![];
    for n in 0..300 { let c = Instant::now(); h.scroll_to(n as f32 * 96.0); h.paint()?; t.push(ms(c)); }
    tell("scrolling the list, a notch at a time", t, 8.0);
    let mut t = vec![];
    for n in 0..40 { for k in 1..="the 9:40".len() { let c = Instant::now(); h.search(&["the 9:40", "#garden "][n % 2][..k]); h.paint()?; t.push(ms(c)); } }
    tell("a letter of a search, drawn", t, 50.0);
    h.search("");
    h.invoke(&Part::Layout);
    let mut t = vec![];
    for n in 0..300 { let c = Instant::now(); h.scroll_to(n as f32 * 48.0); h.paint()?; t.push(ms(c)); }
    tell("scrolling the grid, its cards being made", t, 8.0);
    for _ in 0..30 { h.paint()?; }
    let at = h.scroll;
    let mut t = vec![];
    for n in 0..100 { let c = Instant::now(); h.scroll_to(at - (n % 2) as f32 * 20.0); h.paint()?; t.push(ms(c)); }
    tell("scrolling the grid, its cards made", t, 8.0);
    Ok(())
}

// MARK: On the desktop

/// What the note window's bar and menus do reaches the library, and never at the text's cost.
fn the_bar_changes_the_note(g: &Rc<Gfx>) -> Done {
    use goby_win32::{bar::{self, Button}, window::{Command, NoteWindow, PRESS}};
    for width in [200.0, 300.0, 400.0, 900.0] {
        let all = bar::places(width);
        yes!(all.windows(2).all(|p| p[0].1.right <= p[1].1.left) && all[0].1.left >= 0.0 && all.last().unwrap().1.right <= width, "buttons over each other at {width}");
        yes!(all.len() == 13 || width < 400.0, "a button's missing at {width}");
        same!(all[all.len() - 3..].iter().map(|p| p.0).collect::<Vec<_>>(), [Button::Archive, Button::More, Button::Close], "always there");
    }
    let f = Folder::new("bar", vec![note(1, "one 日本 👍", ""), note(2, "", "")]);
    let open = |n: usize| -> std::result::Result<_, Box<dyn std::error::Error>> {
        let (ed, bound) = goby_core::editor::ffi::Bound::open(&f.1, id(n), prefs::editor())?;
        let w = NoteWindow::open(ed, Some(bound), g.clone(), Some(false), (420.0, 400.0))?;
        w.borrow_mut().belongs_to(f.1.clone(), id(n))?;
        Ok(w)
    };
    let kept = |n: usize| -> serde_json::Value { serde_json::from_str(&f.1.note(id(n)).unwrap_or("null".into())).unwrap() };
    let w = open(1)?;
    let handle = w.borrow().handle;
    let send = |m: u32, k: usize| unsafe { SendMessageW(handle, m, Some(WPARAM(k)), None); };
    let typed = |t: &str| for c in t.encode_utf16() { send(WM_CHAR, c as usize); };
    let end = || { let n = w.borrow().view.ed.content.text.len(); w.borrow().view.select(n, n) };
    let font = |at: usize| w.borrow().view.doc_font(at);
    end()?;
    typed("a");
    w.borrow_mut().command(Command::Key("color", "mint".into()))?;
    typed("b");
    w.borrow_mut().command(Command::Resize(1))?;
    w.borrow_mut().command(Command::Key("font", "serif".into()))?;
    typed("c");
    same!((kept(1)["text"].as_str(), kept(1)["color"].as_str(), kept(1)["fontSize"].as_f64(), kept(1)["font"].as_str()), (Some("one 日本 👍abc"), Some("mint"), Some(15.0), Some("serif")), "typed between changes");
    same!((font(0)?, font(7)?, font(9)?), ("Georgia".into(), "Segoe UI Emoji".into(), "Georgia".into()), "fonts");
    yes!(!["Georgia", "Segoe UI Emoji"].contains(&font(4)?.as_str()), "日 in {}", font(4)?);
    w.borrow_mut().command(Command::Undo)?;
    yes!(kept(1)["color"] == "mint" && !kept(1)["text"].as_str().unwrap().ends_with('c'), "undo's the text's only: {}", kept(1));
    // A title, by the keyboard.
    send(WM_KEYDOWN, VK_F2.0 as usize); typed("Plans"); send(WM_KEYDOWN, VK_RETURN.0 as usize); send(WM_CHAR, 13);
    same!(kept(1)["customTitle"].as_str(), Some("Plans"), "F2");
    let mut name = [0; 32];
    let n = unsafe { GetWindowTextW(handle, &mut name) } as usize;
    same!(String::from_utf16_lossy(&name[..n]), "Plans", "the window's name");
    // The bar by the keyboard: Space presses, and types nothing.
    let text = kept(1)["text"].clone();
    end()?;
    send(WM_SYSKEYDOWN, VK_F10.0 as usize); for _ in 0..3 { send(WM_KEYDOWN, VK_RIGHT.0 as usize); }
    same!(w.borrow().bar_focus, Some(Button::Italic), "F10 and Right");
    send(WM_KEYDOWN, VK_SPACE.0 as usize); typed(" ");
    yes!(w.borrow().lit(Button::Italic) && !w.borrow().lit(Button::Bold), "italic's lit");
    same!(kept(1)["text"], text, "Space in the bar");
    send(WM_KEYDOWN, VK_ESCAPE.0 as usize); typed("!");
    yes!(w.borrow().bar_focus.is_none() && kept(1)["italic"].as_array().is_some_and(|i| i.len() == 1), "italic typed: {}", kept(1));
    // Archiving closes it, but not one that's in the archive already.
    send(PRESS, Button::Archive as usize);
    window::settle();
    yes!(kept(1)["archivedAt"].is_string() && !unsafe { IsWindow(Some(handle)) }.as_bool(), "archived and closed");
    let w = open(1)?;
    let handle = w.borrow().handle;
    yes!(w.borrow().lit(Button::Archive), "lit in the archive");
    w.borrow_mut().command(Command::Archive)?;
    window::settle();
    yes!(kept(1)["archivedAt"].is_null() && unsafe { IsWindow(Some(handle)) }.as_bool(), "out of the archive, and open");
    w.borrow_mut().command(Command::Trash)?;
    window::settle();
    yes!(kept(1)["trashedAt"].is_string() && kept(1)["text"].as_str().unwrap().ends_with('!') && !unsafe { IsWindow(Some(handle)) }.as_bool(), "in the trash, with its text");
    Ok(())
}

/// The caret stays lit while typing, then blinks at Windows' own rate.
fn the_caret_rests_while_typing(g: &Rc<Gfx>) -> Done {
    let f = Folder::new("caret", vec![note(1, "one", "")]);
    let (ed, bound) = goby_core::editor::ffi::Bound::open(&f.1, id(1), prefs::editor())?;
    let w = window::NoteWindow::open(ed, Some(bound), g.clone(), Some(false), (420.0, 400.0))?;
    w.borrow_mut().belongs_to(f.1.clone(), id(1))?;
    let handle = w.borrow().handle;
    let every = unsafe { GetCaretBlinkTime() };
    // (It doesn't blink at all, by Windows' settings.)
    if every == u32::MAX { unsafe { DestroyWindow(handle)?; } return Ok(()); }
    let every = Duration::from_millis(every as u64);
    let send = |m: u32, k: usize| unsafe { SendMessageW(handle, m, Some(WPARAM(k)), None); };
    let wait = |long: Duration| -> bool { let from = Instant::now(); while from.elapsed() < long { window::settle(); if !w.borrow().view.lit { return false; } std::thread::sleep(Duration::from_millis(5)); } true };
    send(WM_SETFOCUS, 0);
    for n in 0..12 { send(WM_CHAR, 'a' as usize); yes!(wait(every / 3), "out after letter {n}"); }
    send(WM_CHAR, 'a' as usize);
    let from = Instant::now();
    yes!(!wait(every * 2), "it never blinks");
    yes!(from.elapsed() >= every * 9 / 10, "out {:?} after the last letter, not {every:?}", from.elapsed());
    unsafe { DestroyWindow(handle)?; }
    Ok(())
}

/// The click that closes a button's menu doesn't press the button as well; the next does.
fn a_click_closes_a_menu(g: &Rc<Gfx>) -> Done {
    let f = Folder::new("menu", vec![note(1, "one", "")]);
    let (ed, bound) = goby_core::editor::ffi::Bound::open(&f.1, id(1), prefs::editor())?;
    let w = window::NoteWindow::open(ed, Some(bound), g.clone(), Some(false), (420.0, 400.0))?;
    let (handle, r) = { let w = w.borrow(); (w.handle, w.button_place(goby_win32::bar::Button::More).ok_or("no ⋯")?) };
    let mut p = POINT { x: (r.left + r.right) / 2, y: (r.top + r.bottom) / 2 };
    unsafe { let _ = ScreenToClient(handle, &mut p); }
    // Whether the button went down, which has the window follow the mouse. (Let go of, it would open its menu, and wait.)
    let pressed = |shut: bool| -> std::result::Result<bool, Box<dyn std::error::Error>> {
        unsafe {
            PostMessageW(Some(handle), WM_LBUTTONDOWN, WPARAM(1), LPARAM((p.y << 16 | p.x) as isize))?;
            if shut { std::thread::sleep(Duration::from_millis(40)); window::shut(r); }
            window::settle();
            let is = GetCapture() == handle;
            let _ = ReleaseCapture();
            Ok(is)
        }
    };
    yes!(pressed(false)?, "a click doesn't press it");
    yes!(!pressed(true)?, "the click that closed its menu pressed it");
    yes!(pressed(false)?, "nor does the next");
    // One long after: a menu closed some other way.
    window::shut(r);
    std::thread::sleep(Duration::from_millis(40));
    yes!(pressed(false)?, "a click after its menu was closed by a key");
    unsafe { DestroyWindow(handle)?; }
    Ok(())
}

/// A collapsed note opens and shuts by its edges, and it and its place come back as they were.
fn windows_are_kept(g: &Rc<Gfx>) -> Done {
    use goby_win32::{places::{self, Kept}, window::{Command, opening, shutting}};
    // Room below; not enough, so it goes up the rest of the way; not enough at all.
    same!(opening((100, 138), 400, (0, 1000)), [(100, 138), (100, 500)], "down");
    same!(opening((800, 838), 400, (0, 1000)), [(800, 838), (800, 1000), (600, 1000)], "then up");
    same!(opening((800, 838), 1400, (0, 1000)), [(800, 838), (800, 1000), (0, 1400)], "no higher than the screen");
    same!(shutting((600, 1000), 38, Some(800)), [(600, 1000), (800, 1000), (800, 838)], "back to where it was");
    same!(shutting((100, 500), 38, None).last().unwrap(), &(100, 138), "shut");

    let f = Folder::new("places", vec![note(1, "Milk\\nand the rest", ""), note(2, "two", r#","pinned":true,"collapsedToBar":true,"frame":[[1,2],[3,4]]"#)]);
    for n in 1..=2 { places::forget(&id(n)); }
    let it = Home::hidden(f.1.clone(), g.clone(), Some(false), (980.0, 640.0))?;
    let open = |n: usize| { open_note(it, id(n)); let h = *it.borrow().open_notes().last().unwrap(); (h, window::of(h).unwrap()) };
    let rect = |h: HWND| { let mut r = RECT::default(); unsafe { let _ = GetWindowRect(h, &mut r); } r };
    let still = |w: &std::cell::RefCell<window::NoteWindow>| for _ in 0..100 { window::settle(); if !w.borrow().gliding() { break; } std::thread::sleep(std::time::Duration::from_millis(10)); };
    let (h, w) = open(1);
    unsafe { SetWindowPos(h, None, 120, 90, 500, 400, SWP_NOZORDER)?; }
    w.borrow_mut().command(Command::Pin)?;
    yes!(goby_win32::stack::floats(h), "pinned floats");
    let before = f.1.note(id(1));
    w.borrow_mut().command(Command::Collapse)?;
    still(w);
    let r = rect(h);
    yes!(w.borrow().strip() && (r.left, r.top, r.right) == (120, 90, 620) && (r.bottom - r.top) as f32 / unsafe { GetDpiForWindow(h) } as f32 * 96.0 < 40.0, "a strip at {r:?}");
    let mut inside = RECT::default();
    unsafe { GetClientRect(h, &mut inside)?; }
    same!(inside.bottom, (window::BAR * unsafe { GetDpiForWindow(h) } as f32 / 96.0).round() as i32, "only the bar shows");
    same!(f.1.note(id(1)), before, "the note isn't changed by either");
    // A key opens it, and isn't typed.
    unsafe { SendMessageW(h, WM_KEYDOWN, Some(WPARAM(VK_SPACE.0 as usize)), None); }
    still(w);
    yes!(!w.borrow().strip() && w.borrow().kept.collapsed && rect(h).bottom == 490, "open for now: {:?}", rect(h));
    same!(f.1.note(id(1)), before, "Space typed");
    unsafe { SendMessageW(h, WM_CLOSE, None, None); }
    let kept = places::read(&id(1)).ok_or("nothing kept")?;
    same!((kept.at, kept.pinned, kept.collapsed), (Some((120, 90)), true, true), "kept");
    let (h, w) = open(1);
    w.borrow_mut().command(Command::Collapse)?;
    still(w);
    let r = rect(h);
    yes!(goby_win32::stack::floats(h) && (r.left, r.top, r.right, r.bottom) == (120, 90, 620, 490), "back, and open for good: {r:?}");
    w.borrow_mut().command(Command::Pin)?;
    yes!(!goby_win32::stack::floats(h), "unpinned");
    // Somewhere there's no screen any more.
    unsafe { SendMessageW(h, WM_CLOSE, None, None); }
    places::write(&id(1), &Kept { at: Some((-30000, 50)), ..kept });
    let (h, _) = open(1);
    yes!(rect(h).left > -1000, "off the screen: {:?}", rect(h));
    unsafe { SendMessageW(h, WM_CLOSE, None, None); }
    // The Mac's own are neither followed nor changed.
    let (h, w) = open(2);
    yes!(!w.borrow().kept.pinned && !w.borrow().kept.collapsed, "the Mac's");
    unsafe { SendMessageW(h, WM_CLOSE, None, None); }
    let n: serde_json::Value = serde_json::from_str(&f.1.note(id(2)).unwrap())?;
    yes!(n["pinned"] == true && n["collapsedToBar"] == true && n["frame"][1][0] == 3, "changed: {n}");
    for n in 1..=2 { places::forget(&id(n)); }
    Ok(())
}

/// A note left blank goes when it's closed, and no other does.
fn blank_notes_go(g: &Rc<Gfx>) -> Done {
    let f = Folder::new("blank", vec![note(1, "", ""), note(2, "words", ""), note(3, "￼", &tagged(&["home"]))]);
    let it = Home::hidden(f.1.clone(), g.clone(), Some(false), (980.0, 640.0))?;
    for n in 1..=3 { open_note(it, id(n)); }
    for w in it.borrow().open_notes() { unsafe { SendMessageW(w, WM_CLOSE, None, None); } }
    same!(f.1.ids(), [id(2), id(3)], "what's left");
    Ok(())
}

/// A note's open until it's closed: Goby ending isn't that, and the ones that were open come back as they were.
fn open_notes_come_back(g: &Rc<Gfx>) -> Done {
    use goby_win32::places::{self, Kept};
    let archived = r#","archivedAt":"2026-02-05T00:00:00Z""#;
    let f = Folder::new("back", vec![note(1, "one", ""), note(2, "two", SHUT), note(3, "three", archived), note(4, "", ""), note(5, "five", ""), note(6, "gone", &format!(r#","trashedAt":"{}""#, now()))]);
    places::write(&id(5), &Kept { at: Some((100, 100)), collapsed: true, ..(300.0, 300.0).into() });
    let key = |n: usize, k: &str| serde_json::from_str::<serde_json::Value>(&f.1.note(id(n)).unwrap_or("null".into())).unwrap()[k].clone();
    let start = || Home::hidden(f.1.clone(), g.clone(), Some(false), (980.0, 640.0));
    let close = |it: &std::cell::RefCell<Home>| { let all = it.borrow().open_notes(); for w in all { unsafe { SendMessageW(w, WM_CLOSE, None, None); } } };
    let it = start()?;
    same!(were_open(it), [id(1), id(4), id(5)], "open, the last changed last");
    reopen(it, were_open(it));
    let all = it.borrow().open_notes();
    same!((all.len(), all.iter().filter(|w| window::of(**w).unwrap().borrow().strip()).count()), (3, 1), "windows, and strips");
    open_note(it, id(2)); open_note(it, id(3));
    yes!(key(2, "closed").is_null(), "opened");
    // Goby ends: they're all still open, but the one in the archive is only in the archive; and a blank one stays.
    it.borrow_mut().leaving = true;
    close(it);
    let it = start()?;
    same!(were_open(it), [id(1), id(2), id(4), id(5)], "after Goby ended");
    reopen(it, were_open(it));
    open_note(it, id(3));
    close(it);
    same!((were_open(start()?), f.1.ids().len()), (vec![], 5), "closed, and the blank one gone");
    yes!(key(1, "closed") == true && key(3, "closed").is_null() && key(3, "archivedAt").is_string(), "{:?} {:?}", key(1, "closed"), key(3, "closed"));
    same!(key(1, "modifiedAt"), "2026-02-01T00:00:00Z", "neither changes when it was changed");
    // Out of the archive or the trash, it's listed and not on screen.
    { let mut h = it.borrow_mut(); h.move_to(&[id(3)], Place::Active); h.go(Place::Trash); h.chosen = [id(6)].into(); h.command(Command::PutBack); }
    same!((were_open(start()?), key(3, "archivedAt"), key(6, "trashedAt")), (vec![], serde_json::Value::Null, serde_json::Value::Null), "put back");
    places::forget(&id(5));
    Ok(())
}

/// Storage that won't take a file for a while loses nothing: not what's written then, nor the older chunks it replaces.
fn what_cant_be_saved_is_kept(_: &Rc<Gfx>) -> Done {
    let f = Folder::new("unsaved", vec![]);
    let files = Files::new(f.0.clone());
    let dir = f.0.join("docs/N/shared");
    files.put("docs/N/shared/snapshot/0".into(), b"old".to_vec());
    // A folder where the new file's written first is in its way.
    let way = dir.join("snapshot/.1.tmp");
    std::fs::create_dir_all(&way)?;
    files.put("docs/N/shared/snapshot/1".into(), b"new".to_vec());
    files.remove("docs/N/shared/snapshot/0".into());
    files.put("docs/N/device".into(), b"{}".to_vec());
    yes!(files.unsaved() && std::fs::read(dir.join("snapshot/0"))? == b"old" && !dir.join("snapshot/1").exists(), "the old chunk stays until the new one's there");
    let there: Vec<_> = files.load_prefix("docs/N/".into()).into_iter().map(|s| (s.key, s.data)).collect();
    same!(there, [("docs/N/device".to_string(), b"{}".to_vec()), ("docs/N/shared/snapshot/1".into(), b"new".to_vec())], "read as it will be");
    same!((files.load("docs/N/shared/snapshot/1".into()), files.load("docs/N/shared/snapshot/0".into())), (Some(b"new".to_vec()), None), "one at a time too");
    std::fs::remove_dir(&way)?;
    files.retry();
    yes!(!files.unsaved() && std::fs::read(dir.join("snapshot/1"))? == b"new" && !dir.join("snapshot/0").exists() && f.0.join("docs/N/device").exists(), "saved once it can be, in order");
    // A note whose saving failed as its chunks became a snapshot is whole again.
    let library = NoteLibrary::new(Arc::new(Files::new(f.0.clone())));
    std::fs::remove_dir_all(f.0.join("docs"))?;
    library.load();
    for n in 0..200 { library.save(note(1, &format!("words {n}"), "")); }
    library.ids();
    let again = NoteLibrary::new(Arc::new(Files::new(f.0.clone())));
    same!(again.load().len(), 0, "unreadable notes");
    yes!(again.note(id(1)).unwrap().contains("words 199"), "the last words");
    Ok(())
}

/// A note file from before the library is taken into it whole, and backed up as it was.
fn old_note_files_come_in(_: &Rc<Gfx>) -> Done {
    let f = Folder::new("old", vec![]);
    let (path, file) = (f.0.join(format!("{}.json", id(1))), note(1, "one", r#","kept":{"unknown":true}"#));
    std::fs::write(&path, &file)?;
    for time in ["first", "next"] {
        let library = NoteLibrary::new(Arc::new(Files::new(f.0.clone())));
        same!((library.load().len(), library.ids()), (0, vec![id(1)]), "the {time} time");
        let n: serde_json::Value = serde_json::from_str(&library.note(id(1)).ok_or("no note")?)?;
        same!((&n["text"], &n["kept"]["unknown"]), (&"one".into(), &true.into()), "what it holds, the {time} time");
    }
    yes!(!path.exists() && std::fs::read_to_string(f.0.join("json-backup").join(format!("{}.json", id(1))))? == file, "backed up as it was");
    Ok(())
}

/// Goby.exe itself, on a folder of its own: a second copy hands over to the first, and what's typed is there afterwards,
/// whether it's quit or killed.
fn one_copy_runs_and_saves(_: &Rc<Gfx>) -> Done {
    let f = Folder::new("app", few());
    f.1.ids();
    let exe = std::env::current_exe()?.with_file_name("Goby.exe");
    let start = |what: &str| std::process::Command::new(&exe).arg(what).env("GOBY_NOTES_DIR", &f.0).spawn();
    let windows = |process: u32| { let (mut out, mut last) = (vec![], None); while let Ok(w) = unsafe { FindWindowExW(None, last, w!("GobyNote"), None) } { let mut p = 0; unsafe { GetWindowThreadProcessId(w, Some(&mut p)); } if p == process { out.push(w); } last = Some(w); } out };
    let until = |what: &str, ok: &mut dyn FnMut() -> bool| -> Done { let end = Instant::now() + Duration::from_secs(10); while !ok() { yes!(Instant::now() < end, "never: {what}"); std::thread::sleep(Duration::from_millis(50)); } Ok(()) };
    let kept = |id: &str| { let l = NoteLibrary::new(Arc::new(Files::new(f.0.clone()))); l.load(); (l.ids().len(), l.note(id.into()).unwrap_or_default()) };
    let mut one = start(&id(4))?;
    let done = (|| -> Done {
        until("a note's window", &mut || windows(one.id()).len() == 1)?;
        let mut two = start("new")?;
        until("the second copy ends", &mut || two.try_wait().is_ok_and(|e| e.is_some()))?;
        yes!(two.wait()?.success(), "the second copy failed");
        until("the new note's window is the first copy's", &mut || windows(one.id()).len() == 2)?;
        start(&id(4))?.wait()?;
        std::thread::sleep(Duration::from_millis(300));
        same!(windows(one.id()).len(), 2, "windows, with the same note asked for again");
        for w in windows(one.id()) { for c in "zq ".encode_utf16() { unsafe { PostMessageW(Some(w), WM_CHAR, WPARAM(c as usize), LPARAM(1))?; } } }
        std::thread::sleep(Duration::from_millis(700));
        Ok(())
    })();
    one.kill()?; one.wait()?;
    done?;
    let (count, text) = kept(&id(4));
    same!(count, 7, "notes, with the new one");
    yes!(text.contains("zq "), "typed, then killed: {text}");
    // `quit` with none running starts none; with one, it quits as the menu by the clock does.
    let mut none = start("quit")?;
    let ended = until("nothing to quit", &mut || none.try_wait().is_ok_and(|e| e.is_some()));
    let _ = none.kill();
    ended?;
    let mut one = start(&id(1))?;
    let done = (|| -> Done {
        until("a note's window, and the two that were open", &mut || windows(one.id()).len() == 3)?;
        std::thread::sleep(Duration::from_millis(300));
        for w in windows(one.id()) { for c in "bye ".encode_utf16() { unsafe { PostMessageW(Some(w), WM_CHAR, WPARAM(c as usize), LPARAM(1))?; } } }
        start("quit")?.wait()?;
        until("it quits", &mut || one.try_wait().is_ok_and(|e| e.is_some()))
    })();
    let _ = one.kill();
    done?;
    yes!(kept(&id(1)).1.contains("bye "), "typed, then quit");
    // What was open comes back, with All Notes if it was: after it's closed by hand, not until there's nothing else.
    // (Asked by its style: over SSH there's no desktop on screen, and Windows calls no window visible.)
    let home = |process: u32| { let mut last = None; while let Ok(w) = unsafe { FindWindowExW(None, last, w!("GobyHome"), None) } { let mut p = 0; unsafe { GetWindowThreadProcessId(w, Some(&mut p)); } if p == process { return (unsafe { GetWindowLongPtrW(w, GWL_STYLE) } as u32 & WS_VISIBLE.0 != 0).then_some(w); } last = Some(w); } None };
    for (notes, all_notes, close) in [(3, true, 1), (2, false, 2), (0, true, 0)] {
        let mut one = start("")?;
        let done = (|| -> Done {
            let mut saw = (0, false);
            until(&format!("{notes} notes back"), &mut || { saw = (windows(one.id()).len(), home(one.id()).is_some()); saw == (notes, all_notes) }).map_err(|e| format!("{e}: {saw:?}"))?;
            std::thread::sleep(Duration::from_millis(300));
            same!((windows(one.id()).len(), home(one.id()).is_some()), (notes, all_notes), "back");
            for w in windows(one.id()).into_iter().take(close).chain(home(one.id())) { unsafe { PostMessageW(Some(w), WM_CLOSE, WPARAM(0), LPARAM(0))?; } }
            until("they close", &mut || windows(one.id()).len() == notes - close && home(one.id()).is_none())?;
            start("quit")?.wait()?;
            until("it quits", &mut || one.try_wait().is_ok_and(|e| e.is_some()))
        })();
        let _ = one.kill();
        done?;
    }
    Ok(())
}

fn wait(ms: u64) { let until = Instant::now() + Duration::from_millis(ms); while Instant::now() < until { window::settle(); std::thread::sleep(Duration::from_millis(5)); } }
fn key(key: VIRTUAL_KEY, up: bool) -> INPUT {
    let far = if matches!(key.0, 0x21..=0x2E | 0x5B) { 1 } else { 0 };
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: key, dwFlags: KEYBD_EVENT_FLAGS(far | if up { 2 } else { 0 }), ..Default::default() } } }
}
/// The window's part of the screen, as it's seen, Mica and menus included.
fn seen(g: &Gfx, handle: HWND, path: &str) -> std::result::Result<(Vec<u8>, i32, POINT), Box<dyn std::error::Error>> {
    unsafe {
        let mut r = RECT::default();
        windows::Win32::Graphics::Dwm::DwmGetWindowAttribute(handle, windows::Win32::Graphics::Dwm::DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as _, size_of::<RECT>() as u32)?;
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        let screen = GetDC(None);
        let (dc, bitmap) = (CreateCompatibleDC(Some(screen)), CreateCompatibleBitmap(screen, w, h));
        let was = SelectObject(dc, bitmap.into());
        let done = BitBlt(dc, 0, 0, w, h, Some(screen), r.left, r.top, SRCCOPY);
        SelectObject(dc, was);
        let made = g.wic.CreateBitmapFromHBITMAP(bitmap, HPALETTE::default(), WICBitmapIgnoreAlpha);
        let _ = DeleteObject(bitmap.into()); let _ = DeleteDC(dc); ReleaseDC(None, screen);
        done?;
        let made = made?;
        save(g, &made, path)?;
        let mut bytes = vec![0u8; (w * h * 4) as usize];
        made.CopyPixels(std::ptr::null(), w as u32 * 4, &mut bytes)?;
        Ok((bytes, w, POINT { x: r.left, y: r.top }))
    }
}

#[path = "../checks_ime.rs"]
mod ime;

/// Notes that were open come back: a strip is still one, and the last of the others is in front.
fn live_back(g: &Rc<Gfx>) -> std::result::Result<(String, String), Box<dyn std::error::Error>> {
    use goby_win32::places::{self, Kept};
    let f = Folder::new("live-back", vec![note(1, "one", ""), note(2, "two", ""), note(3, "three", "")]);
    for n in 1..=3 { places::write(&id(n), &Kept { at: Some((100 + 330 * n as i32, 120)), collapsed: n != 2, ..(300.0, 300.0).into() }); }
    let it = Home::hidden(f.1.clone(), g.clone(), Some(false), (980.0, 640.0))?;
    reopen(it, were_open(it));
    wait(900);
    let all = it.borrow().open_notes();
    let of = |w: &HWND| { let w = window::of(*w).unwrap().borrow(); (w.name.clone(), w.strip()) };
    let mut strips: Vec<_> = all.iter().map(of).collect();
    strips.sort();
    let got = format!("{strips:?}, in front: {:?}", all.iter().find(|w| **w == unsafe { GetForegroundWindow() }).map(of));
    for w in all { unsafe { SendMessageW(w, WM_CLOSE, None, None); } }
    for n in 1..=3 { places::forget(&id(n)); }
    Ok((got, r#"[("one", true), ("three", true), ("two", false)], in front: Some(("two", false))"#.into()))
}

fn live(g: &Rc<Gfx>, log: &str, ime: bool, out: &mut Vec<String>) -> Done {
    let f = Folder::new("live", samples::notes(40));
    let it = Home::open(f.1.clone(), g.clone(), Some(false), (980.0, 640.0))?;
    let handle = it.borrow().handle;
    // (Windows lets a program come to the front only once it's had input.)
    unsafe { SendInput(&[INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dwFlags: MOUSEEVENTF_LEFTUP, ..Default::default() } } }], size_of::<INPUT>() as i32); }
    unsafe { let _ = SetWindowPos(handle, Some(HWND_TOPMOST), 60, 40, 0, 0, SWP_NOSIZE); let _ = SetForegroundWindow(handle); }
    wait(600);
    let mine = || { let mut p = 0; unsafe { GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut p)); } p == std::process::id() };
    // Only ever into this check's own windows.
    let send = |all: &[INPUT]| -> Done { yes!(mine(), "another program's window is in front"); yes!(unsafe { SendInput(all, size_of::<INPUT>() as i32) } == all.len() as u32, "Windows took no input"); Ok(()) };
    let chord = |keys: &[VIRTUAL_KEY]| -> Done { send(&keys.iter().map(|k| key(*k, false)).chain(keys.iter().rev().map(|k| key(*k, true))).collect::<Vec<_>>())?; wait(60); Ok(()) };
    let said = std::cell::RefCell::new(out);
    let check = |what: &str, got: String, wanted: &str| said.borrow_mut().push(if got == wanted { format!("ok    {what}: {got}") } else { format!("FAIL  {what}: {got}, wanted {wanted}") });
    let png = |name: &str| format!("{}-{name}.png", log.trim_end_matches(".txt"));
    let result = (|| -> Done {
        seen(g, handle, &png("list-light"))?;

        if ime {
            chord(&[VK_CONTROL, VK_F])?;
            for (name, method, typed, whole) in [("Japanese", ime::JAPANESE, "NIHONGO", "日本語"), ("Pinyin", ime::PINYIN, "NIHAO", "你好"), ("Bopomofo", ime::BOPOMOFO, "SU3CL3", "你好")] {
                ime::in_language(method, handle, &mut || {
                    // The first time, Windows is still loading it.
                    for first in [true, false] {
                        for k in typed.bytes() { chord(&[VIRTUAL_KEY(k as u16)])?; }
                        wait(if first { 1200 } else { 300 });
                        if first { for _ in 0..4 { chord(&[VK_ESCAPE])?; wait(200); } chord(&[VK_CONTROL, VK_F])?; chord(&[VK_CONTROL, VK_A])?; chord(&[VK_BACK])?; }
                    }
                    if name != "Bopomofo" { chord(&[VK_SPACE])?; wait(300); }
                    if name != "Pinyin" { chord(&[VK_RETURN])?; wait(300); }
                    check(&format!("{name} in the search box"), it.borrow().query.clone(), whole);
                    chord(&[VK_CONTROL, VK_A])?; chord(&[VK_BACK])
                }, wait)?;
            }
            return Ok(());
        }

        // The search box.
        chord(&[VK_CONTROL, VK_F])?;
        for k in [VK_K, VK_E, VK_X, VK_BACK, VK_T, VK_T] { chord(&[k])?; }
        check("typing in the search box", format!("{:?}, {} shown", it.borrow().query, it.borrow().shown.len()), "\"kett\", 4 shown");
        chord(&[VK_CONTROL, VK_A])?; chord(&[VK_CONTROL, VK_X])?;
        check("Ctrl+A and Ctrl+X in it", format!("{:?}", it.borrow().query), "\"\"");
        chord(&[VK_CONTROL, VK_V])?;
        check("Ctrl+V", format!("{:?}", it.borrow().query), "\"kett\"");
        chord(&[VK_CONTROL, VK_Z])?;
        check("Ctrl+Z", format!("{:?}", it.borrow().query), "\"\"");
        unsafe {
            let was = GetKeyboardLayout(0);
            let mut had = vec![HKL::default(); GetKeyboardLayoutList(None) as usize];
            GetKeyboardLayoutList(Some(&mut had));
            let dead = LoadKeyboardLayoutW(w!("00020409"), KLF_ACTIVATE)?;
            wait(200);
            let done = (|| -> Done { for k in [VK_C, VK_A, VK_F, VK_OEM_7, VK_E, VK_OEM_3, VK_BACK, VK_OEM_3, VK_SPACE] { chord(&[k])?; } Ok(()) })();
            let _ = ActivateKeyboardLayout(was, ACTIVATE_KEYBOARD_LAYOUT_FLAGS(0));
            if !had.contains(&dead) { let _ = UnloadKeyboardLayout(dead); }
            done?;
        }
        check("dead keys", format!("{:?}", it.borrow().query), "\"café`\"");
        chord(&[VK_ESCAPE])?;

        // The menu, by keyboard: its fourth row stars.
        chord(&[VK_HOME])?; chord(&[VK_DOWN])?; chord(&[VK_DOWN])?; chord(&[VK_DOWN])?;
        let first = it.borrow().lead.clone().ok_or("a note has the focus")?;
        let was = it.borrow().item(&first).unwrap().starred;
        // (The menu has its own loop until it's done with, so the keys for it come from another thread.)
        let typing = std::thread::spawn(|| { std::thread::sleep(Duration::from_millis(500)); let up = unsafe { FindWindowW(w!("#32768"), None).is_ok() };
            for k in if up { &[VK_DOWN, VK_DOWN, VK_DOWN, VK_DOWN, VK_RETURN][..] } else { &[] } { unsafe { SendInput(&[key(*k, false), key(*k, true)], size_of::<INPUT>() as i32); } std::thread::sleep(Duration::from_millis(60)); } up });
        chord(&[VK_SHIFT, VK_F10])?;
        while !typing.is_finished() { wait(20); }
        check("Shift+F10's menu stars it", format!("{}, {}", typing.join().unwrap_or(false), it.borrow().item(&first).unwrap().starred != was), "true, true");
        wait(200);

        // The mouse: a note onto the archive.
        let at = |part: &Part| { let h = it.borrow(); let (x, y) = middle(h.place_of(part).unwrap()); let mut p = POINT { x: (x * h.scale) as i32, y: (y * h.scale) as i32 }; unsafe { let _ = ClientToScreen(handle, &mut p); } p };
        let mouse = |p: POINT, flags: MOUSE_EVENT_FLAGS| -> Done {
            unsafe { SetCursorPos(p.x, p.y)?; }
            wait(60);
            yes!(unsafe { WindowFromPoint(p) } == handle, "something's over the window");
            if flags.0 != 0 { send(&[INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dwFlags: flags, ..Default::default() } } }])?; }
            wait(60);
            Ok(())
        };
        let mut had = POINT::default();
        unsafe { GetCursorPos(&mut had)?; }
        let (note, archive) = (Part::Note(it.borrow().shown[4].clone()), Part::Place(Place::Archive));
        let before = it.borrow().count(Place::Archive);
        mouse(at(&note), MOUSEEVENTF_LEFTDOWN)?;
        mouse(POINT { x: at(&note).x - 80, ..at(&note) }, Default::default())?;
        mouse(at(&archive), Default::default())?;
        seen(g, handle, &png("dragging"))?;
        send(&[INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dwFlags: MOUSEEVENTF_LEFTUP, ..Default::default() } } }])?;
        wait(100);
        check("a note dragged onto the archive", (it.borrow().count(Place::Archive) - before).to_string(), "1");

        // Opened, typed in and closed.
        let id = it.borrow().shown[5].clone();
        mouse(at(&Part::Note(id.clone())), MOUSEEVENTF_LEFTDOWN)?;
        for flags in [MOUSEEVENTF_LEFTUP, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP] { send(&[INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dwFlags: flags, ..Default::default() } } }])?; }
        wait(700);
        unsafe { SetCursorPos(had.x, had.y)?; }
        let front = unsafe { GetForegroundWindow() };
        yes!(front != handle && mine(), "the note's window is in front");
        unsafe { SetWindowPos(front, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE)?; }
        chord(&[VK_CONTROL, VK_HOME])?;
        for k in [VK_Z, VK_Q, VK_J] { chord(&[k])?; }
        wait(1300);
        let title = |id: &str| { let h = it.borrow(); let i = h.item(id).unwrap().clone(); i.title.unwrap_or(i.preview).to_lowercase().chars().take(3).collect::<String>() };
        check("typing in it shows here as it's typed", title(&id), "zqj");
        chord(&[VK_CONTROL, VK_W])?;
        wait(400);
        unsafe { let _ = SetForegroundWindow(handle); }
        wait(200);
        check("closed, it's the last changed", format!("{}", { let h = it.borrow(); let stars = h.shown.iter().filter(|s| h.item(s).unwrap().starred).count(); h.shown.iter().position(|s| *s == id) == Some(if h.item(&id).unwrap().starred { 0 } else { stars }) }), "true");

        // What a screen reader finds, chooses and is told, asked from another thread as one would.
        let window = handle.0 as isize;
        let reader = std::thread::spawn(move || -> Result<String> { unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            let a: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_ALL)?;
            let top = a.ElementFromHandle(HWND(window as _))?;
            let of = |kind: UIA_CONTROLTYPE_ID| a.CreatePropertyCondition(UIA_ControlTypePropertyId, &kind.0.into());
            let list = top.FindFirst(TreeScope_Descendants, &of(UIA_ListControlTypeId)?)?;
            let notes = list.FindAll(TreeScope_Children, &of(UIA_ListItemControlTypeId)?)?;
            let side = top.FindAll(TreeScope_Children, &of(UIA_ListItemControlTypeId)?)?;
            let buttons = top.FindAll(TreeScope_Children, &of(UIA_ButtonControlTypeId)?)?;
            let has = a.CreatePropertyCondition(UIA_IsTextPatternAvailablePropertyId, &true.into())?;
            let search = top.FindFirst(TreeScope_Descendants, &has).is_ok();
            let mut names = vec![];
            for n in 0..buttons.Length()? { names.push(buttons.GetElement(n)?.CurrentName()?.to_string()); }
            let second = notes.GetElement(1)?;
            let pattern: IUIAutomationSelectionItemPattern = second.GetCurrentPatternAs(UIA_SelectionItemPatternId)?;
            pattern.Select()?;
            second.SetFocus()?;
            std::thread::sleep(Duration::from_millis(200));
            let focused = a.GetFocusedElement()?;
            Ok(format!("{} notes, {} in the sidebar, {}, search {search}, chosen {}, focused {}, unnamed {}", notes.Length()?, side.Length()?, names.join("/"), pattern.CurrentIsSelected()?.as_bool(), a.CompareElements(&focused, &second)?.as_bool(),
                (0..notes.Length()?).filter(|n| notes.GetElement(*n).and_then(|e| e.CurrentName()).is_ok_and(|n| n.is_empty())).count()))
        } });
        while !reader.is_finished() { wait(20); }
        let (notes, side) = { let h = it.borrow(); (h.shown.len(), 3 + h.tags.len()) };
        check("a screen reader", match reader.join().map_err(|_| "panicked")? { Ok(s) => s, Err(e) => e.to_string() }, &format!("{notes} notes, {side} in the sidebar, Sort tags/Sort/Show as a grid/New Note/Settings, search true, chosen true, focused true, unnamed 0"));

        // A note's window, as it's seen: each line has its text where RichEdit says it is.
        let (ed, bound) = goby_core::editor::ffi::Bound::open(&f.1, "7B1D0C52-3E0A-4C55-9A53-0F2C5E6D7A10".into(), prefs::editor())?;
        let w = window::NoteWindow::open(ed, Some(bound), g.clone(), Some(false), (460.0, 640.0))?;
        let n = w.borrow().handle;
        unsafe { let _ = SetWindowPos(n, Some(HWND_TOPMOST), 200, 60, 0, 0, SWP_NOSIZE); }
        for name in ["note", "note-end"] {
            if name == "note-end" { let v = &mut w.borrow_mut().view; let end = v.ed.content.text.len(); v.select(end, end)?; v.send(windows::Win32::UI::Controls::EM_SCROLLCARET, 0, 0); }
            wait(500);
            let (bytes, width, corner) = seen(g, n, &png(name))?;
            let (w, mut lines, mut lost) = (w.borrow(), 0, vec![]);
            let (v, scale) = (&w.view, unsafe { GetDpiForWindow(n) } as f32 / 96.0);
            let mut at = POINT::default();
            unsafe { let _ = ClientToScreen(n, &mut at); }
            for k in 0..v.ed.content.line_count() {
                let start = v.ed.content.content_start(k);
                let Some((x, y)) = v.point(start) else { continue };
                if v.is_hidden(k) || y < 60.0 || y > 610.0 || v.ed.content.text.get(start).is_none_or(|c| matches!(c, 10 | 0xFFFC)) { continue; }
                lines += 1;
                let px = |v: f32, by: i32| (v * scale) as i32 + by;
                let ink = (px(y - 9.0, at.y - corner.y)..px(y, at.y - corner.y)).any(|y| (px(x, at.x - corner.x)..px(x + 12.0, at.x - corner.x)).any(|x| bytes[((y * width + x) * 4 + 1) as usize] < 160));
                if !ink { lost.push(k); }
            }
            check(&format!("the {name}'s text is where it's said to be"), format!("{}, without: {lost:?}", lines > 5), "true, without: []");
        }
        unsafe { DestroyWindow(n)?; let _ = SetForegroundWindow(handle); }
        wait(200);
        check("the grid's cards, at the screen's own scale", match cards(g, handle) { Ok(()) => "right".into(), Err(e) => e.to_string() }, "right");

        let (got, wanted) = live_back(g)?;
        check("notes come back as they were", got, &wanted);
        unsafe { let _ = SetForegroundWindow(handle); }
        wait(200);

        // A tag renamed with real keys, into the box over the window; then Esc, and a click on Cancel.
        let first = it.borrow().tags[0].0.clone();
        it.borrow_mut().ask_for(Asking::Rename(first.clone()))?;
        wait(200);
        seen(g, handle, &png("rename"))?;
        for k in [VK_Q, VK_Z] { chord(&[k])?; }
        chord(&[VK_RETURN])?;
        wait(200);
        let named = |t: &str| it.borrow().tags.iter().any(|x| x.0 == t);
        check("a tag renamed by typing", format!("{} {} {}", it.borrow().prompt.is_some(), named(&first), named("qz")), "false false true");
        for by_mouse in [false, true] {
            it.borrow_mut().ask_for(Asking::Rename("qz".into()))?;
            chord(&[VK_X])?;
            if by_mouse { let no = at(&Part::No); mouse(no, MOUSEEVENTF_LEFTDOWN)?; mouse(no, MOUSEEVENTF_LEFTUP)?; } else { chord(&[VK_ESCAPE])?; }
            wait(200);
            check("and not, cancelled", format!("{} {}", it.borrow().prompt.is_some(), named("qz")), "false true");
        }

        // The grid, by its button; then in the dark, with a menu open.
        it.borrow_mut().invoke(&Part::Layout);
        wait(700);
        seen(g, handle, &png("grid-light"))?;
        Ok(())
    })();
    unsafe { let _ = SetWindowPos(handle, Some(HWND_NOTOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE); }
    result?;
    let dark = Home::open(f.1.clone(), g.clone(), Some(true), (980.0, 640.0))?;
    let other = dark.borrow().handle;
    let photo = (|| -> Done {
        unsafe { let _ = SetWindowPos(other, Some(HWND_TOPMOST), 60, 40, 0, 0, SWP_NOSIZE); let _ = SetForegroundWindow(other); }
        wait(600);
        chord(&[VK_HOME])?; chord(&[VK_DOWN])?;
        let (window, path) = (other.0 as isize, png("menu-dark"));
        let looking = std::thread::spawn(move || -> std::result::Result<(), String> {
            std::thread::sleep(Duration::from_millis(700));
            let done = (|| -> Done { unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()?; } seen(&Gfx::new()?, HWND(window as _), &path).map(|_| ()) })().map_err(|e| e.to_string());
            unsafe { SendInput(&[key(VK_ESCAPE, false), key(VK_ESCAPE, true)], size_of::<INPUT>() as i32); }
            done
        });
        chord(&[VK_SHIFT, VK_F10])?;
        while !looking.is_finished() { wait(20); }
        looking.join().map_err(|_| "panicked")??;
        dark.borrow_mut().invoke(&Part::Layout);
        wait(700);
        seen(g, other, &png("grid-dark")).map(|_| ())
    })();
    unsafe { DestroyWindow(other)?; DestroyWindow(handle)?; }
    photo
}

fn main() -> Done {
    let g = window::start()?;
    let args: Vec<String> = std::env::args().skip(1).collect();
    // The checks' own windows' places, not the app's.
    let tidy = || unsafe { let _ = windows::Win32::System::Registry::RegDeleteTreeW(windows::Win32::System::Registry::HKEY_CURRENT_USER, w!(r"Software\Goby-checks")); };
    tidy();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["shots", dir] => return shots(&g, dir),
        [what @ ("live" | "ime" | "perf"), log] => {
            let mut out = vec![];
            if let Err(e) = if what == "perf" { perf(&g, &mut out) } else { live(&g, log, what == "ime", &mut out) } { out.push(format!("FAIL  {e}")); }
            let failed = out.iter().filter(|l| l.starts_with("FAIL")).count();
            out.push(if failed == 0 { "All passed.".into() } else { format!("{failed} failed.") });
            tidy();
            std::fs::write(format!("{log}.tmp"), out.join("\r\n"))?;
            std::fs::rename(format!("{log}.tmp"), log)?;
            return Ok(());
        }
        _ => {}
    }
    let checks: &[(&str, fn(&Rc<Gfx>) -> Done)] = &[
        ("starred_come_first_then_the_newest", starred_come_first_then_the_newest), ("tags_and_search_narrow", tags_and_search_narrow), ("the_search_box_edits", the_search_box_edits), ("tags_go_in_order", tags_go_in_order), ("a_tag_changes_in_every_note", a_tag_changes_in_every_note), ("stamps_colors_and_the_trash", stamps_colors_and_the_trash), ("all_notes_looks_as_it_was", all_notes_looks_as_it_was),
        ("notes_are_chosen_as_in_explorer", notes_are_chosen_as_in_explorer), ("everything_has_the_keyboard", everything_has_the_keyboard), ("notes_change_state_and_keep_it", notes_change_state_and_keep_it),
        ("a_new_note_is_made_and_opened", a_new_note_is_made_and_opened), ("cards_look_like_their_notes", cards_look_like_their_notes), ("anything_done_agrees_with_the_library", anything_done_agrees_with_the_library), ("the_bar_changes_the_note", the_bar_changes_the_note), ("the_caret_rests_while_typing", the_caret_rests_while_typing), ("a_click_closes_a_menu", a_click_closes_a_menu), ("windows_are_kept", windows_are_kept), ("blank_notes_go", blank_notes_go), ("open_notes_come_back", open_notes_come_back), ("what_cant_be_saved_is_kept", what_cant_be_saved_is_kept), ("old_note_files_come_in", old_note_files_come_in), ("one_copy_runs_and_saves", one_copy_runs_and_saves),
    ];
    let mut failed = 0;
    let only = args.first().map_or("", |a| a);
    for (name, check) in checks.iter().filter(|c| c.0.contains(only)) {
        match check(&g) { Ok(()) => println!("ok    {name}"), Err(e) => { failed += 1; println!("FAIL  {name}: {e}"); } }
    }
    tidy();
    println!("{}", if failed == 0 { "All passed.".into() } else { format!("{failed} failed.") });
    if failed > 0 { std::process::exit(1); }
    Ok(())
}
