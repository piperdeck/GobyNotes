//! The trial's checks (apps/windows/trial/README.md).
//!   checks [NAME]     the checks, or the ones with NAME in their name
//!   checks perf LOG   a keystroke's time in long notes, in a window (needs a desktop)
//!   checks live LOG   real key presses, dead keys and snapping (needs a desktop: takes the keyboard for some seconds)
//!   checks ime LOG    typing in Japanese and Chinese (needs a desktop, and those languages among the account's)
//!   checks shots DIR  pictures of trial/note.json, light and dark
use goby_core::editor::ffi::Bound;
use goby_core::editor::{Editor, Input, content::Content};
use goby_core::library::NoteLibrary;
use goby_win32::{table::Hit, draw::*, files::Files, prefs, view::*, window};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Controls::EM_SCROLLCARET;
use windows::Win32::UI::Controls::RichEdit::*;
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[path = "../checks_ime.rs"]
mod ime;
use ime::*;

type Done = Result<(), Box<dyn std::error::Error>>;
const ID: &str = "6F9619FF-8B86-D011-B42D-00C04FC964FF";
const NONE: Mods = Mods { ctrl: false, shift: false, alt: false };
const CTRL: Mods = Mods { ctrl: true, ..NONE };
const SHIFT: Mods = Mods { shift: true, ..NONE };
const ALT: Mods = Mods { alt: true, ..NONE };
const BOTH: Mods = Mods { ctrl: true, shift: true, alt: false };

fn note(text: &str, extra: &str) -> String { format!(r#"{{"id":"{ID}","formatVersion":2,"text":"{text}"{extra}}}"#) }
fn trial() -> String { include_str!("../../trial/note.json").into() }
fn editor(file: &str) -> Editor { Editor::new(Content::from_note(goby_core::note::load(file).map_err(|e| e.0).unwrap()), prefs::editor()) }
fn view(gfx: &Rc<Gfx>, file: &str, width: i32, height: i32, scale: f32, dark: bool) -> windows::core::Result<View> {
    let ed = editor(file);
    let look = window::look(&ed, dark);
    let mut v = View::new(ed, None, gfx.clone(), look, scale, HWND::default(), window::text_area((width as f32 * scale) as i32, (height as f32 * scale) as i32, scale))?;
    v.focus_all(true)?;
    v.place_checklists()?;
    Ok(v)
}
macro_rules! same { ($got:expr, $wanted:expr, $($what:tt)+) => { match (&$got, &$wanted) { (got, wanted) => if got != wanted { return Err(format!("{}: got {got:?}, wanted {wanted:?}", format!($($what)+)).into()); } } } }
macro_rules! yes { ($ok:expr, $($what:tt)+) => { if !$ok { return Err(format!($($what)+).into()); } } }

fn text(v: &View) -> String { String::from_utf16_lossy(&v.text().unwrap()) }
fn typed(v: &mut View, text: &str) -> Done { for c in text.chars() { v.typed(&c.to_string())?; } Ok(()) }
fn press(v: &mut View, key: VIRTUAL_KEY, m: &Mods) -> Done { yes!(v.key(key, m)?, "{key:?} is Goby's"); Ok(()) }
fn caret(v: &View) -> usize { v.ends().1 }

/// RichEdit shows what the core holds: its text, and every character's and line's looks.
fn agree(v: &View) -> Done {
    let c = &v.ed.content;
    same!(text(v), String::from_utf16_lossy(&c.text), "text");
    unsafe {
        for k in 0..c.line_count() {
            let r = v.doc.Range2(c.start(k) as i32, c.start(k) as i32)?;
            // The last line a fold hides takes after the folded one.
            let like = v.folds.iter().find(|f| c.line_of(f.1) == k).map_or(k, |f| c.line_of(f.0));
            same!((r.GetPara()?.GetLeftIndent()? / 0.75).round(), left((c.indent(like), c.lines[like].has_marker(), false)), "line {k}'s indent");
            for (a, b, face) in v.runs(k) {
                // (Past the end is RichEdit's own last character.)
                if a >= c.text.len() { continue; }
                // Hidden and shown in one run only where a fold starts or ends.
                for (a, b) in cut(a, b.min(c.text.len()), &v.folds) {
                    let f = v.doc.Range2(a as i32, b as i32)?.GetFont2()?;
                    let on = |v: i32| match v { -1 => Some(true), 0 => Some(false), _ => None };
                    let hidden = face.hidden || v.folds.iter().any(|f| a >= f.0 && b <= f.1);
                    same!((on(f.GetBold()?), on(f.GetItalic()?), on(f.GetStrikeThrough()?), on(f.GetHidden()?)), (Some(face.bold), Some(face.italic), Some(face.strike), Some(hidden)), "{a} to {b}'s looks (line {k})");
                    same!(f.GetBackColor()?, face.back.map_or(tomAutoColor.0, |c| bgr(c) as i32), "{a} to {b}'s highlight");
                    yes!((f.GetSize()? - v.look.at(face.level) * 0.75).abs() < 0.6, "{a} to {b}'s size is {}", f.GetSize()?);
                }
            }
        }
    }
    Ok(())
}
fn cut(a: usize, b: usize, folds: &[(usize, usize)]) -> Vec<(usize, usize)> {
    let mut at: Vec<usize> = folds.iter().flat_map(|f| [f.0, f.1]).filter(|p| *p > a && *p < b).chain([a, b]).collect();
    at.sort();
    at.windows(2).map(|w| (w[0], w[1])).filter(|w| w.0 < w.1).collect()
}

// MARK: The checks

fn a_librarys_note_keeps_whats_typed(_: &Rc<Gfx>) -> Done {
    let gfx = Rc::new(Gfx::new()?);
    let folder = std::env::temp_dir().join(format!("goby-check-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    std::fs::write(folder.join(format!("{ID}.json")), note("one", r#","mystery":{"kept":[1,2.5]}"#))?;
    let library = NoteLibrary::new(Arc::new(Files::new(folder.clone())));
    library.load();
    let (ed, bound) = Bound::open(&library, ID.into(), prefs::editor())?;
    let look = window::look(&ed, false);
    let mut v = View::new(ed, Some(bound), gfx, look, 1.0, HWND::default(), window::text_area(460, 640, 1.0))?;
    v.select(3, 3)?;
    typed(&mut v, " two")?;
    library.ids();
    drop(v);
    let again = NoteLibrary::new(Arc::new(Files::new(folder.clone())));
    again.load();
    let kept: serde_json::Value = serde_json::from_str(&again.note(ID.into()).ok_or("no note")?)?;
    std::fs::remove_dir_all(&folder)?;
    same!(kept["text"], "one two", "text");
    same!(kept["mystery"].to_string(), r#"{"kept":[1,2.5]}"#, "an unknown key");
    Ok(())
}

fn typing_goes_through_the_core(g: &Rc<Gfx>) -> Done {
    let v = &mut view(g, &note("", ""), 460, 640, 1.0, false)?;
    typed(v, "- milk")?;
    press(v, VK_RETURN, &NONE)?;
    typed(v, "eggs")?;
    same!(text(v), "milk\neggs", "text");
    same!((v.ed.content.lines[0].name(), v.ed.content.lines[1].name(), caret(v)), ("bullet", "bullet", 9), "styles and caret");
    agree(v)?;
    press(v, VK_TAB, &NONE)?;
    press(v, VK_RETURN, &SHIFT)?;
    typed(v, "x")?;
    same!(text(v), "milk\n\teggs\u{2028}x", "text");
    press(v, VK_UP, &ALT)?;
    same!(text(v), "\teggs\u{2028}x\nmilk", "moved up");
    agree(v)
}

fn undo_and_redo_are_the_cores(g: &Rc<Gfx>) -> Done {
    let v = &mut view(g, &note("", ""), 460, 640, 1.0, false)?;
    typed(v, "# Title")?;
    same!(v.ed.content.lines[0].name(), "heading", "style");
    press(v, VK_Z, &CTRL)?;
    same!(text(v), "", "undone");
    press(v, VK_Z, &CTRL)?;
    same!((text(v).as_str(), v.ed.content.lines[0].name(), caret(v)), ("# ", "body", 2), "undone again");
    agree(v)?;
    while v.ed.can_undo() { press(v, VK_Z, &CTRL)?; }
    same!(text(v), "", "all undone");
    while v.ed.can_redo() { press(v, VK_Y, &CTRL)?; }
    same!((text(v).as_str(), caret(v)), ("Title", 5), "all redone");
    agree(v)
}

fn formatting_is_drawn(g: &Rc<Gfx>) -> Done {
    let v = &mut view(g, &note(r"Big\nbold text", r#","bold":[[4,4]],"styles":[{"line":0,"style":"heading","level":1}]"#), 460, 640, 1.0, false)?;
    agree(v)?;
    v.select(4, 13)?;
    press(v, VK_I, &CTRL)?;
    same!((v.selected().location, v.selected().length), (4, 9), "selection");
    same!(v.runs(1).iter().map(|r| (r.0, r.1, r.2.bold, r.2.italic)).collect::<Vec<_>>(), vec![(4, 8, true, true), (8, 13, false, true), (13, 14, false, false)], "runs");
    agree(v)
}

fn wrapped_lines_hang_under_their_text(g: &Rc<Gfx>) -> Done {
    let words = "words enough to wrap onto a second line and then a third in a window as narrow as this one is";
    let file = note(&format!(r"{words}\n{words}\n\t{words}\n\t\t{words}\n{words}"),
        r#","styles":[{"line":1,"style":"bullet"},{"line":2,"style":"numbered"},{"line":3,"style":"checklist","checked":false},{"line":4,"style":"quote"}]"#);
    for scale in [1.0, 1.5, 2.0] {
        let v = view(g, &file, 320, 900, scale, false)?;
        for (k, wanted) in [0.0, 26.0, 50.0, 74.0, 26.0].into_iter().enumerate() {
            let c = &v.ed.content;
            let points: Vec<_> = (c.content_start(k)..c.end(k)).filter_map(|at| v.point(at)).collect();
            let mut rows = vec![points[0]];
            for p in points { if p.1 > rows.last().unwrap().1 + 3.0 { rows.push(p); } }
            yes!(rows.len() >= 2, "line {k} wraps");
            for (x, _) in rows { yes!((x - MARGIN - wanted).abs() <= 1.0, "line {k} at {scale}: a row starts at {}, not {wanted}", x - MARGIN); }
        }
    }
    Ok(())
}

fn a_new_width_moves_everything(g: &Rc<Gfx>) -> Done {
    let places = |v: &View| (0..12).map(|k| v.point(v.ed.content.content_start(k)).map(|p| p.1 as i32)).collect::<Vec<_>>();
    let mut v = view(g, &trial(), 230, 320, 2.0, false)?;
    v.place(window::text_area(920, 1280, 2.0))?;
    same!(places(&v), places(&view(g, &trial(), 460, 640, 2.0, false)?), "the lines, before it's drawn again");
    Ok(())
}
fn empty_items_have_their_marker_and_size(g: &Rc<Gfx>) -> Done {
    let v = &mut view(g, &note(r"\n\n\t\n", r#","styles":[{"line":0,"style":"heading","level":1},{"line":1,"style":"bullet"},{"line":2,"style":"bullet"}]"#), 460, 640, 1.0, false)?;
    let y = |at| v.point(at).unwrap().1;
    yes!(y(1) - 0.0 > 1.5 * (y(4) - y(3)), "an empty heading keeps its height");
    for (at, x) in [(1, 26.0), (3, 50.0)] {
        v.select(at, at)?;
        let left = v.shared.caret.get().0 as f32 - MARGIN;
        yes!((left - x).abs() <= 1.0, "the caret's after the marker, not at {left}");
    }
    Ok(())
}

fn folding_hides_and_the_caret_skips_it(g: &Rc<Gfx>) -> Done {
    let v = &mut view(g, &note(r"A\n\ta1\nB", r#","styles":[{"line":0,"style":"bullet"},{"line":1,"style":"bullet"},{"line":2,"style":"bullet"}]"#), 460, 640, 1.0, false)?;
    v.toggle_fold(0, false)?;
    yes!(!v.is_hidden(0) && v.is_hidden(1) && !v.is_hidden(2), "the nested line's hidden");
    yes!(v.ed.content.lines[0].folded, "and the note says so");
    agree(v)?;
    v.select(1, 1)?;
    for at in [5, 6] { press(v, VK_RIGHT, &NONE)?; same!(caret(v), at, "→"); }
    for at in [5, 1] { press(v, VK_LEFT, &NONE)?; same!(caret(v), at, "←"); }
    press(v, VK_DOWN, &NONE)?;
    same!(v.ed.content.line_of(caret(v)), 2, "↓ goes past what's hidden");
    press(v, VK_UP, &NONE)?;
    same!(v.ed.content.line_of(caret(v)), 0, "↑ too");
    v.select(1, 1)?;
    press(v, VK_RETURN, &NONE)?;
    same!((text(v).as_str(), caret(v)), ("A\n\ta1\n\nB", 6), "Return");
    yes!(v.is_hidden(1), "still folded");
    agree(v)?;
    v.select(5, 5)?;
    typed(v, "!")?;
    same!(text(v), "A\n\ta1!\n\nB", "typed past the ⋯");
    yes!(!v.is_hidden(1), "typing past the ⋯ unfolds it");
    agree(v)
}

fn folded_lines_keep_their_place(g: &Rc<Gfx>) -> Done {
    let words = vec!["words"; 30].join(" ");
    let v = &mut view(g, &note(&format!(r"A\n\t{words}\n\t\tdeeper\nB"), r#","styles":[{"line":0,"style":"bullet"},{"line":1,"style":"bullet"}]"#), 320, 640, 1.0, false)?;
    v.toggle_fold(1, false)?;
    yes!(v.is_hidden(2), "folded");
    let c = &v.ed.content;
    for at in c.content_start(1)..c.end(1) {
        let (x, _) = v.point(at).ok_or("a place")?;
        yes!(x - MARGIN >= 49.0, "{at} is at {}, left of its line's indent", x - MARGIN);
    }
    agree(v)?;
    v.toggle_fold(1, false)?;
    agree(v)
}

fn chips_are_one_character(g: &Rc<Gfx>) -> Done {
    let v = &mut view(g, &note("a \u{FFFC} b", r#","tags":[{"location":2,"name":"trial"}]"#), 460, 640, 1.0, false)?;
    agree(v)?;
    v.select(2, 2)?;
    press(v, VK_RIGHT, &NONE)?;
    same!(caret(v), 3, "→ over a chip");
    press(v, VK_LEFT, &SHIFT)?;
    same!((v.selected().location, v.selected().length), (2, 1), "selected");
    v.select(3, 3)?;
    press(v, VK_BACK, &NONE)?;
    same!(text(v), "a  b", "deleted");
    press(v, VK_Z, &CTRL)?;
    same!(v.ed.content.objects[&2].json["name"], "trial", "undo puts it back");
    agree(v)
}

fn a_cell_is_edited_in_place(g: &Rc<Gfx>) -> Done {
    let v = &mut view(g, &note("above\\n\u{FFFC}\\nbelow", r#","tables":[{"location":6,"cells":[["one","two"],["3",""]]}]"#), 460, 640, 1.0, false)?;
    let cell = |v: &View, r: usize, c: usize| String::from_utf16_lossy(&v.ed.table(v.ed.tables()[0]).unwrap().cells[r][c].text.text);
    v.edit_cell(6, 0, 1)?;
    typed(v, "s!")?;
    same!(text(v.editing().ok_or("still editing")?), "twos!", "in the cell");
    same!((cell(v, 0, 1).as_str(), text(v).as_str()), ("twos!", "above\n\u{FFFC}\nbelow"), "in the note's table, not its text");
    press(v, VK_Z, &CTRL)?;
    same!((cell(v, 0, 1), text(v.editing().ok_or("still editing")?)), ("two".to_string(), "two".to_string()), "undone in both");
    press(v, VK_RETURN, &NONE)?; press(v, VK_LEFT, &CTRL)?;
    typed(v, "4")?;
    same!(cell(v, 1, 0), "4", "typing replaces what a cell held");
    press(v, VK_ESCAPE, &NONE)?;
    yes!(v.editing().is_none() && ranges(v) == [(6, 1)], "Escape goes back to the note, the table selected");
    v.select(0, 0)?;
    typed(v, "x")?;
    same!(v.ed.tables(), vec![7], "the table moves with the text");
    agree(v)
}

fn long_cells_wrap(g: &Rc<Gfx>) -> Done {
    let words = vec!["words"; 30].join(" ");
    let v = &mut view(g, &note("\u{FFFC}\\nafter", &format!(r#","tables":[{{"location":0,"cells":[["{words}","b"]]}}]"#)), 460, 640, 1.0, false)?;
    let room = |v: &View| v.point(2).unwrap().1;
    let was = room(v);
    yes!(was > 80.0, "the table takes up {was}");
    v.edit_cell(0, 0, 0)?;
    typed(v, " and more words so there's another row of them")?;
    yes!(room(v) > was + 10.0, "and more as it's typed in: {}", room(v));
    Ok(())
}

/// What an input method does, as RichEdit sees it: it puts text in itself, changes it, and is done.
fn text_richedit_puts_in_is_typed_once(g: &Rc<Gfx>) -> Done {
    let v = &mut view(g, &note("a\u{FFFC}b", r#","tags":[{"location":1,"name":"trial"}]"#), 460, 640, 1.0, false)?;
    let put = |v: &View, a: i32, b: i32, t: &str| unsafe { v.doc.Range2(a, b)?.SetText2(0, &windows::core::BSTR::from(t)) };
    v.message(WM_IME_STARTCOMPOSITION, WPARAM(0), LPARAM(0))?;
    put(v, 1, 1, "に")?;
    v.reconcile()?;
    put(v, 1, 2, "日本語")?;
    v.reconcile()?;
    same!(String::from_utf16_lossy(&v.ed.content.text), "a\u{FFFC}b", "nothing sent while composing");
    v.message(WM_IME_ENDCOMPOSITION, WPARAM(0), LPARAM(0))?;
    same!((String::from_utf16_lossy(&v.ed.content.text).as_str(), caret(v)), ("a日本語\u{FFFC}b", 4), "sent once");
    agree(v)?;
    press(v, VK_Z, &CTRL)?;
    same!(text(v), "a\u{FFFC}b", "undone as one");
    agree(v)?;
    // Over what was there, an object with it (the emoji panel, dictation).
    put(v, 0, 2, "👍")?;
    v.shared.strayed.set(true);
    v.reconcile()?;
    same!(String::from_utf16_lossy(&v.ed.content.text), "👍b", "typed over");
    agree(v)?;
    press(v, VK_Z, &CTRL)?;
    yes!(v.ed.content.objects.contains_key(&1), "and its undo has the object");
    agree(v)
}

fn changes_from_elsewhere_are_put_in(g: &Rc<Gfx>) -> Done {
    let v = &mut view(g, &note(r"one\ntwo", ""), 460, 640, 1.0, false)?;
    v.select(5, 5)?;
    v.receive(&note(r"zero\none\ntwo!", ""))?;
    same!((text(v).as_str(), caret(v)), ("zero\none\ntwo!", 10), "text and caret");
    agree(v)
}

fn the_trial_note_opens_whole(g: &Rc<Gfx>) -> Done {
    let v = view(g, &trial(), 460, 640, 1.0, false)?;
    agree(&v)?;
    yes!(v.ed.content.to_note().contains_key("keptUnknown"), "an unknown key is kept");
    Ok(())
}

fn emoji_have_their_colours(g: &Rc<Gfx>) -> Done {
    // One at a time: RichEdit treats joined ones and plain ones differently.
    let colours = |v: &mut View| -> Result<usize, Box<dyn std::error::Error>> {
        let mut bytes = vec![0u8; 200 * 80 * 4];
        unsafe { shot(g, v, 200, 80, 1.0)?.CopyPixels(std::ptr::null(), 800, &mut bytes)?; }
        Ok(bytes.chunks(4).filter(|p| p[..3].iter().max().unwrap() - p[..3].iter().min().unwrap() > 60).count())
    };
    for text in ["🏳️‍🌈", "💙", "👍", "👍🏽", "🍡", "⭐️", "❤️"] {
        let n = colours(&mut view(g, &note(text, r#","color":"chalk""#), 200, 80, 1.0, false)?)?;
        yes!(n > 25, "{text} has {n} coloured pixels");
    }
    // Typed, with words after it, whose font isn't the emoji's; nor is what's typed where one was.
    let v = &mut view(g, &note("", r#","color":"chalk""#), 200, 80, 1.0, false)?;
    typed(v, "a👍b1日")?;
    yes!(colours(v)? > 25, "typed in colour");
    let font = |v: &View, at: i32| unsafe { v.doc.Range2(at, at + 1).and_then(|r| r.GetFont()?.GetName()) }.map(|n| n.to_string()).unwrap_or_default();
    same!((font(v, 0), font(v, 1), font(v, 3), font(v, 4)), ("Segoe UI".into(), "Segoe UI Emoji".into(), "Segoe UI".into(), "Segoe UI".into()), "fonts");
    yes!(font(v, 5) != "Segoe UI Emoji", "日 in {}", font(v, 5));
    v.select(0, v.ed.content.text.len())?;
    typed(v, "👍")?; press(v, VK_BACK, &NONE)?; typed(v, "c")?;
    same!((text(v), font(v, 0)), ("c".to_string(), "Segoe UI".to_string()), "where one was");
    agree(v)
}

struct Random(u64);
impl Random { fn below(&mut self, n: usize) -> usize { self.0 ^= self.0 << 13; self.0 ^= self.0 >> 7; self.0 ^= self.0 << 17; (self.0 % n as u64) as usize } }

/// The middle of a character, to click at.
fn spot(v: &View, at: usize) -> (f32, f32) { let r = v.boxes(at, at + 1)[0]; ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0) }
/// Just inside where a caret at `at` is.
fn beside(v: &View, at: usize) -> (f32, f32) { let (x, y) = v.point(at).unwrap(); (x + 0.5, y - 4.0) }
fn click(v: &mut View, (x, y): (f32, f32), m: &Mods) -> Done { v.down(x, y, 1, m)?; v.up(x, y, m)?; Ok(()) }
fn middle(r: Option<D2D_RECT_F>) -> Result<(f32, f32), String> { r.map(|r| ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0)).ok_or("not there".into()) }
fn ranges(v: &View) -> Vec<(usize, usize)> { let mut all: Vec<_> = v.spans().iter().map(|s| (s.location, s.length)).collect(); all.sort(); all }
fn rows(v: &View) -> Vec<&str> { v.list.rows.iter().map(|r| r.0.as_str()).collect() }
fn has(v: &View, kind: &str, at: usize) -> bool { v.ed.content.kinds_at(at).iter().any(|k| k == kind) }

fn several_cursors(g: &Rc<Gfx>) -> Done {
    let v = &mut view(g, &note(r"one two\nthree\nfour", ""), 460, 640, 1.0, false)?;
    let add = |v: &mut View, at: usize| { let p = beside(v, at); click(v, p, &ALT) };
    let p = beside(v, 3); click(v, p, &NONE)?;
    add(v, 13)?; add(v, 18)?;
    same!(ranges(v), [(3, 0), (13, 0), (18, 0)], "Alt+click adds");
    typed(v, "ab")?;
    same!(text(v), "oneab two\nthreeab\nfourab", "typed at each");
    agree(v)?;
    press(v, VK_LEFT, &SHIFT)?; press(v, VK_LEFT, &SHIFT)?;
    same!(ranges(v), [(3, 2), (15, 2), (22, 2)], "each extended");
    press(v, VK_B, &CTRL)?;
    yes!(has(v, "bold", 3) && has(v, "bold", 15) && has(v, "bold", 22) && !has(v, "bold", 5), "each bold");
    same!(v.copied().ok_or("nothing")?.markdown, "**ab**\n**ab**\n**ab**", "copied, one a line");
    v.undo()?; v.undo()?;
    same!((text(v).as_str(), ranges(v)), ("one two\nthree\nfour", vec![(3, 0), (13, 0), (18, 0)]), "undone together");
    agree(v)?;
    // Down and up again, each keeps to its column.
    press(v, VK_UP, &NONE)?; press(v, VK_DOWN, &NONE)?;
    same!(ranges(v).len(), 3, "up and down");
    v.set_cursors(&[(18, 18), (3, 3), (13, 13)])?;
    add(v, 13)?;
    same!(ranges(v), [(3, 0), (18, 0)], "a click on one takes it away");
    press(v, VK_ESCAPE, &NONE)?;
    same!(ranges(v), [(18, 0)], "Escape leaves the main one");
    let ((x, y), to) = (beside(v, 8), beside(v, 11));
    v.down(x, y, 1, &ALT)?; v.moved(to.0, to.1, &ALT)?; v.up(to.0, to.1, &ALT)?;
    same!(ranges(v), [(8, 3), (18, 0)], "dragged");
    let (x, y) = beside(v, 5);
    v.down(x, y, 1, &ALT)?; v.up(x, y, &ALT)?; v.down(x, y, 2, &ALT)?; v.up(x, y, &ALT)?;
    same!(ranges(v), [(4, 3), (8, 3), (18, 0)], "a double-click adds the word");
    same!(v.copied().ok_or("nothing")?.markdown, "two\nthr", "copied");
    v.act(Input::DeleteSelection)?;
    same!(text(v), "one \nee\nfour", "cut");
    agree(v)?;
    v.paste(None, Some("two\nthr".into()), false)?;
    same!(text(v), "one two\nthree\nfour", "pasted back, a line each");
    let p = beside(v, 1); click(v, p, &NONE)?;
    same!(ranges(v), [(1, 0)], "a plain click goes back to one");
    let (x, y) = beside(v, 9);
    v.down(x, y, 3, &ALT)?; v.up(x, y, &ALT)?;
    same!(ranges(v), [(1, 0), (8, 6)], "a triple-click adds the paragraph");
    // Selections show, and what's folded away loses its cursor.
    shot(g, v, 460, 640, 1.0)?;
    Ok(())
}

fn typed_names_make_widgets_and_stamps(g: &Rc<Gfx>) -> Done {
    let v = &mut view(g, &note(r"3\n4\n", ""), 460, 640, 1.0, false)?;
    v.select(4, 4)?;
    typed(v, ";su")?;
    same!(rows(v), [";sum"], "offered");
    shot(g, v, 460, 640, 1.0)?;
    typed(v, "m ")?;
    same!((v.label(4), rows(v).len()), ("Sum 7".to_string(), 0), "made");
    typed(v, "Due ;today ")?;
    yes!(!v.label(10).is_empty(), "a stamp");
    agree(v)?;
    // A table is gone into; and a rule reaches across.
    let v = &mut view(g, &note("", ""), 460, 640, 1.0, false)?;
    typed(v, ";table ")?;
    yes!(v.editing().is_some(), "typing in the new table");
    let v = &mut view(g, &note("", ""), 460, 640, 1.0, false)?;
    typed(v, "---")?; press(v, VK_RETURN, &NONE)?;
    same!(text(v), "\u{FFFC}\n", "a rule");
    let wide = |v: &View| v.boxes(0, 1).first().map_or(0.0, |r| r.right - r.left);
    let was = wide(v);
    v.place(window::text_area(700, 640, 1.0))?;
    yes!(wide(v) > was + 200.0, "as wide as the note: {was} then {}", wide(v));
    agree(v)
}

fn tags_are_chosen_from_the_list(g: &Rc<Gfx>) -> Done {
    let v = &mut view(g, &note("", ""), 460, 640, 1.0, false)?;
    typed(v, "a #pl")?;
    same!(rows(v), ["Create “pl”"], "a new one");
    press(v, VK_RETURN, &NONE)?;
    same!((v.label(2).as_str(), caret(v)), ("#pl", 3), "made");
    typed(v, " #p")?;
    same!(rows(v), ["Create “p”", "#pl"], "offered");
    press(v, VK_DOWN, &NONE)?; press(v, VK_DOWN, &NONE)?; press(v, VK_UP, &NONE)?;
    same!(v.list.at, 1, "↑ and ↓ go round it");
    press(v, VK_ESCAPE, &NONE)?;
    same!(rows(v).len(), 0, "Escape puts it away");
    typed(v, "l")?;
    same!(rows(v), ["#pl"], "until something else is typed");
    press(v, VK_LEFT, &NONE)?;
    same!(rows(v).len(), 0, "and so does moving away");
    press(v, VK_RIGHT, &NONE)?; press(v, VK_BACK, &NONE)?;
    // Chosen with a click.
    let (x, _, h) = v.shared.caret.get();
    let y = v.shared.caret.get().1 + h + 4 + 4 + 24 + 12;
    click(v, (x as f32 + 20.0, y as f32), &NONE)?;
    same!(v.label(4), "#pl", "clicked");
    agree(v)
}

fn copying_gives_markdown_and_pasting_makes_structure(g: &Rc<Gfx>) -> Done {
    let v = &mut view(g, &note("", ""), 460, 640, 1.0, false)?;
    v.paste(None, Some("# Trip\r\n- [x] book cabin\r\n- call sam".into()), false)?;
    same!((text(v).as_str(), held(v, 5).as_str()), ("Trip\n\u{FFFC}\ncall sam", "x book cabin"), "pasted, the item in a widget");
    same!([0, 2].map(|k| v.ed.content.lines[k].name().to_string()), ["heading", "bullet"], "styles");
    agree(v)?;
    press(v, VK_A, &CTRL)?;
    let c = v.copied().ok_or("nothing copied")?;
    same!(c.markdown, "# Trip\n- [x] book cabin\n- call sam", "copied");
    let end = v.ed.content.text.len();
    v.select(end, end)?;
    v.paste(None, Some("\n- not a bullet".into()), true)?;
    yes!(text(v).ends_with("\n- not a bullet"), "Plain Paste is exactly the text");
    agree(v)?;
    // Goby's own keeps everything.
    let v = &mut view(g, &note("a \u{FFFC}", r#","bold":[[0,1]],"tags":[{"location":2,"name":"trial","mystery":1}]"#), 460, 640, 1.0, false)?;
    press(v, VK_A, &CTRL)?;
    let own = serde_json::Value::Object(v.copied().ok_or("nothing copied")?.note).to_string();
    v.select(3, 3)?;
    v.paste(Some(&own), Some("not this".into()), false)?;
    same!((text(v).as_str(), v.ed.content.objects[&5].json["mystery"].as_i64(), has(v, "bold", 3)), ("a \u{FFFC}a \u{FFFC}", Some(1), true), "Goby's own");
    agree(v)
}

fn circles_and_chevrons_are_clicked(g: &Rc<Gfx>) -> Done {
    let v = &mut view(g, &note(r"a\n\tb\nc", r#","styles":[{"line":0,"style":"checklist","checked":false},{"line":1,"style":"checklist","checked":false}]"#), 460, 640, 1.0, false)?;
    let checked = |v: &View| [0, 1].map(|k| v.ed.content.lines[k].style.as_ref().unwrap()["checked"] == true);
    let circle = |v: &View, k: usize| { let (x, y) = v.point(v.ed.content.content_start(k)).unwrap(); (x - 14.0, y - 4.0) };
    let p = circle(v, 0); click(v, p, &SHIFT)?;
    same!(checked(v), [true, true], "Shift: with what's under it");
    let p = circle(v, 1); click(v, p, &NONE)?;
    same!(checked(v), [true, false], "a plain click");
    let (_, y) = circle(v, 0);
    click(v, (6.0, y), &NONE)?;
    yes!(v.is_hidden(1), "the chevron folds");
    let p = middle(v.dots(0))?; click(v, p, &NONE)?;
    yes!(!v.is_hidden(1), "the ⋯ unfolds");
    // Below everything, nothing's clicked but the end of the text.
    click(v, (6.0, 600.0), &NONE)?;
    yes!(!v.is_hidden(1), "nothing folds from below");
    agree(v)
}

fn math_is_edited_and_answered(g: &Rc<Gfx>) -> Done {
    const MATH: &str = r#","widgets":[{"location":0,"kind":"math","direction":"both"}]"#;
    let v = &mut view(g, &note("\u{FFFC}\\n", MATH), 460, 640, 1.0, false)?;
    v.select(2, 2)?;
    typed(v, "a, b :=")?;
    same!((&text(v)[4..], ranges(v)), ("a, b := □, □", vec![(10, 1)]), "a box for each value");
    typed(v, "3")?; press(v, VK_TAB, &NONE)?; typed(v, "4")?; press(v, VK_RETURN, &NONE)?;
    typed(v, "a * b =")?;
    same!(&text(v)[4..], "a, b := 3, 4\na * b =", "typed");
    let last = v.ed.content.text.len() - 1;
    same!(v.answers.get(&last).map(|a| a.text.as_str()), Some("12"), "answered");
    agree(v)?;
    shot(g, v, 460, 640, 1.0)?;
    let p = middle(v.answer_box(last))?; click(v, p, &NONE)?;
    same!(v.copied().map(|c| c.plain), Some("12".to_string()), "an answer's copied");
    press(v, VK_BACK, &NONE)?;
    yes!(text(v).ends_with("a * b ="), "Backspace only lets go of it");
    let p = spot(v, 10); click(v, p, &NONE)?;
    same!(ranges(v), [(10, 1)], "a number clicked is selected");
    std::thread::sleep(Duration::from_millis(unsafe { GetDoubleClickTime() } as u64 + 50));
    click(v, p, &NONE)?;
    yes!(ranges(v)[0].1 == 0, "and clicked again, has the caret in it");
    // Its name selected where it's set, a cursor at every use.
    std::thread::sleep(Duration::from_millis(unsafe { GetDoubleClickTime() } as u64 + 50));
    let (x, y) = spot(v, 2);
    v.down(x, y, 2, &NONE)?; v.up(x, y, &NONE)?;
    same!(ranges(v), [(2, 1), (15, 1)], "every use");
    typed(v, "cats")?;
    same!(&text(v)[4..], "cats, b := 3, 4\ncats * b =", "renamed");
    agree(v)?;

    let v = &mut view(g, &note("\u{FFFC}\\ncarrots := 4\\n", MATH), 460, 640, 1.0, false)?;
    let end = v.ed.content.text.len();
    v.select(end, end)?;
    typed(v, "ca")?;
    same!(rows(v), ["carrots   = 4"], "a variable");
    press(v, VK_RETURN, &NONE)?;
    typed(v, " @root")?;
    same!(rows(v), ["sqrt(□)   Square root"], "an operation");
    press(v, VK_RETURN, &NONE)?;
    yes!(text(v).ends_with("\ncarrots × sqrt(□) ="), "put in: {}", text(v));
    typed(v, "9")?;
    press(v, VK_LEFT, &SHIFT)?;
    press(v, VK_OEM_PERIOD, &CTRL)?;
    same!(rows(v).len(), 21, "every operation");
    typed(v, "squa")?;
    same!(rows(v).len(), 2, "narrowed");
    press(v, VK_RETURN, &NONE)?;
    yes!(text(v).ends_with("\ncarrots × sqrt(9^2) ="), "put around it: {}", text(v));
    same!(v.answers.get(&(v.ed.content.text.len() - 1)).map(|a| a.text.as_str()), Some("36"), "answered");
    agree(v)
}

/// The first table's cells: | between columns, / between rows.
fn cells(v: &View) -> String {
    let Some(at) = v.ed.tables().first().copied() else { return "none".into() };
    v.ed.table(at).unwrap().cells.iter().map(|r| r.iter().map(|c| String::from_utf16_lossy(&c.text.text)).collect::<Vec<_>>().join("|")).collect::<Vec<_>>().join("/")
}
fn table(rows: &str) -> String { format!(r#","tables":[{{"location":0,"cells":{rows}}}]"#) }
fn cell_at(v: &View, row: usize, column: usize) -> Result<(f32, f32), String> { middle(v.cell_rect(*v.ed.tables().first().ok_or("no table")?, row, column)) }
fn drag(v: &mut View, from: (f32, f32), to: (f32, f32)) -> Done {
    v.down(from.0, from.1, 1, &NONE)?;
    v.moved((from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0, &NONE)?;
    v.moved(to.0, to.1, &NONE)?;
    v.up(to.0, to.1, &NONE)?;
    Ok(())
}
const ALT_SHIFT: Mods = Mods { alt: true, shift: true, ctrl: false };

fn tables_are_typed_in(g: &Rc<Gfx>) -> Done {
    let v = &mut view(g, &note("", ""), 460, 640, 1.0, false)?;
    typed(v, ";table ")?;
    // Tab adds a column, and Return a row, under the column Tab started from.
    typed(v, "Item")?; press(v, VK_TAB, &NONE)?; typed(v, "Cost")?; press(v, VK_RETURN, &NONE)?;
    same!((cells(v).as_str(), v.active()), ("Item|Cost/|", Some((1, 0))), "a row and a column");
    // A cell takes the note's typing: triggers for its styles, formatting.
    typed(v, "-[tea (hot)")?;
    press(v, VK_RETURN, &CTRL)?;
    press(v, VK_TAB, &NONE)?; typed(v, "3")?; press(v, VK_A, &CTRL)?; press(v, VK_B, &CTRL)?;
    same!(cells(v), "Item|Cost/tea (hot)|3", "typed");
    let t = |v: &View| v.ed.table(v.ed.tables()[0]).unwrap();
    yes!(t(v).cells[1][0].style.as_ref().is_some_and(|s| s["checked"] == true), "ticked");
    yes!(t(v).cells[1][1].text.marks.iter().any(|m| m.0 == "bold"), "bold");
    agree(v)?;
    shot(g, v, 460, 640, 1.0)?;
    // Undo takes back a cell's whole edit, then the one before.
    press(v, VK_Z, &CTRL)?; same!(cells(v), "Item|Cost/tea (hot)|", "undone");
    press(v, VK_Z, &CTRL)?; same!(cells(v), "Item|Cost/|", "undone again");
    press(v, VK_Y, &CTRL)?; same!(cells(v), "Item|Cost/tea (hot)|", "redone");
    agree(v)
}

fn tables_are_moved_through_and_left(g: &Rc<Gfx>) -> Done {
    let v = &mut view(g, &note("above\\n\u{FFFC}\\nbelow", r#","tables":[{"location":6,"cells":[["ab","cd"],["ef","gh"]]}]"#), 460, 640, 1.0, false)?;
    v.select(5, 5)?;
    press(v, VK_RIGHT, &NONE)?; same!(v.active(), Some((0, 0)), "in from above");
    // Through the cells as one text, wrapping between rows, and out of the last.
    for _ in 0..3 { press(v, VK_RIGHT, &NONE)?; }
    same!(v.active(), Some((0, 1)), "on to the next");
    for _ in 0..3 { press(v, VK_RIGHT, &NONE)?; }
    same!(v.active(), Some((1, 0)), "and the next row");
    press(v, VK_UP, &NONE)?; same!(v.active(), Some((0, 0)), "up");
    press(v, VK_DOWN, &CTRL)?; press(v, VK_DOWN, &CTRL)?;
    same!((v.active(), ranges(v)), (None, vec![(8, 0)]), "out below");
    press(v, VK_UP, &NONE)?; same!(v.active(), Some((1, 0)), "in from below");
    press(v, VK_UP, &ALT_SHIFT)?;
    same!((cells(v).as_str(), v.active()), ("ef|gh/ab|cd", Some((0, 0))), "the row moved");
    press(v, VK_RETURN, &ALT_SHIFT)?;
    typed(v, "x")?;
    same!(cells(v), "ef|x|gh/ab||cd", "a column added");
    // Shift and an arrow go on from a cell's text into cells.
    press(v, VK_A, &CTRL)?; press(v, VK_DOWN, &SHIFT)?;
    yes!(v.chosen.is_some(), "cells selected");
    press(v, VK_B, &CTRL)?;
    press(v, VK_DELETE, &BOTH)?;
    same!(cells(v), "ef|gh/ab|cd", "the column deleted");
    agree(v)?;
    press(v, VK_ESCAPE, &NONE)?;
    same!(ranges(v), [(6, 1)], "the table selected");
    press(v, VK_BACK, &NONE)?;
    same!(v.ed.tables().len(), 0, "and deleted");
    agree(v)?;
    v.undo()?;
    same!(cells(v), "ef|gh/ab|cd", "and back");
    // Up out of a table that's first makes a line above it.
    let v = &mut view(g, &note("\u{FFFC}", &table(r#"[["a"]]"#)), 460, 640, 1.0, false)?;
    v.edit_cell(0, 0, 0)?;
    press(v, VK_UP, &NONE)?;
    same!((text(v).as_str(), ranges(v)), ("\n\u{FFFC}", vec![(0, 0)]), "a line made above");
    agree(v)
}

fn tables_are_selected_copied_and_dragged(g: &Rc<Gfx>) -> Done {
    let v = &mut view(g, &note("\u{FFFC}\\n", r#","tables":[{"location":0,"cells":[["a","b","c"],["d","e","f"],["g","h","i"]],"styles":[[{},{},{}],[{"style":"checklist","checked":false},{},{}],[{},{},{}]]}]"#), 460, 640, 1.0, false)?;
    // A click goes into a cell, its text selected; a drag selects cells.
    let p = cell_at(v, 0, 1)?; click(v, p, &NONE)?;
    same!((v.active(), v.editing().ok_or("not editing")?.ends()), (Some((0, 1)), (0, 1)), "clicked");
    let (from, to) = (cell_at(v, 1, 1)?, cell_at(v, 0, 2)?);
    drag(v, from, to)?;
    let c = v.copied().ok_or("nothing selected")?;
    same!(c.markdown, "b\tc\ne\tf", "copied");
    let own = serde_json::Value::Object(c.note).to_string();
    // Put in at the last cell, adding a row and a column.
    let p = cell_at(v, 2, 2)?; click(v, p, &NONE)?;
    v.paste(Some(&own), Some(c.markdown), false)?;
    same!(cells(v), "a|b|c|/d|e|f|/g|h|b|c/||e|f", "pasted");
    press(v, VK_DELETE, &NONE)?;
    same!(cells(v), "a|b|c|/d|e|f|/g|h||/|||", "emptied");
    agree(v)?;
    v.leave_table()?;
    same!(cells(v), "a|b|c/d|e|f/g|h|", "its empty edges dropped");
    // A checkbox ticks with a click, without going into its cell.
    let r = v.cell_rect(0, 1, 0).ok_or("no cell")?;
    click(v, (r.left + 16.0, r.top + 13.0), &NONE)?;
    yes!(v.active().is_none() && v.ed.table(0).unwrap().cells[1][0].style.as_ref().unwrap()["checked"] == true, "ticked");
    // A column dragged by its handle, and its edge to make it wider.
    let place = |v: &View, h: Hit| v.handle_place(0, h).ok_or("no handle");
    let (from, to) = (place(v, Hit::Column(0))?, place(v, Hit::Column(2))?);
    drag(v, from, to)?;
    same!(cells(v), "b|c|a/e|f|d/h||g", "a column moved");
    v.undo()?;
    let (from, to) = (place(v, Hit::Row(2))?, place(v, Hit::Row(0))?);
    drag(v, from, to)?;
    same!(cells(v), "g|h|/a|b|c/d|e|f", "a row moved");
    v.undo()?;
    let from = place(v, Hit::ColumnEdge(1))?;
    drag(v, from, (from.0 + 60.0, from.1))?;
    yes!(v.ed.table(0).unwrap().widths[1].as_f64().is_some(), "a width set");
    let (x, y) = place(v, Hit::ColumnEdge(1))?;
    v.down(x, y, 2, &NONE)?; v.up(x, y, &NONE)?;
    yes!(v.ed.table(0).unwrap().widths[1].as_f64().is_none(), "and automatic again");
    // Its menu.
    let (x, y) = place(v, Hit::Row(1))?;
    v.right_down(x, y)?;
    let (menu, only) = v.table_menu();
    let names: Vec<_> = menu.iter().flatten().map(|m| m.0).collect();
    same!((only, names), (true, vec!["Insert Row Above", "Insert Row Below", "Delete Row", "Freeze Up to This Row", "Maximum Height…", "Reset Maximum Height", "Delete Table"]), "a row's menu");
    v.table_act(menu[4].clone().unwrap().1)?;
    same!(v.ed.table(0).unwrap().frozen_rows, 2, "frozen");
    v.table_act(menu[1].clone().unwrap().1)?;
    same!((cells(v).as_str(), v.active()), ("a|b|c/d|e|f/||/g|h|", Some((2, 0))), "a row put in, and gone into");
    agree(v)
}

fn wide_and_long_tables_scroll(g: &Rc<Gfx>) -> Done {
    let row = |r: usize| format!("[{}]", (0..12).map(|c| format!("\"r{r} c{c}\"")).collect::<Vec<_>>().join(","));
    let rows = (0..40).map(row).collect::<Vec<_>>().join(",");
    let v = &mut view(g, &note("\u{FFFC}\\nafter", &format!(r#","tables":[{{"location":0,"cells":[{rows}],"frozenRows":1,"frozenColumns":1}}]"#)), 460, 640, 1.0, false)?;
    same!((v.ed.table(0).unwrap().frozen_rows, v.ed.table(0).unwrap().frozen_columns), (1, 1), "frozen");
    v.edit_cell(0, 30, 10)?;
    let r = |v: &View, a, b| v.cell_rect(0, a, b).unwrap();
    let cell = r(v, 30, 10);
    yes!(cell.right <= 460.0 && cell.bottom <= 640.0 && cell.top > 34.0, "in sight: {cell:?}");
    yes!(r(v, 0, 10).top >= 34.0 && r(v, 0, 10).top < 60.0, "the first row stays at the top: {:?}", r(v, 0, 10));
    yes!(r(v, 30, 0).left < 60.0, "and the first column at the left");
    yes!(r(v, 1, 1).right < r(v, 1, 0).right, "the rest goes under them");
    // It's drawn, tall as it is: text down the middle of every row on screen.
    let mut bytes = vec![0u8; 460 * 640 * 4];
    unsafe { shot(g, v, 460, 640, 1.0)?.CopyPixels(std::ptr::null(), 460 * 4, &mut bytes)?; }
    for row in (1..40).map(|k| r(v, k, 0)).filter(|r| r.top > 70.0 && r.bottom < 630.0) {
        let dark = (row.top as usize + 3..row.bottom as usize - 2).flat_map(|y| (row.left as usize + 3..row.right as usize - 3).map(move |x| (y * 460 + x) * 4)).filter(|at| bytes[at + 1] < 110).count();
        yes!(dark > 20, "the row at {} has {dark} dark pixels", row.top);
    }
    v.scroll_table(cell.left, cell.top + 5.0, -5000.0);
    yes!(r(v, 1, 1).left >= r(v, 1, 0).right, "scrolled back");
    // Narrower, it still fits.
    v.place(window::text_area(300, 640, 1.0))?;
    yes!(v.boxes(0, 1).iter().all(|b| b.right <= 300.0), "as wide as there's room for");
    agree(v)
}

fn several_cursors_in_a_table(g: &Rc<Gfx>) -> Done {
    let v = &mut view(g, &note("\u{FFFC}\\nafter", &table(r#"[["one","two"],["three","four"]]"#)), 460, 640, 1.0, false)?;
    let places = |v: &View| { let mut all: Vec<_> = v.spots().iter().map(|s| (s.0, s.1, s.2.0.min(s.2.1), s.2.0.abs_diff(s.2.1))).collect(); all.sort(); all };
    // Alt+click in another cell selects its text, and again puts a caret there.
    let p = cell_at(v, 0, 0)?; click(v, p, &NONE)?;
    press(v, VK_END, &NONE)?;
    let p = cell_at(v, 1, 1)?; click(v, p, &ALT)?;
    same!(places(v), [(0, 0, 3, 0), (1, 1, 0, 4)], "another cell's text");
    press(v, VK_END, &NONE)?;
    typed(v, "(x")?;
    same!(cells(v), "one(x)|two/three|four(x)", "typed in both");
    same!(places(v), [(0, 0, 5, 0), (1, 1, 6, 0)], "the cursors go along");
    agree(v)?;
    // One undo takes the typing back and puts the cursors back; redo does it again.
    press(v, VK_Z, &CTRL)?;
    same!((cells(v).as_str(), places(v)), ("one|two/three|four", vec![(0, 0, 3, 0), (1, 1, 4, 0)]), "undone");
    press(v, VK_Y, &CTRL)?; same!(cells(v), "one(x)|two/three|four(x)", "redone");
    press(v, VK_Z, &CTRL)?;
    // The arrows go from cell to cell, none leaving the table; Tab takes every cursor along.
    press(v, VK_RIGHT, &NONE)?;
    same!(places(v), [(0, 1, 0, 0), (1, 1, 4, 0)], "→");
    press(v, VK_TAB, &SHIFT)?;
    same!(places(v), [(0, 0, 0, 3), (1, 0, 0, 5)], "Shift+Tab");
    let c = v.copied().ok_or("nothing copied")?;
    same!(c.plain, "one\nthree", "copied, one a line");
    press(v, VK_TAB, &NONE)?;
    v.paste(Some(&serde_json::Value::Object(c.note).to_string()), Some(c.plain), false)?;
    same!(cells(v), "one|one/three|three", "pasted, one each");
    press(v, VK_B, &CTRL)?;
    shot(g, v, 460, 640, 1.0)?;
    press(v, VK_ESCAPE, &NONE)?;
    same!(v.spots().len(), 1, "Escape leaves one");
    typed(v, "!")?;
    same!(cells(v).matches('!').count(), 1, "typed in one");
    agree(v)?;
    // Several in the cell being edited, and gone with a plain click.
    let r = { let (r, c) = v.active().ok_or("not editing")?; v.cell_rect(0, r, c).unwrap() };
    click(v, (r.left + 8.0, r.top + 13.0), &ALT)?;
    same!(v.spots().len(), 2, "two in one cell");
    typed(v, "-")?;
    same!(cells(v).matches('-').count(), 2, "typed at both");
    let p = cell_at(v, 0, 0)?; click(v, p, &NONE)?;
    same!(v.spots().len(), 1, "a plain click");
    agree(v)
}

fn changes_from_elsewhere_in_a_table(g: &Rc<Gfx>) -> Done {
    let v = &mut view(g, &note("\u{FFFC}\\nafter", &table(r#"[["one","two"],["three","four"]]"#)), 460, 640, 1.0, false)?;
    v.edit_cell(0, 1, 1)?;
    typed(v, "!")?;
    // A row put in above the cell being edited, which is gone on with.
    let file = |v: &View| serde_json::Value::Object(v.ed.content.to_note()).to_string();
    let mut other = view(g, &file(v), 460, 640, 1.0, false)?;
    other.edit_cell(0, 0, 0)?;
    typed(&mut other, "x")?;
    other.table_act(goby_win32::cells::TableAct::InsertRow(1))?;
    typed(&mut other, "new")?;
    yes!(v.receive(&file(&other))?, "received");
    same!((cells(v).as_str(), v.active()), ("onex|two/new|/three|four!", Some((2, 1))), "the same cell");
    typed(v, "?")?;
    same!(cells(v), "onex|two/new|/three|four!?", "gone on with");
    agree(v)?;
    // Another table's handle acts on that one, whatever's being edited.
    let two = &mut view(g, &note("\u{FFFC}\\n\u{FFFC}", r#","tables":[{"location":0,"cells":[["a"]]},{"location":2,"cells":[["b"]]}]"#), 460, 640, 1.0, false)?;
    two.edit_cell(0, 0, 0)?;
    let (x, y) = two.handle_place(2, Hit::Row(0)).ok_or("no handle")?;
    two.right_down(x, y)?;
    let menu = two.table_menu().0;
    two.table_act(menu[1].clone().unwrap().1)?;
    same!([0, 2].map(|at| two.ed.table(at).unwrap().rows()), [1, 2], "a row in the second");
    agree(two)?;
    // The table deleted: back in the note's text.
    yes!(v.receive(&note("after", ""))?, "received");
    same!((text(v).as_str(), v.active()), ("after", None), "gone");
    typed(v, "y")?;
    same!(text(v), "yafter", "typed in the note");
    agree(v)
}

/// Keys and clicks at random in a table: the note's always holds what the cell shows.
fn anything_done_in_a_table_agrees(g: &Rc<Gfx>) -> Done {
    let mut random = Random(11);
    for round in 0..4 {
        let v = &mut view(g, &note("above\\n\u{FFFC}\\nbelow", r#","tables":[{"location":6,"cells":[["one","two","x"],["three",""," y"],["a b","c","d"]],"styles":[[{},{},{}],[{"style":"checklist","checked":false},{},{}],[{},{},{}]],"frozenRows":1}]"#), 360, 400, 1.0, false)?;
        v.edit_cell(6, 1, 1)?;
        let mut did = vec![];
        for _ in 0..150 {
            let keys = [VK_LEFT, VK_RIGHT, VK_UP, VK_DOWN, VK_TAB, VK_RETURN, VK_BACK, VK_DELETE, VK_HOME, VK_END, VK_ESCAPE, VK_A, VK_B, VK_Z, VK_Y];
            let p = (random.below(340) as f32, 34.0 + random.below(200) as f32);
            match random.below(10) {
                0..2 => { let t = ["a", "b c", "(", "é👍", "12"][random.below(5)]; did.push(format!("{t:?}")); v.typed(t)?; }
                2..7 => {
                    let k = keys[random.below(keys.len())];
                    let m = if matches!(k, VK_A | VK_B | VK_Z | VK_Y) { CTRL } else { [NONE, NONE, SHIFT, CTRL, ALT_SHIFT][random.below(5)].clone() };
                    did.push(format!("{k:?} {}{}{}", m.ctrl as u8, m.shift as u8, m.alt as u8));
                    v.key(k, &m)?;
                }
                7 => { did.push(format!("click {p:?}")); click(v, p, &NONE)?; }
                8 => { did.push(format!("Alt+click {p:?}")); click(v, p, &ALT)?; }
                _ => { let to = (random.below(340) as f32, 34.0 + random.below(200) as f32); did.push(format!("drag {p:?} {to:?}")); drag(v, p, to)?; }
            }
            v.ask = None;
            let last = || format!("round {round}, after {}", did[did.len().saturating_sub(6)..].join(", "));
            agree(v).and_then(|()| caret_agrees(v)).map_err(|e| format!("{}: {e}", last()))?;
            if let (Some((r, c)), Some(at)) = (v.active(), v.ed.tables().first().copied()) {
                let held = v.ed.cell_editor(at, r, c).ok_or_else(|| format!("{}: the cell's gone", last()))?.content.text;
                let shown = text(v.editing().unwrap());
                same!(shown, String::from_utf16_lossy(&held), "{}", last());
                let n = shown.encode_utf16().count();
                yes!(v.spots().iter().all(|s| (s.0, s.1) != (r, c) || s.2.0.max(s.2.1) <= n), "{}: a cursor past the end", last());
            }
            if v.ed.tables().is_empty() { break; }
        }
        shot(g, v, 360, 400, 1.0)?;
    }
    Ok(())
}

/// Thousands of edits at random, RichEdit compared with the core after each.
fn anything_done_agrees(g: &Rc<Gfx>) -> Done {
    let v = &mut view(g, &trial(), 460, 640, 1.0, false)?;
    let mut random = Random(20261223);
    let keys = [VK_RETURN, VK_TAB, VK_BACK, VK_DELETE, VK_RETURN, VK_BACK];
    let chords = [(VK_TAB, SHIFT), (VK_RETURN, SHIFT), (VK_RETURN, CTRL), (VK_UP, ALT), (VK_DOWN, ALT), (VK_B, CTRL), (VK_I, CTRL), (VK_2, CTRL), (VK_L, BOTH), (VK_O, BOTH), (VK_Q, BOTH), (VK_H, BOTH),
        (VK_BACK, CTRL), (VK_K, BOTH), (VK_Z, CTRL), (VK_Z, CTRL), (VK_Y, CTRL)];
    let texts = ["a", " ", "- ", "# ", "> ", "1. ", "日本", "é", "👩‍👩‍👧", "(", "`", "\"", "12"];
    for n in 0..3000 {
        if v.ed.content.text.len() < 200 { v.receive(&trial())?; }
        // Where a person could put the caret: not in the middle of a character, or in what's hidden.
        let place = |v: &View, mut at: usize| { while at > 0 && at < v.ed.content.text.len() && ((0xDC00..0xE000).contains(&v.ed.content.text[at]) || v.folds.iter().any(|f| at > f.0 && at < f.1)) { at -= 1; } at };
        let length = v.ed.content.text.len();
        let at = place(v, random.below(length + 1));
        let to = if random.below(3) > 0 { at } else { place(v, (at + random.below(12)).min(length)).max(at) };
        v.select(at, to)?;
        let mut what = String::new();
        let folds = v.folds.clone();
        let done = (|| -> Done {
            match random.below(12) {
                10 => { what = "another cursor".into(); let p = (random.below(440) as f32, 34.0 + random.below(600) as f32); click(v, p, &ALT)?; let t = texts[random.below(texts.len())]; what += t; v.typed(t)?; press(v, VK_LEFT, &SHIFT)?; press(v, VK_BACK, &NONE)?; }
                11 => { let p = (random.below(440) as f32, 34.0 + random.below(600) as f32); what = format!("a click at {p:?}"); click(v, p, &NONE)?; v.ask = None; }
                0..5 => { what = texts[random.below(texts.len())].into(); v.typed(&what)?; }
                5..7 => { let k = keys[random.below(keys.len())]; what = format!("{k:?}"); press(v, k, &NONE)?; }
                7..=8 => { let (k, m) = &chords[random.below(chords.len())]; what = format!("{k:?} ctrl {} shift {} alt {}", m.ctrl, m.shift, m.alt); press(v, *k, m)?; }
                _ => { let k = random.below(v.ed.content.line_count()); what = format!("fold {k}"); if v.foldable.contains(&k) && !v.is_hidden(k) { v.toggle_fold(k, random.below(2) == 0)?; } }
            }
            agree(v)?;
            caret_agrees(v)?;
            if n % 50 == 0 { shot(g, v, 460, 640, 1.0)?; }
            Ok(())
        })();
        if let Err(e) = done { return Err(format!("edit {n} ({what}) at {at} to {to}, folds {folds:?} then {:?}: {e}", v.folds).into()); }
    }
    Ok(())
}

// MARK: Checklist widgets

/// A checklist widget at `at`: each line as its tabs, `x` or `o` for a checked or unchecked item, and its text.
fn widget(at: usize, lines: &str, more: &str) -> String {
    let (mut text, mut styles) = (vec![], vec![]);
    for (k, l) in lines.split('|').enumerate() {
        let tabs = l.len() - l.trim_start_matches('\t').len();
        let (kind, rest) = l[tabs..].split_at(2);
        text.push("\\t".repeat(tabs) + rest);
        match kind { "x " | "o " => styles.push(format!(r#"{{"line":{k},"style":"checklist","checked":{}}}"#, kind == "x ")), "- " => styles.push(format!(r#"{{"line":{k},"style":"bullet"}}"#)), _ => {} }
    }
    format!(r#","widgets":[{{"location":{at},"kind":"checklist","direction":"down","content":{{"text":"{}","styles":[{}]}}{more}}}]"#, text.join("\\n"), styles.join(","))
}
/// All of a widget's list, as `widget` takes it.
fn held(v: &View, at: usize) -> String {
    let Some(c) = v.ed.checklist(at) else { return "no widget".into() };
    (0..c.line_count()).map(|k| {
        let l = &c.lines[k];
        let kind = match (l.name(), l.style.as_ref().is_some_and(|s| s.get("checked").is_some_and(|v| v == true))) { ("checklist", true) => "x ", ("checklist", _) => "o ", ("bullet", _) => "- ", _ => "  " };
        "\t".repeat(c.indent(k)) + kind + &String::from_utf16_lossy(&c.text[c.content_start(k)..c.end(k)])
    }).collect::<Vec<_>>().join("|")
}
fn listed(v: &View) -> String { v.inside().and_then(|at| v.list_at(at)).map_or("not in a list".into(), text) }
fn list_caret(v: &View) -> usize { v.inside().and_then(|at| v.list_at(at)).map_or(999, caret) }
/// (Its places in a list are from the last time it was laid out: `lists_agree` does that too.)
fn at_circle(v: &View, k: usize) -> (f32, f32) { let (x, y) = v.point(v.ed.content.content_start(k)).unwrap(); (x - 14.0, y - 4.0) }

/// The caret's drawn where the cursor is, in the note, a cell or a list.
fn caret_agrees(v: &mut View) -> Done {
    let (x, y, h) = v.caret_place();
    let l = match v.inside() { Some(at) => v.list_at(at).unwrap(), None if v.active().is_some() => &*v.editing().unwrap(), None => v };
    let at = caret(l);
    if l.cursors().len() > 1 || l.ends().0 != at { return Ok(()); }
    let near = |(px, py): (f32, f32)| (x as f32 - px).abs() < 3.0 && (y as f32) < py && (y + h) as f32 > py - 4.0;
    // (End leaves it at the end of a wrapped line, which is also the start of the next.)
    let wrapped = at > 0 && l.point(at - 1).is_some_and(|(_, py)| (y as f32) < py && (y + h) as f32 > py - 4.0) && l.point(at).is_some_and(|p| p.1 > l.point(at - 1).unwrap().1);
    let p = l.point(at).ok_or("no caret")?;
    yes!(near(p) || wrapped, "the caret's drawn at {x}, {y} ({h} tall), but is at {p:?}, {at} in {:?}", text(l));
    Ok(())
}

/// The widgets' views show what the core has in them, in the room the note keeps for it.
fn lists_agree(v: &mut View) -> Done {
    agree(v)?;
    v.place_checklists()?;
    for at in v.ed.checklists() {
        let list = v.list_at(at).ok_or(format!("no view at {at}"))?;
        agree(list)?;
        let fresh = v.ed.checklist_editor(at).ok_or("no editor")?;
        same!(text(list), String::from_utf16_lossy(&fresh_text(fresh)), "the list at {at}");
        let done = v.ed.done_rows(at).ok_or("no Done")?;
        let folded = v.ed.content.lines[v.ed.content.line_of(at)].folded;
        same!(v.done_at(at).is_some(), !folded && !done.lines.is_empty(), "Done's there at {at}");
        if let Some(d) = v.done_at(at) { agree(d)?; let c = Content::from_note(done.note); yes!(goby_win32::checklist::same(&d.ed.content, &c), "Done at {at}: got {:?}, wanted {c:?}", d.ed.content); }
        if let Some(p) = v.checklist_parts(at) {
            let end = list.boxes(0, 1).first().map_or(p.list.top, |b| b.top);
            yes!(p.frame.top < p.list.top && p.list.bottom < p.frame.bottom && end > -10000.0, "the list's in its box at {at}");
        }
    }
    caret_agrees(v)?;
    let c = &v.ed.content;
    if v.inside().is_none() && v.active().is_none() {
        let (a, b) = v.ends();
        yes!(a != b || !v.ed.checklists().contains(&c.content_start(c.line_of(b))), "a caret beside a widget, at {b}: {:?}, cursors {:?}, folds {:?}, box {:?}", text(v), v.cursors(), v.ed.content.lines.iter().map(|l| (l.name().to_string(), l.folded)).collect::<Vec<_>>(), v.checklist_parts(b).map(|p| p.frame));
    }
    Ok(())
}
fn fresh_text(mut e: goby_core::editor::ChecklistEditor) -> Vec<u16> { let mut ed = editor(&note("", "")); e.swap(&mut ed); ed.content.text }

fn checklists_are_typed_in(g: &Rc<Gfx>) -> Done {
    let v = &mut view(g, &note("", ""), 460, 640, 1.0, false)?;
    typed(v, "-[ milk")?;
    same!((held(v, 0).as_str(), listed(v).as_str(), list_caret(v)), ("o milk", "milk", 4), "made by typing");
    press(v, VK_RETURN, &NONE)?; typed(v, "eggs")?; press(v, VK_TAB, &NONE)?;
    press(v, VK_RETURN, &NONE)?; typed(v, "six")?;
    same!(held(v, 0), "o milk|\to eggs|\to six", "Return and Tab");
    lists_agree(v)?;
    press(v, VK_B, &CTRL)?; typed(v, " b")?;
    yes!(v.list_at(0).unwrap().ed.content.marks.contains_key("bold"), "bold");
    press(v, VK_Z, &CTRL)?; press(v, VK_Z, &CTRL)?;
    lists_agree(v)?;
    yes!(v.inside() == Some(0), "undo stays in the list");
    while v.ed.can_undo() { v.undo()?; lists_agree(v)?; }
    same!((text(v).as_str(), v.inside()), ("", None), "all undone");
    while v.ed.can_redo() { v.redo()?; lists_agree(v)?; }
    // ⌫ until an item's gone: to the end of the one above, the caret drawn there.
    let v = &mut view(g, &note("\u{FFFC}\\nafter", &widget(0, "o one|\to ab|o c", "")), 460, 640, 1.0, false)?;
    v.enter_checklist(0, false, None)?;
    press(v, VK_BACK, &NONE)?; caret_agrees(v)?;
    press(v, VK_BACK, &NONE)?; caret_agrees(v)?;
    same!((held(v, 0).as_str(), v.inside(), list_caret(v)), ("o one|\to ab", Some(0), 7), "⌫ on an empty item");
    press(v, VK_TAB, &SHIFT)?; caret_agrees(v)?;
    same!((held(v, 0).as_str(), list_caret(v)), ("o one|o ab", 6), "Shift+Tab");
    // A line that isn't an item goes out into the note, and splits it.
    let v = &mut view(g, &note("\u{FFFC}\\nafter", &widget(0, "o one|o two|o three", "")), 460, 640, 1.0, false)?;
    v.focus_all(true)?;
    let p = v.checklist_parts(0).ok_or("no box")?;
    click(v, (p.list.left + 40.0, p.list.top + 5.0), &NONE)?;
    yes!(v.inside() == Some(0), "a click goes in");
    press(v, VK_DOWN, &NONE)?; press(v, VK_L, &BOTH)?; press(v, VK_HOME, &NONE)?;
    same!((text(v).as_str(), v.inside(), caret(v)), ("\u{FFFC}\ntwo\n\u{FFFC}\nafter", None, 2), "no longer an item, it splits it");
    same!((held(v, 0).as_str(), held(v, 6).as_str()), ("o one", "o three"), "in two");
    typed(v, "!")?;
    lists_agree(v)?;
    press(v, VK_Z, &CTRL)?; press(v, VK_Z, &CTRL)?;
    same!((held(v, 0).as_str(), v.inside()), ("o one|o two|o three", Some(0)), "undone, back in the list");
    lists_agree(v)
}

fn checklists_are_gone_through(g: &Rc<Gfx>) -> Done {
    let v = &mut view(g, &note("above\\n\u{FFFC}\\nbelow", &widget(6, "o one|o two", "")), 460, 640, 1.0, false)?;
    v.select(5, 5)?;
    press(v, VK_RIGHT, &NONE)?; same!((v.inside(), list_caret(v)), (Some(6), 0), "→ goes in at the start");
    press(v, VK_LEFT, &NONE)?; same!((v.inside(), caret(v)), (None, 5), "← goes out");
    press(v, VK_DOWN, &NONE)?; same!(v.inside(), Some(6), "↓ goes in");
    yes!(list_caret(v) <= 3, "in the first item: {}", list_caret(v));
    press(v, VK_DOWN, &NONE)?; yes!(list_caret(v) >= 4, "on to the second item");
    press(v, VK_DOWN, &NONE)?; same!((v.inside(), v.ed.content.line_of(caret(v))), (None, 2), "↓ goes out below");
    press(v, VK_UP, &NONE)?; yes!(v.inside() == Some(6) && list_caret(v) >= 4, "↑ goes in at the bottom");
    typed(v, "x")?;
    lists_agree(v)?;
    press(v, VK_ESCAPE, &NONE)?; same!((v.inside(), v.ends()), (None, (6, 7)), "Escape selects the whole of it");
    press(v, VK_DELETE, &NONE)?; yes!(v.ed.checklists().is_empty(), "and Delete deletes it");
    v.undo()?; lists_agree(v)?;
    // Lines beside it deleted: the caret goes into the list.
    let v = &mut view(g, &note("\\n\u{FFFC}\\n\\nbelow", &widget(1, "o one|o two", "")), 460, 640, 1.0, false)?;
    v.select(0, 0)?; press(v, VK_DELETE, &NONE)?;
    same!((text(v).as_str(), v.inside(), list_caret(v)), ("\u{FFFC}\n\nbelow", Some(0), 0), "⌦ above");
    v.leave_checklist()?; v.select(2, 2)?; press(v, VK_BACK, &NONE)?;
    same!((text(v).as_str(), v.inside(), list_caret(v)), ("\u{FFFC}\nbelow", Some(0), 7), "⌫ below");
    // First in the note, a line's made above it.
    press(v, VK_HOME, &NONE)?; press(v, VK_UP, &NONE)?; press(v, VK_UP, &NONE)?;
    same!((text(v).as_str(), v.inside(), caret(v)), ("\n\u{FFFC}\nbelow", None, 0), "a line above");
    lists_agree(v)
}

fn checked_items_go_into_done(g: &Rc<Gfx>) -> Done {
    let v = &mut view(g, &note("above\\n\u{FFFC}\\nbelow", &(widget(6, "o a|\to b|\to c|o d", "") + r#","collapsed":[1]"#)), 460, 640, 1.0, false)?;
    v.select(2, 2)?;
    let p = at_circle(v.list_at(6).unwrap(), 1); click(v, p, &NONE)?;
    same!((held(v, 6).as_str(), v.done_count(6), v.inside(), caret(v)), ("o a|\tx b|\to c|o d", 1, None, 2), "ticked, the caret staying in the note");
    lists_agree(v)?;
    let header = |v: &View| { let r = v.checklist_parts(6).unwrap().header.unwrap(); (r.0.left + 60.0, (r.0.top + r.0.bottom) / 2.0) };
    let p = header(v); click(v, p, &NONE)?;
    same!(v.done_at(6).map(text), Some("a\n\tb".into()), "unfolded, under the item it's in");
    lists_agree(v)?;
    yes!(v.done_at(6).unwrap().cross(0).is_none(), "no ✕ on what isn't done");
    let p = middle(v.done_at(6).unwrap().cross(1))?;
    v.moved(p.0, p.1, &NONE)?; shot(g, v, 460, 640, 1.0)?;
    click(v, p, &NONE)?;
    same!(held(v, 6), "o a|\to c|o d", "its ✕ deletes it");
    v.undo()?; lists_agree(v)?;
    let p = at_circle(v.done_at(6).unwrap(), 1); click(v, p, &NONE)?;
    same!((held(v, 6).as_str(), v.done_count(6)), ("o a|\to b|\to c|o d", 0), "unticked, back where it was");
    // From the keyboard, and with the caret in the list.
    v.leave_checklist()?; v.select(5, 5)?; press(v, VK_RIGHT, &NONE)?;
    press(v, VK_RETURN, &CTRL)?;
    same!((held(v, 6).as_str(), listed(v).as_str(), v.done_count(6)), ("x a|\tx b|\tx c|o d", "d", 3), "an item, with what's under it");
    lists_agree(v)?;
    use goby_core::editor::ChecklistOp;
    v.act_on_checklist(6, Input::Checklist { at: 6, op: ChecklistOp::SetDone { on: false } })?;
    same!((listed(v).as_str(), v.has_done(6), v.done_count(6)), ("a\n\tb\n\tc\nd", false, 0), "with no Done, they stay in the list");
    lists_agree(v)?;
    v.act_on_checklist(6, Input::Checklist { at: 6, op: ChecklistOp::SetDone { on: true } })?;
    v.act_on_checklist(6, Input::Checklist { at: 6, op: ChecklistOp::DeleteDone })?;
    same!(held(v, 6), "o d", "all deleted");
    let p = middle(v.checklist_parts(6).map(|p| p.dots))?; click(v, p, &NONE)?;
    same!(v.ask.take(), Some(window::Ask::Checklist(6)), "its ⋯ is a menu");
    v.act_on_checklist(6, Input::DissolveChecklist { at: 6 })?;
    same!((text(v).as_str(), v.inside(), v.ed.content.lines[1].name()), ("above\nd\nbelow", None, "checklist"), "dissolved");
    v.undo()?;
    lists_agree(v)
}

fn items_are_selected_whole(g: &Rc<Gfx>) -> Done {
    let v = &mut view(g, &note("\u{FFFC}\\nafter", &widget(0, "o one|o two|o three", "")), 460, 640, 1.0, false)?;
    let (a, b) = { let l = v.list_at(0).unwrap(); (beside(l, 1), beside(l, 6)) };
    // (RichEdit only selects by dragging in a window: `live` does that.)
    v.down(a.0, a.1, 1, &NONE)?; v.moved(b.0, b.1, &NONE)?;
    v.editing().unwrap().set_cursors(&[(1, 6)])?;
    v.up(b.0, b.1, &NONE)?;
    same!(v.list_at(0).unwrap().ends(), (0, 8), "dragged from one to another");
    same!(v.copied().map(|c| c.markdown), Some("- [ ] one\n- [ ] two\n".into()), "copied");
    shot(g, v, 460, 640, 1.0)?;
    press(v, VK_DELETE, &NONE)?;
    same!(held(v, 0), "o three", "deleted");
    v.undo()?;
    let end = v.list_at(0).unwrap().ed.content.text.len();
    v.editing().unwrap().set_cursors(&[(end, end)])?;
    press(v, VK_UP, &SHIFT)?;
    same!(span_of(v), (4, 13), "Shift+↑ too");
    typed(v, "z")?;
    same!(held(v, 0), "o one|o z", "typed over");
    v.paste(None, Some("- [x] p\n- [ ] q".into()), false)?;
    lists_agree(v)?;
    // From outside, it's all of it.
    v.leave_checklist()?;
    let end = v.ed.content.text.len();
    v.select(0, end)?;
    yes!(v.copied().is_some_and(|c| c.markdown.starts_with("- [ ] one") && c.markdown.contains("after")), "the note copied, with its items");
    press(v, VK_DELETE, &NONE)?;
    same!(text(v), "", "deleted");
    v.undo()?;
    lists_agree(v)?;
    let v = &mut view(g, &note("", ""), 460, 640, 1.0, false)?;
    v.paste(None, Some("- [ ] a\n- [ ] b".into()), false)?;
    same!((held(v, 0).as_str(), v.inside()), ("o a|o b", Some(0)), "Markdown pasted makes one");
    lists_agree(v)
}
fn span_of(v: &View) -> (usize, usize) { let e = v.list_at(v.inside().unwrap()).unwrap().ends(); (e.0.min(e.1), e.0.max(e.1)) }

fn long_checklists_scroll(g: &Rc<Gfx>) -> Done {
    let lines = (0..60).map(|k| format!("o item {k}")).collect::<Vec<_>>().join("|");
    let v = &mut view(g, &note("above\\n\u{FFFC}\\nbelow", &widget(6, &lines, "")), 460, 400, 1.0, false)?;
    v.select(8, 8)?; press(v, VK_UP, &NONE)?;
    let seen = |v: &View| { let (_, y, h) = v.caret_place(); y >= 30 && y + h <= 400 };
    yes!(v.inside() == Some(6) && seen(v), "the last item shows: {:?}", v.caret_place());
    for _ in 0..40 { press(v, VK_UP, &NONE)?; yes!(seen(v), "going up: {:?}", v.caret_place()); }
    typed(v, "word that goes on for long enough to need another line of the list to hold all of it")?;
    yes!(seen(v), "typing: {:?}", v.caret_place());
    shot(g, v, 460, 400, 1.0)?;
    let (_, y, _) = v.caret_place();
    let p = at_circle(v.list_at(6).unwrap(), v.list_at(6).unwrap().ed.content.line_of(list_caret(v)) - 1);
    click(v, p, &NONE)?;
    yes!((v.caret_place().1 - y).abs() < 30, "ticking doesn't scroll: {y} to {}", v.caret_place().1);
    v.place(window::text_area(300, 400, 1.0))?;
    lists_agree(v)
}

fn changes_from_elsewhere_in_a_checklist(g: &Rc<Gfx>) -> Done {
    let v = &mut view(g, &note("above\\n\u{FFFC}\\nbelow", &widget(6, "o one|o two", "")), 460, 640, 1.0, false)?;
    v.select(8, 8)?; press(v, VK_LEFT, &NONE)?;
    let file = |v: &View| serde_json::Value::Object(v.ed.content.to_note()).to_string();
    let mut other = view(g, &file(v), 460, 640, 1.0, false)?;
    other.select(0, 0)?; typed(&mut other, "z")?; press(&mut other, VK_END, &NONE)?; press(&mut other, VK_RIGHT, &NONE)?; typed(&mut other, "new ")?;
    yes!(v.receive(&file(&other))?, "received");
    same!((held(v, 7).as_str(), v.inside(), list_caret(v)), ("o new one|o two", Some(7), 11), "the caret's place kept");
    typed(v, "!")?;
    same!(held(v, 7), "o new one|o two!", "gone on with");
    lists_agree(v)?;
    v.undo()?;
    same!(held(v, 7), "o new one|o two", "only what was typed here undone");
    yes!(v.receive(&note("after", ""))?, "received");
    same!((text(v).as_str(), v.inside()), ("after", None), "gone");
    typed(v, "y")?;
    yes!(text(v).contains('y'), "typed in the note");
    lists_agree(v)
}

/// Keys and clicks at random around a checklist: its view always shows what the note has.
fn anything_done_in_a_checklist_agrees(g: &Rc<Gfx>) -> Done {
    let mut random = Random(20261224);
    for round in 0..6 {
        let v = &mut view(g, &note("above\\n\u{FFFC}\\nbelow", &(widget(6, "o one|\to two|\tx three|\t- note|x four|o five", "") + r#","collapsed":[1]"#)), 360, 400, 1.0, false)?;
        v.act_on_checklist(6, Input::ToggleFold { recursive: false })?;
        let mut did = vec![];
        for _ in 0..200 {
            let keys = [VK_LEFT, VK_RIGHT, VK_UP, VK_DOWN, VK_TAB, VK_RETURN, VK_RETURN, VK_BACK, VK_DELETE, VK_HOME, VK_END, VK_ESCAPE, VK_A, VK_B, VK_L, VK_Z, VK_Y];
            let p = (random.below(340) as f32, 34.0 + random.below(300) as f32);
            let done = (|| -> Done {
                match random.below(12) {
                    0..3 => { let t = ["a", "b c", "-[ ", "é👍", "12", "#t "][random.below(6)]; did.push(format!("{t:?}")); v.typed(t)?; }
                    3..8 => {
                        let k = keys[random.below(keys.len())];
                        let m = match k { VK_A | VK_B | VK_Z | VK_Y => CTRL, VK_L => BOTH, VK_UP | VK_DOWN => [NONE, NONE, SHIFT, ALT][random.below(4)].clone(), _ => [NONE, NONE, SHIFT, CTRL][random.below(4)].clone() };
                        did.push(format!("{k:?} {}{}{}", m.ctrl as u8, m.shift as u8, m.alt as u8));
                        v.key(k, &m)?;
                    }
                    8 => { did.push(format!("click {p:?}")); click(v, p, &NONE)?; }
                    9 => { did.push(format!("Alt+click {p:?}")); click(v, p, &ALT)?; }
                    10 => { did.push("paste".into()); v.paste(None, Some(["- [ ] p\n\t- [x] q", "plain", "# head\n- [x] r"][random.below(3)].into()), false)?; }
                    _ => { let to = (random.below(340) as f32, 34.0 + random.below(300) as f32); did.push(format!("drag {p:?} {to:?}")); drag(v, p, to)?; }
                }
                v.ask = None;
                lists_agree(v)?;
                if let Some(l) = v.editing() { let n = l.ed.content.text.len(); yes!(l.cursors().iter().all(|c| c.0.max(c.1) <= n), "a cursor past the end"); }
                Ok(())
            })();
            if let Err(e) = done { return Err(format!("round {round}, after {}: {e}", did[did.len().saturating_sub(8)..].join(", ")).into()); }
        }
        shot(g, v, 360, 400, 1.0)?;
    }
    Ok(())
}

// MARK: Pictures and speed

fn shot(gfx: &Rc<Gfx>, v: &mut View, width: i32, height: i32, scale: f32) -> Result<IWICBitmap, Box<dyn std::error::Error>> {
    let (w, h) = ((width as f32 * scale) as u32, (height as f32 * scale) as u32);
    unsafe {
        let picture = gfx.wic.CreateBitmap(w, h, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad)?;
        let how = D2D1_RENDER_TARGET_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0, ..Default::default() };
        let to = gfx.d2d.CreateWicBitmapRenderTarget(&picture, &how)?;
        window::draw(v, &to)?;
        Ok(picture)
    }
}

fn shots(gfx: &Rc<Gfx>, dir: &str) -> Done {
    std::fs::create_dir_all(dir)?;
    for (dark, name) in [(false, "light"), (true, "dark")] {
        let v = &mut view(gfx, &trial(), 460, 790, 2.0, dark)?;
        save(gfx, &shot(gfx, v, 460, 790, 2.0)?, &format!(r"{dir}\{name}.png"))?;
        // The rest of it, with a cell being edited.
        let end = v.ed.content.text.len();
        v.select(end, end)?;
        v.send(EM_SCROLLCARET, 0, 0);
        let at = v.ed.tables()[0];
        v.edit_cell(at, 1, 1)?;
        save(gfx, &shot(gfx, v, 460, 790, 2.0)?, &format!(r"{dir}\{name}-end.png"))?;

        // The bar, with some of it lit.
        let w = window::NoteWindow::open(editor(&note("Shopping\\nsome **bold** text", r#","color":"mint","bold":[[14,4]]"#)), None, gfx.clone(), Some(dark), (460.0, 200.0))?;
        w.borrow().view.select(16, 16)?;
        w.borrow_mut().focus_bar(Some(goby_win32::bar::Button::Italic))?;
        save(gfx, &w.borrow_mut().picture()?, &format!(r"{dir}\{name}-bar.png"))?;
        unsafe { DestroyWindow(w.borrow().handle)?; }
        for (over, file) in [(false, "strip"), (true, "strip-bar")] {
            let kept = goby_win32::places::Kept { pinned: true, ..(420.0, 200.0).into() };
            let w = window::NoteWindow::open(editor(&note("Shopping", r#","color":"coral""#)), None, gfx.clone(), Some(dark), kept)?;
            w.borrow_mut().refresh()?;
            w.borrow_mut().command(window::Command::Collapse)?;
            while w.borrow().gliding() { wait(10); }
            if over { w.borrow_mut().focus_bar(Some(goby_win32::bar::Button::Collapse))?; }
            save(gfx, &w.borrow_mut().picture()?, &format!(r"{dir}\{name}-{file}.png"))?;
            unsafe { DestroyWindow(w.borrow().handle)?; }
        }

        // Tables: one with everything a cell can hold and cells selected, and one that's scrolled under its frozen cells.
        let v = &mut view(gfx, &note("Costs\\n\u{FFFC}\\nand after", r#","styles":[{"line":0,"style":"heading","level":2}],"tables":[{"location":6,"cells":[["Item","Cost","Notes"],["tea \u2028(hot)","3","see"],["milk","12.50","a quote that's long enough to go over several lines of its cell"],["","",""]],"styles":[[{"style":"heading","level":2},{},{}],[{"style":"checklist","checked":true},{},{}],[{"style":"checklist","checked":false},{},{"style":"quote"}],[{},{},{}]],"frozenRows":1}]"#), 460, 400, 2.0, dark)?;
        v.edit_cell(6, 1, 1)?;
        v.paste(None, Some("[Goby](https://example.com) **bold**".into()), false)?;
        v.edit_cell(6, 0, 1)?;
        press(v, VK_A, &CTRL)?; press(v, VK_DOWN, &SHIFT)?; press(v, VK_RIGHT, &SHIFT)?;
        save(gfx, &shot(gfx, v, 460, 400, 2.0)?, &format!(r"{dir}\{name}-table.png"))?;
        let rows = (0..30).map(|r| format!("[{}]", (0..9).map(|c| format!("\"row {r}, {c}\"")).collect::<Vec<_>>().join(","))).collect::<Vec<_>>().join(",");
        let v = &mut view(gfx, &note("\u{FFFC}\\nafter", &format!(r#","tables":[{{"location":0,"cells":[{rows}],"frozenRows":1,"frozenColumns":1}}]"#)), 460, 400, 2.0, dark)?;
        v.edit_cell(0, 20, 6)?;
        let p = cell_at(v, 18, 5)?; click(v, p, &ALT)?;
        press(v, VK_END, &NONE)?; typed(v, "!")?;
        save(gfx, &shot(gfx, v, 460, 400, 2.0)?, &format!(r"{dir}\{name}-frozen.png"))?;

        // Checklist widgets: with its Done open and the caret in it, items selected, and one that's selected whole.
        let v = &mut view(gfx, &note("Shopping\\n\u{FFFC}\\nand after", &(widget(9, "o Milk, and whatever else there is in the shop that looks good enough to eat|\to Oat|\tx Soya|\t- a note|o Eggs|x Bread", "") + r#","styles":[{"line":0,"style":"heading","level":2}]"#)), 460, 400, 2.0, dark)?;
        let p = v.done_at(9).ok_or("no Done")?.cross(1); let p = middle(p)?; v.moved(p.0, p.1, &NONE)?;
        v.select(8, 8)?; press(v, VK_RIGHT, &NONE)?; press(v, VK_END, &NONE)?;
        save(gfx, &shot(gfx, v, 460, 400, 2.0)?, &format!(r"{dir}\{name}-checklist.png"))?;
        press(v, VK_DOWN, &NONE)?; press(v, VK_DOWN, &SHIFT)?;
        save(gfx, &shot(gfx, v, 460, 400, 2.0)?, &format!(r"{dir}\{name}-checklist-items.png"))?;
        press(v, VK_ESCAPE, &NONE)?;
        save(gfx, &shot(gfx, v, 460, 400, 2.0)?, &format!(r"{dir}\{name}-checklist-whole.png"))?;
        // As a card in All Notes has it.
        let v = &mut view(gfx, &note("Shopping\\n\u{FFFC}", &widget(9, "o Milk|\to Oat|o Eggs|x Bread", "")), 190, 200, 2.0, dark)?;
        v.focus_all(false)?;
        v.for_show();
        save(gfx, &shot(gfx, v, 190, 200, 2.0)?, &format!(r"{dir}\{name}-checklist-card.png"))?;

        // Several cursors, math with its list, and a Done section.
        let v = &mut view(gfx, &note("one two\\nthree\\n\\n\u{FFFC}\\ncats := 4\\ncats * 3 =\\n", r#","widgets":[{"location":15,"kind":"math","direction":"both"}]"#), 460, 400, 2.0, dark)?;
        v.set_cursors(&[(4, 7), (8, 11), (1, 1)])?;
        save(gfx, &shot(gfx, v, 460, 400, 2.0)?, &format!(r"{dir}\{name}-cursors.png"))?;
        let end = v.ed.content.text.len();
        v.set_cursors(&[(end, end)])?;
        typed(v, "ca")?;
        save(gfx, &shot(gfx, v, 460, 400, 2.0)?, &format!(r"{dir}\{name}-math.png"))?;
    }
    Ok(())
}

/// Typing in a 200-item checklist, at its start and its end, with its Done folded and open. Drawn into a picture, so it runs over SSH.
fn lists_perf(gfx: &Rc<Gfx>, out: &mut Vec<String>) -> Done {
    let items = (0..200).map(|k| format!("{} item {k} of the list", if k % 5 == 4 { "x" } else { "o" })).collect::<Vec<_>>().join("|");
    let prose = vec!["note paper list window hello thing ".repeat(10); 60].join("\\n");
    let picture = unsafe { gfx.wic.CreateBitmap(920, 1280, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad)? };
    let how = D2D1_RENDER_TARGET_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0, ..Default::default() };
    let to = unsafe { gfx.d2d.CreateWicBitmapRenderTarget(&picture, &how)? };
    for open in [false, true] {
        let folded = if open { "" } else { r#","collapsed":[0]"# };
        let v = &mut view(gfx, &note(&format!("\u{FFFC}\\n{prose}"), &(widget(0, &items, "") + folded)), 460, 640, 2.0, false)?;
        for (name, below) in [("first item", false), ("last item", true)] {
            v.leave_checklist()?;
            v.select(2, 2)?;
            press(v, VK_UP, &NONE)?;
            if !below { press(v, VK_HOME, &CTRL)?; }
            yes!(v.inside() == Some(0), "in the list");
            for what in ["letter", "Return, then undo"] {
                let mut times = vec![];
                for n in 0..120 {
                    let clock = Instant::now();
                    if what == "letter" { v.typed("x")?; } else { if n % 2 == 0 { press(v, VK_RETURN, &NONE)?; } else { press(v, VK_Z, &CTRL)?; } }
                    let typed = clock.elapsed();
                    unsafe { window::draw(v, &to)?; }
                    if n >= 20 { times.push((clock.elapsed().as_secs_f64() * 1000.0, typed.as_secs_f64() * 1000.0)); }
                }
                times.sort_by(|a, b| a.0.total_cmp(&b.0));
                out.push(format!("200 items, Done {}, {name:<10} {what:<23} median {:.2} ms ({:.2} before drawing), 95% {:.2}", if open { "open  " } else { "folded" }, times[50].0, times[50].1, times[95].0));
            }
        }
    }
    Ok(())
}

fn perf(gfx: &Rc<Gfx>, out: &mut Vec<String>) -> Done {
    let words = ["note", "paper", "list", "window", "hello", "thing", "about", "where", "first", "second", "colour", "garden", "kettle", "morning", "letter"];
    let mut random = Random(1);
    for (prose, emoji) in [(true, false), (false, true), (false, false)] {
        let (mut text, mut styles, mut folded, mut widget) = (String::new(), vec![], vec![], String::new());
        let mut line = 0;
        while text.encode_utf16().count() < 44_000 {
            if line > 0 { text.push('\n'); }
            if !prose {
                if line % 25 == 0 { styles.push(format!(r#"{{"line":{line},"style":"heading","level":2}}"#)); if line == 100 || line == 200 { folded.push(line.to_string()); } }
                else if line == 26 { widget = format!(r#","widgets":[{{"location":{},"kind":"sum","direction":"both"}}]"#, text.encode_utf16().count()); text.push_str("\u{FFFC} "); }
                else if line % 3 > 0 { styles.push(format!(r#"{{"line":{line},"style":"{}"}}"#, if line % 2 == 0 { "bullet" } else { "numbered" })); text.push_str(&"\t".repeat(line % 3 - 1)); }
            }
            text.push_str(&(0..if prose { 60 } else { 9 }).map(|_| words[random.below(words.len())]).collect::<Vec<_>>().join(" "));
            if line % 7 == 0 { text.push_str(" 12"); }
            // (Which makes for more to do on each line after.)
            if emoji && line == 3 { text.push('👍'); }
            line += 1;
        }
        let file = note(&text.replace('\n', "\\n").replace('\t', "\\t"), &format!(r#","styles":[{}],"collapsed":[{}]{widget}"#, styles.join(","), folded.join(",")));
        let folder = std::env::temp_dir().join(format!("goby-perf-{}", std::process::id()));
        std::fs::create_dir_all(&folder)?;
        let library = NoteLibrary::new(Arc::new(Files::new(folder.clone())));
        library.load();
        library.save(file);
        let clock = Instant::now();
        let (ed, bound) = Bound::open(&library, ID.into(), prefs::editor())?;
        let w = window::NoteWindow::open(ed, Some(bound), gfx.clone(), Some(false), (460.0, 640.0))?;
        window::settle();
        w.borrow_mut().paint()?;
        out.push(format!("== {}: {} characters, {line} lines, opened in {} ms", if prose { "prose" } else { "lists, headings, folds and a sum" }.to_string() + if emoji { ", with an emoji" } else { "" }, text.encode_utf16().count(), clock.elapsed().as_millis()));
        for (name, at) in [("top", 0), ("middle", 22_000), ("end", 44_000)] {
            {
                let v = &mut w.borrow_mut().view;
                v.focus_all(true)?;
                let end = v.ed.content.end(v.ed.content.line_of(at));
                v.select(end, end)?;
                v.send(EM_SCROLLCARET, 0, 0);
            }
            window::settle();
            for what in ["letter", "Return, then Backspace"] {
                let mut w = w.borrow_mut();
                let mut times = vec![];
                for n in 0..120 {
                    let clock = Instant::now();
                    if what == "letter" { w.view.typed("x")?; } else { press(&mut w.view, if n % 2 == 0 { VK_RETURN } else { VK_BACK }, &NONE)?; }
                    w.paint()?;
                    if n >= 20 { times.push(clock.elapsed().as_secs_f64() * 1000.0); }
                }
                times.sort_by(f64::total_cmp);
                out.push(format!("{name:<7} {what:<23} median {:.2} ms, 95% {:.2}, worst {:.2}", times[50], times[95], times[99]));
            }
        }
        unsafe { DestroyWindow(w.borrow().handle)?; }
        library.ids();
        drop(library);
        std::fs::remove_dir_all(&folder)?;
    }
    lists_perf(gfx, out)?;
    let rows = (0..30).map(|r| format!("[{}]", (0..9).map(|c| format!("\"row {r}, {c}\"")).collect::<Vec<_>>().join(","))).collect::<Vec<_>>().join(",");
    let w = window::NoteWindow::open(editor(&note("\u{FFFC}\\nafter", &format!(r#","tables":[{{"location":0,"cells":[{rows}],"frozenRows":1}}]"#))), None, gfx.clone(), Some(false), (460.0, 640.0))?;
    let mut w = w.borrow_mut();
    w.view.focus_all(true)?;
    w.view.edit_cell(0, 10, 1)?;
    out.push("== a table of 30 rows and 9 columns".into());
    for what in ["letter", "the next cell"] {
        let mut times = vec![];
        for n in 0..120 {
            let clock = Instant::now();
            if what == "letter" { w.view.typed("x")?; } else { press(&mut w.view, if n % 2 == 0 { VK_TAB } else { VK_RETURN }, &NONE)?; }
            w.paint()?;
            if n >= 20 { times.push(clock.elapsed().as_secs_f64() * 1000.0); }
        }
        times.sort_by(f64::total_cmp);
        out.push(format!("{what:<31} median {:.2} ms, 95% {:.2}, worst {:.2}", times[50], times[95], times[99]));
    }
    unsafe { DestroyWindow(w.handle)?; }
    Ok(())
}

// MARK: Real key presses

fn wait(ms: u64) { let until = Instant::now() + Duration::from_millis(ms); while Instant::now() < until { window::settle(); std::thread::sleep(Duration::from_millis(5)); } }

fn live(gfx: &Rc<Gfx>, ime: Option<&str>, out: &mut Vec<String>) -> Done {
    let w = window::NoteWindow::open(editor(&note("", "")), None, gfx.clone(), Some(false), (460.0, 640.0))?;
    let handle = w.borrow().handle;
    // (Windows lets a program come to the front only once it's had input. A run that was stopped may have left the button down, too.)
    unsafe { SendInput(&[INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dwFlags: MOUSEEVENTF_LEFTUP, ..Default::default() } } }], size_of::<INPUT>() as i32); }
    unsafe { let _ = SetWindowPos(handle, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE); let _ = SetForegroundWindow(handle); }
    wait(400);
    let send = |all: &[INPUT]| -> Done {
        // Only ever into this window.
        let front = unsafe { GetForegroundWindow() };
        let mut class = [0; 64];
        let n = unsafe { GetClassNameW(front, &mut class) } as usize;
        yes!(front == handle || String::from_utf16_lossy(&class[..n]) == "GobyForm", "the check's window isn't in front: {} is", String::from_utf16_lossy(&class[..n]));
        yes!(unsafe { SendInput(all, size_of::<INPUT>() as i32) } == all.len() as u32, "Windows took no keys");
        wait(40);
        Ok(())
    };
    let one = |key: VIRTUAL_KEY, scan: u16, flags: u32| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: key, wScan: scan, dwFlags: KEYBD_EVENT_FLAGS(flags), ..Default::default() } } };
    let chord = |keys: &[VIRTUAL_KEY]| -> Done {
        let far = |k: &VIRTUAL_KEY| if matches!(k.0, 0x21..=0x2E | 0x5B) { 1 } else { 0 };
        send(&keys.iter().map(|k| one(*k, 0, far(k))).chain(keys.iter().rev().map(|k| one(*k, 0, far(k) | 2))).collect::<Vec<_>>())
    };
    let unicode = |t: &str| -> Done { for c in t.encode_utf16() { send(&[one(VIRTUAL_KEY(0), c, 4), one(VIRTUAL_KEY(0), c, 6)])?; } Ok(()) };
    // (Written as it goes too: a run that sticks says where.)
    let progress = std::env::current_exe()?.with_file_name("live-progress.txt");
    let _ = std::fs::remove_file(&progress);
    let mut check = |what: &str, got: String, wanted: &str| {
        out.push(if got == wanted { format!("ok    {what}: {got:?}") } else { format!("FAIL  {what}: {got:?}, wanted {wanted:?}") });
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&progress) { let _ = std::io::Write::write_all(&mut f, format!("{}\n", out.last().unwrap()).as_bytes()); }
    };
    let now = || text(&w.borrow().view);

    for k in [&[VK_OEM_MINUS][..], &[VK_SPACE], &[VK_SHIFT, VK_M], &[VK_I], &[VK_RETURN], &[VK_TAB], &[VK_A]] { chord(k)?; }
    check("typing, Return and Tab", now(), "Mi\n\ta");
    chord(&[VK_MENU, VK_UP])?;
    check("Alt+Up moves the line", now(), "\ta\nMi");
    chord(&[VK_CONTROL, VK_Z])?; chord(&[VK_CONTROL, VK_Z])?;
    check("Ctrl+Z", now(), "Mi\n\t");
    chord(&[VK_CONTROL, VK_Y])?;
    check("Ctrl+Y", now(), "Mi\n\ta");
    chord(&[VK_SHIFT, VK_LEFT])?; chord(&[VK_CONTROL, VK_B])?;
    check("Shift+Left and Ctrl+B", format!("{:?}", w.borrow().view.ed.content.marks.get("bold").map(|s| (s[0].location, s[0].length))), "Some((4, 1))");
    chord(&[VK_CONTROL, VK_X])?; chord(&[VK_CONTROL, VK_V])?;
    check("Ctrl+X and Ctrl+V", now(), "Mi\n\ta");
    chord(&[VK_CONTROL, VK_LEFT])?; chord(&[VK_LEFT])?;
    check("the caret steps over a line's tabs", caret(&w.borrow().view).to_string(), "2");
    chord(&[VK_CONTROL, VK_END])?; unicode("日本👍")?;
    check("text another program types", now(), "Mi\n\ta日本👍");
    agree(&w.borrow().view)?;

    // Accents, on keyboards that have them as dead keys. (' and ` get their pair where there's room for one.) Each only for this window, and unloaded again.
    let on_keyboard = |name: windows::core::PCWSTR, f: &mut dyn FnMut() -> Done| -> Done {
        unsafe {
            let was = GetKeyboardLayout(0);
            let mut had = vec![HKL::default(); GetKeyboardLayoutList(None) as usize];
            GetKeyboardLayoutList(Some(&mut had));
            let new = LoadKeyboardLayoutW(name, KLF_ACTIVATE)?;
            wait(200);
            let done = f();
            let _ = ActivateKeyboardLayout(was, ACTIVATE_KEYBOARD_LAYOUT_FLAGS(0));
            if !had.contains(&new) { let _ = UnloadKeyboardLayout(new); }
            done
        }
    };
    let clear = || -> Done { chord(&[VK_ESCAPE])?; chord(&[VK_CONTROL, VK_A])?; chord(&[VK_BACK])?; chord(&[VK_BACK]) };
    const S: VIRTUAL_KEY = VK_SHIFT;
    let click = |x: f32, y: f32, flags: &[MOUSE_EVENT_FLAGS]| -> Done {
        let s = unsafe { GetDpiForWindow(handle) } as f32 / 96.0;
        let mut p = POINT { x: (x * s) as i32, y: (y * s) as i32 };
        unsafe { let _ = ClientToScreen(handle, &mut p); SetCursorPos(p.x, p.y)?; }
        wait(40);
        send(&flags.iter().map(|f| INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dwFlags: *f, ..Default::default() } } }).collect::<Vec<_>>())
    };
    let both = [MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP];
    if let Some(log) = ime {
        let shown = || String::from_utf16_lossy(&w.borrow().view.text().unwrap_or_default());
        let keys = |t: &str| -> Done { for k in t.bytes() { chord(&[VIRTUAL_KEY(k as u16)])?; } wait(250); Ok(()) };
        let key = |k: VIRTUAL_KEY| -> Done { chord(&[k])?; wait(250); Ok(()) };
        for (name, method, typed, reading, whole) in [("Japanese", JAPANESE, "NIHONGO", "にほんご", "日本語"), ("Pinyin", PINYIN, "NIHAO", "ni'hao", "你好"), ("Bopomofo", BOPOMOFO, "SU3CL3", "你好", "你好")] {
            in_language(method, handle, &mut || {
                // (Bopomofo has chosen by itself, and Pinyin's space takes the first.)
                let choose = || -> Done { if name != "Bopomofo" { key(VK_SPACE)?; } if name != "Pinyin" { key(VK_RETURN)?; } Ok(()) };
                let now = || String::from_utf16_lossy(&w.borrow().view.ed.content.text);
                // Put in without the keyboard, which is the input method's.
                let put = |t: &str| -> Done { wait(250); for c in t.chars() { w.borrow_mut().view.typed(&c.to_string())?; } Ok(()) };
                // The first time, Windows is still loading it.
                clear()?; keys(typed)?; wait(1000); for _ in 0..4 { key(VK_ESCAPE)?; }
                let mut is = |what: &str, got: String, wanted: &str| check(&format!("{name}: {what}"), got, wanted);
                clear()?; keys(typed)?;
                is("composing, on screen", shown(), reading); is("composing, in the core", now(), "");
                if name == "Bopomofo" { key(VK_DOWN)?; } else { key(VK_SPACE)?; if name == "Japanese" { key(VK_SPACE)?; } }
                wait(500);
                if name != "Pinyin" { save(gfx, &on_screen(&gfx.wic, handle, (1400, 1100))?, &log.replace(".txt", &format!("-{name}.png")))?; }
                for _ in 0..5 { key(VK_ESCAPE)?; }
                clear()?; keys(typed)?;
                if name == "Pinyin" { save(gfx, &on_screen(&gfx.wic, handle, (1400, 1100))?, &log.replace(".txt", "-Pinyin.png"))?; }
                choose()?;
                is("chosen, on screen", shown(), whole); is("chosen, in the core", now(), whole);
                chord(&[VK_CONTROL, VK_Z])?; wait(100);
                is("undone", now(), "");
                chord(&[VK_CONTROL, VK_Y])?; wait(100);
                is("done again", now(), whole);
                clear()?; keys(typed)?; for _ in 0..4 { key(VK_ESCAPE)?; }
                is("cancelled, on screen", shown(), ""); is("cancelled, in the core", now(), "");
                clear()?; put("ab")?; key(VK_LEFT)?; keys(typed)?; choose()?;
                is("inside a word", now(), &format!("a{whole}b"));
                clear()?; put("ab")?; chord(&[S, VK_LEFT])?; keys(typed)?; choose()?;
                is("over a selection", now(), &format!("a{whole}"));
                clear()?; put("- a")?; keys(typed)?; choose()?; key(VK_RETURN)?; keys(typed)?; choose()?;
                is("in a list, then Return", now(), &format!("a{whole}\n{whole}"));
                clear()?; clear()?; put("a b")?; w.borrow_mut().view.set_cursors(&[(1, 1), (3, 3)])?; keys(typed)?; choose()?;
                is("at two cursors", now(), &format!("a{whole} b{whole}"));
                clear()?; put(";table a")?; keys(typed)?; choose()?; key(VK_TAB)?; keys(typed)?; choose()?;
                is("in cells", cells(&w.borrow().view), &format!("a{whole}|{whole}"));
                agree(&w.borrow().view)?;
                chord(&[VK_ESCAPE])?; chord(&[VK_DELETE])?;
                clear()?; w.borrow_mut().command(window::Command::Title)?; keys(typed)?; choose()?; key(VK_RETURN)?;
                is("in the title's box", w.borrow().title().unwrap_or("").to_string(), &whole.to_string());
                w.borrow_mut().keys.remove("customTitle");
                // Interrupted halfway: what's there is kept, once, and what comes next goes where it should.
                let half = if name == "Pinyin" { "nihao" } else { reading };
                let halves = |t: String| t.replace('\'', "");
                clear()?; put("one two")?; keys(typed)?;
                let (x, y) = beside(&w.borrow().view, 1);
                click(x, y, &both)?; wait(300);
                is("a click elsewhere", halves(now()), &format!("one two{half}"));
                agree(&w.borrow().view)?;
                is("the caret is where the click was", caret(&w.borrow().view).to_string(), "1");
                for _ in 0..4 { key(VK_ESCAPE)?; }
                clear()?; put("a")?; keys(typed)?;
                send(&[one(VIRTUAL_KEY(0), '!' as u16, 4), one(VIRTUAL_KEY(0), '!' as u16, 6)])?; wait(300);
                is("another program's text", halves(now()).replace('！', "!"), &format!("a{half}!"));
                for _ in 0..4 { key(VK_ESCAPE)?; }
                agree(&w.borrow().view)?;
                clear()?; put("a")?; keys(typed)?;
                unsafe { let _ = SetFocus(None); } wait(300);
                is("the window left", halves(now()), &format!("a{half}"));
                unsafe { let _ = SetFocus(Some(handle)); } wait(300);
                agree(&w.borrow().view)?;
                for _ in 0..4 { key(VK_ESCAPE)?; }
                clear()?; w.borrow_mut().command(window::Command::Title)?; keys(typed)?;
                click(x, y + 200.0, &both)?; wait(300);
                is("the title's box left by a click", now(), "");
                clear()?;
                agree(&w.borrow().view)
            }, wait)?;
        }
        unsafe { DestroyWindow(handle)?; }
        return Ok(());
    }
    type Keys<'a> = &'a [&'a [VIRTUAL_KEY]];
    let quote: &[VIRTUAL_KEY] = &[VK_OEM_7];
    let us: &[(&str, Keys, &str)] = &[
        ("letters with accents", &[quote, &[VK_E], &[VK_OEM_3], &[VK_A], &[S, VK_6], &[VK_O], &[S, VK_OEM_3], &[VK_N], &[S, VK_OEM_7], &[VK_U]], "éàôñü"),
        ("' alone", &[&[VK_A], quote, &[VK_SPACE], &[VK_X]], "a'x"),
        ("` alone", &[&[VK_A], &[VK_OEM_3], &[VK_SPACE], &[VK_X]], "a`x"),
        ("~ alone", &[&[VK_A], &[S, VK_OEM_3], &[VK_SPACE], &[VK_X]], "a~x"),
        ("^ alone", &[&[VK_A], &[S, VK_6], &[VK_SPACE], &[VK_X]], "a^x"),
        ("\" alone", &[&[VK_A], &[S, VK_OEM_7], &[VK_SPACE], &[VK_X]], "a\"x"),
        ("' at the start", &[quote, &[VK_SPACE]], "''"),
        ("~ and ^ twice", &[&[S, VK_OEM_3], &[S, VK_OEM_3], &[S, VK_6], &[S, VK_6]], "~~^^"),
        ("an accent its letter can't have", &[quote, &[VK_X]], "'x'"),
        ("one, then another", &[&[S, VK_6], &[VK_OEM_3], &[VK_X]], "^`x`"),
        ("an accent, then Backspace", &[&[VK_A], &[VK_B], &[S, VK_6], &[VK_BACK]], "ab"),
        ("an accent, then Return", &[&[VK_A], &[S, VK_6], &[VK_RETURN], &[VK_B]], "a^\nb"),
        ("an accent, then Tab", &[&[VK_A], &[S, VK_6], &[VK_TAB], &[VK_B]], "\ta^b"),
        ("an accent, then Ctrl+Z", &[&[VK_A], &[S, VK_6], &[VK_CONTROL, VK_Z]], ""),
        ("an accent over what's selected", &[&[VK_A], &[VK_B], &[S, VK_LEFT], &[S, VK_6], &[VK_SPACE]], "a^"),
        ("an accent, undone", &[&[VK_A], &[VK_SPACE], &[S, VK_6], &[VK_SPACE], &[VK_CONTROL, VK_Z]], ""),
    ];
    let spanish: &[(&str, Keys, &str)] = &[
        ("´ ¨ ` and ^ alone (Spanish)", &[&[VK_OEM_7], &[VK_SPACE], &[S, VK_OEM_7], &[VK_SPACE], &[VK_OEM_1], &[VK_SPACE], &[S, VK_OEM_1], &[VK_SPACE], &[VK_X]], "´¨`^x`"),
        ("ñ and ~ from AltGr (Spanish)", &[&[VK_CONTROL, VK_MENU, VK_4], &[VK_N], &[VK_CONTROL, VK_MENU, VK_4], &[VK_SPACE]], "ñ~"),
    ];
    let french: &[(&str, Keys, &str)] = &[("^ ¨ and ê (French)", &[&[VK_OEM_6], &[VK_SPACE], &[S, VK_OEM_6], &[VK_SPACE], &[VK_OEM_6], &[VK_E]], "^¨ê")];
    let german: &[(&str, Keys, &str)] = &[("^ ´ ` and é (German)", &[&[VK_OEM_5], &[VK_SPACE], &[VK_OEM_6], &[VK_SPACE], &[S, VK_OEM_6], &[VK_SPACE], &[VK_OEM_6], &[VK_E]], "^´`é`")];
    use windows::core::w as wide;
    for (keyboard, cases) in [(wide!("00020409"), us), (wide!("0000040a"), spanish), (wide!("0000040c"), french), (wide!("00000407"), german)] {
        on_keyboard(keyboard, &mut || {
            for (what, keys, wanted) in cases {
                clear()?;
                for k in *keys { chord(k)?; }
                check(what, now(), wanted);
                agree(&w.borrow().view)?;
            }
            Ok(())
        })?;
    }
    // At every cursor, and in a cell.
    on_keyboard(wide!("00020409"), &mut || {
        clear()?; unicode("a b")?;
        w.borrow_mut().view.set_cursors(&[(1, 1), (3, 3)])?;
        for k in [&[S, VK_6][..], &[VK_SPACE], quote, &[VK_E]] { chord(k)?; }
        check("accents at two cursors", now(), "a^é b^é");
        clear()?;
        w.borrow_mut().command(window::Command::Title)?;
        for k in [quote, &[VK_E], &[VK_OEM_3], &[VK_BACK], &[S, VK_6], &[VK_RETURN]] { chord(k)?; }
        check("accents in the title's box", w.borrow().title().unwrap_or("").to_string(), "é^");
        w.borrow_mut().keys.remove("customTitle");
        clear()?; unicode(";table a")?;
        for k in [&[S, VK_6][..], &[VK_SPACE], quote, &[VK_E], &[S, VK_6], &[VK_TAB]] { chord(k)?; }
        check("accents in a cell", cells(&w.borrow().view), "a^é^|");
        agree(&w.borrow().view)?;
        chord(&[VK_ESCAPE])?; chord(&[VK_DELETE])?;
        Ok(())
    })?;
    clear()?;

    // The mouse, a menu, the clipboard and the box for a link's address, in a table.
    let rows_held = || cells(&w.borrow().view);
    // (Backspace again, since it's still a bullet.)
    chord(&[VK_CONTROL, VK_A])?; chord(&[VK_BACK])?; chord(&[VK_BACK])?;
    unicode(";table a")?;
    check("a table named", now(), "\u{FFFC}\n");
    chord(&[VK_TAB])?; unicode("b")?; chord(&[VK_RETURN])?; unicode("c")?;
    check("a table typed", rows_held(), "a|b/c|");
    chord(&[VK_MENU, VK_RETURN])?; unicode("d")?;
    check("Alt+Enter adds a row", rows_held(), "a|b/c|/d|");
    let at = |r, c| cell_at(&w.borrow().view, r, c);
    let (from, to) = (at(0, 0)?, at(1, 1)?);
    click(from.0, from.1, &both)?;
    check("a click goes into a cell", format!("{:?}", w.borrow().view.active()), "Some((0, 0))");
    let (x, y) = at(0, 1)?;
    click(x, y, &both[..1])?; click(from.0, from.1, &[])?; click(to.0, to.1, &both[1..])?;
    check("a drag selects cells", format!("{:?}", w.borrow().view.chosen.map(|c| (c.anchor, c.head))), "Some(((0, 1), (1, 1)))");
    chord(&[VK_CONTROL, VK_C])?;
    let (x, y) = at(2, 1)?;
    click(x, y, &both)?;
    chord(&[VK_CONTROL, VK_V])?;
    check("copied and pasted", rows_held(), "a|b/c|/d|b/|");
    let (x, y) = w.borrow().view.handle_place(0, Hit::Row(0)).ok_or("no handle")?;
    click(x, y, &[])?;
    // (All at once: the menu has the keys until it's gone.)
    let mouse = |f| INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dwFlags: f, ..Default::default() } } };
    let mut menu = vec![mouse(MOUSEEVENTF_RIGHTDOWN), mouse(MOUSEEVENTF_RIGHTUP)];
    for k in [VK_DOWN, VK_DOWN, VK_DOWN, VK_RETURN] { menu.extend([one(k, 0, 0), one(k, 0, 2)]); }
    send(&menu)?;
    check("a row's menu deletes it", rows_held(), "c|/d|b");
    let (x, y) = at(0, 1)?;
    click(x, y, &both)?;
    chord(&[VK_CONTROL, VK_K])?; unicode("goby.example")?; chord(&[VK_RETURN])?;
    check("Ctrl+K puts a link in", format!("{:?}", w.borrow().view.ed.table(0).unwrap().cells[0][1].text.objects.first().map(|o| o.1.json["url"].to_string())), r#"Some("\"https://goby.example\"")"#);
    agree(&w.borrow().view)?;
    chord(&[VK_ESCAPE])?; chord(&[VK_DELETE])?;

    // A checklist: typed, an item ticked, a drag from one to another, and its menu from the keyboard.
    chord(&[VK_CONTROL, VK_A])?; chord(&[VK_BACK])?;
    unicode("-[ one")?; chord(&[VK_RETURN])?; unicode("two")?; chord(&[VK_RETURN])?; unicode("three")?;
    check("a checklist typed", held(&w.borrow().view, 0), "o one|o two|o three");
    let in_list = |at: usize| -> Result<(f32, f32), Box<dyn std::error::Error>> { let w = w.borrow(); Ok(beside(w.view.list_at(0).ok_or("no list")?, at)) };
    let (from, to) = (in_list(1)?, in_list(6)?);
    click(from.0, from.1, &both[..1])?; click(to.0, to.1 - 2.0, &[])?; click(to.0, to.1, &both[1..])?;
    check("a drag selects items whole", format!("{:?}", w.borrow().view.list_at(0).map(|l| l.ends())), "Some((0, 8))");
    let (x, y) = { let w = w.borrow(); at_circle(w.view.list_at(0).ok_or("no list")?, 0) };
    click(x, y, &both)?;
    check("a circle ticks it", held(&w.borrow().view, 0), "x one|o two|o three");
    let (x, y) = middle(w.borrow().view.checklist_parts(0).map(|p| p.dots))?;
    click(x, y, &[])?;
    let mut menu = vec![mouse(MOUSEEVENTF_LEFTDOWN), mouse(MOUSEEVENTF_LEFTUP)];
    for k in [VK_DOWN, VK_DOWN, VK_RETURN] { menu.extend([one(k, 0, 0), one(k, 0, 2)]); }
    send(&menu)?;
    // (There's always a line after a widget to type on.)
    check("its menu dissolves it", now(), "one\ntwo\nthree\n");
    agree(&w.borrow().view)?;
    chord(&[VK_CONTROL, VK_A])?; chord(&[VK_BACK])?; chord(&[VK_BACK])?; unicode("éà'")?;

    // The note's bar: it comes with the pointer and goes with it, its buttons press, and they have menus.
    use goby_win32::bar::{self, Button};
    let middle = |b: Button| -> std::result::Result<(f32, f32), Box<dyn std::error::Error>> {
        let mut c = RECT::default();
        unsafe { GetClientRect(handle, &mut c)?; }
        let scale = unsafe { GetDpiForWindow(handle) } as f32 / 96.0;
        let p = bar::places(c.right as f32 / scale).into_iter().find(|p| p.0 == b).ok_or("no such button")?.1;
        Ok(((p.left + p.right) / 2.0, (p.top + p.bottom) / 2.0))
    };
    let shows = || w.borrow().bar_shows();
    click(200.0, 200.0, &[])?;
    check("the bar's away from the pointer", shows().to_string(), "false");
    let (_, high) = middle(Button::Color)?;
    // (Between Color and Archive, or as near as this narrow window has: where it's dragged by.)
    click((middle(Button::Color)?.0 + middle(Button::Archive)?.0) / 2.0, high, &[])?;
    check("the pointer brings it, where the window's dragged by", shows().to_string(), "true");
    let (x, y) = middle(Button::Bold)?;
    chord(&[VK_CONTROL, VK_A])?;
    click(x, y, &both)?;
    check("its Bold presses", format!("{:?} {}", w.borrow().view.ed.content.marks.get("bold").map(|s| s[0].length), w.borrow().lit(Button::Bold)), "Some(3) true");
    let (x, y) = middle(Button::Color)?;
    click(x, y, &[])?;
    let mut menu = vec![mouse(MOUSEEVENTF_LEFTDOWN), mouse(MOUSEEVENTF_LEFTUP)];
    for k in [VK_DOWN, VK_DOWN, VK_RETURN] { menu.extend([one(k, 0, 0), one(k, 0, 2)]); }
    send(&menu)?; wait(200);
    check("its Color's menu", w.borrow().keys["color"].to_string(), "\"coral\"");
    chord(&[VK_CONTROL, VK_OEM_PLUS])?; chord(&[VK_CONTROL, VK_OEM_PLUS])?; chord(&[VK_CONTROL, VK_OEM_MINUS])?;
    check("Ctrl+= twice and Ctrl+-", w.borrow().view.look.size.to_string(), "15");
    chord(&[VK_CONTROL, VK_0])?;
    check("Ctrl+0", w.borrow().view.look.size.to_string(), "14");
    click(200.0, 200.0, &[])?; wait(100);
    check("and it goes with the pointer", shows().to_string(), "false");
    chord(&[VK_F10])?;
    check("F10 brings it", format!("{} {:?}", shows(), w.borrow().bar_focus), "true Some(Pin)");
    chord(&[VK_ESCAPE])?;
    chord(&[VK_F2])?; unicode("Plans")?; chord(&[VK_RETURN])?;
    check("F2 sets the title", w.borrow().keys["customTitle"].to_string(), "\"Plans\"");

    // Collapsed, with a real pointer: it opens under it, shuts without it, stays open once it's used, and is dragged shut.
    let high = || { let mut r = RECT::default(); unsafe { let _ = GetWindowRect(handle, &mut r); } (r.bottom - r.top) as f32 };
    let state = || { let s = unsafe { GetDpiForWindow(handle) } as f32 / 96.0; format!("{} {}", if w.borrow().strip() { "strip" } else { "open" }, if high() < 40.0 * s { "low" } else { "high" }) };
    let point = |x: f32, y: f32| -> Done { let s = unsafe { GetDpiForWindow(handle) } as f32 / 96.0; let mut p = POINT { x: (x * s) as i32, y: (y * s) as i32 }; unsafe { let _ = ClientToScreen(handle, &mut p); SetCursorPos(p.x, p.y)?; } Ok(()) };
    point(200.0, 200.0)?; wait(100);
    chord(&[VK_CONTROL, VK_SHIFT, VK_M])?; wait(500);
    check("Ctrl+Shift+M collapses it", state(), "strip low");
    point(340.0, 15.0)?; wait(700);
    check("the pointer rests on it", state(), "open high");
    point(200.0, 700.0)?; wait(900);
    check("and leaves it", state(), "strip low");
    point(340.0, 15.0)?; wait(700);
    click(200.0, 200.0, &both)?;
    point(200.0, 700.0)?; wait(900);
    check("clicked in, it stays", state(), "open high");
    let corner = || { let mut r = RECT::default(); unsafe { let _ = GetWindowRect(handle, &mut r); } (r.left, r.top) };
    let was = corner();
    point(340.0, 15.0)?; wait(60);
    yes!(unsafe { GetForegroundWindow() } == handle, "not in front to be dragged");
    // (From another thread: Windows has this one until the window's let go.)
    let its = handle.0 as isize;
    let hand = std::thread::spawn(move || unsafe {
        let press = |f| { SendInput(&[INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dwFlags: f, ..Default::default() } } }], size_of::<INPUT>() as i32); };
        press(MOUSEEVENTF_LEFTDOWN);
        for _ in 0..8 { std::thread::sleep(Duration::from_millis(50)); let mut p = POINT::default(); let _ = GetCursorPos(&mut p); let _ = SetCursorPos(p.x + 6, p.y + 4); }
        std::thread::sleep(Duration::from_millis(500));
        let mut r = RECT::default();
        let _ = GetWindowRect(HWND(its as _), &mut r);
        press(MOUSEEVENTF_LEFTUP);
        r.bottom - r.top
    });
    while !hand.is_finished() { wait(20); }
    let during = hand.join().map_err(|_| "panicked")? as f32;
    check("dragged, it shuts", format!("{}", during < 40.0 * unsafe { GetDpiForWindow(handle) } as f32 / 96.0), "true");
    wait(600);
    check("and stays shut where it's put", format!("{} {}", state(), corner() != was), "strip low true");
    click(340.0, 15.0, &both)?; wait(500);
    check("a click opens it", state(), "open high");
    chord(&[VK_CONTROL, VK_SHIFT, VK_M])?; wait(500);
    check("Ctrl+Shift+M opens it for good", format!("{} {}", state(), w.borrow().kept.collapsed), "open high false");

    // Pinned notes and another program's window, which is over an unpinned one only once it's gone to.
    unsafe { SetWindowPos(handle, Some(HWND_NOTOPMOST), 40, 40, 0, 0, SWP_NOSIZE)?; }
    let pinned = window::NoteWindow::open(editor(&note("pinned", "")), None, gfx.clone(), Some(false), goby_win32::places::Kept { at: Some((700, 60)), pinned: true, ..(300.0, 200.0).into() })?.borrow().handle;
    let mut other = std::process::Command::new(std::env::current_exe()?).arg("other").spawn()?;
    let mut found = HWND::default();
    for _ in 0..40 { wait(50); if let Ok(o) = unsafe { FindWindowW(windows::core::w!("GobyOther"), None) } { found = o; break; } }
    let above = |a: HWND, b: HWND| { let mut n = a; loop { n = match unsafe { GetWindow(n, GW_HWNDNEXT) } { Ok(n) => n, Err(_) => return false }; if n == b { return true; } } };
    let press = |h: HWND| -> Done {
        let mut r = RECT::default();
        unsafe { GetWindowRect(h, &mut r)?; SetCursorPos(r.right - 60, r.bottom - 60)?; }
        wait(60);
        yes!(unsafe { WindowFromPoint({ let mut p = POINT::default(); GetCursorPos(&mut p)?; p }) } == h, "something's over the window to click");
        unsafe { SendInput(&[mouse(MOUSEEVENTF_LEFTDOWN), mouse(MOUSEEVENTF_LEFTUP)], size_of::<INPUT>() as i32); }
        wait(300);
        Ok(())
    };
    let stacked = (|| -> std::result::Result<Vec<String>, Box<dyn std::error::Error>> {
        let mut got = vec![];
        press(handle)?;
        got.push(format!("used {}", above(handle, pinned)));
        press(found)?;
        got.push(format!("left: pinned {}, other over the note {}", above(pinned, found), above(found, handle)));
        press(handle)?;
        got.push(format!("back {}", above(handle, pinned)));
        Ok(got)
    })();
    let _ = other.kill(); let _ = other.wait(); wait(200);
    unsafe { DestroyWindow(pinned)?; }
    check("pinned notes stack", format!("{stacked:?}"), r#"Ok(["used true", "left: pinned true, other over the note true", "back true"])"#);

    // What a screen reader is told (asked from another thread, as one would).
    let window = handle.0 as isize;
    let reader = std::thread::spawn(move || -> windows::core::Result<String> { unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let automation: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_ALL)?;
        let it = automation.ElementFromHandle(HWND(window as _))?;
        let has = automation.CreatePropertyCondition(UIA_IsTextPatternAvailablePropertyId, &true.into())?;
        let buttons = it.FindAll(TreeScope_Children, &automation.CreatePropertyCondition(UIA_ControlTypePropertyId, &UIA_ButtonControlTypeId.0.into())?)?;
        let mut names = vec![];
        for n in 0..buttons.Length()? { names.push(buttons.GetElement(n)?.CurrentName()?.to_string()); }
        let bold = buttons.GetElement(2)?;
        let switch: IUIAutomationTogglePattern = bold.GetCurrentPatternAs(UIA_TogglePatternId)?;
        let was = switch.CurrentToggleState()?;
        switch.Toggle()?;
        std::thread::sleep(Duration::from_millis(200));
        let states = format!("{} then {}", was.0, switch.CurrentToggleState()?.0);
        let it = it.FindFirst(TreeScope_Subtree, &has)?;
        let text: IUIAutomationTextPattern = it.GetCurrentPatternAs(UIA_TextPatternId)?;
        Ok(format!("{}; {}; {states}", text.DocumentRange()?.GetText(-1)?, names.join(", ")))
    } });
    while !reader.is_finished() { wait(20); }
    check("a screen reader finds the text and the bar", format!("{:?}", reader.join().map_err(|_| "panicked")?), r#"Ok("éà'; Pin, Collapse, Bold, Italic, Strikethrough, Code, Highlight, Text Style: Body, Font, Color, Archive, More, Close; 1 then 0")"#);

    let mut area = RECT::default();
    unsafe {
        let _ = SetWindowPos(handle, Some(HWND_NOTOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
        SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut area as *mut _ as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0))?;
    }
    chord(&[VK_LWIN, VK_LEFT])?;
    wait(900);
    let mut b = RECT::default();
    unsafe { GetWindowRect(handle, &mut b)?; }
    let snapped = ((b.right - b.left) - area.right / 2).abs() < 40 && ((b.bottom - b.top) - area.bottom).abs() < 40;
    out.push(format!("{} Win+Left snaps it to half the screen: {} by {}, of {} by {}", if snapped { "ok   " } else { "FAIL " }, b.right - b.left, b.bottom - b.top, area.right, area.bottom));
    if unsafe { GetForegroundWindow() } == handle { chord(&[VK_LWIN, VK_UP])?; wait(700); }
    unsafe { DestroyWindow(handle)?; }
    Ok(())
}

fn main() -> Done {
    let gfx = window::start()?;
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["shots", dir] => return shots(&gfx, dir),
        // Another program's window, for the live checks. (It goes by itself if nothing stops it.)
        ["other"] => {
            unsafe extern "system" fn plain(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT { unsafe { DefWindowProcW(h, m, w, l) } }
            unsafe {
                RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(plain), lpszClassName: windows::core::w!("GobyOther"), ..Default::default() });
                CreateWindowExW(WINDOW_EX_STYLE(0), windows::core::w!("GobyOther"), windows::core::w!("Other"), WS_OVERLAPPEDWINDOW | WS_VISIBLE, 650, 300, 500, 400, None, None, None, None)?;
            }
            wait(20_000);
            return Ok(());
        }
        ["lists"] => { let mut out = vec![]; lists_perf(&gfx, &mut out)?; println!("{}", out.join("\n")); return Ok(()); }
        [what @ ("live" | "ime" | "perf"), log] => {
            // (A crash would leave nothing to read.)
            let crashed = log.to_string();
            std::panic::set_hook(Box::new(move |e| { let _ = std::fs::write(&crashed, format!("FAIL  {e}")); }));
            let mut out = vec![];
            if let Err(e) = if what == "perf" { perf(&gfx, &mut out) } else { live(&gfx, (what == "ime").then_some(log), &mut out) } { out.push(format!("FAIL  {e}")); }
            let failed = out.iter().filter(|l| l.starts_with("FAIL")).count();
            out.push(if failed == 0 { "All passed.".into() } else { format!("{failed} failed.") });
            std::fs::write(format!("{log}.tmp"), out.join("\r\n"))?;
            std::fs::rename(format!("{log}.tmp"), log)?;
            return Ok(());
        }
        _ => {}
    }
    let checks: &[(&str, fn(&Rc<Gfx>) -> Done)] = &[
        ("a_librarys_note_keeps_whats_typed", a_librarys_note_keeps_whats_typed), ("typing_goes_through_the_core", typing_goes_through_the_core),
        ("undo_and_redo_are_the_cores", undo_and_redo_are_the_cores), ("formatting_is_drawn", formatting_is_drawn),
        ("wrapped_lines_hang_under_their_text", wrapped_lines_hang_under_their_text), ("a_new_width_moves_everything", a_new_width_moves_everything), ("empty_items_have_their_marker_and_size", empty_items_have_their_marker_and_size),
        ("folding_hides_and_the_caret_skips_it", folding_hides_and_the_caret_skips_it), ("folded_lines_keep_their_place", folded_lines_keep_their_place), ("chips_are_one_character", chips_are_one_character),
        ("a_cell_is_edited_in_place", a_cell_is_edited_in_place), ("long_cells_wrap", long_cells_wrap),
        ("text_richedit_puts_in_is_typed_once", text_richedit_puts_in_is_typed_once), ("changes_from_elsewhere_are_put_in", changes_from_elsewhere_are_put_in),
        ("the_trial_note_opens_whole", the_trial_note_opens_whole), ("emoji_have_their_colours", emoji_have_their_colours), ("several_cursors", several_cursors),
        ("typed_names_make_widgets_and_stamps", typed_names_make_widgets_and_stamps),
        ("tags_are_chosen_from_the_list", tags_are_chosen_from_the_list),
        ("copying_gives_markdown_and_pasting_makes_structure", copying_gives_markdown_and_pasting_makes_structure),
        ("circles_and_chevrons_are_clicked", circles_and_chevrons_are_clicked),
        ("math_is_edited_and_answered", math_is_edited_and_answered),
        ("tables_are_typed_in", tables_are_typed_in),
        ("tables_are_moved_through_and_left", tables_are_moved_through_and_left),
        ("tables_are_selected_copied_and_dragged", tables_are_selected_copied_and_dragged),
        ("wide_and_long_tables_scroll", wide_and_long_tables_scroll),
        ("several_cursors_in_a_table", several_cursors_in_a_table),
        ("changes_from_elsewhere_in_a_table", changes_from_elsewhere_in_a_table),
        ("anything_done_in_a_table_agrees", anything_done_in_a_table_agrees),
        ("checklists_are_typed_in", checklists_are_typed_in),
        ("checklists_are_gone_through", checklists_are_gone_through),
        ("checked_items_go_into_done", checked_items_go_into_done),
        ("items_are_selected_whole", items_are_selected_whole),
        ("long_checklists_scroll", long_checklists_scroll),
        ("changes_from_elsewhere_in_a_checklist", changes_from_elsewhere_in_a_checklist),
        ("anything_done_in_a_checklist_agrees", anything_done_in_a_checklist_agrees),
        ("anything_done_agrees", anything_done_agrees),
    ];
    let mut failed = 0;
    let only = args.first().map_or("", |a| a);
    for (name, check) in checks.iter().filter(|c| c.0.contains(only)) {
        match check(&gfx) { Ok(()) => println!("ok    {name}"), Err(e) => { failed += 1; println!("FAIL  {name}: {e}"); } }
    }
    println!("{}", if failed == 0 { "All passed.".into() } else { format!("{failed} failed.") });
    if failed > 0 { std::process::exit(1); }
    Ok(())
}
