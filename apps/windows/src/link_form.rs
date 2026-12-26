//! The form a link's made and changed with: its title, where it goes (typing lists notes and headings to choose from) and
//! its icon.
use crate::form::{Form, Next, Row, Source, Value};
use crate::links::{self, is_web};
use crate::options::{put_away, set, small};
use crate::prefs;
use crate::view::View;
use crate::window::{self, NoteWindow};
use goby_core::display::LinkTarget;
use goby_core::editor::Input;
use goby_core::editor::ffi::Bound;
use goby_core::link_targets::{Choice, address, matching, new_anchor, typed_address};
use goby_core::note::Note;
use serde_json::Value as Json;
use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::*;
use windows::core::*;

type Window = &'static RefCell<NoteWindow>;
/// How many notes and headings are listed. The Mac's list scrolls through 60.
const MOST: usize = 8;

struct LinkForm {
    window: Window,
    /// None: it's to be made, where the caret is.
    was: Option<Note>,
    title: RefCell<String>,
    address: RefCell<String>,
    /// What shows in the title's box while it's empty.
    hint: RefCell<String>,
    /// The icon chosen, or none, once it's been changed.
    icon: RefCell<Option<Option<String>>>,
    choices: OnceCell<Vec<Choice>>,
    listing: Cell<bool>,
}

fn get(note: &Note, key: &str) -> String { note.get(key).and_then(Json::as_str).unwrap_or("").to_string() }

/// The link the window was asked about, or, with nothing asked, a new one: to the address on the clipboard, called what's
/// selected.
pub fn open(window: Window) -> Result<Rc<RefCell<Form>>> {
    let (was, selected, handle) = { let w = window.borrow(); (w.view.asked_object().map(|(_, o)| o.json.clone()), w.view.inner().unwrap_or(&w.view).selected_text(), w.handle) };
    let link = was.clone().unwrap_or_else(|| {
        let copied = crate::clip::get(handle).text.map(|t| t.trim().to_string()).filter(|t| t.len() < 2048 && !t.contains(char::is_whitespace) && (is_web(t) || LinkTarget::parse(t).is_some()));
        [("url", copied.unwrap_or_default()), ("title", selected.trim().to_string())].into_iter().map(|(k, v)| (k.to_string(), v.into())).collect()
    });
    let (title, url) = (get(&link, "title"), get(&link, "url"));
    let hint = if LinkTarget::parse(&url).is_some() { links::shown(&url).map(|s| s.text()) } else { None };
    let start = if url.is_empty() || was.is_none() { "address" } else { "title" };
    let form = LinkForm { window, was, title: title.into(), address: url.into(), hint: hint.unwrap_or_else(|| "Title (from the page)".into()).into(), icon: RefCell::default(), choices: OnceCell::new(), listing: Cell::new(false) };
    let form = small(window, Rc::new(form), 380.0)?;
    form.borrow_mut().focus_on(Some(crate::form::Spot::Part(start.into())));
    Ok(form)
}

impl LinkForm {
    fn note(&self) -> String { self.window.borrow().id().unwrap_or("").to_string() }
    fn listed(&self) -> Vec<Choice> {
        if !self.listing.get() { return vec![]; }
        matching(self.choices.get_or_init(|| links::library().map_or(vec![], |l| l.link_choices(&self.note()))), &self.address.borrow(), MOST)
    }
    fn icon(&self) -> String { self.icon.borrow().clone().unwrap_or_else(|| self.was.as_ref().map(|w| get(w, "icon")).filter(|i| !i.is_empty())).unwrap_or_default() }

    /// Its address is `choice`'s from here on, and it's called what that is unless it was given a title.
    fn choose(&self, choice: &Choice) -> Option<()> {
        let anchor = match &choice.heading { None => None, Some(h) => Some(self.anchor(choice, h.location, &h.text)?) };
        let old = self.was.as_ref().map(|w| get(w, "url")).unwrap_or_default();
        if !old.is_empty() && self.was.as_ref().is_some_and(|w| get(w, "title") == *self.title.borrow()) { self.title.replace(String::new()); }
        self.address.replace(address(&choice.note, anchor.as_deref()));
        self.hint.replace(choice.shown().text());
        // (The page's icon goes with the page.)
        if !self.icon().is_empty() && self.icon.borrow().is_none() { self.icon.replace(Some(None)); }
        Some(())
    }
    /// The heading's anchor, made if it has none: through the editor its note is open in, or one of its own.
    fn anchor(&self, choice: &Choice, at: usize, text: &str) -> Option<String> {
        let own = |v: &mut View| -> Option<String> { let at = v.own_headings().iter().filter(|h| h.text == text).min_by_key(|h| h.location.abs_diff(at))?.location; v.anchor(at).ok()? };
        if choice.note == self.note() { return own(&mut self.window.borrow_mut().view); }
        if let Some(w) = crate::app::window_of(&choice.note).and_then(window::of) { return own(&mut w.borrow_mut().view); }
        if let Some(a) = choice.heading.as_ref().and_then(|h| h.anchor.clone()) { return Some(a); }
        let library = links::library()?;
        let (mut ed, bound) = Bound::open(&library, choice.note.clone(), prefs::editor()).ok()?;
        // (With no cursor, the core does nothing.)
        ed.input(Input::SetAnchor { at, id: new_anchor() }, &[goby_core::parse::Span::new(at, 0)]);
        bound.write(&mut ed);
        library.ids();
        Some(ed.content.lines[ed.content.line_of(at)].anchor.as_ref()?.get("id")?.as_str()?.to_string())
    }

    fn put(&self) {
        let url = typed_address(&self.address.borrow());
        if url.is_empty() { return; }
        let old = self.was.as_ref().map(|w| get(w, "url")).unwrap_or_default();
        let mut json = self.was.clone().unwrap_or_default();
        json.insert("url".into(), url.clone().into());
        json.insert("title".into(), self.title.borrow().trim().into());
        match &*self.icon.borrow() {
            Some(Some(icon)) => { json.insert("icon".into(), icon.clone().into()); }
            Some(None) => { json.remove("icon"); }
            None => if old != url { json.remove("icon"); },
        }
        let handle = self.window.borrow().handle;
        if self.was.is_some() { set(self.window, json.clone()); }
        else {
            let mut w = self.window.borrow_mut();
            if let Err(e) = w.view.act(Input::InsertObject { list: "links".into(), json: json.clone() }) { eprintln!("Goby: a link: {e}"); }
            w.redraw();
        }
        if (old != url || self.icon.borrow().is_some()) && (get(&json, "icon").is_empty() || get(&json, "title").is_empty()) { links::look_up_page(&url, handle, true); }
    }
}

impl Source for LinkForm {
    fn title(&self, _: usize) -> String { if self.was.is_some() { "Link" } else { "New Link" }.into() }
    fn rows(&self, _: usize) -> Vec<Row> {
        let mut out = vec![
            Row::new("").text("title", "Title", &self.title.borrow(), &self.hint.borrow(), 0.0),
            Row::new("").text("address", "Link", &self.address.borrow(), "Web address, or a note's name", 0.0),
        ];
        out.extend(self.listed().iter().enumerate().map(|(n, c)| {
            let aside = if c.heading.is_some() { "" } else if c.note == self.note() { "This note" } else if c.archived { "Archived" } else { "" };
            Row::item(&format!("to {n}"), c.heading.as_ref().map_or(&c.title, |h| &h.text), aside, c.heading.as_ref().map_or(0.0, |h| 14.0 * h.level.min(4) as f32))
        }));
        let web = LinkTarget::parse(&self.address.borrow()).is_none();
        let mut icon = Row::new("Icon").help(if self.icon().is_empty() { "The page's own" } else { "Its own picture" }).button("choose", "Choose…");
        if !self.icon().is_empty() { icon = icon.button("page", "Use Page Icon"); }
        if web { out.push(icon); }
        out.push(Row::new("").button("open", "Open").only_if(!self.address.borrow().trim().is_empty()).main_button("done", "Done"));
        out
    }
    fn act(&self, id: &str, value: Value, form: HWND) -> Next {
        match (id, value) {
            ("title", Value::Text(t)) => { self.title.replace(t); self.listing.set(false); }
            ("address", Value::Text(t)) => { self.listing.set(true); self.address.replace(t); }
            ("choose", _) => match pick(form) {
                Ok(Some(icon)) => { self.icon.replace(Some(Some(icon))); }
                Ok(None) => {}
                Err(_) => crate::app::tell("Windows can't read that picture."),
            },
            ("page", _) => { self.icon.replace(Some(None)); }
            ("open", _) => { let url = typed_address(&self.address.borrow()); self.window.borrow_mut().open_link(&url); return Next::Close; }
            ("done", _) => return Next::Close,
            (to, _) => if let Some(c) = to.strip_prefix("to ").and_then(|n| self.listed().get(n.parse::<usize>().ok()?).cloned()) {
                if self.choose(&c).is_none() { crate::app::tell("That heading isn't there any more."); }
                self.listing.set(false);
            },
        }
        Next::Stay
    }
    fn closed(&self, kept: bool) { if kept { self.put(); } put_away(self.window); }
}

/// Asks for a picture, and gives it as an icon.
fn pick(form: HWND) -> Result<Option<String>> {
    unsafe {
        let ask: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        ask.SetTitle(w!("Choose the link's icon"))?;
        ask.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: w!("Pictures"), pszSpec: w!("*.png;*.jpg;*.jpeg;*.gif;*.bmp;*.ico;*.webp;*.heic;*.tif;*.tiff") }])?;
        // (Put away with Cancel or Esc.)
        if ask.Show(Some(form)).is_err() { return Ok(None); }
        let name = ask.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let path = name.to_string();
        CoTaskMemFree(Some(name.0 as *const _));
        let bytes = std::fs::read(path.map_err(|_| E_FAIL)?).map_err(|_| E_FAIL)?;
        let wic: windows::Win32::Graphics::Imaging::IWICImagingFactory = CoCreateInstance(&windows::Win32::Graphics::Imaging::CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        Ok(Some(goby_core::note::to_base64(&links::icon_from(&wic, &bytes)?)))
    }
}

