//! Settings (specs/features/settings.md): what's in each section, and which setting each control changes.
use crate::draw::*;
use crate::form::{self, Control, Form, Next, Row, Source, Value, Where};
use crate::{prefs, stamps};
use goby_core::editor::MACROS;
use serde_json::{Value as Json, json};
use std::cell::RefCell;
use std::rc::{Rc, Weak};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

const SECTIONS: [&str; 6] = ["General", "Appearance", "Widgets", "Lists and Dates", "Sync", "Export"];
const SYNC: usize = 4;
/// The keys whose controls are a menu of names, by what each name stands for.
const THEMES: [(&str, &str); 3] = [("system", "Match Windows"), ("light", "Light"), ("dark", "Dark")];
pub(crate) const STYLES: [(&str, &str); 5] = [("numbers", "1, 2, 3"), ("upperRoman", "I, II, III"), ("lowerRoman", "i, ii, iii"), ("upperLetters", "A, B, C"), ("lowerLetters", "a, b, c")];
pub(crate) const PUNCTUATION: [(&str, &str); 7] = [("period", "1."), ("parenthesis", "1)"), ("parentheses", "(1)"), ("dash", "1–"), ("none", "1 alone"), ("circle", "1 in a circle"), ("square", "1 in a square")];
pub(crate) const BACKGROUNDS: [&str; 7] = ["Gray", "Orange", "Blue", "Green", "Purple", "Pink", "Teal"];
const STAMPS: [&str; 7] = ["ISO 8601", "ISO 8601 with weekday", "ISO 8601 with seconds and time zone", "Windows, short", "Windows, medium", "Windows, long", "Custom"];
const FONTS_SET: [(&str, &str, &str); 3] = [("sansFont", "Sans-Serif", "Segoe UI"), ("serifFont", "Serif", "Georgia"), ("monoFont", "Monospaced", "Cascadia Mono")];

/// What typing a widget's name makes, for the list of names.
pub fn about(name: &str) -> &'static str {
    match name {
        "sum" => "Adds up the numbers", "count" => "Counts words, lines, sentences…", "math" => "Works out sums like 3 + 4 =", "end" => "Stops other widgets looking further",
        "hr" => "A horizontal rule", "paste" => "Writes out what you copy", "numlist" => "An item in a numbered list", "table" => "A grid of cells, like a small spreadsheet",
        "toc" => "A table of contents of the headings", "checklist" => "A checklist, with what's done put away", "now" => "A date and time stamp", "today" => "A date stamp", _ => "",
    }
}

/// A color by its name, as people read it.
pub fn titled(name: &str) -> String { name[..1].to_uppercase() + &name[1..] }
pub(crate) fn names(all: &[(&str, &str)]) -> Vec<String> { all.iter().map(|a| a.1.into()).collect() }
pub(crate) fn place(all: &[(&str, &str)], now: &str) -> usize { all.iter().position(|a| a.0 == now).unwrap_or(0) }

/// What's behind a numbered list's labels, with its color.
pub(crate) fn backgrounds(at: usize) -> Control {
    Control::Choice { all: BACKGROUNDS.iter().enumerate().map(|(n, name)| (name.to_string(), Some(n.checked_sub(1).map_or(0x8E8E93, |n| WIDGET_COLORS[n])))).collect(), at }
}

struct Settings { gfx: Rc<Gfx>, families: Vec<String>, fixed: Vec<String> }

impl Settings {
    fn general(&self) -> Vec<Row> {
        let mut out: Vec<Row> = crate::places::starts_with_windows().map(|on| Row::new("Start Goby when you sign in to Windows").help("The notes you left open come back, without All Notes.").switch("startUp", on)).into_iter().collect();
        out.extend([
            Row::new("Auto-hide title bars").help("Show a note's title bar only when the pointer reaches its top edge.").switch("autoHideBars", prefs::on("autoHideBars")),
            Row::heading("Typing"),
            Row::new("Automatically close quotation marks and brackets").help("Quotation marks, brackets and backticks close themselves as you type.").switch("autoPairs", prefs::on("autoPairs")),
        ]);
        if prefs::on("autoPairs") {
            let off = prefs::get("autoPairsOff");
            for (key, pair, name) in prefs::PAIRS { out.push(Row::new(&format!("{pair}   {name}")).inner().switch(&format!("pair {key}"), !off.as_array().is_some_and(|all| all.iter().any(|o| o == key)))); }
        }
        out.extend([
            Row::new("Check spelling").help("Words Windows doesn't know are underlined. Right-click one to correct it.").switch("spellChecking", prefs::on("spellChecking")),
            Row::new("Smart quotes").help("Straight quotation marks become curly ones as you type.").switch("smartQuotes", prefs::on("smartQuotes")),
            Row::new("Automatically create checklist widgets").help("Making a line a checklist, or pasting one, makes a checklist widget, which puts checked items away under Done.").switch("autoChecklistWidgets", prefs::on("autoChecklistWidgets")),
            Row::new("Number the lines of code blocks").switch("codeLineNumbers", prefs::on("codeLineNumbers")),
            Row::new("Sticky headings").help("The headings of what's showing stay at the top of the note as it scrolls.").switch("stickyHeadings", prefs::on("stickyHeadings")),
            Row::new("Tab key").choice("tabTypesTab", "", vec!["Tab and Shift+Tab indent and outdent".into(), "Tab types a tab".into()], prefs::on("tabTypesTab") as usize),
        ]);
        out
    }
    fn appearance(&self) -> Vec<Row> {
        let mut out = vec![Row::new("Theme").choice("theme", "", names(&THEMES), place(&THEMES, &prefs::text("theme"))), Row::heading("Fonts")];
        for (key, name, own) in FONTS_SET {
            let (all, now) = (self.fonts(key), prefs::text(key));
            let at = if now.is_empty() { 0 } else { all.iter().position(|f| *f == now).map_or(0, |n| n + 1) };
            out.push(Row::new(name).choice(key, "", std::iter::once(format!("Goby's own ({own})")).chain(all).collect(), at));
        }
        let (color, dark) = (prefs::text("defaultColor"), crate::theme::is_dark());
        out.extend([
            Row::heading("New notes"),
            Row::new("Font").choice("defaultFont", "", names(&FONTS), place(&FONTS, &prefs::text("defaultFont"))),
            Row::new("Text size").choice("defaultFontSize", "", self.sizes().iter().map(f32::to_string).collect(), self.sizes().iter().position(|s| *s == prefs::number("defaultFontSize")).unwrap_or(0)),
            Row::new("Color").with("defaultColor", "", Control::Choice { all: COLORS.iter().map(|c| (titled(c), Some(paper(c, dark)))).collect(), at: COLORS.iter().position(|c| *c == color).unwrap_or(0) }),
            Row::new("Size").number("newWidth", "Width", prefs::number("newWidth"), (120.0, 4000.0, 10.0)).said("×").number("newHeight", "Height", prefs::number("newHeight"), (120.0, 4000.0, 10.0)),
            Row::heading("Reader layout"),
            Row::new("Keep lines short in wide notes").help("The text keeps to a column in the middle of the note.").switch("readerLayout", prefs::on("readerLayout")),
        ]);
        if prefs::on("readerLayout") {
            out.extend([
                Row::new("Maximum line length").inner().number("readerWidth", "Maximum line length", prefs::number("readerWidth"), (400.0, 1200.0, 20.0)),
                Row::new("List the headings in the margin").inner().switch("readerContents", prefs::on("readerContents")),
            ]);
        }
        out
    }
    /// The sizes to choose from, with the one that's set (another device's may be in between).
    fn sizes(&self) -> Vec<f32> {
        let (mut all, now) = (SIZES.to_vec(), prefs::number("defaultFontSize"));
        if !all.contains(&now) { all.push(now); all.sort_by(f32::total_cmp); }
        all
    }
    /// The fonts for a setting, with the one that's set, even if it's gone.
    fn fonts(&self, key: &str) -> Vec<String> {
        let (mut all, now) = (if key == "monoFont" { &self.fixed } else { &self.families }.clone(), prefs::text(key));
        if !now.is_empty() && !all.contains(&now) { all.insert(0, now); }
        all
    }
    fn widgets(&self) -> Vec<Row> {
        let mark = prefs::text("widgetCharacter");
        let mut out = vec![Row::new("Widget character").help(&format!("Typed before a widget's name, like {mark}sum")).text("widgetCharacter", "", &mark, ";", 48.0), Row::heading("Aliases")];
        let typed = prefs::get("widgetAliases");
        for name in MACROS { out.push(Row::new(&format!("{mark}{name}")).help(about(name)).text(&format!("alias {name}"), "", typed[name].as_str().unwrap_or(""), "none", 180.0)); }
        out.push(Row::words(&format!("Other names to type after {mark}, like {mark}total for {mark}sum. Separate several with commas.")));
        out
    }
    fn lists(&self) -> Vec<Row> {
        let mark = prefs::text("widgetCharacter");
        let mut out = vec![Row::heading("Numbered lists")];
        for (n, level) in prefs::numbered_levels().iter().enumerate() {
            let get = |key: &str| level.get(key).and_then(Json::as_str).unwrap_or("").to_string();
            let (behind, color) = (level.get("background") != Some(&Json::Bool(false)), level.get("backgroundColor").and_then(Json::as_u64).map_or(0, |c| c as usize + 1).min(6));
            out.push(Row::new(&format!("Level {}", n + 1)).choice(&format!("level {n} style"), "Style", names(&STYLES), place(&STYLES, &get("style"))).choice(&format!("level {n} punctuation"), "Punctuation", names(&PUNCTUATION), place(&PUNCTUATION, &get("punctuation")))
                .with(&format!("level {n} background"), "Background", Control::Switch(behind)).with(&format!("level {n} backgroundColor"), "Background color", backgrounds(color)).only_if(behind));
        }
        out.push(Row::words(&format!("How a {mark}numlist looks at each level of indentation. Deeper levels take turns with these. A list whose look you've changed by clicking one of its numbers keeps it.")));
        let (format, now) = (prefs::text("stampFormat"), now());
        let written = |f: &str, day: bool| stamps::write(&now, day, f).unwrap_or_default();
        out.push(Row::heading("Date stamps"));
        out.push(Row::new("Format").choice("stampFormat", "", prefs::STAMP_FORMATS.iter().zip(STAMPS).map(|(f, name)| if *f == "custom" { name.into() } else { format!("{name}  ·  {}", written(f, false)) }).collect(), prefs::STAMP_FORMATS.iter().position(|f| *f == format).unwrap_or(0)));
        if format == "custom" {
            out.push(Row::new(&format!("{mark}now")).inner().text("stampCustomDateTime", "", &prefs::text("stampCustomDateTime"), "yyyy-MM-dd HH:mm", 220.0));
            out.push(Row::new(&format!("{mark}today")).inner().text("stampCustomDate", "", &prefs::text("stampCustomDate"), "yyyy-MM-dd", 220.0));
        }
        out.push(Row::words(&format!("Now: [{}]  [{}]", written(&format, false), written(&format, true))));
        out.push(Row::words(&format!("How {mark}now and {mark}today are written, between square brackets, when copied to other apps or exported.{}", if format == "custom" { " Patterns use Unicode date symbols, like yyyy-MM-dd HH:mm." } else { "" })));
        out
    }
    fn export(&self) -> Vec<Row> {
        let chosen = prefs::text("exportStylesheet");
        let own = crate::export::default_stylesheet().to_string_lossy().to_string();
        let mut row = Row::new("Stylesheet").button("showStyles", "Show").button("chooseStyles", "Choose…");
        if !chosen.is_empty() { row = row.button("ownStyles", "Use Goby's"); }
        vec![row, Row::words(if chosen.is_empty() { &own } else { &chosen }),
            Row::words("Notes exported as HTML are styled by this file. Goby makes it the first time it's needed, with a style for every part of a note and notes on how to change them. Delete it to go back to Goby's own styles.")]
    }
}

fn choose_styles(window: HWND) -> Result<Option<String>> {
    use windows::Win32::UI::Shell::{Common::COMDLG_FILTERSPEC, FileOpenDialog, IFileOpenDialog};
    unsafe {
        let ask: IFileOpenDialog = windows::Win32::System::Com::CoCreateInstance(&FileOpenDialog, None, windows::Win32::System::Com::CLSCTX_INPROC_SERVER)?;
        ask.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: w!("Stylesheets"), pszSpec: w!("*.css") }])?;
        if ask.Show(Some(window)).is_err() { return Ok(None); }
        Ok(Some(crate::export::chosen(&ask.GetResult()?)?.to_string_lossy().into()))
    }
}

impl Source for Settings {
    fn title(&self, _: usize) -> String { "Goby Settings".into() }
    fn sections(&self) -> Vec<&'static str> { SECTIONS.into() }
    fn rows(&self, section: usize) -> Vec<Row> { match section { 0 => self.general(), 1 => self.appearance(), 2 => self.widgets(), 3 => self.lists(), SYNC => crate::sync_form::rows(), _ => self.export() } }
    fn closed(&self, _: bool) { crate::sync_form::closed(); }
    fn act(&self, id: &str, value: Value, window: HWND) -> Next {
        if let Some(id) = id.strip_prefix("sync ") { crate::sync_form::act(id, value, window, &self.gfx); return Next::Stay; }
        let (what, name) = id.split_once(' ').unwrap_or((id, ""));
        match (what, value) {
            ("startUp", Value::On(on)) => crate::places::start_with_windows(on),
            ("pair", Value::On(on)) => {
                let mut off: Vec<Json> = prefs::get("autoPairsOff").as_array().cloned().unwrap_or_default();
                off.retain(|o| o != name);
                if !on { off.push(name.into()); }
                prefs::set("autoPairsOff", off.into());
            }
            ("alias", Value::Text(text)) => {
                let Json::Object(mut all) = prefs::get("widgetAliases") else { return Next::Stay };
                if text.trim().is_empty() { all.remove(name); } else { all.insert(name.into(), text.into()); }
                prefs::set("widgetAliases", all.into());
            }
            ("level", value) => {
                let Some((n, key)) = name.split_once(' ').and_then(|(n, key)| Some((n.parse::<usize>().ok()?, key))) else { return Next::Stay };
                let mut levels = prefs::numbered_levels();
                let Some(level) = levels.get_mut(n) else { return Next::Stay };
                match (key, value) {
                    ("style", Value::At(k)) => { level.insert(key.into(), STYLES[k].0.into()); }
                    ("punctuation", Value::At(k)) => { level.insert(key.into(), PUNCTUATION[k].0.into()); }
                    ("backgroundColor", Value::At(0)) => { level.remove(key); }
                    ("backgroundColor", Value::At(k)) => { level.insert(key.into(), (k - 1).into()); }
                    (_, Value::On(on)) => { level.insert(key.into(), on.into()); }
                    _ => {}
                }
                prefs::set("numlistLevels", json!(levels));
            }
            ("showStyles", Value::Pressed) => if let Err(e) = crate::export::stylesheet().map_err(|e| e.to_string()).and_then(|p| crate::export::reveal(&p).map_err(|e| e.message())) { crate::app::tell(&format!("The stylesheet couldn't be shown.\n\n{e}")); },
            ("chooseStyles", Value::Pressed) => match choose_styles(window) { Ok(Some(path)) => prefs::set("exportStylesheet", path.into()), Ok(None) => {} Err(e) => eprintln!("Goby: choosing a stylesheet: {e}") },
            ("ownStyles", Value::Pressed) => prefs::set("exportStylesheet", Json::Null),
            (_, Value::On(on)) => prefs::set(id, on.into()),
            ("tabTypesTab", Value::At(n)) => prefs::set(id, (n == 1).into()),
            ("theme", Value::At(n)) => prefs::set(id, THEMES[n].0.into()),
            ("defaultFont", Value::At(n)) => prefs::set(id, FONTS[n].0.into()),
            ("defaultColor", Value::At(n)) => prefs::set(id, COLORS[n].into()),
            ("defaultFontSize", Value::At(n)) => prefs::set(id, json!(self.sizes()[n])),
            ("stampFormat", Value::At(n)) => prefs::set(id, prefs::STAMP_FORMATS[n].into()),
            (_, Value::At(n)) => prefs::set(id, n.checked_sub(1).map_or(json!(""), |n| self.fonts(id)[n].clone().into())),
            // (A size still being typed is set once it's one that can be.)
            ("readerWidth", Value::Text(t)) => if let Some(n) = t.trim().parse::<f64>().ok().filter(|n| (400.0..=1200.0).contains(n)) { prefs::set(id, json!(n)); },
            ("newWidth" | "newHeight", Value::Text(t)) => if let Some(n) = t.trim().parse::<f64>().ok().filter(|n| (120.0..=4000.0).contains(n)) { prefs::set(id, json!(n)); },
            ("widgetCharacter", Value::Text(t)) => if let Some(c) = t.chars().last().map(String::from).filter(|c| prefs::is_widget_character(c)) { prefs::set(id, c.into()); },
            (_, Value::Text(t)) => prefs::set(id, t.into()),
            _ => {}
        }
        Next::Stay
    }
}

/// Every font family there is, and those whose letters are all as wide.
fn families(gfx: &Gfx) -> Result<(Vec<String>, Vec<String>)> {
    unsafe {
        let mut fonts = None;
        gfx.write.GetSystemFontCollection(&mut fonts, false)?;
        let fonts = fonts.ok_or(E_FAIL)?;
        let (mut all, mut fixed) = (vec![], vec![]);
        for n in 0..fonts.GetFontFamilyCount() {
            let family = fonts.GetFontFamily(n)?;
            let names = family.GetFamilyNames()?;
            let (mut at, mut there) = (0, BOOL::default());
            names.FindLocaleName(w!("en-us"), &mut at, &mut there)?;
            if !there.as_bool() { at = 0; }
            let mut name = vec![0u16; names.GetStringLength(at)? as usize + 1];
            names.GetString(at, &mut name)?;
            let name = String::from_utf16_lossy(&name[..name.len() - 1]);
            let regular = family.GetFirstMatchingFont(DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL)?;
            if regular.cast::<IDWriteFont1>().is_ok_and(|f| f.IsMonospacedFont().as_bool()) { fixed.push(name.clone()); }
            all.push(name);
        }
        for list in [&mut all, &mut fixed] { list.sort_by_key(|n| n.to_lowercase()); }
        Ok((all, fixed))
    }
}

pub fn source(gfx: &Rc<Gfx>) -> Result<Rc<dyn Source>> { let (families, fixed) = families(gfx)?; Ok(Rc::new(Settings { gfx: gfx.clone(), families, fixed })) }

/// The one window, in front.
pub fn open(gfx: Rc<Gfx>, dark: Option<bool>) -> Result<Rc<RefCell<Form>>> {
    thread_local! { static OPEN: RefCell<Weak<RefCell<Form>>> = const { RefCell::new(Weak::new()) }; }
    if let Some(form) = OPEN.with_borrow(Weak::upgrade) {
        let window = form.borrow().handle;
        unsafe { if IsIconic(window).as_bool() { let _ = ShowWindow(window, SW_RESTORE); } let _ = SetForegroundWindow(window); }
        return Ok(form);
    }
    let form = form::open(source(&gfx)?, gfx, Where::Window(760.0, 620.0), dark)?;
    OPEN.set(Rc::downgrade(&form));
    Ok(form)
}
