//! All Notes (specs/features/all-notes.md): an ordinary window, with everything inside its frame drawn here.
//! What's in it is one list of parts, each with its place and name: what's drawn, pressed, focused and read out.
use crate::images;
use crate::draw::*;
use crate::elements;
use crate::theme::{self, Theme};
use crate::field::Field;
use crate::host::FOCUS_ME;
use crate::view::{Mods, View};
use crate::window::{self, BLINK, NoteWindow, held};
use goby_core::editor::ffi::Bound;
use goby_core::editor::{Editor, content::Content};
use goby_core::library::NoteLibrary;
use serde_json::Value as Json;
use std::cell::{Cell, RefCell};
use crate::{places, prefs, stack};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::UI::Accessibility::{IRawElementProviderFragment, UiaReturnRawElementProvider, UiaRootObjectId};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

/// How high the sidebar's foot is, with Settings in it.
const FOOT: f32 = 46.0;

mod tags;
pub use tags::{Asking, TagSort};
use tags::Prompt;

const SIDE: f32 = 208.0;
const TOP: f32 = 56.0;
const ROW: f32 = 68.0;
const CARD: (f32, f32) = (190.0, 176.0);
const GAP: f32 = 10.0;
/// What sets starred notes apart.
const APART: f32 = 16.0;
const TICK: usize = 0x60B2;
/// How big a new note's window is.
fn new_note_size() -> (f32, f32) { (prefs::number("newWidth"), prefs::number("newHeight")) }
const TEXT: PCWSTR = w!("Segoe UI Variable Text");
const ICONS: PCWSTR = w!("Segoe Fluent Icons");

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Place { Active, Archive, Trash }
impl Place {
    pub const ALL: [Place; 3] = [Place::Active, Place::Archive, Place::Trash];
    pub fn name(self) -> &'static str { match self { Place::Active => "Active Notes", Place::Archive => "Archive", Place::Trash => "Trash" } }
    fn icon(self) -> &'static str { match self { Place::Active => "\u{E70B}", Place::Archive => "\u{E7B8}", Place::Trash => "\u{E74D}" } }
}

#[derive(Clone, PartialEq, Eq, Debug, Hash)]
pub enum Part { Place(Place), TagSort, Tag(String), Search, Sort, Layout, New, List, Note(String), Settings, /** What a tag's called, while that's asked. */ Name, Yes, No }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Command { Share, Open, CopyLink, Export, Star, Tag, Color(&'static str), Archive, Unarchive, Trash, PutBack, Delete, Empty }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sort { Changed, Made, Stamp }

/// What's done once the window isn't busy with a message, since each runs messages of its own.
#[derive(Clone, PartialEq, Debug)]
pub enum Ask { Share(String), Settings, Export(Vec<String>), Menu(i32, i32), SortMenu, TagMenu(String, i32, i32), TagSortMenu, Delete, Empty, Open(Vec<String>) }

#[derive(Clone, PartialEq, Debug)]
pub struct Item { pub id: String, pub title: Option<String>, pub tags: Vec<String>, pub preview: String, pub place: Place, pub starred: bool, closed: bool, color: String, changed: String, made: String, trashed: Option<String>, stamp: String, /** Its first few images. */ images: Vec<goby_core::note::Note> }

/// The latest of a note's date stamps, those in its tables and checklists too, or "".
fn latest(v: &Json, stamps: bool) -> &str {
    match v {
        Json::Object(o) => o.iter().map(|(k, v)| match v { Json::String(d) if stamps && k == "date" => d, v => latest(v, stamps || k == "stamps") }).max().unwrap_or(""),
        Json::Array(a) => a.iter().map(|v| latest(v, stamps)).max().unwrap_or(""),
        _ => "",
    }
}

/// A note's images, in the order they're kept, those in its tables and checklists too, up to what a row has room for.
fn pictures(v: &Json, out: &mut Vec<goby_core::note::Note>) {
    match v {
        Json::Object(o) => for (k, v) in o { if k == "images" { out.extend(v.as_array().into_iter().flatten().filter_map(|i| i.as_object().cloned())); } else { pictures(v, out); } },
        Json::Array(a) => for v in a { pictures(v, out); },
        _ => {}
    }
    out.truncate(3);
}

/// Changes what a note is besides its text, whether or not it's open: the library keeps an open note's text its editor's.
pub fn change_note(library: &NoteLibrary, id: &str, how: impl Fn(&mut serde_json::Map<String, Json>)) -> bool {
    let Some(Ok(Json::Object(mut n))) = library.note(id.into()).map(|n| serde_json::from_str(&n)) else { return false };
    how(&mut n);
    let saved = library.save(Json::Object(n).to_string());
    if saved { crate::sync::saved(id); } else { eprintln!("Goby: note {id} not saved"); }
    saved
}

/// A new note with nothing in it, as Settings has new ones.
pub fn blank(id: &str) -> serde_json::Map<String, Json> {
    let now = now();
    serde_json::json!({ "id": id, "formatVersion": 2, "text": "", "color": prefs::text("defaultColor"), "font": prefs::text("defaultFont"), "fontSize": prefs::get("defaultFontSize"), "createdAt": now, "modifiedAt": now }).as_object().unwrap().clone()
}

fn item(library: &NoteLibrary, id: &str) -> Option<Item> {
    let note: Json = serde_json::from_str(&library.note(id.into())?).ok()?;
    let s = library.summary(id.into())?;
    let get = |key: &str| note.get(key).and_then(Json::as_str).map(String::from);
    let place = if get("trashedAt").is_some() { Place::Trash } else if get("archivedAt").is_some() { Place::Archive } else { Place::Active };
    let (mut preview, mut images) = (String::new(), vec![]);
    pictures(&note, &mut images);
    for l in &s.preview_lines { if preview.len() > 400 { break; } if !preview.is_empty() { preview.push_str("   "); } preview.push_str(l); }
    Some(Item {
        id: id.into(), title: s.explicit_title, tags: s.tags, preview, place, starred: note.get("starred") == Some(&Json::Bool(true)), closed: note.get("closed") == Some(&Json::Bool(true)),
        color: get("color").unwrap_or_default(), changed: get("modifiedAt").unwrap_or_default(), made: get("createdAt").unwrap_or_default(), trashed: get("trashedAt"), images, stamp: latest(&note, false).into(),
    })
}

enum Press { Note { at: (f32, f32), id: String, was_chosen: bool, dragging: bool }, Tag { at: (f32, f32), name: String, dragging: bool }, Thumb { from: f32 }, Field }

pub struct Home {
    pub library: Arc<NoteLibrary>,
    pub(crate) gfx: Rc<Gfx>,
    pub handle: HWND,
    pub scale: f32,
    /// In points.
    size: (f32, f32),
    theme: Theme,
    fixed_theme: bool,
    target: Option<ID2D1HwndRenderTarget>,
    pub field: Field,
    field_element: Option<IRawElementProviderFragment>,
    items: BTreeMap<String, Item>,
    /// The notes showing, in order, and how many of the first are starred.
    pub shown: Vec<String>,
    stars: usize,
    /// The tags of the notes in this place that search finds, with how many have each.
    pub tags: Vec<(String, usize)>,
    pub place: Place,
    pub tag: Option<String>,
    pub tag_sort: TagSort,
    /// The order by hand, in lower case.
    tag_order: Vec<String>,
    side_scroll: f32,
    pub prompt: Option<Prompt>,
    pub query: String,
    pub grid: bool,
    pub sort: Sort,
    pub scroll: f32,
    pub chosen: BTreeSet<String>,
    /// The note with the focus, and the one Shift chooses from.
    pub lead: Option<String>,
    anchor: Option<String>,
    pub focus: Part,
    /// The focus shows once the keyboard's been used, as in Windows' own.
    pub by_keyboard: bool,
    active: bool,
    pub hover: Option<Part>,
    pointer: (f32, f32),
    press: Option<Press>,
    /// The tops of notes, as they look, for the grid; they go with the target.
    cards: HashMap<String, (String, ID2D1Bitmap)>,
    opened: HashMap<String, HWND>,
    pub ask: Option<Ask>,
    /// Closing it only hides it, as the app goes on.
    pub stays: bool,
    /// Goby's ending: the notes it closes are still open, for next time.
    pub leaving: bool,
    /// It filled the screen when it was last there, and does when it's next shown.
    fills: bool,
}

fn inside(r: &D2D_RECT_F, (x, y): (f32, f32)) -> bool { x >= r.left && x < r.right && y >= r.top && y < r.bottom }
fn shrink(r: D2D_RECT_F, by: f32) -> D2D_RECT_F { rect(r.left + by, r.top + by, r.right - by, r.bottom - by) }

impl Home {
    /// `size` in points; `handle`: none draws into pictures (the checks).
    pub fn new(library: Arc<NoteLibrary>, gfx: Rc<Gfx>, handle: HWND, size: (f32, f32), scale: f32, dark: Option<bool>) -> Result<Home> {
        let theme = Theme::new(dark.unwrap_or_else(theme::is_dark));
        let items = library.ids().into_iter().filter_map(|id| Some((id.clone(), item(&library, &id)?))).collect();
        let field = Field::new(handle, RECT::default(), 14.0, theme.ink, mix(theme.solid(), theme.accent, 110), scale)?;
        let mut h = Home {
            library, gfx, handle, scale, size, theme, fixed_theme: dark.is_some(), target: None, field, field_element: None, items, shown: vec![], stars: 0, tags: vec![], place: Place::Active, tag: None, tag_sort: TagSort::Count, tag_order: vec![], side_scroll: 0.0, prompt: None,
            query: String::new(), grid: false, sort: Sort::Changed, scroll: 0.0, chosen: BTreeSet::new(), lead: None, anchor: None, focus: Part::List, by_keyboard: false, active: false,
            hover: None, pointer: (-1.0, -1.0), press: None, cards: HashMap::new(), opened: HashMap::new(), ask: None, stays: false, leaving: false, fills: false,
        };
        h.resize(size)?;
        h.show();
        Ok(h)
    }

    pub fn item(&self, id: &str) -> Option<&Item> { self.items.get(id) }
    pub fn count(&self, place: Place) -> usize { self.items.values().filter(|i| i.place == place).count() }

    /// Reads these notes again.
    pub fn reload(&mut self, ids: &[String]) {
        for id in ids { match item(&self.library, id) { Some(i) => { self.items.insert(id.clone(), i); } None => { self.items.remove(id); } } }
        self.show();
    }

    /// Which notes show, in what order, and what's still chosen.
    pub fn show(&mut self) {
        let terms: Vec<String> = self.query.split_whitespace().map(String::from).collect();
        let here: Vec<String> = self.items.values().filter(|i| i.place == self.place).map(|i| i.id.clone()).collect();
        let found = if terms.is_empty() { here } else { self.library.search(terms, Some(here)) };
        self.tags = self.tags_of(&found);
        // (Tags ignore case.)
        let tag = self.tag.as_ref().map(|t| t.to_lowercase());
        let spelled = tag.as_ref().and_then(|t| self.tags.iter().find(|(n, _)| n.to_lowercase() == *t)).map(|t| t.0.clone());
        self.tag = spelled;
        let mut shown: Vec<&Item> = found.iter().map(|id| &self.items[id]).filter(|i| tag.as_ref().is_none_or(|t| i.tags.iter().any(|n| n.to_lowercase() == *t))).collect();
        let key = |i: &Item| match self.sort { Sort::Changed => (i.changed.clone(), String::new()), Sort::Made => (i.made.clone(), String::new()), Sort::Stamp => (i.stamp.clone(), i.changed.clone()) };
        shown.sort_by(|a, b| b.starred.cmp(&a.starred).then_with(|| key(b).cmp(&key(a))).then_with(|| a.id.cmp(&b.id)));
        let stars = shown.iter().filter(|i| i.starred).count();
        let shown: Vec<String> = shown.into_iter().map(|i| i.id.clone()).collect();
        let was = self.lead.as_ref().and_then(|l| self.shown.iter().position(|id| id == l));
        (self.shown, self.stars) = (shown, stars);
        let on: HashSet<&String> = self.shown.iter().collect();
        self.chosen.retain(|id| on.contains(id));
        // The focused note went: the one that took its place has the focus, and is chosen if nothing is.
        if let Some(was) = was && !self.lead.as_ref().is_some_and(|l| on.contains(l)) {
            self.lead = self.shown.get(was.min(self.shown.len().saturating_sub(1))).cloned();
            self.anchor = self.lead.clone();
            if self.chosen.is_empty() { self.chosen.extend(self.lead.clone()); }
        }
        if !self.anchor.as_ref().is_some_and(|a| on.contains(a)) { self.anchor = self.lead.clone(); }
        if let Part::Tag(t) = &self.focus && !self.tags.iter().any(|(n, _)| n == t) { self.focus = Part::Place(self.place); }
        if self.focus == Part::TagSort && self.tags.is_empty() { self.focus = Part::Place(self.place); }
        self.scroll_tags(self.side_scroll);
        self.scroll_to(self.scroll);
        self.redraw();
    }

    // MARK: Places

    fn list(&self) -> D2D_RECT_F { rect(SIDE, TOP, self.size.0.max(SIDE + 240.0), self.size.1) }
    fn columns(&self) -> usize { if self.grid { (((self.list().right - SIDE - 24.0 + GAP) / (CARD.0 + GAP)) as usize).max(1) } else { 1 } }
    /// A note's place, before scrolling, from the top of the list.
    fn slot(&self, n: usize) -> D2D_RECT_F {
        let l = self.list();
        let after = self.stars > 0 && n >= self.stars;
        let apart = if after { APART } else { 0.0 };
        if !self.grid { let y = 6.0 + n as f32 * ROW + apart; return rect(l.left + 12.0, y, l.right - 14.0, y + ROW - 4.0); }
        let c = self.columns();
        let (row, column) = if after { (self.stars.div_ceil(c) + (n - self.stars) / c, (n - self.stars) % c) } else { (n / c, n % c) };
        let (x, y) = (l.left + 14.0 + column as f32 * (CARD.0 + GAP), 8.0 + row as f32 * (CARD.1 + GAP) + apart);
        rect(x, y, x + CARD.0, y + CARD.1)
    }
    pub fn rect_of(&self, n: usize) -> D2D_RECT_F { let (r, by) = (self.slot(n), TOP - self.scroll); rect(r.left, r.top + by, r.right, r.bottom + by) }
    fn whole(&self) -> f32 { if self.shown.is_empty() { 0.0 } else { self.slot(self.shown.len() - 1).bottom + 12.0 } }
    pub fn scroll_to(&mut self, y: f32) {
        let l = self.list();
        let y = y.clamp(0.0, (self.whole() - (l.bottom - l.top)).max(0.0));
        if y != self.scroll { self.scroll = y; self.redraw(); }
    }
    pub fn reveal(&mut self, id: &str) {
        let Some(n) = self.shown.iter().position(|s| s == id) else { return };
        let (r, page) = (self.slot(n), self.size.1 - TOP);
        if r.top - 8.0 < self.scroll { self.scroll_to(r.top - 8.0); } else if r.bottom + 8.0 > self.scroll + page { self.scroll_to(r.bottom + 8.0 - page); }
    }
    /// The notes on screen.
    pub fn visible(&self) -> std::ops::Range<usize> {
        let n = self.shown.len();
        let find = |past: &dyn Fn(D2D_RECT_F) -> bool| { let (mut a, mut b) = (0, n); while a < b { let m = (a + b) / 2; if past(self.rect_of(m)) { b = m; } else { a = m + 1; } } a };
        find(&|r| r.bottom > TOP)..find(&|r| r.top >= self.size.1)
    }

    /// Everything but the notes, in the order Tab and screen readers go: its place and its name.
    /// While a tag's name is asked for, only that.
    pub fn parts(&self) -> Vec<(Part, D2D_RECT_F, String)> { self.prompt_parts().unwrap_or_else(|| self.all_parts()) }
    fn all_parts(&self) -> Vec<(Part, D2D_RECT_F, String)> {
        let row = |y: f32| rect(6.0, y, SIDE - 8.0, y + 34.0);
        let mut out: Vec<_> = Place::ALL.iter().enumerate().map(|(n, p)| (Part::Place(*p), row(10.0 + 37.0 * n as f32), p.name().to_string())).collect();
        if !self.tags.is_empty() { out.push((Part::TagSort, rect(SIDE - 42.0, 128.0, SIDE - 10.0, 154.0), "Sort tags".into())); }
        out.extend(self.tags.iter().enumerate().map(|(n, (t, _))| (Part::Tag(t.clone()), self.tag_row(n), format!("#{t}"))));
        let l = self.list();
        let (new, layout) = (l.right - 14.0 - 104.0, l.right - 14.0 - 104.0 - 80.0);
        out.push((Part::Search, rect(l.left + 14.0, 12.0, (layout - 100.0 - 8.0).max(l.left + 60.0), 44.0), "Search".into()));
        out.push((Part::Sort, rect(layout - 100.0, 12.0, layout - 4.0, 44.0), match self.sort { Sort::Changed => "Changed", Sort::Made => "Created", Sort::Stamp => "Stamped" }.into()));
        out.push((Part::Layout, rect(layout, 12.0, new - 4.0, 44.0), if self.grid { "List" } else { "Grid" }.into()));
        out.push((Part::New, rect(new, 12.0, new + 104.0, 44.0), "New Note".into()));
        out.push((Part::List, l, self.place.name().into()));
        out.push((Part::Settings, row(self.size.1 - FOOT + 4.0), "Settings".into()));
        out
    }
    pub fn place_of(&self, part: &Part) -> Option<D2D_RECT_F> {
        if let Part::Note(id) = part { return Some(self.rect_of(self.shown.iter().position(|s| s == id)?)); }
        self.parts().into_iter().find(|p| p.0 == *part).map(|p| p.1)
    }
    pub fn hit(&self, x: f32, y: f32) -> Option<Part> {
        if self.prompt.is_none() && inside(&self.list(), (x, y)) {
            return Some(self.visible().find(|n| inside(&self.rect_of(*n), (x, y))).map_or(Part::List, |n| Part::Note(self.shown[n].clone())));
        }
        self.parts().into_iter().find(|p| inside(&p.1, (x, y)) && (!matches!(p.0, Part::Tag(_)) || inside(&self.tags_area(), (x, y)))).map(|p| p.0)
    }
    /// The scrollbar's thumb.
    fn thumb(&self) -> Option<D2D_RECT_F> {
        let (l, whole) = (self.list(), self.whole());
        let page = l.bottom - l.top;
        if whole <= page { return None; }
        let (track, high) = (page - 8.0, ((page - 8.0) * page / whole).max(28.0));
        let y = l.top + 4.0 + (track - high) * self.scroll / (whole - page);
        Some(rect(l.right - 9.0, y, l.right - 3.0, y + high))
    }

    pub fn resize(&mut self, size: (f32, f32)) -> Result<()> {
        self.size = size;
        let r = self.all_parts().into_iter().find(|p| p.0 == Part::Search).unwrap().1;
        self.field.place(self.pixels(rect(r.left + 34.0, r.top + 6.0, r.right - 8.0, r.bottom - 4.0)))?;
        if let Some(p) = &self.prompt { p.field.place(self.pixels(self.prompt_places()[0]))?; }
        self.scroll_tags(self.side_scroll);
        self.scroll_to(self.scroll);
        self.redraw();
        Ok(())
    }
    fn redraw(&self) { if !self.handle.is_invalid() { unsafe { let _ = InvalidateRect(Some(self.handle), None, false); } } }

    // MARK: Doing things

    pub fn go(&mut self, place: Place) { if self.place != place { self.place = place; self.tag = None; self.chosen.clear(); self.lead = None; self.scroll = 0.0; self.show(); } }
    pub fn pick(&mut self, tag: &str) { self.tag = if self.tag.as_deref() == Some(tag) { None } else { Some(tag.into()) }; self.scroll = 0.0; self.show(); }
    pub fn search(&mut self, query: &str) { if self.query != query { self.query = query.into(); self.scroll = 0.0; self.show(); } }

    /// A part of the window pressed: with the mouse, Space, or by a screen reader.
    pub fn invoke(&mut self, part: &Part) {
        match part {
            Part::Place(p) => self.go(*p),
            Part::Tag(t) => self.pick(&t.clone()),
            Part::Sort => self.ask = Some(Ask::SortMenu),
            Part::Layout => {
                self.grid = !self.grid;
                self.scroll = 0.0;
                self.redraw();
                if let Some(l) = self.lead.clone() { self.reveal(&l); }
                self.keep();
            }
            Part::TagSort => self.ask = Some(Ask::TagSortMenu),
            Part::Yes | Part::No => self.answer_prompt(*part == Part::Yes),
            Part::Name => {}
            Part::New => self.make(),
            Part::Settings => self.ask = Some(Ask::Settings),
            Part::Note(id) => self.ask = Some(Ask::Open(vec![id.clone()])),
            Part::Search | Part::List => self.focus_on(part.clone()),
        }
    }
    pub fn focus_on(&mut self, part: Part) {
        self.field.focus(part == Part::Search && self.prompt.is_none() && (self.active || self.handle.is_invalid()));
        if part == Part::List && self.lead.is_none() { self.lead = self.shown.first().cloned(); }
        if let Part::Tag(t) = &part { self.reveal_tag(t); }
        self.focus = part;
        self.redraw();
    }
    /// What has the focus, down to the note.
    pub fn focused(&self) -> Part { if self.prompt.is_some() { return Part::Name; } match (&self.focus, &self.lead) { (Part::List, Some(l)) => Part::Note(l.clone()), (p, _) => p.clone() } }

    fn make(&mut self) {
        let Ok(id) = GUID::new().map(|g| format!("{g:?}")) else { return };
        if !self.library.save(Json::Object(blank(&id)).to_string()) { return; }
        (self.place, self.tag, self.chosen) = (Place::Active, None, BTreeSet::from([id.clone()]));
        (self.lead, self.anchor) = (Some(id.clone()), Some(id.clone()));
        self.field.set("");
        self.query.clear();
        self.reload(&[id.clone()]);
        self.reveal(&id);
        self.ask = Some(Ask::Open(vec![id]));
    }

    /// Chooses a note, as clicking it does.
    pub fn choose(&mut self, id: &str, ctrl: bool, shift: bool) {
        let at = |id: &str| self.shown.iter().position(|s| s == id);
        let Some(to) = at(id) else { return };
        if shift {
            let from = self.anchor.as_deref().and_then(at).unwrap_or(to);
            if !ctrl { self.chosen.clear(); }
            self.chosen.extend(self.shown[from.min(to)..=from.max(to)].iter().cloned());
        } else {
            if !ctrl { self.chosen = BTreeSet::from([id.to_string()]); } else if !self.chosen.remove(id) { self.chosen.insert(id.into()); }
            self.anchor = Some(id.into());
        }
        self.lead = Some(id.into());
        self.redraw();
    }

    /// What can be done with the notes chosen.
    pub fn commands(&self) -> Vec<(Command, &'static str)> {
        let starred = self.chosen.iter().all(|id| self.items.get(id).is_some_and(|i| i.starred));
        let look = || [(Command::Tag, "Add Tag…")].into_iter().chain(COLORS.map(|c| (Command::Color(c), c)));
        let mut all = match self.place {
            Place::Trash if self.chosen.is_empty() => vec![],
            _ if self.chosen.is_empty() => return vec![],
            Place::Active => vec![(Command::Open, "Open\tEnter"), (Command::CopyLink, "Copy Link"), (Command::Export, "Export…\tCtrl+E"), (Command::Star, if starred { "Unstar\tCtrl+Shift+S" } else { "Star\tCtrl+Shift+S" }), (Command::Archive, "Archive\tCtrl+Shift+A"), (Command::Trash, "Move to Trash\tDelete")],
            Place::Archive => vec![(Command::Open, "Open\tEnter"), (Command::CopyLink, "Copy Link"), (Command::Export, "Export…\tCtrl+E"), (Command::Unarchive, "Unarchive\tCtrl+Shift+A"), (Command::Trash, "Move to Trash\tDelete")],
            Place::Trash => vec![(Command::Open, "Put Back and Open\tEnter"), (Command::PutBack, "Put Back"), (Command::Delete, "Delete Forever…\tDelete")],
        };
        if self.place != Place::Trash && self.chosen.len() == 1 && crate::sync::number() != 0 { all.insert(1, (Command::Share, "Share…")); }
        if self.place == Place::Trash { if self.count(Place::Trash) > 0 { all.push((Command::Empty, "Empty Trash…")); } } else { let last = all.len() - 2; all.splice(last..last, look()); }
        all
    }
    pub fn command(&mut self, what: Command) {
        if !self.commands().iter().any(|c| c.0 == what) { return; }
        let ids: Vec<String> = self.chosen.iter().cloned().collect();
        match what {
            Command::Open => {
                if self.place == Place::Trash { self.change(&ids, |n| { n.remove("trashedAt"); }); }
                self.ask = Some(Ask::Open(ids));
            }
            Command::Share => self.ask = ids.first().map(|id| Ask::Share(id.clone())),
            Command::Star => { let on = !ids.iter().all(|id| self.items[id].starred); self.change(&ids, |n| { if on { n.insert("starred".into(), true.into()); } else { n.remove("starred"); } }) }
            Command::Export => self.ask = Some(Ask::Export(ids)),
            Command::CopyLink => { let all: Vec<String> = ids.iter().map(|id| goby_core::link_targets::address(id, None)).collect(); if let Err(e) = crate::clip::put(self.handle, &all.join("\n")) { eprintln!("Goby: a note's link wasn't copied: {e}"); } }
            Command::Archive => self.move_to(&ids, Place::Archive),
            Command::Unarchive => self.move_to(&ids, Place::Active),
            Command::Trash => self.move_to(&ids, Place::Trash),
            Command::PutBack => self.change(&ids, |n| { n.remove("trashedAt"); }),
            Command::Delete => self.ask = Some(Ask::Delete),
            Command::Empty => self.ask = Some(Ask::Empty),
            Command::Tag => if let Err(e) = self.ask_for(Asking::Tag(ids)) { eprintln!("Goby: asking for a tag: {e}"); },
            Command::Color(c) => self.change(&ids, |n| { n.insert("color".into(), c.into()); }),
        }
    }
    pub fn move_to(&mut self, ids: &[String], place: Place) {
        let now = now();
        self.change(ids, |n| match place {
            Place::Active => { n.remove("trashedAt"); n.remove("archivedAt"); }
            Place::Archive => { n.remove("trashedAt"); n.entry("archivedAt").or_insert(now.clone().into()); }
            Place::Trash => { n.entry("trashedAt").or_insert(now.clone().into()); }
        });
        if place != Place::Active { for id in ids { if let Some(h) = self.opened.get(id) { unsafe { let _ = PostMessageW(Some(*h), WM_CLOSE, WPARAM(0), LPARAM(0)); } } } }
    }
    fn change(&mut self, ids: &[String], how: impl Fn(&mut serde_json::Map<String, Json>)) {
        for id in ids {
            // (Out of the archive or the trash, a note's listed, not on screen.)
            let shut = self.window_of(id).is_none();
            change_note(&self.library, id, |n| { how(n); if shut { n.insert("closed".into(), true.into()); } });
            if let Some(w) = self.window_of(id).and_then(window::of) && let Err(e) = w.borrow_mut().refresh() { eprintln!("Goby: note {id}'s window: {e}"); }
        }
        self.reload(ids);
    }
    /// For good: only after asking.
    pub fn delete(&mut self) {
        let ids: Vec<String> = self.chosen.iter().filter(|id| self.items[*id].place == Place::Trash).cloned().collect();
        self.remove(ids);
    }
    fn trashed(&self, which: impl Fn(&str) -> bool) -> Vec<String> { self.items.values().filter(|i| i.place == Place::Trash && i.trashed.as_deref().is_some_and(&which)).map(|i| i.id.clone()).collect() }
    /// For good: only after asking.
    pub fn empty_trash(&mut self) { let ids = self.trashed(|_| true); self.remove(ids); }
    /// Notes that have been in the trash for 30 days go for good.
    pub fn purge(&mut self) { let now = now(); let ids = self.trashed(|t| days(t, &now).is_some_and(|d| d >= 30.0)); if !ids.is_empty() { self.remove(ids); } }
    fn remove(&mut self, ids: Vec<String>) {
        for id in &ids { self.library.delete(id.clone()); crate::sync::saved(id); places::forget(id); }
        self.reload(&ids);
    }

    // MARK: Keyboard and mouse

    pub fn key(&mut self, key: VIRTUAL_KEY, m: &Mods) -> bool {
        let stops: Vec<Part> = [match &self.focus { p @ (Part::Place(_) | Part::Tag(_)) => p.clone(), _ => Part::Place(self.place) }, Part::TagSort, Part::Search, Part::Sort, Part::Layout, Part::New, Part::List, Part::Settings].into_iter().filter(|p| *p != Part::TagSort || !self.tags.is_empty()).collect();
        if key == VK_ESCAPE && matches!(self.press, Some(Press::Tag { .. })) { self.press = None; self.redraw(); return true; }
        let was_by_keyboard = std::mem::replace(&mut self.by_keyboard, true);
        match (key, m.ctrl, m.shift, m.alt) {
            (VK_TAB, true, back, false) => stack::next(back),
            (VK_TAB, false, back, false) => {
                let at = stops.iter().position(|p| *p == self.focus).unwrap_or(0);
                self.focus_on(stops[(at + if back { stops.len() - 1 } else { 1 }) % stops.len()].clone());
            }
            (VK_F, true, false, false) => { self.focus_on(Part::Search); self.field.send(windows::Win32::UI::Controls::EM_SETSEL, 0, -1); }
            (VK_N, true, false, false) => self.make(),
            (VK_E, true, false, false) => self.command(Command::Export),
            (VK_OEM_COMMA, true, false, false) => self.ask = Some(Ask::Settings),
            (VK_S, true, true, false) => self.command(Command::Star),
            (VK_A, true, true, false) => self.command(if self.place == Place::Archive { Command::Unarchive } else { Command::Archive }),
            _ => {
                let done = match self.focus.clone() {
                    Part::Search => match key {
                        VK_ESCAPE => { self.field.set(""); self.search(""); self.focus_on(Part::List); true }
                        VK_DOWN | VK_RETURN => { self.lead = self.shown.first().cloned(); self.chosen = self.lead.iter().cloned().collect(); self.anchor = self.lead.clone(); self.focus_on(Part::List); true }
                        _ => false,
                    },
                    Part::List => self.list_key(key, m),
                    part => match key {
                        VK_SPACE | VK_RETURN => { self.invoke(&part); true }
                        VK_UP | VK_DOWN if matches!(part, Part::Place(_) | Part::Tag(_)) => {
                            let side: Vec<Part> = self.parts().into_iter().map(|p| p.0).filter(|p| matches!(p, Part::Place(_) | Part::Tag(_))).collect();
                            let at = side.iter().position(|p| *p == part).unwrap_or(0);
                            self.focus_on(side[if key == VK_UP { at.saturating_sub(1) } else { (at + 1).min(side.len() - 1) }].clone());
                            true
                        }
                        _ => false,
                    },
                };
                if !done { self.by_keyboard = was_by_keyboard; return false; }
            }
        }
        self.redraw();
        true
    }
    fn list_key(&mut self, key: VIRTUAL_KEY, m: &Mods) -> bool {
        match key {
            VK_RETURN => { self.command(Command::Open); return true; }
            VK_DELETE => { self.command(if self.place == Place::Trash { Command::Delete } else { Command::Trash }); return true; }
            VK_A if m.ctrl => { self.chosen = self.shown.iter().cloned().collect(); return true; }
            VK_SPACE => { if let Some(l) = self.lead.clone() { self.choose(&l, m.ctrl, false); } return true; }
            VK_ESCAPE => { self.press = None; self.chosen.clear(); return true; }
            _ => {}
        }
        if self.shown.is_empty() { return false; }
        let last = self.shown.len() - 1;
        let at = self.lead.as_ref().and_then(|l| self.shown.iter().position(|s| s == l));
        let from = self.slot(at.unwrap_or(0));
        let page = (self.size.1 - TOP - 40.0).max(40.0);
        // The nearest note in the row found, so up and down go straight in a grid.
        let row = |top: Option<f32>| top.and_then(|t| (0..=last).filter(|n| self.slot(*n).top == t).min_by(|a, b| (self.slot(*a).left - from.left).abs().total_cmp(&(self.slot(*b).left - from.left).abs())));
        let tops = || (0..=last).map(|n| self.slot(n).top);
        let to = match key {
            _ if at.is_none() && matches!(key, VK_UP | VK_DOWN | VK_LEFT | VK_RIGHT | VK_HOME) => Some(0),
            VK_HOME => Some(0),
            VK_END => Some(last),
            VK_LEFT if self.grid => at.map(|n| n.saturating_sub(1)),
            VK_RIGHT if self.grid => at.map(|n| (n + 1).min(last)),
            VK_UP => row(tops().filter(|t| *t < from.top).max_by(f32::total_cmp)).or(at),
            VK_DOWN => row(tops().filter(|t| *t > from.top).min_by(f32::total_cmp)).or(at),
            VK_PRIOR => row(tops().filter(|t| *t >= from.top - page).min_by(f32::total_cmp)),
            VK_NEXT => row(tops().filter(|t| *t <= from.top + page).max_by(f32::total_cmp)),
            _ => return false,
        };
        if let Some(id) = to.map(|n| self.shown[n].clone()) {
            // Ctrl moves only the focus, as in File Explorer.
            if m.ctrl && !m.shift { self.lead = Some(id.clone()); } else { self.choose(&id, m.ctrl, m.shift); }
            self.reveal(&id);
        }
        true
    }

    pub fn press(&mut self, x: f32, y: f32, m: &Mods) {
        self.by_keyboard = false;
        if let Some(t) = self.thumb() && x >= t.left - 5.0 {
            if y < t.top || y > t.bottom { self.scroll_by_thumb(y - (t.bottom - t.top) / 2.0); }
            self.press = self.thumb().map(|t| Press::Thumb { from: y - t.top });
            return;
        }
        match self.hit(x, y) {
            Some(Part::Note(id)) => {
                let was_chosen = self.chosen.contains(&id) && !m.ctrl && !m.shift;
                if !was_chosen { self.choose(&id, m.ctrl, m.shift); }
                self.focus_on(Part::List);
                self.press = Some(Press::Note { at: (x, y), id, was_chosen, dragging: false });
            }
            Some(Part::List) => { if !m.ctrl { self.chosen.clear(); } self.focus_on(Part::List); }
            Some(Part::Search) => { self.focus_on(Part::Search); self.press = Some(Press::Field); }
            // (Pressed once it's let go of, as it may be dragged.)
            Some(Part::Tag(name)) => { self.focus_on(Part::Tag(name.clone())); self.press = Some(Press::Tag { at: (x, y), name, dragging: false }); }
            Some(part) => { self.focus_on(part.clone()); self.invoke(&part); }
            None => {}
        }
        self.redraw();
    }
    pub fn moved(&mut self, x: f32, y: f32) {
        self.pointer = (x, y);
        let hover = self.hit(x, y).filter(|p| *p != Part::List);
        if hover != self.hover { self.hover = hover; self.redraw(); }
        match &mut self.press {
            Some(Press::Note { at, dragging, .. } | Press::Tag { at, dragging, .. }) => {
                if (x - at.0).abs().max((y - at.1).abs()) > 5.0 { *dragging = true; }
                if *dragging { self.redraw(); }
            }
            Some(Press::Thumb { from }) => { let to = y - *from; self.scroll_by_thumb(to); }
            _ => {}
        }
    }
    fn scroll_by_thumb(&mut self, top: f32) {
        let (Some(t), l) = (self.thumb(), self.list()) else { return };
        let room = l.bottom - l.top - 8.0 - (t.bottom - t.top);
        self.scroll_to((top - l.top - 4.0) / room.max(1.0) * (self.whole() - (l.bottom - l.top)));
    }
    pub fn released(&mut self, x: f32, y: f32) {
        let press = self.press.take();
        if let Some(Press::Tag { name, dragging, .. }) = press { if !dragging { self.invoke(&Part::Tag(name)); } else if inside(&self.tags_area(), (x, y)) { self.move_tag(&name, self.tag_gap(y)); } }
        else if let Some(Press::Note { id, was_chosen, dragging, .. }) = press {
            if !dragging { if was_chosen { self.choose(&id, false, false); } }
            else if let Some(Part::Place(p)) = self.hit(x, y) { let ids: Vec<String> = self.chosen.iter().cloned().collect(); if p != self.place { self.move_to(&ids, p); } }
        }
        self.redraw();
    }
    fn dragging(&self) -> bool { matches!(self.press, Some(Press::Note { dragging: true, .. })) }

    // MARK: Drawing

    pub fn paint(&mut self) -> Result<()> {
        let mut r = RECT::default();
        unsafe { GetClientRect(self.handle, &mut r)?; }
        if r.right == 0 || r.bottom == 0 { return Ok(()); }
        if self.target.is_none() {
            let how = D2D1_RENDER_TARGET_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0, ..Default::default() };
            let on = D2D1_HWND_RENDER_TARGET_PROPERTIES { hwnd: self.handle, pixelSize: D2D_SIZE_U { width: r.right as u32, height: r.bottom as u32 }, presentOptions: D2D1_PRESENT_OPTIONS_IMMEDIATELY };
            self.target = Some(unsafe { self.gfx.d2d.CreateHwndRenderTarget(&how, &on)? });
            self.cards.clear();
        }
        let to = self.target.clone().unwrap();
        let done = self.draw(&to, false);
        if done.is_err() && let Some(t) = self.target.take() { images::forget(&t); }
        if !done? { self.redraw(); }
        Ok(())
    }

    /// False: some cards are still to be made. `solid`: on a plain colour, where there's no Mica behind.
    pub fn draw(&mut self, to: &ID2D1RenderTarget, solid: bool) -> Result<bool> {
        let whole = if self.grid { self.make_cards(to)? } else { true };
        unsafe {
            to.BeginDraw();
            to.SetTransform(&windows_numerics::Matrix3x2::identity());
            to.Clear(Some(&color(self.theme.solid(), if solid || self.theme.contrast.is_some() { 1.0 } else { 0.0 })));
            // (ClearType needs to know what's behind it.)
            to.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let done = self.draw_all(to);
            to.EndDraw(None, None)?;
            done.map(|_| whole)
        }
    }

    fn draw_all(&self, to: &ID2D1RenderTarget) -> Result<()> {
        let (t, l) = (&self.theme, self.list());
        let pen = Pen::new(to, self.scale)?;
        pen.points(true);
        let say = |text: &str, font: PCWSTR, size: f32, weight: i32, x: f32, mid: f32, width: f32, c: Rgb| -> Result<f32> {
            let text = self.gfx.line(text, font, size, weight, width)?;
            let (w, h, _) = measure(&text);
            pen.text(&text, x, mid - h / 2.0, c);
            Ok(w.min(width))
        };
        let ring = |r: D2D_RECT_F, radius: f32| if self.by_keyboard && self.active { pen.ring(shrink(r, 1.0), radius, (t.ink, 1.0), 2.0); };
        // (Its right and bottom are past the window's edge.)
        pen.round(rect(l.left, l.top, l.right + 20.0, l.bottom + 20.0), 8.0, t.layer());

        if !self.tags.is_empty() { say("Tags", TEXT, 12.0, 600, 18.0, 142.0, 100.0, t.faint)?; }
        for (part, r, name) in self.all_parts() {
            let tag = matches!(part, Part::Tag(_));
            if tag && (r.bottom < self.tags_area().top || r.top > self.tags_area().bottom) { continue; }
            if tag { unsafe { to.PushAxisAlignedClip(&self.tags_area(), D2D1_ANTIALIAS_MODE_ALIASED); } }
            let mid = (r.top + r.bottom) / 2.0;
            let hovered = self.hover.as_ref() == Some(&part);
            match &part {
                Part::Place(_) | Part::Tag(_) => {
                    let (on, icon, count) = match &part {
                        Part::Place(p) => (self.place == *p, p.icon(), self.count(*p)),
                        Part::Tag(n) => (self.tag.as_ref() == Some(n), "\u{E8EC}", self.tags.iter().find(|x| x.0 == *n).map_or(0, |x| x.1)),
                        _ => unreachable!(),
                    };
                    let dropping = self.dragging() && hovered && matches!(part, Part::Place(p) if p != self.place);
                    if dropping { pen.round(r, 4.0, (t.accent, 0.35)); } else if on { pen.round(r, 4.0, t.chosen()); } else if hovered { pen.round(r, 4.0, t.hover()); }
                    if on { pen.round(rect(r.left, mid - 8.0, r.left + 3.0, mid + 8.0), 1.5, (t.accent, 1.0)); }
                    let shade = match &part { Part::Tag(n) => prefs::tag_color(n).map_or(t.ink, |c| prefs::tag_shade(&c)), _ => t.ink };
                    say(icon, ICONS, 16.0, 400, r.left + 12.0, mid, 30.0, shade)?;
                    let n = count.to_string();
                    let w = measure(&self.gfx.line(&n, TEXT, 12.0, 400, 80.0)?).0;
                    say(&n, TEXT, 12.0, 400, r.right - 10.0 - w, mid, 80.0, t.faint)?;
                    say(name.trim_start_matches('#'), TEXT, 14.0, 400, r.left + 40.0, mid, r.right - r.left - 60.0 - w, t.ink)?;
                }
                Part::Search => {
                    pen.round(r, 4.0, t.control());
                    pen.ring(r, 4.0, t.edge(), 1.0);
                    let on = self.focus == Part::Search && self.active;
                    if on { pen.fill(rect(r.left + 2.0, r.bottom - 2.0, r.right - 2.0, r.bottom), t.accent); }
                    say("\u{E721}", ICONS, 14.0, 400, r.left + 11.0, mid, 20.0, t.faint)?;
                    if self.query.is_empty() { say("Search", TEXT, 14.0, 400, r.left + 36.0, mid, r.right - r.left - 40.0, t.faint)?; }
                }
                Part::TagSort => { if hovered { pen.round(r, 4.0, t.hover()); } say("\u{E8CB}", ICONS, 13.0, 400, r.left + 10.0, mid, 20.0, t.faint)?; }
                Part::List => {}
                Part::Settings => { if hovered { pen.round(r, 4.0, t.hover()); } say("\u{E713}", ICONS, 16.0, 400, r.left + 12.0, mid, 30.0, t.ink)?; say(&name, TEXT, 14.0, 400, r.left + 40.0, mid, 120.0, t.ink)?; }
                _ => {
                    let accent = part == Part::New;
                    if accent { pen.round(r, 4.0, (t.accent, if hovered { 0.9 } else { 1.0 })); } else { pen.round(r, 4.0, if hovered { t.chosen() } else { t.control() }); pen.ring(r, 4.0, t.edge(), 1.0); }
                    let c = if !accent { t.ink } else if t.dark { 0 } else { 0xFFFFFF };
                    let icon = match part { Part::Sort => "\u{E8CB}", Part::New => "\u{E710}", _ if self.grid => "\u{EA37}", _ => "\u{F0E2}" };
                    say(icon, ICONS, 14.0, 400, r.left + 10.0, mid, 20.0, c)?;
                    say(&name, TEXT, 14.0, 400, r.left + 31.0, mid, r.right - r.left - 34.0, c)?;
                }
            }
            if self.focus == part && !matches!(part, Part::Search | Part::List) { ring(r, 5.0); }
            if tag { unsafe { to.PopAxisAlignedClip(); } }
        }
        self.draw_tag_bits(&pen)?;

        unsafe { to.PushAxisAlignedClip(&l, D2D1_ANTIALIAS_MODE_ALIASED); }
        for n in self.visible() {
            let (i, r) = (&self.items[&self.shown[n]], self.rect_of(n));
            let (on, hovered) = (self.chosen.contains(&i.id), self.hover == Some(Part::Note(i.id.clone())));
            if self.grid { self.draw_card(&pen, i, r, on, hovered)?; } else { self.draw_row(&pen, i, r, on, hovered)?; }
            if self.focus == Part::List && self.lead.as_ref() == Some(&i.id) { ring(r, 6.0); }
        }
        if self.shown.is_empty() {
            let text = if !self.query.is_empty() || self.tag.is_some() { "No notes found" } else { match self.place { Place::Active => "No notes yet", Place::Archive => "Nothing in the archive", Place::Trash => "The trash is empty" } };
            let w = measure(&self.gfx.line(text, TEXT, 14.0, 400, 300.0)?).0;
            say(text, TEXT, 14.0, 400, (l.left + l.right - w) / 2.0, l.top + 80.0, 300.0, t.faint)?;
        }
        if let Some(b) = self.thumb() { pen.round(if self.pointer.0 > l.right - 16.0 || matches!(self.press, Some(Press::Thumb { .. })) { b } else { rect(b.left + 3.0, b.top, b.right, b.bottom) }, 3.0, (t.faint, 0.7)); }
        unsafe { to.PopAxisAlignedClip(); }

        if self.dragging() {
            let (x, y) = (self.pointer.0 + 12.0, self.pointer.1 + 10.0);
            let text = match self.chosen.len() { 1 => "1 note".into(), n => format!("{n} notes") };
            let w = measure(&self.gfx.line(&text, TEXT, 12.0, 600, 200.0)?).0;
            pen.round(rect(x, y, x + w + 20.0, y + 26.0), 5.0, (t.accent, 1.0));
            say(&text, TEXT, 12.0, 600, x + 10.0, y + 13.0, 200.0, if t.dark { 0 } else { 0xFFFFFF })?;
        }
        pen.points(false);
        self.field.draw(to)?;
        if let Some((x, y, h)) = self.field.caret() { pen.fill(rect(x as f32, y as f32, x as f32 + self.scale.round(), (y + h) as f32), t.ink); }
        let Some(p) = &self.prompt else { return Ok(()) };
        pen.points(true);
        self.draw_prompt(&pen, p)?;
        pen.points(false);
        p.field.draw(to)?;
        if let Some((x, y, h)) = p.field.caret() { pen.fill(rect(x as f32, y as f32, x as f32 + self.scale.round(), (y + h) as f32), t.ink); }
        Ok(())
    }

    /// When it was last changed (or made, or its latest stamp), or how long the trash keeps it.
    fn when(&self, i: &Item) -> String {
        if let Some(t) = &i.trashed { let left = 30.0 - days(t, &now()).unwrap_or(0.0); return match left.ceil().max(0.0) as i64 { 1 => "1 day left".into(), n => format!("{n} days left") }; }
        stamp(match self.sort { Sort::Made => &i.made, Sort::Stamp if !i.stamp.is_empty() => &i.stamp, _ => &i.changed }, true).unwrap_or_default()
    }

    /// When it changed, after who shared it, if it's someone else's.
    fn told(&self, i: &Item) -> String { crate::sync::with(|s| s.shared_by(&i.id)).map_or_else(|| self.when(i), |by| format!("Shared by {by}  ·  {}", self.when(i))) }
    fn draw_row(&self, pen: &Pen, i: &Item, r: D2D_RECT_F, on: bool, hovered: bool) -> Result<()> {
        let t = &self.theme;
        if on { pen.round(r, 5.0, (t.accent, if t.dark { 0.25 } else { 0.16 })); } else if hovered { pen.round(r, 5.0, t.hover()); }
        let look = Look::new(&i.color, 14.0, t.dark);
        pen.round(rect(r.left + 10.0, r.top + 12.0, r.left + 16.0, r.bottom - 12.0), 3.0, (look.paper, 1.0));
        pen.ring(rect(r.left + 10.0, r.top + 12.0, r.left + 16.0, r.bottom - 12.0), 3.0, (t.over, 0.18), 0.8);
        let (left, mut right) = (r.left + 28.0, r.right - 12.0);
        // Its images, each a square of its middle.
        let side = r.bottom - r.top - 16.0;
        for i in i.images.iter().rev() {
            let at = rect(right - side, r.top + 8.0, right, r.top + 8.0 + side);
            images::draw(&self.gfx, pen, i, Some(images::square(i)), at, 1.0, self.handle, t.faint);
            pen.ring(at, 0.0, (t.over, 0.15), 0.8);
            right -= side + 6.0;
        }
        if !i.images.is_empty() { right -= 6.0; }
        let when = self.gfx.line(&self.told(i), TEXT, 12.0, 400, 260.0)?;
        let mut edge = right - measure(&when).0;
        pen.text(&when, edge, r.top + 11.0, t.faint);
        for (yes, icon, c) in [(i.starred, "\u{E735}", t.accent), (self.opened.contains_key(&i.id), "\u{E8A7}", t.faint)] {
            if yes { edge -= 20.0; pen.text(&self.gfx.line(icon, ICONS, 12.0, 400, 20.0)?, edge, r.top + 13.0, c); }
        }
        let mut x = left;
        if let Some(title) = &i.title {
            let line = self.gfx.line(title, TEXT, 14.0, 600, (edge - 12.0 - left).max(20.0))?;
            pen.text(&line, x, r.top + 9.0, t.ink);
            x += measure(&line).0 + 10.0;
        }
        for tag in &i.tags {
            let line = self.gfx.line(tag, TEXT, 12.0, 400, 120.0)?;
            let w = measure(&line).0.min(120.0);
            if x + w + 14.0 > edge - 8.0 { break; }
            pen.round(rect(x, r.top + 10.0, x + w + 14.0, r.top + 28.0), 9.0, if prefs::tag_color(tag).is_some() { look.tag(tag) } else { look.chip("tags") });
            pen.text(&line, x + 7.0, r.top + 10.5, t.ink);
            x += w + 20.0;
        }
        // Without a title or tags, its text starts on the first line.
        let y = if x == left { r.top + 9.0 } else { r.top + 34.0 };
        let preview = if i.preview.is_empty() && i.title.is_none() { "Empty note" } else { &i.preview };
        pen.text(&self.gfx.line(preview, TEXT, if x == left { 14.0 } else { 13.0 }, 400, if x == left { edge - 12.0 - left } else { right - left })?, left, y, if x == left && !i.preview.is_empty() { t.ink } else { t.faint });
        Ok(())
    }

    fn draw_card(&self, pen: &Pen, i: &Item, r: D2D_RECT_F, on: bool, hovered: bool) -> Result<()> {
        let t = &self.theme;
        let look = Look::new(&i.color, 14.0, t.dark);
        pen.round(r, 7.0, (look.paper, 1.0));
        if let Some((_, picture)) = self.cards.get(&i.id) {
            let s = 1.0 / self.scale;
            let how = D2D1_BITMAP_BRUSH_PROPERTIES { extendModeX: D2D1_EXTEND_MODE_CLAMP, extendModeY: D2D1_EXTEND_MODE_CLAMP, interpolationMode: D2D1_BITMAP_INTERPOLATION_MODE_LINEAR };
            let place = D2D1_BRUSH_PROPERTIES { opacity: 1.0, transform: windows_numerics::Matrix3x2 { M11: s, M12: 0.0, M21: 0.0, M22: s, M31: r.left, M32: r.top } };
            unsafe {
                let brush = pen.to.CreateBitmapBrush(picture, Some(&how), Some(&place))?;
                pen.to.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: 7.0, radiusY: 7.0 }, &brush);
            }
        }
        pen.text(&self.gfx.line(&self.told(i), TEXT, 11.0, 400, CARD.0 - 58.0)?, r.left + 12.0, r.bottom - 21.0, look.faint());
        if i.starred { pen.text(&self.gfx.line("\u{E735}", ICONS, 12.0, 400, 20.0)?, r.right - 24.0, r.bottom - 21.0, look.ink()); }
        if self.opened.contains_key(&i.id) { pen.text(&self.gfx.line("\u{E8A7}", ICONS, 12.0, 400, 20.0)?, r.right - 42.0, r.bottom - 21.0, look.faint()); }
        if on { pen.ring(shrink(r, 1.0), 6.0, (t.accent, 1.0), 2.5); } else { pen.ring(shrink(r, 0.5), 7.0, (t.over, if hovered { 0.35 } else { 0.1 }), 1.0); }
        Ok(())
    }

    /// The tops of the notes on screen, as the editor draws them, a few milliseconds' worth at a time. True once they're all there.
    fn make_cards(&mut self, to: &ID2D1RenderTarget) -> Result<bool> {
        let clock = Instant::now();
        // shortcut: kept for the 300 last made, then all let go of.
        if self.cards.len() > 300 { self.cards.clear(); }
        for n in self.visible() {
            let id = self.shown[n].clone();
            let i = &self.items[&id];
            let key = format!("{} {} {}", i.changed, i.color, i.preview);
            if self.cards.get(&id).is_some_and(|c| c.0 == key) { continue; }
            // (The checks draw into pictures, and want them whole.)
            if !self.handle.is_invalid() && clock.elapsed().as_millis() >= 6 { return Ok(false); }
            let picture = self.card(to, &id)?;
            self.cards.insert(id, (key, picture));
        }
        Ok(true)
    }
    fn card(&self, to: &ID2D1RenderTarget, id: &str) -> Result<ID2D1Bitmap> {
        let missing = || Error::from(E_FAIL);
        let mut note = goby_core::note::load(&self.library.note(id.into()).ok_or_else(missing)?).map_err(|_| missing())?;
        // Only its start: a long note would take as long to lay out as to open. (What's past the end is left out on loading.)
        if let Some(text) = note.get("text").and_then(Json::as_str) && text.len() > 600 { let start: String = text.chars().take(400).collect(); note.insert("text".into(), start.into()); }
        let ed = Editor::new(Content::from_note(note), prefs::editor());
        let scale = self.scale * 0.72;
        let p = |v: f32| (v * self.scale).round();
        let (w, h) = (p(CARD.0), p(CARD.1));
        let look = window::look(&ed, self.theme.dark);
        let mut view = View::new(ed, None, self.gfx.clone(), look, scale, HWND::default(), RECT { left: p(12.0) as i32, top: p(8.0) as i32, right: (w - p(8.0)) as i32, bottom: (h - p(24.0)) as i32 })?;
        view.for_show();
        unsafe {
            // (Not `CreateCompatibleRenderTarget`, on which RichEdit draws emoji in black and white.)
            let picture = self.gfx.wic.CreateBitmap(w as u32, h as u32, &windows::Win32::Graphics::Imaging::GUID_WICPixelFormat32bppPBGRA, windows::Win32::Graphics::Imaging::WICBitmapCacheOnLoad)?;
            let how = D2D1_RENDER_TARGET_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0, ..Default::default() };
            let room = self.gfx.d2d.CreateWicBitmapRenderTarget(&picture, &how)?;
            room.BeginDraw();
            room.Clear(Some(&color(look.paper, 1.0)));
            let done = view.draw(&room);
            room.EndDraw(None, None)?;
            images::forget(&room);
            done?;
            to.CreateBitmapFromWicBitmap(&picture, None)
        }
    }

    // MARK: The window

    pub fn field_element(&mut self, part: &Part, parent: IRawElementProviderFragment) -> Result<IRawElementProviderFragment> {
        if *part == Part::Name { return self.prompt.as_mut().ok_or(E_FAIL)?.element(parent); }
        if self.field_element.is_none() { self.field_element = Some(self.field.element(parent)?); }
        Ok(self.field_element.clone().unwrap())
    }

    /// Open notes as they are now: what's typed in them shows here too.
    fn tick(&mut self) {
        let ids: Vec<String> = self.opened.keys().cloned().collect();
        if ids.is_empty() { return; }
        self.opened.retain(|_, h| unsafe { IsWindow(Some(*h)).as_bool() });
        for id in self.opened.keys() { self.library.touch(id.clone(), now()); }
        let before = (self.items.clone(), self.opened.len());
        for id in &ids { match item(&self.library, id) { Some(i) => { self.items.insert(id.clone(), i); } None => { self.items.remove(id); } } }
        if before != (self.items.clone(), ids.len()) { self.show(); }
    }

    fn message(&mut self, message: u32, w: WPARAM, l: LPARAM) -> Result<Option<LRESULT>> {
        const DONE: Option<LRESULT> = Some(LRESULT(0));
        if let Some(out) = self.prompt_message(message, w, l) { return Ok(out); }
        let scale = self.scale;
        let point = || (((l.0 & 0xFFFF) as i16) as f32 / scale, ((l.0 >> 16 & 0xFFFF) as i16) as f32 / scale);
        let mods = || Mods { ctrl: held(VK_CONTROL), shift: held(VK_SHIFT), alt: held(VK_MENU) };
        Ok(match message {
            WM_PAINT => {
                // First, as painting asks for another while there are cards to make.
                unsafe { let _ = ValidateRect(Some(self.handle), None); }
                self.paint()?;
                DONE
            }
            images::READY => { self.redraw(); Some(LRESULT(0)) }
            WM_ERASEBKGND => Some(LRESULT(1)),
            WM_SIZE => {
                let size = ((l.0 & 0xFFFF) as u32, (l.0 >> 16 & 0xFFFF) as u32);
                if size.0 == 0 || size.1 == 0 { return Ok(DONE); }
                if let Some(t) = &self.target { unsafe { if t.Resize(&D2D_SIZE_U { width: size.0, height: size.1 }).is_err() && let Some(t) = self.target.take() { images::forget(&t); } } }
                self.resize((size.0 as f32 / self.scale, size.1 as f32 / self.scale))?;
                DONE
            }
            WM_GETMINMAXINFO => { unsafe { (*(l.0 as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: (640.0 * self.scale) as i32, y: (360.0 * self.scale) as i32 }; } DONE }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                if self.focus == Part::Search && let Some(accent) = crate::window::waiting(self.handle, VIRTUAL_KEY(w.0 as u16), &mods()) { self.edit(WM_CHAR, WPARAM(accent as usize), LPARAM(0)); }
                if self.key(VIRTUAL_KEY(w.0 as u16), &mods()) { return Ok(DONE); }
                if message == WM_SYSKEYDOWN || self.focus != Part::Search { return Ok(None); }
                self.edit(message, w, l)
            }
            // (Return, Tab and Esc were done with as keys.)
            WM_CHAR if self.focus == Part::Search && !matches!(w.0, 9 | 13 | 27) => self.edit(message, w, l),
            WM_CHAR => DONE,
            WM_KEYUP | WM_IME_STARTCOMPOSITION..=WM_IME_KEYLAST | WM_IME_SETCONTEXT..=WM_IME_KEYUP if self.focus == Part::Search => self.edit(message, w, l),
            WM_SETFOCUS | WM_KILLFOCUS => {
                self.active = message == WM_SETFOCUS;
                self.field.focus(self.active && self.focus == Part::Search && self.prompt.is_none());
                unsafe { if self.active { SetTimer(Some(self.handle), BLINK, GetCaretBlinkTime(), None); } else { let _ = KillTimer(Some(self.handle), BLINK); } }
                self.tick();
                self.redraw();
                DONE
            }
            WM_TIMER if w.0 == BLINK => { if self.field.focused { self.field.lit = !self.field.lit; self.redraw(); } DONE }
            WM_TIMER if w.0 == TICK => { self.tick(); DONE }
            WM_LBUTTONDOWN => {
                let (x, y) = point();
                unsafe { SetCapture(self.handle); }
                self.press(x, y, &mods());
                if matches!(self.press, Some(Press::Field)) { self.edit(message, w, l); }
                DONE
            }
            WM_MOUSEMOVE => {
                let (x, y) = point();
                self.moved(x, y);
                unsafe { let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.handle, dwHoverTime: 0 }); }
                if matches!(self.press, Some(Press::Field)) { self.edit(message, w, l); }
                DONE
            }
            windows::Win32::UI::Controls::WM_MOUSELEAVE => { self.moved(-1.0, -1.0); DONE }
            WM_LBUTTONUP => {
                let (x, y) = point();
                if matches!(self.press, Some(Press::Field)) { self.press = None; self.edit(message, w, l); }
                self.released(x, y);
                unsafe { let _ = ReleaseCapture(); }
                DONE
            }
            WM_CAPTURECHANGED => { if self.dragging() || matches!(self.press, Some(Press::Tag { dragging: true, .. })) { self.press = None; self.redraw(); } DONE }
            WM_LBUTTONDBLCLK => {
                let (x, y) = point();
                match self.hit(x, y) { Some(Part::Note(_)) => self.command(Command::Open), Some(Part::Search) => { self.edit(message, w, l); } Some(p) if p != Part::List => self.invoke(&p), _ => {} }
                DONE
            }
            WM_RBUTTONDOWN => {
                let (x, y) = point();
                match self.hit(x, y) {
                    Some(Part::Note(id)) => { if !self.chosen.contains(&id) { self.choose(&id, false, false); } self.focus_on(Part::List); }
                    Some(Part::List) => { self.chosen.clear(); self.focus_on(Part::List); }
                    Some(tag @ Part::Tag(_)) => self.focus_on(tag),
                    _ => {}
                }
                DONE
            }
            WM_CONTEXTMENU => {
                let on;
                let mut at = POINT { x: (l.0 & 0xFFFF) as i16 as i32, y: (l.0 >> 16 & 0xFFFF) as i16 as i32 };
                if l.0 == -1 {
                    on = self.focused();
                    let Some(r) = self.place_of(&on) else { return Ok(DONE) };
                    at = POINT { x: ((r.left + 30.0) * self.scale) as i32, y: ((r.top + 30.0) * self.scale) as i32 };
                    unsafe { let _ = ClientToScreen(self.handle, &mut at); }
                } else {
                    let mut p = at;
                    unsafe { let _ = ScreenToClient(self.handle, &mut p); }
                    let Some(part) = self.hit(p.x as f32 / self.scale, p.y as f32 / self.scale) else { return Ok(DONE) };
                    on = part;
                }
                match on {
                    Part::Note(_) | Part::List if !self.commands().is_empty() => self.ask = Some(Ask::Menu(at.x, at.y)),
                    Part::Tag(t) => self.ask = Some(Ask::TagMenu(t, at.x, at.y)),
                    _ => {}
                }
                DONE
            }
            WM_MOUSEWHEEL => {
                let by = ((w.0 >> 16) as i16) as f32 / 120.0 * 96.0;
                let (x, y) = self.pointer;
                if (0.0..SIDE).contains(&x) { self.scroll_tags(self.side_scroll - by); } else { self.scroll_to(self.scroll - by); }
                self.moved(x, y);
                DONE
            }
            crate::sync::CHANGED => { self.redraw(); DONE }
            WM_EXITSIZEMOVE => { self.keep(); DONE }
            WM_SETCURSOR if l.0 & 0xFFFF == HTCLIENT as isize => { unsafe { SetCursor(LoadCursorW(None, if self.hover == Some(Part::Search) { IDC_IBEAM } else { IDC_ARROW }).ok()); } Some(LRESULT(1)) }
            WM_SETTINGCHANGE | WM_SYSCOLORCHANGE | WM_DWMCOLORIZATIONCOLORCHANGED | prefs::CHANGED => { self.dress(if self.fixed_theme { self.theme.dark } else { theme::is_dark() })?; None }
            WM_DPICHANGED => { let dark = self.theme.dark; self.dress(dark)?; DONE }
            WM_CLOSE if self.stays => { self.keep(); places::keep_all_notes(false); unsafe { let _ = ShowWindow(self.handle, SW_HIDE); } DONE }
            WM_DESTROY => { unsafe { PostQuitMessage(0); } DONE }
            _ => None,
        })
    }

    /// The search box's to do.
    fn edit(&mut self, message: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        self.field.lit = true;
        let (how, out) = self.field.send(message, w.0, l.0);
        let text = self.field.text();
        self.search(&text);
        self.redraw();
        how.then_some(out)
    }

    /// Light or dark: the frame, its Mica, the menus and everything drawn.
    fn dress(&mut self, dark: bool) -> Result<()> {
        let theme = Theme::new(dark);
        let scale = if self.handle.is_invalid() { self.scale } else { theme::scale(self.handle) };
        // (Its size is in points, and the window's still as many pixels.)
        if scale != self.scale { self.size = (self.size.0 * self.scale / scale, self.size.1 * self.scale / scale); }
        if theme != self.theme || scale != self.scale {
            self.scale = scale;
            self.target = None;
            let (text, focused) = (self.field.text(), self.field.focused);
            self.field = Field::new(self.handle, RECT::default(), 14.0, theme.ink, mix(theme.solid(), theme.accent, 110), self.scale)?;
            self.field.set(&text);
            self.field.focus(focused);
            self.field_element = None;
            // (Its text was in the old colours.)
            self.answer_prompt(false);
            self.cards.clear();
        }
        self.theme = theme;
        self.resize(self.size)?;
        theme::dress(self.handle, dark);
        Ok(())
    }

    pub fn open(library: Arc<NoteLibrary>, gfx: Rc<Gfx>, dark: Option<bool>, size: (f32, f32)) -> Result<&'static RefCell<Home>> {
        let it = Home::hidden(library, gfx, dark, size)?;
        bring(it);
        Ok(it)
    }
    pub fn window_of(&self, id: &str) -> Option<HWND> { self.opened.get(id).copied().filter(|h| unsafe { IsWindow(Some(*h)).as_bool() }) }
    /// The windows of the notes that are open.
    pub fn open_notes(&self) -> Vec<HWND> { self.opened.values().copied().filter(|h| unsafe { IsWindow(Some(*h)).as_bool() }).collect() }
    pub fn hidden(library: Arc<NoteLibrary>, gfx: Rc<Gfx>, dark: Option<bool>, size: (f32, f32)) -> Result<&'static RefCell<Home>> {
        unsafe {
            let module = GetModuleHandleW(None)?;
            let class = WNDCLASSW { lpfnWndProc: Some(procedure), hInstance: module.into(), lpszClassName: w!("GobyHome"), style: CS_DBLCLKS, hIcon: window::icon(false), ..Default::default() };
            RegisterClassW(&class);
            let handle = CreateWindowExW(WINDOW_EX_STYLE(0), w!("GobyHome"), w!("Goby"), WS_OVERLAPPEDWINDOW, CW_USEDEFAULT, CW_USEDEFAULT, 400, 300, None, None, Some(module.into()), None)?;
            let scale = theme::scale(handle);
            let home = Home::new(library, gfx, handle, size, scale, dark)?;
            // shortcut: never freed; it lives as long as the app, or a check.
            let it: &'static RefCell<Home> = Box::leak(Box::new(RefCell::new(home)));
            { let mut h = it.borrow_mut(); let dark = h.theme.dark; h.dress(dark)?; }
            SetWindowLongPtrW(handle, GWLP_USERDATA, it as *const _ as isize);
            SetWindowPos(handle, None, 0, 0, (size.0 * scale) as i32, (size.1 * scale) as i32, SWP_NOMOVE | SWP_NOZORDER | SWP_FRAMECHANGED)?;
            SetTimer(Some(handle), TICK, 1000, None);
            Ok(it)
        }
    }
}

/// How it was when Goby last ended: its place, layout and orders.
/// shortcut: its size is in pixels, so on a screen with another scale it looks bigger or smaller; keep the scale too if that's noticed.
pub fn restore(home: &RefCell<Home>) {
    let Some(k) = places::home() else { return };
    let handle = {
        let mut h = home.borrow_mut();
        h.grid = k["grid"] == true;
        h.sort = match k["sort"].as_str() { Some("made") => Sort::Made, Some("stamp") => Sort::Stamp, _ => Sort::Changed };
        h.tag_sort = match k["tagSort"].as_str() { Some("name") => TagSort::Name, Some("recent") => TagSort::Recent, Some("hand") => TagSort::Hand, _ => TagSort::Count };
        h.tag_order = k["tagOrder"].as_array().into_iter().flatten().filter_map(|t| t.as_str().map(String::from)).collect();
        h.fills = k["fills"] == true;
        h.show();
        h.handle
    };
    let side: Vec<i32> = k["place"].as_array().into_iter().flatten().filter_map(|n| n.as_i64().and_then(|n| n.try_into().ok())).collect();
    let [left, top, right, bottom] = side[..] else { return };
    // (Windows brings it back onto a screen, if its own has gone.)
    if right > left && bottom > top { unsafe { let _ = SetWindowPlacement(handle, &WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, showCmd: SW_HIDE.0 as u32, rcNormalPosition: RECT { left, top, right, bottom }, ..Default::default() }); } }
}
impl Home {
    /// Keeps how it is, for next time.
    pub fn keep(&self) {
        if !self.stays { return; }
        let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        if unsafe { GetWindowPlacement(self.handle, &mut p) }.is_err() { return; }
        let (r, fills) = (p.rcNormalPosition, self.fills || unsafe { IsZoomed(self.handle) }.as_bool());
        places::keep_home(&serde_json::json!({
            "place": [r.left, r.top, r.right, r.bottom], "fills": fills, "grid": self.grid,
            "sort": match self.sort { Sort::Changed => "changed", Sort::Made => "made", Sort::Stamp => "stamp" },
            "tagSort": match self.tag_sort { TagSort::Name => "name", TagSort::Count => "count", TagSort::Recent => "recent", TagSort::Hand => "hand" },
            "tagOrder": self.tag_order,
        }));
    }
}

/// In front, whether it was hidden, minimised or behind.
pub fn bring(home: &RefCell<Home>) {
    let handle = home.borrow().handle;
    places::keep_all_notes(true);
    let fills = std::mem::take(&mut home.borrow_mut().fills);
    unsafe { let _ = ShowWindow(handle, if fills { SW_SHOWMAXIMIZED } else if IsIconic(handle).as_bool() { SW_RESTORE } else { SW_SHOW }); let _ = SetForegroundWindow(handle); }
}
pub fn open_note(home: &'static RefCell<Home>, id: String) {
    // (It may have come from a file.)
    home.borrow_mut().reload(&[id.clone()]);
    answer(home, Ask::Open(vec![id]));
}
/// Follows a link to a note, from anywhere: it's opened, at the heading if the link's to one.
pub fn follow(home: &'static RefCell<Home>, to: &goby_core::display::LinkTarget) {
    if home.borrow().library.summary(to.note.clone()).is_none() { return crate::app::tell("The note that link goes to isn't here."); }
    open_note(home, to.note.clone());
    let Some(w) = home.borrow().window_of(&to.note).and_then(window::of) else { return };
    if let Some(heading) = &to.anchor { w.borrow_mut().go_to_heading(heading); }
}
/// Takes in what's come from the account's other devices, and other people: notes, and settings.
pub fn arrived(home: &'static RefCell<Home>) {
    let (ids, settings) = crate::sync::waiting();
    if let Some(s) = settings { prefs::take(s); }
    if ids.is_empty() { return; }
    // (In the middle of something of its own: the app asks again.)
    match home.try_borrow_mut() { Ok(mut h) if !h.leaving => h.reload(&ids), Ok(_) => return, Err(_) => { for id in ids { crate::sync::later(id); } return; } }
    for id in ids {
        let (window, open) = { let h = home.borrow(); (h.window_of(&id).and_then(window::of), h.item(&id).is_some_and(|i| i.place == Place::Active && !i.closed)) };
        let Some(w) = window else { if open { open_window(home, id, false); } continue };
        let done = w.try_borrow_mut().map_or(Ok(false), |mut w| w.arrived());
        match done { Ok(true) => {} Ok(false) => crate::sync::later(id), Err(e) => eprintln!("Goby: note {id} changed elsewhere, but isn't shown: {e}") }
    }
}
pub fn share(home: &'static RefCell<Home>, id: &str) { answer(home, Ask::Share(id.to_uppercase())); }
pub fn settings(home: &'static RefCell<Home>) { answer(home, Ask::Settings); }
pub fn new_note(home: &'static RefCell<Home>) {
    let ask = { let mut h = home.borrow_mut(); h.make(); h.ask.take() };
    if let Some(ask) = ask { answer(home, ask); }
}

/// What was asked for, with the window free to take messages.
fn answer(home: &'static RefCell<Home>, ask: Ask) {
    let handle = home.borrow().handle;
    // A row's name, whether it's ticked, and whether it goes in the Color submenu.
    let menu = |rows: &[(String, bool, bool)], at: POINT, from: Option<RECT>| -> usize {
        unsafe {
            let Ok(menu) = CreatePopupMenu() else { return 0 };
            let mut colors = None;
            for (n, (name, on, color)) in rows.iter().enumerate() {
                if *color && colors.is_none() && let Ok(inner) = CreatePopupMenu() { let _ = AppendMenuW(menu, MF_POPUP, inner.0 as usize, w!("Color")); colors = Some(inner); }
                let _ = AppendMenuW(colors.filter(|_| *color).unwrap_or(menu), MF_STRING | if *on { MF_CHECKED } else { MF_ENABLED }, n + 1, &HSTRING::from(name));
            }
            let picked = window::pick(menu, TPM_RIGHTBUTTON, at, handle, from);
            let _ = DestroyMenu(menu);
            picked
        }
    };
    // Below a part, as its menu.
    let under = |rows: &[(String, bool, bool)], part: Part| {
        let (r, gap) = { let h = home.borrow(); (h.pixels(h.place_of(&part).unwrap_or_default()), (2.0 * h.scale) as i32) };
        let mut to = POINT::default();
        unsafe { let _ = ClientToScreen(handle, &mut to); }
        menu(rows, POINT { x: to.x + r.left, y: to.y + r.bottom + gap }, Some(RECT { left: to.x + r.left, top: to.y + r.top, right: to.x + r.right, bottom: to.y + r.bottom }))
    };
    let sure = |text: String| unsafe { MessageBoxW(Some(handle), &HSTRING::from(text), w!("Goby"), MB_OKCANCEL | MB_ICONWARNING | MB_DEFBUTTON2) } == IDOK;
    match ask {
        Ask::Share(id) => { let (gfx, dark, name) = { let h = home.borrow(); (h.gfx.clone(), h.fixed_theme.then_some(h.theme.dark), h.library.summary(id.clone()).map_or(String::new(), |s| s.title)) }; if let Err(e) = crate::share::open(gfx, dark, id, name) { eprintln!("Goby: sharing: {e}"); } }
        Ask::Settings => { let (gfx, dark) = { let h = home.borrow(); (h.gfx.clone(), h.fixed_theme.then_some(h.theme.dark)) }; if let Err(e) = crate::settings::open(gfx, dark) { eprintln!("Goby: Settings: {e}"); } }
        Ask::Export(ids) => { let (library, gfx) = { let h = home.borrow(); (h.library.clone(), h.gfx.clone()) }; crate::export::ask(&gfx, handle, &library, &ids); }
        Ask::Menu(x, y) => {
            let (commands, rows) = {
                let h = home.borrow();
                let rows = h.commands().iter().map(|c| match c.0 {
                    Command::Color(name) => (name[..1].to_uppercase() + &name[1..], h.chosen.iter().all(|id| { let c = &h.items[id].color; c == name || c.is_empty() && name == "yellow" }), true),
                    _ => (c.1.to_string(), false, false),
                }).collect::<Vec<_>>();
                (h.commands(), rows)
            };
            let picked = menu(&rows, POINT { x, y }, None);
            if picked > 0 { home.borrow_mut().command(commands[picked - 1].0); }
        }
        Ask::SortMenu => {
            const ALL: [(Sort, &str); 3] = [(Sort::Changed, "Last Changed"), (Sort::Made, "Date Created"), (Sort::Stamp, "Date Stamp")];
            let sort = home.borrow().sort;
            let picked = under(&ALL.map(|s| (s.1.into(), s.0 == sort, false)), Part::Sort);
            if picked > 0 { let mut h = home.borrow_mut(); h.sort = ALL[picked - 1].0; h.show(); h.keep(); }
        }
        Ask::TagSortMenu => {
            let sort = home.borrow().tag_sort;
            let picked = under(&TagSort::ALL.map(|s| (s.1.into(), s.0 == sort, false)), Part::TagSort);
            if picked > 0 { home.borrow_mut().sort_tags(TagSort::ALL[picked - 1].0); }
        }
        Ask::TagMenu(tag, x, y) => {
            let now = prefs::tag_color(&tag);
            let mut rows = vec![("Rename…".to_string(), false, false), ("Delete…".into(), false, false), ("None".into(), now.is_none(), true)];
            rows.extend(prefs::TAG_COLORS.iter().map(|c| (c.0[..1].to_uppercase() + &c.0[1..], now.as_deref() == Some(c.0), true)));
            match menu(&rows, POINT { x, y }, None) {
            1 => if let Err(e) = home.borrow_mut().ask_for(Asking::Rename(tag)) { eprintln!("Goby: renaming a tag: {e}"); },
            2 => {
                let n = home.borrow().with_tag(&tag).len();
                if sure(format!("Delete the tag #{tag}? It's taken out of {}.", if n == 1 { "the note it's in".into() } else { format!("the {n} notes it's in") })) { home.borrow_mut().delete_tag(&tag); }
            }
            3 => prefs::set_tag_color(&tag, None),
            n if n > 3 => prefs::set_tag_color(&tag, Some(prefs::TAG_COLORS[n - 4].0)),
            _ => {}
        } },
        Ask::Delete => {
            let (n, theirs, mine) = { let h = home.borrow(); crate::sync::with(|s| (h.chosen.len(), h.chosen.iter().filter(|id| s.shared_by(id).is_some()).count(), s.account.is_some())) };
            let mut text: String = if n == 1 { "Delete this note forever?".into() } else { format!("Delete these {n} notes forever?") };
            if theirs == n { text += " It was shared with you, so you'll leave it, and it stays with the others."; } else if theirs > 0 { text += " You'll leave those shared with you, and they stay with the others."; } else if mine { text += " Anyone it's shared with loses it too."; }
            if sure(format!("{text} This can't be undone.")) { home.borrow_mut().delete(); }
        }
        Ask::Empty => {
            let n = home.borrow().count(Place::Trash);
            let text = if n == 1 { "Delete the note in the trash forever?".into() } else { format!("Delete the {n} notes in the trash forever?") };
            if sure(format!("{text} This can't be undone.")) { home.borrow_mut().empty_trash(); }
        }
        Ask::Open(ids) => for id in ids { open_window(home, id, true); }
    }
}

/// A note in its window: the one it has, or a new one, in `front` or only on screen.
fn open_window(home: &'static RefCell<Home>, id: String, front: bool) -> Option<&'static RefCell<NoteWindow>> {
    let (library, gfx, dark, already) = { let h = home.borrow(); (h.library.clone(), h.gfx.clone(), h.fixed_theme.then_some(h.theme.dark), h.window_of(&id)) };
    if let Some(w) = already { unsafe { if IsIconic(w).as_bool() { let _ = ShowWindow(w, SW_RESTORE); } let _ = SetForegroundWindow(w); } return window::of(w); }
    let made = Bound::open(&library, id.clone(), prefs::editor()).map_err(|e| e.to_string())
        .and_then(|(ed, bound)| NoteWindow::hidden(ed, Some(bound), gfx, dark, places::read(&id).unwrap_or(new_note_size().into())).map_err(|e| e.to_string()));
    let w = match made { Ok(w) => w, Err(e) => { crate::app::tell(&format!("This note didn't open.\n\n{e}")); return None; } };
    change_note(&library, &id, |n| { n.remove("closed"); });
    let (note, id_too) = (w.borrow().handle, id.clone());
    if let Err(e) = w.borrow_mut().belongs_to(library.clone(), id.clone()) { eprintln!("Goby: note {id}'s window: {e}"); }
    // Its last words are saved, with when; and a note left blank goes. Closed by Goby ending, it's still open, for next time.
    w.borrow_mut().closing = Some(Box::new(move || {
        library.touch(id_too.clone(), now());
        library.ids();
        if home.borrow().leaving { return; }
        if library.summary(id_too.clone()).is_some_and(|s| s.is_blank) { places::forget(&id_too); library.delete(id_too.clone()); crate::sync::saved(&id_too); }
        // (Only an active note keeps this: the library drops it from one in the archive or the trash.)
        else { change_note(&library, &id_too, |n| { n.insert("closed".into(), true.into()); }); }
    }));
    unsafe { let _ = ShowWindow(note, if front { SW_SHOW } else { SW_SHOWNOACTIVATE }); }
    let mut h = home.borrow_mut();
    h.opened.insert(id, note);
    h.redraw();
    Some(w)
}

/// The notes that were open when Goby last ended, the last changed at the end.
pub fn were_open(home: &RefCell<Home>) -> Vec<String> {
    let h = home.borrow();
    let mut open: Vec<&Item> = h.items.values().filter(|i| i.place == Place::Active && !i.closed).collect();
    open.sort_by(|a, b| (&a.changed, &a.id).cmp(&(&b.changed, &b.id)));
    open.into_iter().map(|i| i.id.clone()).collect()
}
/// Opens them as they were, with the last in front. (Collapsed ones aren't: a strip opens when it's come to.)
pub fn reopen(home: &'static RefCell<Home>, ids: Vec<String>) {
    let all: Vec<_> = ids.into_iter().filter_map(|id| open_window(home, id, false)).collect();
    let last = all.into_iter().rev().find(|w| !w.borrow().strip()).map(|w| w.borrow().handle);
    if let Some(w) = last { unsafe { let _ = SetForegroundWindow(w); } }
}

thread_local! { static TOLD: Cell<u64> = const { Cell::new(0) }; }

extern "system" fn procedure(handle: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if message == FOCUS_ME { let _ = SetFocus(Some(handle)); return LRESULT(0); }
        window::finish_word(handle, message);
        window::rest_caret(handle, message);
        if window::only_shut(handle, message, l) { return LRESULT(0); }
        stack::hear(handle, message, w);
        let it = GetWindowLongPtrW(handle, GWLP_USERDATA) as *const RefCell<Home>;
        if it.is_null() { return DefWindowProcW(handle, message, w, l); }
        let it: &'static RefCell<Home> = &*it;
        if message == WM_GETOBJECT && l.0 as i32 == UiaRootObjectId { return UiaReturnRawElementProvider(handle, w, l, elements::root(it, handle).as_ref()); }
        let (mut out, mut ask) = (None, None);
        if let Ok(mut h) = it.try_borrow_mut() {
            match h.message(message, w, l) { Ok(o) => out = o, Err(e) => eprintln!("Goby: message {message:#x}: {e}") }
            ask = h.ask.take();
        }
        if message == WM_DPICHANGED { theme::take_place(handle, l); }
        if let Some(ask) = ask { answer(it, ask); }
        if message != WM_PAINT { TOLD.with(|told| elements::tell(it, told)); }
        out.unwrap_or_else(|| DefWindowProcW(handle, message, w, l))
    }
}
