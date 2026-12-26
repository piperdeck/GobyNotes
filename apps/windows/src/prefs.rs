//! The settings (specs/features/settings.md), in the registry: the synced ones as one JSON object, whose keys are
//! format/Settings.md's, and this device's own as another. A value this version doesn't understand means the default, and
//! is kept as it is.
use crate::draw::{COLORS, FONTS, Rgb};
use crate::places;
use goby_core::editor::{MACROS, Settings, SmartQuotes};
use serde_json::{Map, Value as Json, json};
use std::cell::RefCell;
use std::sync::Mutex;
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::BOOL;

type Keys = Map<String, Json>;

/// Sent to each of Goby's windows when a setting changed.
pub const CHANGED: u32 = WM_APP + 4;

/// The settings that stay on this device, and what each is to start with.
fn device_default(key: &str) -> Option<Json> {
    Some(match key {
        "theme" => json!("system"),
        // (Empty: Goby's own choice.)
        "sansFont" | "serifFont" | "monoFont" | "codeFont" | "exportStylesheet" => json!(""),
        "newWidth" => json!(420.0),
        "newHeight" => json!(440.0),
        "autoHideBars" | "readerLayout" | "readerContents" => json!(true),
        "readerWidth" => json!(680.0),
        "tabTypesTab" | "smartQuotes" => json!(false),
        "widgetCharacter" => json!(";"),
        _ => return None,
    })
}
/// The synced ones (format/Settings.md, "Keys").
fn synced_default(key: &str) -> Json {
    match key {
        "defaultColor" | "highlightColor" => json!("yellow"),
        "defaultFont" => json!("sans"),
        "defaultFontSize" => json!(14.0),
        "autoPairs" | "spellChecking" | "autoChecklistWidgets" | "codeLineNumbers" | "stickyHeadings" => json!(true),
        "stampFormat" => json!("iso"),
        "stampCustomDateTime" => json!("yyyy-MM-dd HH:mm"),
        "stampCustomDate" => json!("yyyy-MM-dd"),
        "autoPairsOff" | "numlistLevels" => json!([]),
        "widgetAliases" | "tagColors" => json!({}),
        _ => Json::Null,
    }
}

/// The colors tags can have, and what each is.
pub const TAG_COLORS: [(&str, Rgb); 9] = [("red", 0xFF3B30), ("orange", 0xFF9500), ("yellow", 0xFFCC00), ("green", 0x34C759), ("teal", 0x30B0C7), ("blue", 0x007AFF), ("purple", 0xAF52DE), ("pink", 0xFF2D55), ("gray", 0x8E8E93)];
pub fn tag_shade(color: &str) -> Rgb { TAG_COLORS.iter().find(|c| c.0 == color).map_or(0x8E8E93, |c| c.1) }
pub const HIGHLIGHTS: [&str; 5] = ["yellow", "green", "blue", "pink", "purple"];
pub const STAMP_FORMATS: [&str; 7] = ["iso", "isoWeekday", "rfc3339", "short", "medium", "long", "custom"];
/// The pairs that can close themselves: the setting's name, the pair, and what it's called.
pub const PAIRS: [(&str, &str, &str); 7] = [
    ("doubleQuotes", "\"\"", "Double quotation marks"), ("singleQuotes", "''", "Single quotation marks"), ("parentheses", "()", "Parentheses"), ("brackets", "[]", "Square brackets"),
    ("braces", "{}", "Curly braces"), ("angleBrackets", "<>", "Angle brackets"), ("backticks", "``", "Backticks"),
];

/// Whether a value is one this version can use for a key.
fn is_good(key: &str, v: &Json) -> bool {
    let one_of = |all: &[&str]| v.as_str().is_some_and(|v| all.contains(&v));
    match key {
        "theme" => one_of(&["system", "light", "dark"]),
        "defaultColor" => one_of(&COLORS),
        "defaultFont" => v.as_str().is_some_and(|v| FONTS.iter().any(|f| f.0 == v)),
        "highlightColor" => one_of(&HIGHLIGHTS),
        "stampFormat" => one_of(&STAMP_FORMATS),
        "widgetCharacter" => v.as_str().is_some_and(is_widget_character),
        "defaultFontSize" => v.as_f64().is_some_and(|n| (1.0..=400.0).contains(&n)),
        "newWidth" | "newHeight" => v.as_f64().is_some_and(|n| (120.0..=4000.0).contains(&n)),
        "readerWidth" => v.as_f64().is_some_and(|n| (400.0..=1200.0).contains(&n)),
        _ => {
            let like = device_default(key).unwrap_or_else(|| synced_default(key));
            std::mem::discriminant(v) == std::mem::discriminant(&like)
        }
    }
}
/// Not a letter, digit or space, nor what starts lists, headings, quotes, tags or code, or closes itself.
pub fn is_widget_character(text: &str) -> bool {
    let mut all = text.chars();
    let (Some(c), None) = (all.next(), all.next()) else { return false };
    c.len_utf16() == 1 && !c.is_alphanumeric() && !c.is_whitespace() && !c.is_control() && !"#-*>[]`(){}<\"'“”‘’".contains(c)
}

struct Prefs { synced: Keys, device: Keys }

const SYNCED: &str = "Settings";
const DEVICE: &str = "DeviceSettings";

/// (Not only for the windows' thread: sync asks for them from its own.)
static ALL: Mutex<Option<Prefs>> = Mutex::new(None);

/// Whether they're kept: the checks have settings of their own, which go with them.
fn are_kept() -> bool { places::KEY.get().is_some() }
fn with<T>(f: impl FnOnce(&mut Prefs) -> T) -> T {
    f(ALL.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(|| {
        let read = |name| if are_kept() { places::text(name).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default() } else { Keys::new() };
        Prefs { synced: read(SYNCED), device: read(DEVICE) }
    }))
}

/// Forgets what's been read, so the next one asked for is read again (the checks).
pub fn read_again() { *ALL.lock().unwrap_or_else(|e| e.into_inner()) = None; }

/// A setting, or its default.
pub fn get(key: &str) -> Json {
    let device = device_default(key);
    let kept = with(|p| if device.is_some() { &p.device } else { &p.synced }.get(key).cloned());
    kept.filter(|v| is_good(key, v)).or(device).unwrap_or_else(|| synced_default(key))
}
pub fn on(key: &str) -> bool { get(key) == true }
pub fn number(key: &str) -> f32 { get(key).as_f64().unwrap_or(0.0) as f32 }
pub fn text(key: &str) -> String { get(key).as_str().unwrap_or("").into() }

/// Changes a setting (`null`: back to its default), and tells every window.
pub fn set(key: &str, value: Json) {
    if value == get(key) { return; }
    let device = device_default(key).is_some();
    if !device { crate::sync::setting(key, &value); }
    with(|p| {
        let keys = if device { &mut p.device } else { &mut p.synced };
        if value.is_null() { keys.remove(key); } else { keys.insert(key.into(), value); }
    });
    if device { keep(DEVICE) } else { keep(SYNCED) }
    tell();
}
fn keep(name: &str) {
    if !are_kept() { return; }
    let text = with(|p| Json::Object(if name == DEVICE { p.device.clone() } else { p.synced.clone() }).to_string());
    places::keep_text(name, &text);
}

/// The synced settings as they are, for the account.
pub fn synced() -> Keys { with(|p| p.synced.clone()) }
/// Takes the account's settings, in place of this device's.
pub fn take(synced: Keys) {
    if with(|p| p.synced == synced) { return; }
    with(|p| p.synced = synced);
    keep(SYNCED);
    tell();
}

fn tell() { tell_windows(unsafe { GetCurrentThreadId() }, CHANGED); }
/// Sends Goby's windows, which are on this thread, a message about nothing in particular.
pub fn tell_windows(thread: u32, message: u32) {
    unsafe extern "system" fn each(window: HWND, message: LPARAM) -> BOOL {
        let mut class = [0; 16];
        unsafe {
            let n = GetClassNameW(window, &mut class) as usize;
            if String::from_utf16_lossy(&class[..n]).starts_with("Goby") { let _ = PostMessageW(Some(window), message.0 as u32, WPARAM(0), LPARAM(0)); }
        }
        true.into()
    }
    unsafe { let _ = EnumThreadWindows(thread, Some(each), LPARAM(message as isize)); }
}

// MARK: What they come to

/// The font a note's `font` is drawn in; `code`: the one code is.
pub fn face(font: &str) -> &'static str {
    let (key, own) = match font { "serif" => ("serifFont", "Georgia"), "mono" => ("monoFont", "Cascadia Mono"), "code" => ("codeFont", "Cascadia Mono"), _ => ("sansFont", "Segoe UI") };
    let chosen = text(key);
    if chosen.is_empty() { own } else { lasting(chosen) }
}
/// The same text for as long as Goby runs. There are only as many as there are fonts chosen.
fn lasting(name: String) -> &'static str {
    thread_local! { static NAMES: RefCell<Vec<&'static str>> = const { RefCell::new(vec![]) }; }
    NAMES.with_borrow_mut(|all| {
        if let Some(n) = all.iter().find(|n| **n == name) { return *n; }
        let n: &'static str = Box::leak(name.into_boxed_str());
        all.push(n);
        n
    })
}

/// The color a tag was given, by name.
pub fn tag_color(name: &str) -> Option<String> {
    get("tagColors").get(name.to_lowercase())?.as_str().filter(|c| TAG_COLORS.iter().any(|t| t.0 == *c)).map(String::from)
}
pub fn set_tag_color(name: &str, color: Option<&str>) {
    let Json::Object(mut all) = get("tagColors") else { return };
    match color { Some(c) => { all.insert(name.to_lowercase(), c.into()); } None => { all.remove(&name.to_lowercase()); } }
    set("tagColors", Json::Object(all));
}
/// A tag was given another name: its color goes with it, unless that name has one.
pub fn rename_tag(old: &str, new: &str) {
    let Some(color) = tag_color(old) else { return };
    set_tag_color(old, None);
    if tag_color(new).is_none() { set_tag_color(new, Some(&color)); }
}

/// The names that stand for a widget's, as (alias, name). An alias two names claim is the first's.
pub fn aliases() -> Vec<(String, String)> {
    let (typed, mark) = (get("widgetAliases"), text("widgetCharacter"));
    let mut out: Vec<(String, String)> = vec![];
    for name in MACROS {
        let words = typed[name].as_str().unwrap_or("").to_lowercase();
        for word in words.split(|c: char| c == ',' || c.is_whitespace()).map(|w| w.trim_start_matches(|c: char| c == ':' || mark.starts_with(c))) {
            let free = !MACROS.contains(&word) && !out.iter().any(|(a, _)| a == word);
            if free && !word.is_empty() && word.chars().all(char::is_alphabetic) { out.push((word.into(), name.into())); }
        }
    }
    out
}

/// How a numbered list looks at each of its first three indents.
pub fn numbered_levels() -> Vec<Keys> {
    let (own, chosen) = (Settings::default().numbered_formats, get("numlistLevels"));
    own.into_iter().enumerate().map(|(n, own)| chosen[n].as_object().cloned().unwrap_or(own)).collect()
}

/// What the core's editor needs of them.
pub fn editor() -> Settings {
    let mut zone = TIME_ZONE_INFORMATION::default();
    // 2: it's summer time.
    let extra = if unsafe { GetTimeZoneInformation(&mut zone) } == 2 { zone.DaylightBias } else { zone.StandardBias };
    let off = get("autoPairsOff");
    let is_off = |name: &str| off.as_array().is_some_and(|all| all.iter().any(|n| n == name));
    Settings {
        auto_pairs: if on("autoPairs") { PAIRS.iter().filter(|p| !is_off(p.0)).map(|p| p.1.as_bytes()[0] as u16).collect() } else { vec![] },
        smart_quotes: on("smartQuotes").then_some(SmartQuotes { double: ('“' as u16, '”' as u16), single: ('‘' as u16, '’' as u16) }),
        tab_types_tab: on("tabTypesTab"),
        numbered_formats: numbered_levels(),
        widget_char: text("widgetCharacter").encode_utf16().next().unwrap_or(';' as u16),
        widget_aliases: aliases(),
        utc_offset_minutes: -(zone.Bias + extra),
        auto_checklist_widgets: on("autoChecklistWidgets"),
    }
}
