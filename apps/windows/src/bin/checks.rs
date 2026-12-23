//! The trial's checks (apps/windows/trial/README.md).
//!   checks [NAME]     the checks, or the ones with NAME in their name
//!   checks perf LOG   a keystroke's time in long notes, in a window (needs a desktop)
//!   checks live LOG   real key presses, dead keys and snapping (needs a desktop: takes the keyboard for some seconds)
//!   checks shots DIR  pictures of trial/note.json, light and dark
use goby_core::editor::ffi::Bound;
use goby_core::editor::{Editor, Input, content::Content};
use goby_core::library::NoteLibrary;
use goby_win32::{draw::*, files::Files, view::*, window};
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
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

type Done = Result<(), Box<dyn std::error::Error>>;
const ID: &str = "6F9619FF-8B86-D011-B42D-00C04FC964FF";
const NONE: Mods = Mods { ctrl: false, shift: false, alt: false };
const CTRL: Mods = Mods { ctrl: true, ..NONE };
const SHIFT: Mods = Mods { shift: true, ..NONE };
const ALT: Mods = Mods { alt: true, ..NONE };
const BOTH: Mods = Mods { ctrl: true, shift: true, alt: false };

fn note(text: &str, extra: &str) -> String { format!(r#"{{"id":"{ID}","formatVersion":2,"text":"{text}"{extra}}}"#) }
fn trial() -> String { include_str!("../../trial/note.json").into() }
fn editor(file: &str) -> Editor { Editor::new(Content::from_note(goby_core::note::load(file).map_err(|e| e.0).unwrap()), window::settings()) }
fn view(gfx: &Rc<Gfx>, file: &str, width: i32, height: i32, scale: f32, dark: bool) -> windows::core::Result<View> {
    let ed = editor(file);
    let look = window::look(&ed, dark);
    let mut v = View::new(ed, None, gfx.clone(), look, scale, HWND::default(), window::text_area((width as f32 * scale) as i32, (height as f32 * scale) as i32, scale))?;
    v.focus_all(true)?;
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
    let (ed, bound) = Bound::open(&library, ID.into(), window::settings())?;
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
    press(v, VK_TAB, &NONE)?;
    typed(v, "4")?;
    same!(cell(v, 1, 0), "34", "Tab goes on to the next cell");
    press(v, VK_ESCAPE, &NONE)?;
    yes!(v.editing().is_none(), "Escape goes back to the note");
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

/// Thousands of edits at random, RichEdit compared with the core after each.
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
    same!((v.label(4), rows(v).len()), ("Sum 7 ↑".to_string(), 0), "made");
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
    same!(text(v), "Trip\nbook cabin\ncall sam", "pasted");
    same!([0, 1, 2].map(|k| v.ed.content.lines[k].name().to_string()), ["heading", "checklist", "bullet"], "styles");
    agree(v)?;
    press(v, VK_A, &CTRL)?;
    let c = v.copied().ok_or("nothing copied")?;
    same!((c.markdown.as_str(), c.plain.as_str()), ("# Trip\n- [x] book cabin\n- call sam", "Trip\nbook cabin\ncall sam"), "copied");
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

fn smart_checklists_put_checked_items_away(g: &Rc<Gfx>) -> Done {
    let open = |v: &mut View, k: usize| v.toggle_fold(k, false);
    let v = &mut view(g, &note(r"a\nb\nc\nafter", r#","smartChecklists":true,"styles":[{"line":0,"style":"checklist","checked":false},{"line":1,"style":"checklist","checked":false},{"line":2,"style":"checklist","checked":false}]"#), 460, 640, 1.0, false)?;
    v.select(5, 5)?;
    let (x, y) = v.point(0).ok_or("no place")?;
    click(v, (x - 14.0, y - 4.0), &NONE)?;
    let done = "b\nc\n\u{FFFC}\na\nafter";
    same!((text(v).as_str(), caret(v), v.label(4).as_str()), (done, 3, "Done  1"), "a circle clicked, the caret staying in its line");
    yes!(v.is_hidden(3), "put away");
    agree(v)?;
    open(v, 2)?;
    v.select(5, 5)?;
    press(v, VK_RIGHT, &NONE)?; same!(caret(v), 8, "→ goes past its items");
    press(v, VK_LEFT, &NONE)?; same!(caret(v), 5, "← goes back to its header");
    let p = spot(v, 6); click(v, p, &NONE)?;
    same!(caret(v), 5, "a click on one leaves the caret be");
    typed(v, "z")?;
    same!(text(v), done, "nothing's typed there");
    let p = spot(v, 6); v.moved(p.0, p.1, &NONE)?;
    shot(g, v, 460, 640, 1.0)?;
    let p = middle(v.cross(3))?; click(v, p, &NONE)?;
    same!(text(v), "b\nc\nafter", "its ✕ deletes it");
    v.undo()?;
    same!(text(v), done, "undone");
    let p = middle(v.dots(2))?; click(v, p, &NONE)?;
    same!(v.ask.take(), Some(window::Ask::Done(4)), "its ⋯ is a menu");
    v.act(Input::UncheckDone { at: 4 })?;
    same!(text(v), "b\nc\na\nafter", "all unchecked");
    v.undo()?;
    v.set_smart_checklists(Some(false))?;
    same!((text(v).as_str(), v.ed.content.smart_checklists()), ("b\nc\na\nafter", Some(false)), "turned off for the note");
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
                7..9 => { let (k, m) = &chords[random.below(chords.len())]; what = format!("{k:?} ctrl {} shift {} alt {}", m.ctrl, m.shift, m.alt); press(v, *k, m)?; }
                _ => { let k = random.below(v.ed.content.line_count()); what = format!("fold {k}"); if v.foldable.contains(&k) && !v.is_hidden(k) { v.toggle_fold(k, random.below(2) == 0)?; } }
            }
            agree(v)?;
            if n % 50 == 0 { shot(g, v, 460, 640, 1.0)?; }
            Ok(())
        })();
        if let Err(e) = done { return Err(format!("edit {n} ({what}) at {at} to {to}, folds {folds:?} then {:?}: {e}", v.folds).into()); }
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
        window::draw(v, &to, scale, w as i32)?;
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
        let (ed, bound) = Bound::open(&library, ID.into(), window::settings())?;
        let w = window::NoteWindow::open(ed, Some(bound), gfx.clone(), Some(false), (460.0, 640.0), false)?;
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
    Ok(())
}

// MARK: Real key presses

fn wait(ms: u64) { let until = Instant::now() + Duration::from_millis(ms); while Instant::now() < until { window::settle(); std::thread::sleep(Duration::from_millis(5)); } }

fn live(gfx: &Rc<Gfx>, out: &mut Vec<String>) -> Done {
    let w = window::NoteWindow::open(editor(&note("", "")), None, gfx.clone(), Some(false), (460.0, 640.0), false)?;
    let handle = w.borrow().handle;
    unsafe { let _ = SetWindowPos(handle, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE); let _ = SetForegroundWindow(handle); }
    wait(400);
    let send = |all: &[INPUT]| -> Done {
        // Only ever into this window.
        yes!(unsafe { GetForegroundWindow() } == handle, "the check's window isn't in front");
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
    let mut check = |what: &str, got: String, wanted: &str| out.push(if got == wanted { format!("ok    {what}: {got:?}") } else { format!("FAIL  {what}: {got:?}, wanted {wanted:?}") });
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

    // US-International, whose ' " ` ~ ^ are dead keys. Only for this window, and unloaded again.
    unsafe {
        let was = GetKeyboardLayout(0);
        let mut had = vec![HKL::default(); GetKeyboardLayoutList(None) as usize];
        GetKeyboardLayoutList(Some(&mut had));
        let dead = LoadKeyboardLayoutW(windows::core::w!("00020409"), KLF_ACTIVATE)?;
        wait(200);
        let done = (|| -> Done {
            chord(&[VK_CONTROL, VK_A])?; chord(&[VK_BACK])?;
            for k in [VK_OEM_7, VK_E, VK_OEM_3, VK_A, VK_OEM_7, VK_SPACE] { chord(&[k])?; }
            Ok(())
        })();
        let _ = ActivateKeyboardLayout(was, ACTIVATE_KEYBOARD_LAYOUT_FLAGS(0));
        if !had.contains(&dead) { let _ = UnloadKeyboardLayout(dead); }
        done?;
    }
    check("dead keys", now(), "éà'");

    // What a screen reader is told (asked from another thread, as one would).
    let window = handle.0 as isize;
    let reader = std::thread::spawn(move || -> windows::core::Result<String> { unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let automation: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_ALL)?;
        let it = automation.ElementFromHandle(HWND(window as _))?;
        let has = automation.CreatePropertyCondition(UIA_IsTextPatternAvailablePropertyId, &true.into())?;
        let it = it.FindFirst(TreeScope_Subtree, &has)?;
        let text: IUIAutomationTextPattern = it.GetCurrentPatternAs(UIA_TextPatternId)?;
        Ok(text.DocumentRange()?.GetText(-1)?.to_string())
    } });
    while !reader.is_finished() { wait(20); }
    check("a screen reader finds the text", format!("{:?}", reader.join().map_err(|_| "panicked")?), r#"Ok("éà'")"#);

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
        [what @ ("live" | "perf"), log] => {
            let mut out = vec![];
            if let Err(e) = if what == "live" { live } else { perf }(&gfx, &mut out) { out.push(format!("FAIL  {e}")); }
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
        ("smart_checklists_put_checked_items_away", smart_checklists_put_checked_items_away),
        ("circles_and_chevrons_are_clicked", circles_and_chevrons_are_clicked),
        ("math_is_edited_and_answered", math_is_edited_and_answered),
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
