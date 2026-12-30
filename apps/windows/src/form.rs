//! Goby's forms: Settings, and the small windows that ask for something (a link's address, a widget's options). What's in
//! one is a list of rows from its `Source`; laying them out, drawing them, and the mouse and keyboard are done here, and
//! screen readers' view of them in `form_access.rs`.
use crate::draw::*;
use crate::field::Field;
use crate::form_access;
use crate::host::FOCUS_ME;
use crate::prefs::CHANGED;
use crate::stamps;
use crate::theme::{self, Theme};
use crate::view::Mods;
use crate::window::{self, BLINK};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::IDWriteTextLayout;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Accessibility::{IRawElementProviderFragment, UiaReturnRawElementProvider, UiaRootObjectId};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

// MARK: What a form is made of

#[derive(Clone, PartialEq, Debug)]
pub enum Control {
    Switch(bool),
    /// One of several, from a menu; some have a color shown beside them.
    Choice { all: Vec<(String, Option<Rgb>)>, at: usize },
    Text(Text),
    /// `main`: Enter presses it, wherever the focus is.
    Button { main: bool },
    /// One of a list under a box, with something fainter after it: Down goes to it from the box, and Enter in the box picks the first.
    Item { aside: String, indent: f32 },
    Calendar { shown: (u16, u16), chosen: (u16, u16, u16) },
    /// Only words.
    Words,
}
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Text {
    pub text: String,
    /// Shown while it's empty.
    pub hint: String,
    /// 0: all there is.
    pub width: f32,
    pub secret: bool,
    /// A number's least, most, and what the arrow keys add.
    pub step: Option<(f32, f32, f32)>,
}

/// A control and what it's called: what a screen reader says, or (none) its row's label.
#[derive(Clone, PartialEq, Debug)]
pub struct Part { pub id: String, pub name: String, pub control: Control, pub on: bool }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind { Heading, Words, Card }

#[derive(Clone, PartialEq, Debug)]
pub struct Row { pub kind: Kind, pub label: String, pub help: String, pub inner: bool, pub parts: Vec<Part> }

impl Row {
    fn of(kind: Kind, label: &str) -> Row { Row { kind, label: label.into(), help: String::new(), inner: false, parts: vec![] } }
    pub fn heading(label: &str) -> Row { Row::of(Kind::Heading, label) }
    /// A paragraph that explains what's above it.
    pub fn words(label: &str) -> Row { Row::of(Kind::Words, label) }
    pub fn new(label: &str) -> Row { Row::of(Kind::Card, label) }
    pub fn help(mut self, help: &str) -> Row { self.help = help.into(); self }
    /// It belongs to the row above.
    pub fn inner(mut self) -> Row { self.inner = true; self }
    pub fn with(mut self, id: &str, name: &str, control: Control) -> Row { self.parts.push(Part { id: id.into(), name: name.into(), control, on: true }); self }
    /// Whether what was last put in it can be used.
    pub fn only_if(mut self, on: bool) -> Row { if let Some(p) = self.parts.last_mut() { p.on = on; } self }

    pub fn switch(self, id: &str, on: bool) -> Row { self.with(id, "", Control::Switch(on)) }
    pub fn choice(self, id: &str, name: &str, all: Vec<String>, at: usize) -> Row { self.with(id, name, Control::Choice { all: all.into_iter().map(|a| (a, None)).collect(), at }) }
    pub fn text(self, id: &str, name: &str, text: &str, hint: &str, width: f32) -> Row { self.with(id, name, Control::Text(Text { text: text.into(), hint: hint.into(), width, ..Default::default() })) }
    pub fn number(self, id: &str, name: &str, n: f32, step: (f32, f32, f32)) -> Row { self.with(id, name, Control::Text(Text { text: n.to_string(), width: 64.0, step: Some(step), ..Default::default() })) }
    pub fn button(self, id: &str, name: &str) -> Row { self.with(id, name, Control::Button { main: false }) }
    pub fn main_button(self, id: &str, name: &str) -> Row { self.with(id, name, Control::Button { main: true }) }
    /// One of a list under a box.
    pub fn item(id: &str, name: &str, aside: &str, indent: f32) -> Row { Row::new("").with(id, name, Control::Item { aside: aside.into(), indent }) }
    pub fn said(self, words: &str) -> Row { self.with("", words, Control::Words) }
}

/// What was done to a control.
#[derive(Clone, PartialEq, Debug)]
pub enum Value { On(bool), At(usize), Text(String), Pressed, /** A calendar's day, and the month it's to show. */ Day(u16, u16, u16), Month(u16, u16) }
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Next { Stay, Close }

/// What a form shows, and what comes of it. The form asks for its rows again after everything it tells.
pub trait Source {
    fn title(&self, section: usize) -> String;
    /// Listed down the left, if it has any.
    fn sections(&self) -> Vec<&'static str> { vec![] }
    fn rows(&self, section: usize) -> Vec<Row>;
    /// `window`: the form's, for anything this opens.
    fn act(&self, id: &str, value: Value, window: HWND) -> Next;
    /// The form's closing: put away (`kept`), or left with Esc.
    fn closed(&self, _kept: bool) {}
}

// MARK: The form

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Spot { Section(usize), /** A heading or a paragraph, by its row. */ Words(usize), Part(String) }

/// Where a row is, before scrolling.
struct Laid { place: D2D_RECT_F, label: Option<(IDWriteTextLayout, f32, f32)>, help: Option<(IDWriteTextLayout, f32, f32)>, parts: Vec<D2D_RECT_F> }
/// A text control's box.
/// `given`: what the source last said is in it.
struct TextBox { field: Field, given: String, element: Option<IRawElementProviderFragment> }

enum Doing { Act(String, Value), Menu(String), Close(bool) }

pub struct Form {
    source: Rc<dyn Source>,
    gfx: Rc<Gfx>,
    pub handle: HWND,
    pub scale: f32,
    size: (f32, f32),
    theme: Theme,
    fixed_theme: bool,
    /// A small one, which closes when it's left.
    small: bool,
    target: Option<ID2D1HwndRenderTarget>,
    pub section: usize,
    pub rows: Vec<Row>,
    laid: Vec<Laid>,
    /// How high it all is.
    pub high: f32,
    pub scroll: f32,
    boxes: HashMap<String, TextBox>,
    pub focus: Option<Spot>,
    /// The focus shows once the keyboard's been used, as in Windows' own.
    by_keyboard: bool,
    active: bool,
    hover: Option<Spot>,
    pressed: Option<Spot>,
    /// What's to be done once the form's free.
    doing: Vec<Doing>,
    /// It's doing it, so being left for a menu or a question doesn't close it.
    busy: bool,
    closed: bool,
}

const SIDE: f32 = 200.0;
const TITLE: f32 = 60.0;
/// A calendar's days, across and down.
const DAY: f32 = 32.0;

fn inside(r: &D2D_RECT_F, (x, y): (f32, f32)) -> bool { x >= r.left && x < r.right && y >= r.top && y < r.bottom }
fn moved(r: D2D_RECT_F, by: f32) -> D2D_RECT_F { rect(r.left, r.top + by, r.right, r.bottom + by) }
fn middle(r: &D2D_RECT_F) -> f32 { (r.top + r.bottom) / 2.0 }

impl Form {
    /// `size` in points; `handle`: none draws into pictures (the checks).
    pub fn new(source: Rc<dyn Source>, gfx: Rc<Gfx>, handle: HWND, size: (f32, f32), scale: f32, small: bool, dark: Option<bool>) -> Result<Form> {
        let mut f = Form {
            source, gfx, handle, scale, size, theme: Theme::new(dark.unwrap_or_else(theme::is_dark)), fixed_theme: dark.is_some(), small, target: None, section: 0, rows: vec![], laid: vec![], high: 0.0, scroll: 0.0,
            boxes: HashMap::new(), focus: None, by_keyboard: false, active: false, hover: None, pressed: None, doing: vec![], busy: false, closed: false,
        };
        f.refresh()?;
        f.focus = f.stops().first().cloned();
        Ok(f)
    }

    fn side(&self) -> f32 { if self.sections().is_empty() { 0.0 } else { SIDE } }
    pub fn sections(&self) -> Vec<&'static str> { self.source.sections() }
    pub fn part(&self, id: &str) -> Option<&Part> { self.rows.iter().flat_map(|r| &r.parts).find(|p| p.id == id && !id.is_empty()) }
    pub fn row_of(&self, id: &str) -> Option<&Row> { self.rows.iter().find(|r| r.parts.iter().any(|p| p.id == id)) }
    /// What a control's called.
    pub fn name_of(&self, id: &str) -> String {
        let (Some(row), Some(part)) = (self.row_of(id), self.part(id)) else { return String::new() };
        match (row.label.is_empty(), part.name.is_empty()) { (_, true) => row.label.clone(), (true, _) => part.name.clone(), _ if matches!(part.control, Control::Button { .. }) => part.name.clone(), _ => format!("{}, {}", row.label, part.name) }
    }

    /// Asks for the rows again. A box being typed in keeps what's in it.
    pub fn refresh(&mut self) -> Result<()> {
        self.rows = self.source.rows(self.section);
        let mut boxes = std::mem::take(&mut self.boxes);
        for p in self.rows.iter().flat_map(|r| &r.parts) {
            let Control::Text(t) = &p.control else { continue };
            let kept = match boxes.remove(&p.id) {
                // (While it's typed in, only for something new: what's half typed may not be anything to the source yet.)
                Some(mut b) => { if (self.focus != Some(Spot::Part(p.id.clone())) || b.given != t.text) && b.field.text() != t.text { b.field.set(&t.text); } b.given = t.text.clone(); b }
                None => {
                    let field = Field::new(self.handle, RECT::default(), 14.0, self.theme.ink, mix(self.theme.solid(), self.theme.accent, 110), self.scale)?;
                    if t.secret { field.hide(); }
                    field.set(&t.text);
                    TextBox { field, given: t.text.clone(), element: None }
                }
            };
            self.boxes.insert(p.id.clone(), kept);
        }
        if matches!(&self.focus, Some(Spot::Part(id)) if self.part(id).is_none_or(|p| !p.on)) { self.focus = None; }
        self.lay()?;
        self.redraw();
        Ok(())
    }

    // MARK: Where things are

    fn width_of(&self, p: &Part, alone: bool) -> Result<f32> {
        let long = |text: &str| Ok::<f32, Error>(measure(&self.gfx.text(&text.encode_utf16().collect::<Vec<_>>(), "Segoe UI", 14.0, false, 1e4)?).0.ceil());
        Ok(match &p.control {
            Control::Switch(_) => 40.0 + if alone { 0.0 } else { long(&p.name)? + 10.0 },
            // (Fonts are hundreds; the longest name's as wide as it gets, near enough.)
            Control::Choice { all, at } => {
                let mut most = all.get(*at).map_or(Ok(0.0), |a| long(&a.0))?;
                if let Some(a) = all.iter().max_by_key(|a| a.0.len()) { most = most.max(long(&a.0)?); }
                (most + if all.iter().any(|a| a.1.is_some()) { 22.0 } else { 0.0 } + 44.0).clamp(72.0, 300.0)
            }
            Control::Text(t) => t.width,
            Control::Button { .. } => (long(&p.name)? + 26.0).max(76.0),
            Control::Item { .. } => 0.0,
            Control::Calendar { .. } => 7.0 * DAY,
            Control::Words => long(&p.name)?,
        })
    }

    fn lay(&mut self) -> Result<()> {
        let edge = if self.small { 16.0 } else { 24.0 };
        let (left, right) = (self.side() + if self.side() > 0.0 { 8.0 } else { edge }, self.size.0 - edge);
        let gfx = self.gfx.clone();
        let words = |text: &str, size: f32, bold: bool, width: f32| gfx.text(&text.encode_utf16().collect::<Vec<_>>(), "Segoe UI", size, bold, width.max(40.0));
        let mut y = if self.small { 12.0 } else { TITLE };
        let mut laid = vec![];
        for row in &self.rows {
            let mut l = Laid { place: rect(left, y, right, y), label: None, help: None, parts: vec![] };
            match row.kind {
                Kind::Heading | Kind::Words => {
                    if row.kind == Kind::Heading && y > TITLE { y += 14.0; }
                    let t = words(&row.label, if row.kind == Kind::Heading { 14.0 } else { 12.0 }, row.kind == Kind::Heading, right - left)?;
                    let high = measure(&t).1;
                    l.label = Some((t, left, y));
                    y += high + 8.0;
                }
                Kind::Card => {
                    let pad = if self.small { 0.0 } else { 16.0 };
                    let (from, to) = (left + pad + if row.inner { 20.0 } else { 0.0 }, right - pad);
                    let mut widths = row.parts.iter().map(|p| self.width_of(p, row.parts.len() == 1)).collect::<Result<Vec<_>>>()?;
                    let fills = widths.contains(&0.0);
                    let sum = widths.iter().sum::<f32>() + 8.0 * widths.len().saturating_sub(1) as f32;
                    // Its controls are beside its label, or below it if there's no room.
                    let below = fills || !row.label.is_empty() && sum + 130.0 > to - from;
                    let tall = |p: &Part| match p.control { Control::Calendar { .. } => 8.0 * DAY, Control::Item { .. } => 28.0, _ => 32.0 };
                    let highest = row.parts.iter().map(tall).fold(32.0, f32::max);
                    let is_item = matches!(row.parts.first(), Some(Part { control: Control::Item { .. }, .. }));
                    if fills { let rest = (to - from - sum).max(60.0); for w in &mut widths { if *w == 0.0 { *w = rest; } } }
                    let room = if below { to - from } else { to - from - sum - if sum > 0.0 { 16.0 } else { 0.0 } };
                    let label = if row.label.is_empty() { None } else { Some(words(&row.label, 14.0, false, room)?) };
                    let help = if row.help.is_empty() { None } else { Some(words(&row.help, 12.0, false, room)?) };
                    let (a, b) = (label.as_ref().map_or(0.0, |t| measure(t).1), help.as_ref().map_or(0.0, |t| measure(t).1 + 2.0));
                    let gap = if self.small { 4.0 } else { 12.0 };
                    // More lines of them, if one's too short.
                    let (mut spots, mut x, mut down) = (vec![], 0.0, 0.0);
                    for w in &widths {
                        if below && x > 0.0 && x + w > to - from { x = 0.0; down += highest + 6.0; }
                        spots.push((x, down));
                        x += w + 8.0;
                    }
                    let high = if is_item { 28.0 } else if below { gap * 2.0 + a + b + if a + b > 0.0 { 6.0 } else { 0.0 } + down + highest } else { (a + b + gap * 2.0).max(highest + if self.small { 8.0 } else { 24.0 }) };
                    let text = if below { y + gap } else { y + (high - a - b) / 2.0 };
                    l.label = label.map(|t| (t, from, text));
                    l.help = help.map(|t| (t, from, text + a + 2.0));
                    let x = if below || row.label.is_empty() && !matches!(row.parts.first(), Some(Part { control: Control::Button { .. }, .. })) { from } else { to - sum };
                    let top = if is_item { y } else if below { y + high - gap - highest - down } else { y + (high - highest) / 2.0 };
                    for ((w, (dx, dy)), p) in widths.iter().zip(spots).zip(&row.parts) { l.parts.push(rect(x + dx, top + dy, x + dx + w, top + dy + if is_item { 28.0 } else { tall(p) })); }
                    y += high + if self.small { 0.0 } else { 4.0 };
                }
            }
            l.place.bottom = y - if row.kind == Kind::Card && !self.small { 4.0 } else { 0.0 };
            laid.push(l);
        }
        self.laid = laid;
        self.high = y + if self.small { 12.0 } else { 24.0 };
        self.scroll_to(self.scroll);
        Ok(())
    }
    pub fn scroll_to(&mut self, y: f32) {
        self.scroll = y.clamp(0.0, (self.high - self.size.1).max(0.0));
        let s = self.scale;
        for (id, b) in &self.boxes {
            let Some(r) = self.place_of(&Spot::Part(id.clone())) else { continue };
            let p = |v: f32| (v * s).round() as i32;
            if let Err(e) = b.field.place(RECT { left: p(r.left + 9.0), top: p(r.top + 6.0), right: p(r.right - 6.0), bottom: p(r.bottom - 3.0) }) { eprintln!("Goby: a box's place: {e}"); }
        }
        self.redraw();
    }
    /// In the window, in points.
    pub fn place_of(&self, spot: &Spot) -> Option<D2D_RECT_F> {
        let r = match spot {
            Spot::Section(n) => return (*n < self.sections().len()).then(|| { let y = 14.0 + 37.0 * *n as f32; rect(6.0, y, SIDE - 8.0, y + 34.0) }),
            Spot::Words(n) => self.laid.get(*n)?.place,
            Spot::Part(id) => self.rows.iter().zip(&self.laid).find_map(|(row, l)| row.parts.iter().position(|p| p.id == *id).map(|k| l.parts[k]))?,
        };
        Some(moved(r, -self.scroll))
    }
    /// Everything there is, in order, as screen readers go through it.
    pub fn spots(&self) -> Vec<Spot> {
        let mut out: Vec<Spot> = (0..self.sections().len()).map(Spot::Section).collect();
        for (n, r) in self.rows.iter().enumerate() {
            if r.kind != Kind::Card { out.push(Spot::Words(n)); }
            out.extend(r.parts.iter().filter(|p| p.control != Control::Words).map(|p| Spot::Part(p.id.clone())));
        }
        out
    }
    /// What Tab goes through.
    fn stops(&self) -> Vec<Spot> {
        let mut out: Vec<Spot> = if self.sections().is_empty() { vec![] } else { vec![Spot::Section(self.section)] };
        out.extend(self.rows.iter().flat_map(|r| &r.parts).filter(|p| p.on && p.control != Control::Words).map(|p| Spot::Part(p.id.clone())));
        out
    }
    pub fn hit(&self, x: f32, y: f32) -> Option<Spot> {
        self.spots().into_iter().find(|s| self.place_of(s).is_some_and(|r| inside(&r, (x, y))))
    }

    // MARK: What's done to it

    pub fn focus_on(&mut self, spot: Option<Spot>) {
        let was = std::mem::replace(&mut self.focus, spot);
        // What was typed in it shows as it was taken.
        if was != self.focus && let Some(Spot::Part(id)) = &was && self.boxes.contains_key(id) { let _ = self.refresh(); }
        for (id, b) in &mut self.boxes { b.field.focus((self.active || self.handle.is_invalid()) && self.focus == Some(Spot::Part(id.clone()))); }
        if let Some(spot @ Spot::Part(_)) = &self.focus && let Some(r) = self.place_of(spot) {
            if r.top < 8.0 { self.scroll_to(self.scroll + r.top - 40.0); } else if r.bottom > self.size.1 - 8.0 { self.scroll_to(self.scroll + r.bottom - self.size.1 + 24.0); }
        }
        self.redraw();
    }
    pub fn go(&mut self, section: usize) {
        if section == self.section || section >= self.sections().len() { return; }
        (self.section, self.scroll) = (section, 0.0);
        if let Err(e) = self.refresh() { eprintln!("Goby: a form's section: {e}"); }
        if !self.handle.is_invalid() { unsafe { let _ = SetWindowTextW(self.handle, &HSTRING::from(self.source.title(section))); } }
    }
    fn act(&mut self, id: &str, value: Value) { self.doing.push(Doing::Act(id.into(), value)); }

    /// A control pressed: with the mouse, a key, or by a screen reader.
    pub fn invoke(&mut self, spot: &Spot) {
        let id = match spot { Spot::Section(n) => { self.go(*n); return self.focus_on(Some(spot.clone())); } Spot::Words(_) => return, Spot::Part(id) => id };
        let Some(p) = self.part(id).filter(|p| p.on) else { return };
        match &p.control {
            Control::Switch(on) => { let to = !on; self.act(id, Value::On(to)); }
            Control::Choice { .. } => self.doing.push(Doing::Menu(id.clone())),
            Control::Button { .. } | Control::Item { .. } => self.act(id, Value::Pressed),
            Control::Calendar { .. } | Control::Text(_) | Control::Words => {}
        }
        self.focus_on(Some(spot.clone()));
    }
    /// One of a menu's.
    pub fn choose(&mut self, id: &str, n: usize) {
        if let Some(Part { control: Control::Choice { all, at }, .. }) = self.part(id) && n < all.len() && n != *at { self.act(id, Value::At(n)); }
    }
    /// What's in a box now.
    pub fn typed(&self, id: &str) -> Option<String> { Some(self.boxes.get(id)?.field.text()) }
    /// Types in a box, in place of what's there.
    pub fn fill(&mut self, id: &str, text: &str) {
        let Some(b) = self.boxes.get(id) else { return };
        b.field.set(text);
        self.act(id, Value::Text(text.into()));
        self.redraw();
    }

    pub fn key(&mut self, key: VIRTUAL_KEY, m: &Mods) -> bool {
        let was = std::mem::replace(&mut self.by_keyboard, true);
        let focus = match &self.focus { Some(Spot::Part(id)) => self.part(id).cloned(), _ => None };
        let sections = self.sections().len();
        match (key, m.ctrl, m.shift, m.alt) {
            (VK_TAB, false, back, false) => {
                let stops = self.stops();
                if stops.is_empty() { return true; }
                let at = stops.iter().position(|s| Some(s) == self.focus.as_ref());
                let next = match at { None => 0, Some(n) => (n + if back { stops.len() - 1 } else { 1 }) % stops.len() };
                self.focus_on(Some(stops[next].clone()));
                if let Some(Spot::Part(id)) = &self.focus && let Some(b) = self.boxes.get(id) { b.field.send(windows::Win32::UI::Controls::EM_SETSEL, 0, -1); }
            }
            (VK_TAB, true, back, false) if sections > 0 => { self.go((self.section + if back { sections - 1 } else { 1 }) % sections); self.focus_on(Some(Spot::Section(self.section))); }
            (VK_ESCAPE, false, false, false) if self.small => self.doing.push(Doing::Close(false)),
            (VK_UP | VK_DOWN, false, false, false) if matches!(self.focus, Some(Spot::Section(_))) => {
                self.go(if key == VK_UP { self.section.saturating_sub(1) } else { (self.section + 1).min(sections - 1) });
                self.focus_on(Some(Spot::Section(self.section)));
            }
            _ => {
                let done = match focus {
                    Some(Part { id, control: Control::Text(t), .. }) => match key {
                        VK_UP | VK_DOWN if t.step.is_some() => {
                            let (least, most, by) = t.step.unwrap();
                            let now = self.typed(&id).and_then(|t| t.trim().parse::<f32>().ok()).unwrap_or(least);
                            self.fill(&id, &(now + if key == VK_UP { by } else { -by }).clamp(least, most).to_string());
                            true
                        }
                        VK_DOWN | VK_RETURN if self.item_by(1).is_some() => { let spot = self.item_by(1).unwrap(); if key == VK_DOWN { self.focus_on(Some(spot)); } else { self.invoke(&spot); } true }
                        VK_RETURN => { self.press_main(); true }
                        _ => false,
                    },
                    Some(Part { id, control: Control::Calendar { chosen: (y, mo, d), .. }, .. }) if matches!(key, VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN | VK_PRIOR | VK_NEXT) => {
                        let to = match key {
                            VK_LEFT => stamps::moved((y, mo, d), -1), VK_RIGHT => stamps::moved((y, mo, d), 1), VK_UP => stamps::moved((y, mo, d), -7), VK_DOWN => stamps::moved((y, mo, d), 7),
                            _ => { let (y, mo) = stamps::month(y, mo, if key == VK_NEXT { 1 } else { -1 }); (y, mo, d.min(stamps::days_in(y, mo))) }
                        };
                        self.act(&id, Value::Day(to.0, to.1, to.2));
                        true
                    }
                    Some(Part { control: Control::Item { .. }, .. }) if matches!(key, VK_UP | VK_DOWN) => {
                        if let Some(spot) = self.item_by(if key == VK_DOWN { 1 } else { -1 }) { self.focus_on(Some(spot)); }
                        true
                    }
                    Some(Part { id, control: Control::Choice { at, .. }, .. }) if matches!(key, VK_UP | VK_DOWN) && !m.alt => {
                        if key == VK_DOWN { self.choose(&id, at + 1); } else if at > 0 { self.choose(&id, at - 1); }
                        true
                    }
                    Some(Part { id, control: Control::Choice { .. }, .. }) if matches!(key, VK_DOWN | VK_F4) => { self.invoke(&Spot::Part(id)); true }
                    Some(Part { id, control, .. }) if key == VK_SPACE || key == VK_RETURN && matches!(control, Control::Button { .. } | Control::Item { .. }) => { self.invoke(&Spot::Part(id)); true }
                    _ if key == VK_RETURN => { self.press_main(); true }
                    _ if matches!(key, VK_PRIOR | VK_NEXT) => { let page = self.size.1 - 60.0; self.scroll_to(self.scroll + if key == VK_NEXT { page } else { -page }); true }
                    _ => false,
                };
                if !done { self.by_keyboard = was; return false; }
            }
        }
        self.redraw();
        true
    }
    /// The item of the list the focus is in, or in the box above, so many further on; above the first, the box.
    fn item_by(&self, by: i32) -> Option<Spot> {
        let stops = self.stops();
        let at = stops.iter().position(|s| Some(s) == self.focus.as_ref())?;
        let next = stops.get(at.checked_add_signed(by as isize)?)?;
        let Spot::Part(id) = next else { return None };
        matches!(self.part(id)?.control, Control::Item { .. } | Control::Text(_)).then(|| next.clone()).filter(|_| by < 0 || matches!(self.part(id).map(|p| &p.control), Some(Control::Item { .. })))
    }
    /// What a calendar has at a point: a day, or one of the arrows beside its month.
    fn on_calendar(&self, id: &str, x: f32, y: f32) -> Option<Value> {
        let Control::Calendar { shown: (year, month), .. } = self.part(id)?.control else { return None };
        let r = self.place_of(&Spot::Part(id.into()))?;
        let (column, line) = (((x - r.left) / DAY) as i32, ((y - r.top) / DAY) as i32);
        if line == 0 { return match column { 5 => Some(stamps::month(year, month, -1)), 6 => Some(stamps::month(year, month, 1)), _ => None }.map(|m| Value::Month(m.0, m.1)); }
        if line < 2 { return None; }
        let day = stamps::moved(stamps::first_shown(year, month), (line - 2) * 7 + column);
        Some(Value::Day(day.0, day.1, day.2))
    }
    /// Enter: the button it stands for. A small form without one is done with.
    fn press_main(&mut self) {
        let main = self.rows.iter().flat_map(|r| &r.parts).find(|p| p.on && p.control == Control::Button { main: true }).map(|p| p.id.clone());
        match main { Some(id) => self.act(&id, Value::Pressed), None if self.small => self.doing.push(Doing::Close(true)), None => {} }
    }

    /// The focused box's to do.
    pub fn edit(&mut self, message: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        let Some(Spot::Part(id)) = self.focus.clone() else { return None };
        let b = self.boxes.get_mut(&id)?;
        b.field.lit = true;
        let before = b.field.text();
        let (how, out) = b.field.send(message, w.0, l.0);
        let after = b.field.text();
        if after != before { self.act(&id, Value::Text(after)); }
        self.redraw();
        how.then_some(out)
    }
    fn typing(&self) -> bool { matches!(&self.focus, Some(Spot::Part(id)) if self.boxes.contains_key(id)) }

    // MARK: Drawing

    pub fn redraw(&self) { if !self.handle.is_invalid() { unsafe { let _ = InvalidateRect(Some(self.handle), None, false); } } }

    fn paint(&mut self) -> Result<()> {
        let mut r = RECT::default();
        unsafe { GetClientRect(self.handle, &mut r)?; }
        if r.right == 0 || r.bottom == 0 { return Ok(()); }
        if self.target.is_none() {
            let how = D2D1_RENDER_TARGET_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0, ..Default::default() };
            let on = D2D1_HWND_RENDER_TARGET_PROPERTIES { hwnd: self.handle, pixelSize: D2D_SIZE_U { width: r.right as u32, height: r.bottom as u32 }, presentOptions: D2D1_PRESENT_OPTIONS_IMMEDIATELY };
            self.target = Some(unsafe { self.gfx.d2d.CreateHwndRenderTarget(&how, &on)? });
        }
        let to = self.target.clone().unwrap();
        let done = self.draw(&to, self.small);
        if done.is_err() { self.target = None; }
        done
    }
    /// `solid`: on a plain colour, where there's no Mica behind.
    pub fn draw(&self, to: &ID2D1RenderTarget, solid: bool) -> Result<()> {
        unsafe {
            to.BeginDraw();
            to.SetTransform(&windows_numerics::Matrix3x2::identity());
            to.Clear(Some(&color(self.theme.solid(), if solid || self.theme.contrast.is_some() { 1.0 } else { 0.0 })));
            to.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let done = self.draw_all(to);
            to.EndDraw(None, None)?;
            done
        }
    }
    fn draw_all(&self, to: &ID2D1RenderTarget) -> Result<()> {
        let (t, pen) = (&self.theme, Pen::new(to, self.scale)?);
        pen.points(true);
        for (n, name) in self.sections().iter().enumerate() {
            let r = self.place_of(&Spot::Section(n)).unwrap();
            if n == self.section { pen.round(r, 4.0, t.chosen()); pen.round(rect(r.left, r.top + 9.0, r.left + 3.0, r.bottom - 9.0), 1.5, (t.accent, 1.0)); }
            else if self.hover == Some(Spot::Section(n)) { pen.round(r, 4.0, t.hover()); }
            pen.text(&self.gfx.line(name, w!("Segoe UI"), 14.0, 400, r.right - r.left - 20.0)?, r.left + 14.0, r.top + 7.0, t.ink);
        }
        unsafe { to.PushAxisAlignedClip(&rect(self.side(), 0.0, self.size.0, self.size.1), D2D1_ANTIALIAS_MODE_ALIASED); }
        let done = self.draw_rows(to, &pen);
        pen.points(true);
        unsafe { to.PopAxisAlignedClip(); }
        done?;
        if self.high > self.size.1 + 1.0 {
            let long = (self.size.1 * self.size.1 / self.high).max(28.0);
            let y = (self.size.1 - long) * self.scroll / (self.high - self.size.1);
            pen.round(rect(self.size.0 - 6.0, y, self.size.0 - 3.0, y + long), 1.5, (t.faint, 0.7));
        }
        if self.by_keyboard && let Some(r) = self.focus.as_ref().and_then(|f| self.place_of(f)) && !self.typing() {
            pen.ring(rect(r.left - 2.0, r.top - 2.0, r.right + 2.0, r.bottom + 2.0), 5.0, (t.ink, 1.0), 2.0);
        }
        Ok(())
    }
    fn draw_rows(&self, to: &ID2D1RenderTarget, pen: &Pen) -> Result<()> {
        let t = &self.theme;
        if !self.small { pen.text(&self.gfx.line(self.sections().get(self.section).unwrap_or(&""), w!("Segoe UI"), 24.0, 600, 400.0)?, self.side() + 8.0, 14.0 - self.scroll, t.ink); }
        for (row, l) in self.rows.iter().zip(&self.laid) {
            let place = moved(l.place, -self.scroll);
            if place.bottom < 0.0 || place.top > self.size.1 { continue; }
            if row.kind == Kind::Card && !self.small { pen.round(place, 4.0, t.layer()); pen.ring(place, 4.0, t.edge(), 1.0); }
            if let Some((text, x, y)) = &l.label { pen.text(text, *x, y - self.scroll, if row.kind == Kind::Words { t.faint } else { t.ink }); }
            if let Some((text, x, y)) = &l.help { pen.text(text, *x, y - self.scroll, t.faint); }
            for (p, r) in row.parts.iter().zip(&l.parts) { self.draw_part(to, pen, p, moved(*r, -self.scroll), row.parts.len() == 1)?; }
        }
        Ok(())
    }
    fn draw_part(&self, to: &ID2D1RenderTarget, pen: &Pen, p: &Part, r: D2D_RECT_F, alone: bool) -> Result<()> {
        let t = &self.theme;
        let spot = Some(Spot::Part(p.id.clone()));
        let ink = if p.on { t.ink } else { mix(t.solid(), t.faint, 120) };
        let words = |text: &str, x: f32, width: f32, c: Rgb| -> Result<()> { let l = self.gfx.line(text, w!("Segoe UI"), 14.0, 400, width)?; pen.text(&l, x, middle(&r) - measure(&l).1 / 2.0, c); Ok(()) };
        let face = |main: bool| {
            pen.round(r, 4.0, if main && p.on { (t.accent, if self.hover == spot { 0.9 } else { 1.0 }) } else { t.control() });
            if !main { if self.hover == spot && p.on { pen.round(r, 4.0, t.hover()); } pen.ring(r, 4.0, t.edge(), 1.0); }
        };
        match &p.control {
            Control::Switch(on) => {
                if !alone { words(&p.name, r.left, r.right - r.left - 40.0, ink)?; }
                let (track, y) = (rect(r.right - 40.0, middle(&r) - 10.0, r.right, middle(&r) + 10.0), middle(&r));
                if *on { pen.round(track, 10.0, (t.accent, if p.on { 1.0 } else { 0.4 })); pen.dot(track.right - 10.0, y, 6.0, if t.dark { 0 } else { 0xFFFFFF }, true); }
                else { pen.round(track, 10.0, t.control()); pen.ring(track, 9.5, (t.faint, 1.0), 1.0); pen.dot(track.left + 10.0, y, 6.0, t.faint, true); }
            }
            Control::Choice { all, at } => {
                face(false);
                let mut x = r.left + 11.0;
                if let Some((name, dot)) = all.get(*at) {
                    if let Some(c) = dot { pen.dot(x + 7.0, middle(&r), 7.0, *c, true); x += 22.0; }
                    words(name, x, r.right - 28.0 - x, ink)?;
                }
                let y = middle(&r) - 1.5;
                pen.line(&[(r.right - 21.0, y - 1.0), (r.right - 16.5, y + 3.5), (r.right - 12.0, y - 1.0)], t.faint, 1.2);
            }
            Control::Button { main } => {
                face(*main);
                let l = self.gfx.line(&p.name, w!("Segoe UI"), 14.0, 400, r.right - r.left - 8.0)?;
                let (w, h, _) = measure(&l);
                pen.text(&l, (r.left + r.right - w) / 2.0, middle(&r) - h / 2.0, if *main && p.on { if t.dark { 0 } else { 0xFFFFFF } } else { ink });
            }
            Control::Item { aside, indent } => {
                if self.focus == spot || self.hover == spot { pen.round(r, 4.0, if self.focus == spot { t.chosen() } else { t.hover() }); }
                let l = self.gfx.line(&p.name, w!("Segoe UI"), 14.0, 400, r.right - r.left - indent - 20.0)?;
                let (w, h, _) = measure(&l);
                pen.text(&l, r.left + 10.0 + indent, middle(&r) - h / 2.0, ink);
                let left = r.right - 10.0 - (r.left + 10.0 + indent + w + 10.0);
                if !aside.is_empty() && left > 30.0 { let a = self.gfx.line(aside, w!("Segoe UI"), 12.0, 400, left)?; pen.text(&a, r.left + indent + w + 20.0, middle(&r) - measure(&a).1 / 2.0, t.faint); }
            }
            Control::Calendar { shown, chosen } => self.draw_calendar(pen, r, *shown, *chosen)?,
            Control::Words => words(&p.name, r.left, 1e4, t.faint)?,
            Control::Text(text) => {
                let Some(b) = self.boxes.get(&p.id) else { return Ok(()) };
                pen.round(r, 4.0, t.control());
                pen.ring(r, 4.0, t.edge(), 1.0);
                if self.focus == spot { pen.round(rect(r.left + 1.0, r.bottom - 2.0, r.right - 1.0, r.bottom), 1.0, (t.accent, 1.0)); } else { pen.round(rect(r.left + 1.0, r.bottom - 1.0, r.right - 1.0, r.bottom), 0.5, (t.faint, 0.8)); }
                if b.field.text().is_empty() { words(&text.hint, r.left + 10.0, r.right - r.left - 16.0, t.faint)?; }
                pen.points(false);
                b.field.draw(to)?;
                if let Some((x, y, h)) = b.field.caret() { pen.fill(rect(x as f32, y as f32, x as f32 + self.scale.round(), (y + h) as f32), t.ink); }
                pen.points(true);
            }
        }
        Ok(())
    }

    fn draw_calendar(&self, pen: &Pen, r: D2D_RECT_F, (year, month): (u16, u16), chosen: (u16, u16, u16)) -> Result<()> {
        let t = &self.theme;
        let at = |line: i32, column: i32| (r.left + DAY * (column as f32 + 0.5), r.top + DAY * (line as f32 + 0.5));
        let put = |text: &str, size: f32, (x, y): (f32, f32), c: Rgb| -> Result<()> { let l = self.gfx.line(text, w!("Segoe UI"), size, 400, DAY * 2.0)?; let (w, h, _) = measure(&l); pen.text(&l, x - w / 2.0, y - h / 2.0, c); Ok(()) };
        let l = self.gfx.line(&stamps::month_name(year, month), w!("Segoe UI"), 14.0, 600, DAY * 5.0)?;
        pen.text(&l, r.left + 8.0, r.top + (DAY - measure(&l).1) / 2.0, t.ink);
        for (column, by) in [(5, 1.0), (6, -1.0)] { let (x, y) = at(0, column); pen.line(&[(x + 2.0 * by, y - 4.5), (x - 2.5 * by, y), (x + 2.0 * by, y + 4.5)], t.ink, 1.3); }
        for (n, name) in stamps::day_names().iter().enumerate() { put(name, 12.0, at(1, n as i32), t.faint)?; }
        let (first, today) = (stamps::first_shown(year, month), stamps::today());
        for n in 0..42 {
            let day = stamps::moved(first, n);
            let place = at(2 + n / 7, n % 7);
            if day == chosen { pen.dot(place.0, place.1, DAY / 2.0 - 2.0, t.accent, true); } else if day == today { pen.dot(place.0, place.1, DAY / 2.0 - 2.0, t.accent, false); }
            put(&day.2.to_string(), 14.0, place, if day == chosen { if t.dark { 0 } else { 0xFFFFFF } } else if day.1 != month { t.faint } else { t.ink })?;
        }
        Ok(())
    }

    // MARK: The window

    pub fn field_element(&mut self, id: &str, parent: IRawElementProviderFragment) -> Result<IRawElementProviderFragment> {
        let b = self.boxes.get_mut(id).ok_or(E_FAIL)?;
        if b.element.is_none() { b.element = Some(b.field.element(parent)?); }
        Ok(b.element.clone().unwrap())
    }

    fn dress(&mut self, dark: bool) -> Result<()> {
        let theme = Theme::new(dark);
        // (A small one has the scale of what it's about, and isn't there for long.)
        let scale = if self.small || self.handle.is_invalid() { self.scale } else { theme::scale(self.handle) };
        if scale != self.scale { self.size = (self.size.0 * self.scale / scale, self.size.1 * self.scale / scale); }
        if theme != self.theme || scale != self.scale {
            self.scale = scale;
            self.target = None;
            // (The boxes' text is in the old colours.)
            let typing = match &self.focus { Some(Spot::Part(id)) => self.typed(id).map(|t| (id.clone(), t)), _ => None };
            self.theme = theme;
            self.boxes.clear();
            self.refresh()?;
            if let Some((id, text)) = typing { if let Some(b) = self.boxes.get(&id) { b.field.set(&text); } let at = self.focus.clone(); self.focus_on(at); }
        }
        if self.small { theme::menus(dark); } else { theme::dress(self.handle, dark); }
        self.redraw();
        Ok(())
    }

    fn message(&mut self, message: u32, w: WPARAM, l: LPARAM) -> Result<Option<LRESULT>> {
        const DONE: Option<LRESULT> = Some(LRESULT(0));
        let scale = self.scale;
        let (x, y) = (((l.0 & 0xFFFF) as i16) as f32 / scale, ((l.0 >> 16 & 0xFFFF) as i16) as f32 / scale);
        Ok(match message {
            WM_PAINT => { unsafe { let _ = ValidateRect(Some(self.handle), None); } self.paint()?; DONE }
            WM_ERASEBKGND => Some(LRESULT(1)),
            WM_SIZE => {
                let size = ((l.0 & 0xFFFF) as u32, (l.0 >> 16 & 0xFFFF) as u32);
                if size.0 == 0 || size.1 == 0 { return Ok(DONE); }
                if let Some(t) = &self.target { unsafe { if t.Resize(&D2D_SIZE_U { width: size.0, height: size.1 }).is_err() { self.target = None; } } }
                self.size = (size.0 as f32 / scale, size.1 as f32 / scale);
                self.lay()?;
                DONE
            }
            WM_GETMINMAXINFO if !self.small => { unsafe { (*(l.0 as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: (560.0 * scale) as i32, y: (320.0 * scale) as i32 }; } DONE }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                if self.typing() && let Some(accent) = window::waiting(self.handle, VIRTUAL_KEY(w.0 as u16), &window::mods()) { self.edit(WM_CHAR, WPARAM(accent as usize), LPARAM(0)); }
                if self.key(VIRTUAL_KEY(w.0 as u16), &window::mods()) { return Ok(DONE); }
                if message == WM_SYSKEYDOWN || !self.typing() { return Ok(None); }
                self.edit(message, w, l)
            }
            // (Return, Tab and Esc were done with as keys.)
            WM_CHAR if self.typing() && !matches!(w.0, 9 | 13 | 27) => self.edit(message, w, l),
            WM_CHAR => DONE,
            WM_KEYUP | WM_IME_STARTCOMPOSITION..=WM_IME_KEYLAST | WM_IME_SETCONTEXT..=WM_IME_KEYUP if self.typing() => self.edit(message, w, l),
            WM_SETFOCUS | WM_KILLFOCUS => {
                self.active = message == WM_SETFOCUS;
                let at = self.focus.clone();
                self.focus_on(at);
                unsafe { if self.active { SetTimer(Some(self.handle), BLINK, GetCaretBlinkTime(), None); } else { let _ = KillTimer(Some(self.handle), BLINK); } }
                DONE
            }
            // Left for something else, a small one's done with.
            WM_ACTIVATE if self.small && w.0 & 0xFFFF == WA_INACTIVE as usize && !self.busy => { self.doing.push(Doing::Close(true)); DONE }
            WM_TIMER if w.0 == BLINK => { for b in self.boxes.values_mut().filter(|b| b.field.focused) { b.field.lit = !b.field.lit; } if self.typing() { self.redraw(); } DONE }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                unsafe { SetCapture(self.handle); }
                self.by_keyboard = false;
                self.pressed = self.hit(x, y);
                if let Some(Spot::Part(id)) = &self.pressed && self.boxes.contains_key(id) { let spot = self.pressed.clone(); self.focus_on(spot); self.edit(message, w, l); }
                self.redraw();
                DONE
            }
            WM_MOUSEMOVE => {
                let at = self.hit(x, y);
                if at != self.hover { self.hover = at; self.redraw(); }
                unsafe { let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.handle, dwHoverTime: 0 }); }
                if self.pressed.is_some() && self.pressed == self.focus && self.typing() { self.edit(message, w, l); }
                DONE
            }
            windows::Win32::UI::Controls::WM_MOUSELEAVE => { self.hover = None; self.redraw(); DONE }
            WM_LBUTTONUP => {
                unsafe { let _ = ReleaseCapture(); }
                let pressed = self.pressed.take();
                if self.typing() && pressed == self.focus { self.edit(message, w, l); } else if let Some(spot) = pressed && self.hit(x, y).as_ref() == Some(&spot) {
                    if let Spot::Part(id) = &spot && let Some(value) = self.on_calendar(id, x, y) { self.act(id, value); }
                    self.invoke(&spot);
                }
                DONE
            }
            WM_MOUSEWHEEL => { self.scroll_to(self.scroll - ((w.0 >> 16) as i16) as f32 / 120.0 * 96.0); DONE }
            WM_SETCURSOR if l.0 & 0xFFFF == HTCLIENT as isize => {
                let text = matches!(&self.hover, Some(Spot::Part(id)) if self.boxes.contains_key(id));
                unsafe { SetCursor(LoadCursorW(None, if text { IDC_IBEAM } else { IDC_ARROW }).ok()); }
                Some(LRESULT(1))
            }
            WM_DPICHANGED => { let dark = self.theme.dark; self.dress(dark)?; DONE }
            WM_SETTINGCHANGE | WM_SYSCOLORCHANGE | WM_DWMCOLORIZATIONCOLORCHANGED | CHANGED | crate::sync::CHANGED => { self.dress(if self.fixed_theme { self.theme.dark } else { theme::is_dark() })?; self.refresh()?; None }
            WM_CLOSE => { self.doing.push(Doing::Close(true)); DONE }
            _ => None,
        })
    }
}

// MARK: Its window

/// Where a form goes: a window of its own, or a small one at a place on the screen, over the window it's from.
pub enum Where { Window(f32, f32), Small { over: HWND, at: POINT, width: f32 } }

pub fn open(source: Rc<dyn Source>, gfx: Rc<Gfx>, place: Where, dark: Option<bool>) -> Result<Rc<RefCell<Form>>> {
    unsafe {
        let module = GetModuleHandleW(None)?;
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(procedure), hInstance: module.into(), lpszClassName: w!("GobyForm"), style: CS_DBLCLKS, hIcon: window::icon(false), ..Default::default() });
        let title = HSTRING::from(source.title(0));
        let make = |ex, style, over| CreateWindowExW(ex, w!("GobyForm"), &title, style, CW_USEDEFAULT, CW_USEDEFAULT, 400, 300, over, None, Some(module.into()), None);
        let small = matches!(place, Where::Small { .. });
        let handle = match &place { Where::Window(..) => make(WINDOW_EX_STYLE(0), WS_OVERLAPPEDWINDOW, None)?, Where::Small { over, .. } => make(WS_EX_TOOLWINDOW, WS_POPUP, Some(*over))? };
        let scale = theme::scale(match &place { Where::Small { over, .. } if !over.is_invalid() => *over, _ => handle });
        let size = match &place { Where::Window(w, h) => (*w, *h), Where::Small { width, .. } => (*width, 100.0) };
        let form = Rc::new(RefCell::new(Form::new(source, gfx, handle, size, scale, small, dark)?));
        SetWindowLongPtrW(handle, GWLP_USERDATA, Rc::into_raw(form.clone()) as isize);
        let high = form.borrow().high;
        { let mut f = form.borrow_mut(); let dark = f.theme.dark; f.dress(dark)?; }
        match place {
            Where::Window(w, h) => SetWindowPos(handle, None, 0, 0, (w * scale) as i32, (h * scale) as i32, SWP_NOMOVE | SWP_NOZORDER | SWP_FRAMECHANGED)?,
            Where::Small { at, width, .. } => {
                let _ = DwmSetWindowAttribute(handle, DWMWA_WINDOW_CORNER_PREFERENCE, &DWMWCP_ROUND as *const _ as _, 4);
                let _ = DwmSetWindowAttribute(handle, DWMWA_USE_IMMERSIVE_DARK_MODE, &BOOL::from(form.borrow().theme.dark) as *const _ as _, 4);
                fit(handle, at, ((width * scale) as i32, (high * scale) as i32))?;
            }
        }
        let _ = ShowWindow(handle, SW_SHOW);
        let _ = SetForegroundWindow(handle);
        Ok(form)
    }
}
/// Puts a small form at a place, or as near as its screen has room for.
fn fit(handle: HWND, at: POINT, (w, h): (i32, i32)) -> Result<()> {
    unsafe {
        let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST), &mut m);
        let r = m.rcWork;
        let h = h.min(r.bottom - r.top);
        SetWindowPos(handle, None, at.x.min(r.right - w).max(r.left), at.y.min(r.bottom - h).max(r.top), w, h, SWP_NOZORDER | SWP_NOACTIVATE)
    }
}

/// Does what the form was asked for, with it free to take messages.
pub fn settle(form: &RefCell<Form>) {
    loop {
        let (doing, source, window) = {
            let Ok(mut f) = form.try_borrow_mut() else { return };
            if f.busy || f.doing.is_empty() { return; }
            f.busy = true;
            (f.doing.remove(0), f.source.clone(), f.handle)
        };
        let mut close = None;
        match doing {
            Doing::Act(id, value) => if source.act(&id, value, window) == Next::Close { close = Some(true); },
            Doing::Menu(id) => if let Some(n) = ask(form, &id) { form.borrow_mut().choose(&id, n); },
            Doing::Close(kept) => close = Some(kept),
        }
        let mut f = form.borrow_mut();
        f.busy = false;
        if let Some(kept) = close {
            f.doing.clear();
            if std::mem::replace(&mut f.closed, true) { return; }
            drop(f);
            source.closed(kept);
            if !window.is_invalid() { unsafe { let _ = DestroyWindow(window); } }
            return;
        }
        let before = f.high;
        if let Err(e) = f.refresh() { eprintln!("Goby: a form: {e}"); }
        // A small one's as high as what's in it.
        let high = f.high;
        if f.small && high != before && !window.is_invalid() {
            let scale = f.scale;
            drop(f);
            let mut r = RECT::default();
            unsafe { let _ = GetWindowRect(window, &mut r); }
            if let Err(e) = fit(window, POINT { x: r.left, y: r.top }, (r.right - r.left, (high * scale) as i32)) { eprintln!("Goby: a form's size: {e}"); }
        }
    }
}

/// A choice's menu, below it.
fn ask(form: &RefCell<Form>, id: &str) -> Option<usize> {
    let (window, r, all, now, scale) = {
        let f = form.borrow();
        let Control::Choice { all, at } = f.part(id)?.control.clone() else { return None };
        let r = f.place_of(&Spot::Part(id.into()))?;
        (f.handle, r, all, at, f.scale)
    };
    if window.is_invalid() { return None; }
    unsafe {
        let mut to = POINT::default();
        let _ = ClientToScreen(window, &mut to);
        let p = |v: f32| (v * scale) as i32;
        let from = RECT { left: to.x + p(r.left), top: to.y + p(r.top), right: to.x + p(r.right), bottom: to.y + p(r.bottom) };
        let menu = CreatePopupMenu().ok()?;
        let mut dots = vec![];
        for (n, (name, dot)) in all.iter().enumerate() {
            let _ = AppendMenuW(menu, MF_STRING | if n == now { MF_CHECKED } else { MF_ENABLED }, n + 1, &HSTRING::from(name.replace('&', "&&")));
            let Some(picture) = dot.and_then(|c| swatch(c, (16.0 * scale) as i32)) else { continue };
            let _ = SetMenuItemInfoW(menu, n as u32, true, &MENUITEMINFOW { cbSize: size_of::<MENUITEMINFOW>() as u32, fMask: MIIM_BITMAP, hbmpItem: picture, ..Default::default() });
            dots.push(picture);
        }
        let picked = window::pick(menu, TPM_LEFTALIGN, POINT { x: from.left, y: to.y + p(r.bottom + 2.0) }, window, Some(from));
        let _ = DestroyMenu(menu);
        for d in dots { let _ = DeleteObject(d.into()); }
        picked.checked_sub(1)
    }
}
/// A dot of a color, for a menu. Whoever asks deletes it.
pub fn swatch(c: Rgb, side: i32) -> Option<HBITMAP> {
    let info = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: side, biHeight: -side, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
    unsafe {
        let mut bits = std::ptr::null_mut();
        let made = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        let pixels = std::slice::from_raw_parts_mut(bits as *mut u32, (side * side) as usize);
        let (mid, radius) = ((side as f32 - 1.0) / 2.0, side as f32 / 2.0 - 1.0);
        for (n, p) in pixels.iter_mut().enumerate() {
            let (x, y) = ((n as i32 % side) as f32 - mid, (n as i32 / side) as f32 - mid);
            let much = (radius + 0.5 - (x * x + y * y).sqrt()).clamp(0.0, 1.0);
            // (Its colours are already multiplied by how solid it is.)
            *p = mix(0, c, (much * 255.0) as u32) | ((much * 255.0) as u32) << 24;
        }
        Some(made)
    }
}

thread_local! { static TOLD: Cell<u64> = const { Cell::new(0) }; }

/// The form a window's of.
pub fn of(handle: HWND) -> Option<Rc<RefCell<Form>>> {
    let mut class = [0; 16];
    unsafe {
        let n = GetClassNameW(handle, &mut class) as usize;
        if class[..n] != *w!("GobyForm").as_wide() { return None; }
        let raw = GetWindowLongPtrW(handle, GWLP_USERDATA) as *const RefCell<Form>;
        if raw.is_null() { return None; }
        Rc::increment_strong_count(raw);
        Some(Rc::from_raw(raw))
    }
}

extern "system" fn procedure(handle: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if message == FOCUS_ME { let _ = SetFocus(Some(handle)); return LRESULT(0); }
        window::finish_word(handle, message);
        window::rest_caret(handle, message);
        if window::only_shut(handle, message, l) { return LRESULT(0); }
        let raw = GetWindowLongPtrW(handle, GWLP_USERDATA) as *const RefCell<Form>;
        if raw.is_null() { return DefWindowProcW(handle, message, w, l); }
        if message == WM_NCDESTROY { SetWindowLongPtrW(handle, GWLP_USERDATA, 0); drop(Rc::from_raw(raw)); return DefWindowProcW(handle, message, w, l); }
        // (Held while it's used, as it may close its own window.)
        Rc::increment_strong_count(raw);
        let form = Rc::from_raw(raw);
        if message == WM_GETOBJECT && l.0 as i32 == UiaRootObjectId { return UiaReturnRawElementProvider(handle, w, l, &form_access::root(&form, handle)); }
        let mut out = None;
        if let Ok(mut f) = form.try_borrow_mut() { match f.message(message, w, l) { Ok(o) => out = o, Err(e) => eprintln!("Goby: a form's message {message:#x}: {e}") } }
        if message == WM_DPICHANGED { theme::take_place(handle, l); }
        settle(&form);
        if message != WM_PAINT && IsWindow(Some(handle)).as_bool() { TOLD.with(|told| form_access::tell(&form, handle, told)); }
        out.unwrap_or_else(|| DefWindowProcW(handle, message, w, l))
    }
}
