//! The small forms about something in a note: a widget's options, a date stamp, a numbered list's look.
use crate::form::{self, Control, Form, Next, Row, Source, Value, Where};
use crate::settings::{PUNCTUATION, STYLES, backgrounds, names, place};
use crate::stamps;
use crate::window::NoteWindow;
use goby_core::editor::Input;
use goby_core::editor::ffi::continued;
use goby_core::note::Note;
use goby_core::widgets::widget_with_option;
use serde_json::{Value as Json, json};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::core::Result;

type Window = &'static RefCell<NoteWindow>;

/// Opens the form about what the note's window was asked about: a chip, or (`numbers`) a numbered list.
pub fn open(window: Window, numbers: bool) -> Result<Option<Rc<RefCell<Form>>>> {
    let (list, kind) = { let w = window.borrow(); match w.view.asked_object() { Some((_, o)) if !numbers => (o.list.clone(), o.json.get("kind").and_then(Json::as_str).unwrap_or("").to_string()), _ => (String::new(), String::new()) } };
    let source: Rc<dyn Source> = match (list.as_str(), kind.as_str()) {
        _ if numbers => Rc::new(Numbers { window }),
        ("stamps", _) => Rc::new(Stamp { window, shown: Cell::new(None), time: RefCell::new(None) }),
        ("widgets", "sum" | "count" | "wc" | "math" | "paste") => Rc::new(Options { window, pattern: RefCell::new(None) }),
        _ => return Ok(None),
    };
    small(window, source, if list == "stamps" { 256.0 } else { 340.0 }).map(Some)
}

/// A small form below what the window was asked about.
pub(crate) fn small(window: Window, source: Rc<dyn Source>, width: f32) -> Result<Rc<RefCell<Form>>> {
    let (gfx, over, at, dark) = {
        let mut w = window.borrow_mut();
        // (A collapsed note stays open meanwhile.)
        w.asking = true;
        // (A new link's below the caret.)
        let r = w.view.asked_place().unwrap_or_else(|| { let (x, y, h) = w.view.inner().unwrap_or(&w.view).caret(); let s = w.scale; crate::draw::rect(x as f32 / s, y as f32 / s, x as f32 / s, (y + h) as f32 / s) });
        let mut at = POINT { x: (r.left * w.scale) as i32, y: ((r.bottom + 4.0) * w.scale) as i32 };
        unsafe { let _ = ClientToScreen(w.handle, &mut at); }
        (w.gfx.clone(), w.handle, at, w.view.look.dark)
    };
    form::open(source, gfx, Where::Small { over, at, width }, Some(dark))
}
/// The form's done with.
pub(crate) fn put_away(window: Window) { if let Ok(mut w) = window.try_borrow_mut() { w.asking = false; w.view.ask_about(None); } }

fn asked(window: Window) -> Note { window.borrow().view.asked_object().map(|(_, o)| o.json.clone()).unwrap_or_default() }
pub(crate) fn set(window: Window, json: Note) {
    let mut w = window.borrow_mut();
    let Some((at, _)) = w.view.asked_object() else { return };
    if let Err(e) = w.view.act(Input::SetObject { at, json }) { eprintln!("Goby: an option: {e}"); }
    w.redraw();
}

// MARK: Widgets

/// The switches of each widget, by the option's name: what it's called, whether it's on to start with, and what else it says.
const SUM: [(&str, &str, bool, &str); 6] = [
    ("ignoreHeadings", "Ignore headings", false, ""), ("ignoreCode", "Ignore code", true, "Leaves out numbers in backticks and code blocks"), ("ignoreCollapsed", "Ignore collapsed sections", false, ""),
    ("ignoreTables", "Ignore tables", true, ""), ("ignoreChecklistWidgets", "Ignore checklist widgets", false, ""), ("ignoreQuotes", "Ignore quoted text", true, "Leaves out numbers in double quotation marks"),
];
const COUNT: [(&str, &str, bool, &str); 5] = [
    ("ignoreHeadings", "Ignore headings", false, ""), ("ignoreCode", "Ignore code", false, "Leaves out text in backticks and code blocks"), ("ignoreCollapsed", "Ignore collapsed sections", false, ""),
    ("ignoreTables", "Ignore tables", false, ""), ("ignoreChecklistWidgets", "Ignore checklist widgets", false, ""),
];
const MODES: [(&str, &str); 5] = [("words", "Words"), ("characters", "Characters"), ("lines", "Lines"), ("sentences", "Sentences"), ("regex", "Regular expression")];
const WAYS: [(&str, &str); 3] = [("both", "Above and below"), ("up", "Above ↑"), ("down", "Below ↓")];
const PASTE_WAYS: [(&str, &str); 4] = [("down", "Down ↓"), ("up", "Up ↑"), ("left", "Left ←"), ("right", "Right →")];

/// `pattern`: a regular expression that's still being typed. It's taken with Enter, or when it's left.
struct Options { window: Window, pattern: RefCell<Option<String>> }

impl Options {
    /// The widget's kind and options, and whether it's in a table's cell.
    fn now(&self) -> (String, Note, Note, bool) {
        let json = asked(self.window);
        let kind = match json.get("kind").and_then(Json::as_str).unwrap_or("") { "wc" => "count", k => k }.to_string();
        let options = json.get(&kind).and_then(Json::as_object).cloned().unwrap_or_default();
        (kind, json, options, self.window.borrow().view.active().is_some())
    }
    fn put(&self, key: &str, value: Json) {
        if let Ok(Json::Object(json)) = serde_json::from_str(&widget_with_option(Json::Object(asked(self.window)).to_string(), key.into(), value.to_string())) { set(self.window, json); }
    }
    fn take_pattern(&self) { if let Some(p) = self.pattern.take() { self.put("count.pattern", p.into()); } }
}

impl Source for Options {
    fn title(&self, _: usize) -> String { "Widget Options".into() }
    fn rows(&self, _: usize) -> Vec<Row> {
        let (kind, json, options, in_cell) = self.now();
        let is = |key: &str, or: bool| options.get(key).and_then(Json::as_bool).unwrap_or(or);
        let switches = |all: &[(&str, &str, bool, &str)]| all.iter().map(|(key, name, or, help)| Row::new(name).help(help).switch(key, is(key, *or))).collect::<Vec<_>>();
        let way = json.get("direction").and_then(Json::as_str).unwrap_or("").to_string();
        let looks = Row::new("Looks").choice("direction", "", names(&WAYS), place(&WAYS, &way));
        match kind.as_str() {
            "sum" => {
                let end = is("endOfLine", false);
                let mut out = vec![looks, Row::new("Adds up").help(if end { "Only a number that ends its line" } else { "Every number anywhere in a line" }).choice("endOfLine", "", vec!["Everything".into(), "End of line".into()], end as usize)];
                out.extend(switches(&SUM));
                out
            }
            "count" => {
                let mode = options.get("mode").and_then(Json::as_str).unwrap_or(if is("characters", false) { "characters" } else { "words" }).to_string();
                let mut out = vec![Row::new("Counts").choice("mode", "", names(&MODES), place(&MODES, &mode)), looks];
                match mode.as_str() {
                    "characters" => out.extend(switches(&[("whitespace", "Include spaces", true, ""), ("punctuation", "Include punctuation and symbols", true, "")])),
                    "lines" => out.extend(switches(&[("blankLines", "Include blank lines", false, "")])),
                    "regex" => {
                        let text = self.pattern.borrow().clone().unwrap_or_else(|| options.get("pattern").and_then(Json::as_str).unwrap_or("").into());
                        out.push(Row::new("").text("pattern", "Regular expression", &text, "Regular expression", 0.0));
                        out.extend(switches(&[("ignoreCase", "Case-insensitive", false, "")]));
                    }
                    _ => {}
                }
                out.extend(switches(&COUNT));
                out
            }
            "math" => {
                let fractions = is("fractions", false);
                let mut out = vec![looks, Row::new("Show fractions").help("Answers that are fractions show as one too, after the decimal: 3.25 (3 + 1/4)").switch("fractions", fractions)];
                if fractions { out.push(Row::new("Show as improper fraction").inner().switch("improper", is("improper", false))); }
                out.extend(switches(&[("ignoreHeadings", "Ignore headings", false, "")]));
                out
            }
            _ => {
                let back = options.get("backAndForth").and_then(Json::as_u64);
                let (over, ways) = (is("overwrite", false), if in_cell { &PASTE_WAYS[..] } else { &PASTE_WAYS[..2] });
                let ways = if back.is_some() { &PASTE_WAYS[2..] } else { ways };
                let what = if in_cell { ["Insert cells", "Overwrite cells", "Back and forth"] } else { ["Insert lines", "Overwrite lines", ""] };
                let at = if back.is_some() { 2 } else { over as usize };
                let mut out = vec![Row::new("Copies").choice("paste", "", what[..if in_cell { 3 } else { 2 }].iter().map(|s| s.to_string()).collect(), at), Row::new("Goes").choice("way", "", names(ways), place(ways, &way))];
                if let Some(n) = back { out.push(Row::new("Cells in a row").number("backAndForth", "", n as f32, (1.0, 999.0, 1.0))); out.push(Row::new("").button("reset", "Reset Position").only_if(options.contains_key("crossed"))); }
                let mark = crate::prefs::text("widgetCharacter");
                out.push(Row::words(&match (in_cell, at) {
                    (true, 2) => "Each thing you copy replaces the next cell along the row. After so many cells it goes back to the column it started in, a row down. At the table's edge it adds a row or column.".into(),
                    (true, 1) => "Each thing you copy replaces the next cell the arrow points at, and the widget moves past it. At the table's edge, or its frozen rows and columns, it adds a row or column.".into(),
                    (true, _) => "Each thing you copy goes in a new row (or column, pointing sideways) where the widget is, and the widget moves on the way the arrow points.".into(),
                    (false, 1) => format!("Each thing you copy replaces the next line the arrow points at, and the widget moves past it. At an {mark}end it switches to inserting lines."),
                    (false, _) => "Each thing you copy goes on a new line where the widget is, and the widget moves on the way the arrow points.".into(),
                }));
                out
            }
        }
    }
    fn act(&self, id: &str, value: Value, _: HWND) -> Next {
        if id != "pattern" { self.take_pattern(); }
        let (kind, _, options, _) = self.now();
        match (id, value) {
            ("pattern", Value::Text(t)) => { self.pattern.replace(Some(t)); }
            ("direction", Value::At(n)) => self.put(id, WAYS[n].0.into()),
            ("endOfLine", Value::At(n)) => self.put("sum.endOfLine", (n == 1).into()),
            ("mode", Value::At(n)) => self.put("count.mode", MODES[n].0.into()),
            ("way", Value::At(n)) => self.put("direction", PASTE_WAYS[if options.contains_key("backAndForth") { n + 2 } else { n }].0.into()),
            ("paste", Value::At(n)) => {
                if n == 2 { self.put("direction", "right".into()); self.put("paste.backAndForth", 2.into()); return Next::Stay; }
                if options.contains_key("backAndForth") { self.put("paste.backAndForth", Json::Null); }
                self.put("paste.overwrite", (n == 1).into());
            }
            ("backAndForth", Value::Text(t)) => if let Some(n) = t.trim().parse::<u64>().ok().filter(|n| (1..=999).contains(n)) { self.put("paste.backAndForth", n.into()); },
            ("reset", _) => self.put("paste.crossed", 0.into()),
            (_, Value::On(on)) => self.put(&format!("{kind}.{id}"), on.into()),
            _ => {}
        }
        Next::Stay
    }
    fn closed(&self, kept: bool) { if kept { self.take_pattern(); } put_away(self.window); }
}

// MARK: Date stamps

/// `shown`: the month its calendar's on. `time`: one that's still being typed.
struct Stamp { window: Window, shown: Cell<Option<(u16, u16)>>, time: RefCell<Option<String>> }

impl Stamp {
    fn date(&self) -> (stamps::Day, (u16, u16)) { asked(self.window).get("date").and_then(Json::as_str).and_then(stamps::parts).unwrap_or((stamps::today(), (0, 0))) }
    fn put(&self, key: &str, value: String) { let mut json = asked(self.window); json.insert(key.into(), value.into()); set(self.window, json); }
    fn take_time(&self) {
        let Some(time) = self.time.take().and_then(|t| stamps::read_time(&t)) else { return };
        let (day, now) = self.date();
        if time != now && let Some(date) = stamps::made(day, time) { self.put("date", date); }
    }
}

impl Source for Stamp {
    fn title(&self, _: usize) -> String { "Date Stamp".into() }
    fn rows(&self, _: usize) -> Vec<Row> {
        let (day, time) = self.date();
        let is_day = asked(self.window).get("kind").and_then(Json::as_str) == Some("today");
        let mut out = vec![
            Row::new("").choice("kind", "Shows", vec!["Date and time".into(), "Date".into()], is_day as usize),
            Row::new("").with("day", "Date", Control::Calendar { shown: self.shown.get().unwrap_or((day.0, day.1)), chosen: day }),
        ];
        if !is_day { out.push(Row::new("Time").text("time", "", &self.time.borrow().clone().unwrap_or_else(|| stamps::time_of(time)), "14:30", 96.0)); }
        out.push(Row::new("").button("now", if is_day { "Today" } else { "Now" }).button("copy", "Copy as Text"));
        out
    }
    fn act(&self, id: &str, value: Value, window: HWND) -> Next {
        if id != "time" { self.take_time(); }
        match (id, value) {
            ("kind", Value::At(n)) => self.put("kind", ["now", "today"][n].into()),
            ("time", Value::Text(t)) => { self.time.replace(Some(t)); }
            ("day", Value::Month(y, m)) => self.shown.set(Some((y, m))),
            ("day", Value::Day(y, m, d)) => { self.shown.set(None); if let Some(date) = stamps::made((y, m, d), self.date().1) { self.put("date", date); } }
            ("now", _) => { self.shown.set(None); self.put("date", stamps::now()); }
            ("copy", _) => {
                if let Err(e) = crate::clip::put(window, None, &format!("[{}]", stamps::written(&asked(self.window)))) { eprintln!("Goby: a stamp's text wasn't copied: {e}"); }
                return Next::Close;
            }
            _ => {}
        }
        Next::Stay
    }
    fn closed(&self, kept: bool) { if kept { self.take_time(); } put_away(self.window); }
}

// MARK: Numbered lists

struct Numbers { window: Window }

impl Numbers {
    fn item(&self) -> Option<goby_core::open_note::NumberedItem> { let w = self.window.borrow(); w.view.numbers.get(&w.view.ed.content.line_of(w.view.asked?)).cloned() }
    /// Gives every item of the list this look, keeping what of it isn't known here.
    fn put(&self, change: &HashMap<&str, Json>) {
        let Some(item) = self.item() else { return };
        let mut w = self.window.borrow_mut();
        let c = &w.view.ed.content;
        let styles = w.view.numbers.values().filter(|n| n.head == item.head).filter_map(|n| {
            let at = n.location as usize;
            let mut style = c.lines[c.line_of(at)].style.clone()?;
            let mut format = style.get("format").and_then(Json::as_object).cloned().unwrap_or_default();
            for (k, v) in [("style", json!(item.format.style)), ("punctuation", json!(item.format.punctuation)), ("background", json!(item.format.background)), ("backgroundColor", json!(item.format.background_color))] { format.insert(k.into(), v); }
            for (k, v) in change { format.insert(k.to_string(), v.clone()); }
            if format.get("backgroundColor") == Some(&Json::Null) { format.remove("backgroundColor"); }
            style.insert("format".into(), format.into());
            Some((at, style))
        }).collect();
        if let Err(e) = w.view.act(Input::SetStyles(styles)) { eprintln!("Goby: a list's look: {e}"); }
        w.redraw();
    }
}

impl Source for Numbers {
    fn title(&self, _: usize) -> String { "Numbered List".into() }
    fn rows(&self, _: usize) -> Vec<Row> {
        let Some(item) = self.item() else { return vec![] };
        let f = &item.format;
        vec![
            Row::new("Sequence").help(if item.can_resume { "Continue carries on from the numbered list above, at the same indentation." } else { "There's no numbered list above this one to carry on from." })
                .choice("sequence", "", vec!["Continue".into(), "Start Over".into()], !item.continues as usize).only_if(item.can_resume),
            Row::new("Numbers").choice("style", "", names(&STYLES), place(&STYLES, &f.style)),
            Row::new("Punctuation").choice("punctuation", "", names(&PUNCTUATION), place(&PUNCTUATION, &f.punctuation)),
            Row::new("Background").switch("background", f.background),
            Row::new("Color").inner().with("backgroundColor", "", backgrounds(f.background_color.map_or(0, |c| c.rem_euclid(6) as usize + 1))).only_if(f.background),
            Row::words("The look applies to the whole list."),
        ]
    }
    fn act(&self, id: &str, value: Value, _: HWND) -> Next {
        match (id, value) {
            ("sequence", Value::At(n)) => {
                let mut w = self.window.borrow_mut();
                let Some(at) = w.view.asked else { return Next::Close };
                if let Some(style) = continued(&w.view.ed, at, n == 0) && let Err(e) = w.view.act(Input::SetStyles(vec![(at, style)])) { eprintln!("Goby: a list's sequence: {e}"); }
                w.redraw();
            }
            ("style", Value::At(n)) => self.put(&HashMap::from([("style", STYLES[n].0.into())])),
            ("punctuation", Value::At(n)) => self.put(&HashMap::from([("punctuation", PUNCTUATION[n].0.into())])),
            ("background", Value::On(on)) => self.put(&HashMap::from([("background", on.into())])),
            ("backgroundColor", Value::At(n)) => self.put(&HashMap::from([("backgroundColor", n.checked_sub(1).map_or(Json::Null, |n| n.into()))])),
            _ => {}
        }
        Next::Stay
    }
    fn closed(&self, _: bool) { put_away(self.window); }
}
