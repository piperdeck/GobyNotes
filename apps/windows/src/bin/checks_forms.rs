//! The checks of Goby's forms, the settings and what they change.
//!   checks_forms [NAME]     the checks, or the ones with NAME in their name
//!   checks_forms shots DIR  pictures, on a plain colour where Mica would be
use goby_core::editor::Editor;
use goby_core::editor::content::Content;
use goby_win32::form::{Control, Form, Kind, Source, Spot, Value, settle};
use goby_win32::{draw::*, prefs, places, settings, stamps, view::Mods, window};
use serde_json::json;
use std::cell::RefCell;
use std::rc::Rc;
use windows::Win32::Foundation::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

#[path = "../checks_kit.rs"]
mod checks_kit;
use checks_kit::picture;

type Done = std::result::Result<(), Box<dyn std::error::Error>>;
const NONE: Mods = Mods { ctrl: false, shift: false, alt: false };

macro_rules! same { ($got:expr, $wanted:expr, $($what:tt)+) => { match (&$got, &$wanted) { (got, wanted) => if got != wanted { return Err(format!("{}: got {got:?}, wanted {wanted:?}", format!($($what)+)).into()); } } } }
macro_rules! yes { ($ok:expr, $($what:tt)+) => { if !$ok { return Err(format!($($what)+).into()); } } }

fn form(g: &Rc<Gfx>, source: Rc<dyn Source>, size: (f32, f32), dark: bool) -> std::result::Result<RefCell<Form>, Box<dyn std::error::Error>> { Ok(RefCell::new(Form::new(source, g.clone(), HWND::default(), size, 1.0, false, Some(dark))?)) }
fn part(id: &str) -> Spot { Spot::Part(id.into()) }

/// Unknown keys and values are kept, and mean the default; and they're there next time.
fn settings_are_kept(_: &Rc<Gfx>) -> Done {
    same!(prefs::text("defaultColor"), "yellow", "to start with");
    places::keep_text("Settings", r#"{"defaultColor":"ultraviolet","future":[1],"stickyHeadings":false,"defaultFontSize":"big"}"#);
    prefs::read_again();
    same!((prefs::text("defaultColor").as_str(), prefs::number("defaultFontSize"), prefs::on("stickyHeadings")), ("yellow", 14.0, false), "values it doesn't know");
    prefs::set("defaultFont", "mono".into());
    prefs::set("theme", "dark".into());
    prefs::read_again();
    let synced = prefs::synced();
    same!((synced.get("defaultColor"), synced.get("future"), synced.get("defaultFont")), (Some(&json!("ultraviolet")), Some(&json!([1])), Some(&json!("mono"))), "what's kept");
    yes!(!synced.contains_key("theme"), "the theme would sync");
    same!(prefs::text("theme"), "dark", "kept on this device");
    prefs::set("stickyHeadings", serde_json::Value::Null);
    yes!(prefs::on("stickyHeadings") && !prefs::synced().contains_key("stickyHeadings"), "back to its default");
    Ok(())
}

fn aliases_are_read_as_on_the_mac(_: &Rc<Gfx>) -> Done {
    prefs::set("widgetAliases", json!({ "sum": "Total, tot  :add 2nd count", "table": "tot grid", "hr": ";rule" }));
    let got: Vec<String> = prefs::aliases().iter().map(|(a, n)| format!("{a}={n}")).collect();
    same!(got, ["total=sum", "tot=sum", "add=sum", "rule=hr", "grid=table"], "the names");
    let mut ed = Editor::new(Content::from_note(goby_core::note::Note::new()), prefs::editor());
    ed.input(goby_core::editor::Input::Type { text: ";rul".into(), kinds: None }, &[goby_core::parse::Span::new(0, 0)]);
    same!(ed.macros("rul", false), [("rule".to_string(), "hr".to_string())], "offered while it's typed");
    Ok(())
}

fn stamps_are_written_in_every_format(_: &Rc<Gfx>) -> Done {
    let at = "2026-11-19T22:30:05Z";
    let iso = stamps::write(at, false, "iso").ok_or("not a date")?;
    yes!(iso.len() == 16 && iso.starts_with("2026-11-") && iso.ends_with(":30"), "ISO: {iso}");
    same!(stamps::write(at, true, "iso"), Some(iso[..10].to_string()), "a day alone");
    let full = stamps::write(at, false, "rfc3339").unwrap();
    yes!(full.starts_with(&iso.replace(' ', "T")) && full[16..].starts_with(":05") && (full.ends_with('Z') || full.as_bytes()[full.len() - 3] == b':'), "with its zone: {full}");
    let named = stamps::write(at, false, "isoWeekday").unwrap();
    yes!(["Thu", "Fri"].contains(&&named[11..14]) && named.len() == 20, "with its weekday: {named}");
    prefs::set("stampCustomDateTime", "'on' d MMMM yy, h:mm a ''".into());
    let own = stamps::write(at, false, "custom").unwrap();
    yes!(own.starts_with("on ") && own.contains("November 26, ") && own.contains(":30 ") && own.ends_with("M '"), "a pattern of one's own: {own}");
    for f in ["short", "medium", "long"] { let s = stamps::write(at, false, f).unwrap(); yes!(s.contains("30") && s.contains("26") && !s.contains('\u{202F}'), "{f}: {s}"); }
    same!(stamps::write("soon", false, "iso"), None, "what isn't a date");
    Ok(())
}

/// Nothing's over anything else, or outside its row, however narrow the window.
fn every_section_has_room(g: &Rc<Gfx>) -> Done {
    for width in [560.0, 760.0, 1200.0] {
        let f = form(g, settings::source(g)?, (width, 500.0), false)?;
        let sections = f.borrow().sections().len();
        for section in 0..sections {
            f.borrow_mut().go(section);
            let f = f.borrow();
            let mut bottom = 0.0;
            for (n, row) in f.rows.iter().enumerate() {
                let r = f.place_of(&Spot::Words(n)).unwrap();
                yes!(r.top >= bottom - 0.5 && r.right <= width, "section {section}, “{}” is over what's above it, or too wide", row.label);
                bottom = r.bottom;
                let mut left = r.left;
                for p in row.parts.iter().filter(|p| p.control != Control::Words) {
                    let q = f.place_of(&Spot::Part(p.id.clone())).unwrap();
                    yes!(q.left >= left && q.right <= r.right + 0.5 && q.top >= r.top && q.bottom <= r.bottom + 0.5, "at {width}, {} isn't in its row: {q:?} in {r:?}", p.id);
                    left = q.right;
                }
            }
            yes!(f.high >= bottom, "section {section} can't be scrolled to its end");
        }
    }
    Ok(())
}

fn the_controls_change_the_settings(g: &Rc<Gfx>) -> Done {
    let f = form(g, settings::source(g)?, (760.0, 620.0), false)?;
    let does = |what: &dyn Fn(&mut Form)| { what(&mut f.borrow_mut()); settle(&f); };
    does(&|f| f.invoke(&part("pair braces")));
    same!(prefs::get("autoPairsOff"), json!(["braces"]), "one pair off");
    yes!(!prefs::editor().auto_pairs.contains(&(b'{' as u16)) && prefs::editor().auto_pairs.contains(&(b'(' as u16)), "the editor's pairs");
    does(&|f| f.invoke(&part("autoPairs")));
    yes!(f.borrow().part("pair braces").is_none() && prefs::editor().auto_pairs.is_empty(), "every pair off");
    // The keyboard: down to Appearance, and through its controls.
    does(&|f| { f.focus_on(Some(Spot::Section(0))); f.key(VK_DOWN, &NONE); });
    same!(f.borrow().section, 1, "the section below");
    does(&|f| { f.key(VK_TAB, &NONE); });
    same!(f.borrow().focus, Some(part("theme")), "Tab");
    does(&|f| { f.key(VK_DOWN, &NONE); });
    same!(prefs::text("theme"), "light", "the next one in a menu");
    does(&|f| f.choose("defaultColor", 3));
    same!(prefs::text("defaultColor"), COLORS[3], "a color");
    does(&|f| f.choose("sansFont", 1));
    yes!(!prefs::text("sansFont").is_empty() && prefs::face("sans") == prefs::text("sansFont"), "a font");
    does(&|f| f.focus_on(Some(part("newWidth"))));
    does(&|f| { f.key(VK_UP, &NONE); });
    same!((prefs::number("newWidth"), f.borrow().typed("newWidth")), (430.0, Some("430".into())), "a number, by its arrow");
    does(&|f| f.fill("newWidth", "9"));
    same!((prefs::number("newWidth"), f.borrow().typed("newWidth")), (430.0, Some("9".into())), "too small a number, while it's typed");
    does(&|f| f.focus_on(Some(part("newHeight"))));
    same!(f.borrow().typed("newWidth"), Some("430".into()), "and once it's left");
    does(&|f| { f.go(2); f.focus_on(Some(part("alias sum"))); });
    for c in "total".encode_utf16() { does(&|f| { f.edit(windows::Win32::UI::WindowsAndMessaging::WM_CHAR, WPARAM(c as usize), LPARAM(0)); }); }
    same!(prefs::get("widgetAliases"), json!({ "sum": "total" }), "typed");
    does(&|f| f.fill("widgetCharacter", "#"));
    same!(prefs::text("widgetCharacter"), ";", "a character that starts something else");
    does(&|f| f.fill("widgetCharacter", ":"));
    yes!(prefs::text("widgetCharacter") == ":" && f.borrow().rows.iter().any(|r| r.label == ":sum"), "another character");
    does(&|f| { f.go(3); f.choose("level 0 style", 1); f.choose("level 0 backgroundColor", 2); });
    let level = &prefs::numbered_levels()[0];
    same!((level.get("style"), level.get("backgroundColor")), (Some(&json!("upperRoman")), Some(&json!(1))), "a numbered list's look");
    does(&|f| f.invoke(&part("level 0 background")));
    yes!(!f.borrow().part("level 0 backgroundColor").unwrap().on, "a color for a background that's off");
    Ok(())
}

/// A small form: its button by Enter, Esc, and what the source is told.
fn small_forms_answer(g: &Rc<Gfx>) -> Done {
    use goby_win32::form::{Next, Row};
    struct Ask(RefCell<Vec<String>>);
    impl Source for Ask {
        fn title(&self, _: usize) -> String { "Ask".into() }
        fn rows(&self, _: usize) -> Vec<Row> { vec![Row::new("Address").text("url", "", "", "https://", 0.0), Row::new("").button("no", "Cancel").main_button("yes", "Save")] }
        fn act(&self, id: &str, value: Value, _: HWND) -> Next { self.0.borrow_mut().push(format!("{id} {value:?}")); if value == Value::Pressed { Next::Close } else { Next::Stay } }
        fn closed(&self, kept: bool) { self.0.borrow_mut().push(format!("closed {kept}")); }
    }
    for (key, end) in [(VK_RETURN, vec!["url Text(\"a.example\")", "yes Pressed", "closed true"]), (VK_ESCAPE, vec!["url Text(\"a.example\")", "closed false"])] {
        let ask = Rc::new(Ask(RefCell::default()));
        let f = RefCell::new(Form::new(ask.clone(), g.clone(), HWND::default(), (320.0, 200.0), 1.0, true, Some(false))?);
        same!(f.borrow().focus, Some(part("url")), "where the keyboard starts");
        yes!(f.borrow().rows[0].kind == Kind::Card && f.borrow().high > 80.0, "its height");
        f.borrow_mut().fill("url", "a.example");
        f.borrow_mut().key(key, &NONE);
        settle(&f);
        same!(*ask.0.borrow(), end, "what it was told");
    }
    Ok(())
}

fn open_notes_follow(g: &Rc<Gfx>) -> Done {
    prefs::set("theme", "light".into());
    let note = goby_core::note::load(r#"{"id":"7B1D0C52-3E0A-4C55-9A53-0F2C5E6D7A11","formatVersion":2,"text":"one"}"#).map_err(|e| e.0)?;
    let w = window::NoteWindow::hidden(Editor::new(Content::from_note(note), prefs::editor()), None, g.clone(), None, (420.0, 440.0))?;
    yes!(!w.borrow().bar_shows() && !w.borrow().view.look.dark, "to start with");
    prefs::set("autoHideBars", false.into());
    prefs::set("theme", "dark".into());
    prefs::set("serifFont", "Cambria".into());
    prefs::set("tabTypesTab", true.into());
    window::settle();
    let it = w.borrow();
    yes!(it.bar_shows(), "its bar hides");
    yes!(it.view.look.dark, "it's still light");
    yes!(it.view.ed.settings.tab_types_tab, "Tab");
    Ok(())
}

fn shots(g: &Rc<Gfx>, dir: &str) -> Done {
    std::fs::create_dir_all(dir)?;
    for dark in [false, true] {
        for section in 0..4 {
            let mut f = Form::new(settings::source(g)?, g.clone(), HWND::default(), (760.0, 900.0), 2.0, false, Some(dark))?;
            f.go(section);
            if section == 1 { f.key(VK_TAB, &NONE); }
            save(g, &picture(g, 760.0, 900.0, 2.0, |to| f.draw(to, true))?.0, &format!(r"{dir}\settings-{section}-{}.png", if dark { "dark" } else { "light" }))?;
        }
    }
    Ok(())
}

fn main() -> Done {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let g = window::start()?;
    if let [what, dir] = &args[..] && what == "shots" { return shots(&g, dir); }
    let _ = places::KEY.set("Goby-checks-forms");
    let checks: &[(&str, fn(&Rc<Gfx>) -> Done)] = &[
        ("settings_are_kept", settings_are_kept), ("aliases_are_read_as_on_the_mac", aliases_are_read_as_on_the_mac), ("stamps_are_written_in_every_format", stamps_are_written_in_every_format),
        ("every_section_has_room", every_section_has_room), ("the_controls_change_the_settings", the_controls_change_the_settings), ("small_forms_answer", small_forms_answer), ("open_notes_follow", open_notes_follow),
    ];
    let only = args.first().map_or("", |a| a);
    let mut failed = 0;
    for (name, check) in checks.iter().filter(|c| c.0.contains(only)) {
        // Each starts with settings nobody's changed.
        places::forget_everything();
        prefs::read_again();
        match check(&g) { Ok(()) => println!("ok    {name}"), Err(e) => { failed += 1; println!("FAIL  {name}: {e}"); } }
    }
    places::forget_everything();
    println!("{}", if failed == 0 { "All passed.".into() } else { format!("{failed} failed.") });
    if failed > 0 { std::process::exit(1); }
    Ok(())
}
