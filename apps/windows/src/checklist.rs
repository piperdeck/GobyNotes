//! Checklist widgets (specs/initiatives/checklist-widgets.md): each is a box over the room RichEdit keeps for its one
//! character, holding its list, which has a `View` of its own, and what's Done, in another that's only looked at.
//!
//! The list's edits are made in the note (`Editor::input_at_checklist`), so undo is the note's. The view of a list never
//! acts by itself: what it's asked to do waits in `View::wanted` for the note's view to do (`take_wanted`).
use crate::draw::*;
use crate::pointer::{Ends, Press, span};
use crate::view::{Mods, View};
use goby_core::editor::content::{Content, Placed};
use goby_core::editor::{ChecklistEditor, ChecklistOp, Edit, Editor, Input, whole_items};
use goby_core::note::Note;
use goby_core::parse::Span;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::ID2D1RenderTarget;
use windows::Win32::UI::Controls::RichEdit::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::core::{Result, w};

/// The room above and below the border, inside it, left of the text, and right of it, where the ⋯ buttons are.
const GAP: f32 = 3.0;
const PAD: f32 = 7.0;
const LEFT: f32 = 10.0;
const RIGHT: f32 = 34.0;
/// Done's header.
const HEAD: f32 = 26.0;

pub fn is_checklist(o: &Placed) -> bool { o.list == "widgets" && o.json.get("kind").and_then(|k| k.as_str()) == Some("checklist") }

pub(crate) struct Checklist {
    /// The lines that aren't Done. Its editor is the one in `editor`, which is given it back for each input.
    pub list: Box<View>,
    editor: ChecklistEditor,
    /// Made when it's first unfolded.
    pub done: Option<Box<View>>,
    /// How many items are Done, and whether they're folded away.
    pub count: usize,
    pub folded: bool,
    /// The widget as it's shown.
    json: Note,
    /// The list's view has what's new in the widget already.
    own: bool,
    /// How wide the texts are, in pixels, and how tall each is.
    width: i32,
    tall: (i32, i32),
}

/// Where a checklist's parts are, in points.
pub struct Parts {
    pub frame: D2D_RECT_F,
    pub dots: D2D_RECT_F,
    pub list: D2D_RECT_F,
    /// Done's header, its ⋯, and its text.
    pub header: Option<(D2D_RECT_F, D2D_RECT_F)>,
    pub done: Option<D2D_RECT_F>,
}

fn has(r: &D2D_RECT_F, x: f32, y: f32) -> bool { x >= r.left && x < r.right && y >= r.top && y < r.bottom }
/// (As notes they'd differ in when each was made.)
pub fn same(a: &Content, b: &Content) -> bool { a.text == b.text && a.lines == b.lines && a.marks == b.marks && a.objects == b.objects }
fn ends(s: &Span) -> Ends { (s.location, s.location + s.length) }

impl Checklist {
    /// Does something with the core's editor for the list in its place.
    fn with<T>(&mut self, act: impl FnOnce(&mut ChecklistEditor, &mut View) -> T) -> T {
        self.editor.swap(&mut self.list.ed);
        let out = act(&mut self.editor, &mut self.list);
        self.editor.swap(&mut self.list.ed);
        out
    }
    /// Has the list as the note's widget at `at` is, changed some other way than by typing in it.
    fn refresh(&mut self, note: &Editor, at: usize) -> Result<()> {
        let spans = self.list.spans();
        match self.with(|editor, _| editor.refresh(note, at, &spans)) {
            Some(edit) if !edit.changes.is_empty() => self.list.apply_and(edit, false),
            _ => Ok(()),
        }
    }
    fn texts(&mut self) -> impl Iterator<Item = &mut Box<View>> { std::iter::once(&mut self.list).chain(self.done.as_mut()) }
}

impl View {
    /// The view the keyboard's in, when that isn't this one: a cell's, or a list's.
    pub(crate) fn inner(&self) -> Option<&View> {
        self.cell.as_ref().map(|c| &*c.view).or_else(|| Some(&*self.checklists.get(&self.inside?)?.list))
    }
    pub(crate) fn inner_mut(&mut self) -> Option<&mut View> {
        match &mut self.cell { Some(c) => Some(&mut c.view), None => Some(&mut self.checklists.get_mut(&self.inside?)?.list) }
    }
    /// Selects in the cell or the list the keyboard's in.
    pub fn select_inside(&mut self, from: usize, to: usize) -> Result<()> { match self.inner_mut() { Some(v) => v.set_cursors(&[(from, to)]), None => Ok(()) } }
    /// The widget whose list the keyboard's in.
    pub fn inside(&self) -> Option<usize> { self.inside }
    /// A checklist's list, and its Done where that's open.
    pub fn list_at(&self, at: usize) -> Option<&View> { self.checklists.get(&at).map(|l| &*l.list) }
    pub fn done_at(&self, at: usize) -> Option<&View> { self.checklists.get(&at).filter(|l| l.tall.1 > 0)?.done.as_deref() }
    /// How many items are in Done.
    pub fn done_count(&self, at: usize) -> usize { self.checklists.get(&at).map_or(0, |l| l.count) }

    // MARK: Following the note

    /// The room the checklist at `at` takes up, once it shows what the note has there.
    pub(crate) fn fit_checklist(&mut self, at: usize) -> Result<(f32, f32)> {
        let mut l = match self.checklists.remove(&at) { Some(l) => l, None => self.new_checklist(at)? };
        let fitted = self.fit(&mut l, at);
        self.checklists.insert(at, l);
        fitted
    }
    fn new_checklist(&self, at: usize) -> Result<Checklist> {
        let mut editor = self.ed.checklist_editor(at).ok_or(E_FAIL)?;
        // (The list's own goes in the view, and this waits in its place.)
        let mut ed = Editor::new(Content::from_note(Note::new()), self.ed.settings.clone());
        editor.swap(&mut ed);
        let mut list = self.for_cell(ed)?;
        list.is_list = true;
        // (Its widget's not known to be shown yet, so what's Done gets worked out.)
        Ok(Checklist { list: Box::new(list), editor, done: None, count: 0, folded: true, json: Note::new(), own: true, width: 0, tall: (0, 0) })
    }
    fn fit(&self, l: &mut Checklist, at: usize) -> Result<(f32, f32)> {
        let c = &self.ed.content;
        let (json, folded) = (&c.objects[&at].json, c.lines[c.line_of(at)].folded);
        let new = l.json != *json;
        if new && !std::mem::take(&mut l.own) { l.refresh(&self.ed, at)?; }
        l.own = false;
        if new || l.folded != folded {
            let rows = self.ed.done_rows(at).ok_or(E_FAIL)?;
            let content = Content::from_note(rows.note);
            l.count = rows.lines.iter().enumerate().filter(|(k, r)| !r.1 && content.lines[*k].is_checkbox()).count();
            l.folded = folded;
            if !folded && !rows.lines.is_empty() {
                let ed = Editor::new(content, self.ed.settings.clone());
                match &mut l.done {
                    Some(d) if d.rows == rows.lines && same(&d.ed.content, &ed.content) => {}
                    Some(d) => { d.ed = ed; d.rows = rows.lines; d.reload()?; }
                    None => { let mut d = self.for_cell(ed)?; d.rows = rows.lines; d.reload()?; l.done = Some(Box::new(d)); }
                }
            }
            if new { l.json = json.clone(); }
        }
        // (A little under, so it always fits on its line.)
        let b = self.bounds();
        let w = (b.right - b.left - 8.0).max(LEFT + RIGHT + 40.0);
        l.width = ((w - LEFT - RIGHT) * self.scale) as i32;
        let line = (self.look.size * 1.33).ceil();
        let shown = l.count > 0 && !l.folded;
        let (width, scale) = (l.width, self.scale);
        let mut tall = [0, 0];
        for (n, v) in l.texts().enumerate() {
            if n == 1 && !shown { continue; }
            let was = v.shared.area.get();
            if was.right - was.left != width { v.place(RECT { right: was.left + width, ..was })?; }
            tall[n] = ((v.height().max(line)) * scale).ceil() as i32;
        }
        l.tall = (tall[0], tall[1]);
        let h = 2.0 * (GAP + PAD) + tall[0] as f32 / scale + if l.count > 0 { HEAD } else { 0.0 } + tall[1] as f32 / scale;
        Ok((w, h.ceil()))
    }

    // MARK: Where it is

    /// Where its parts are; none when it's folded away, or not laid out yet.
    pub fn checklist_parts(&self, at: usize) -> Option<Parts> {
        let (l, size) = (self.checklists.get(&at)?, self.sizes.get(&at)?);
        if self.folds.iter().any(|f| at > f.0 && at < f.1) { return None; }
        let (x, y) = self.point(at)?;
        let (w, h, s) = (size.0 as f32, size.1 as f32, self.scale);
        let top = y - h;
        let frame = rect(x + 0.5, top + GAP, x + w - 0.5, y - GAP);
        let (left, right) = (x + LEFT, x + LEFT + l.width as f32 / s);
        let mut below = top + GAP + PAD;
        let list = rect(left, below, right, below + l.tall.0 as f32 / s);
        // Level with the first line.
        let button = |middle: f32| rect(x + w - 29.0, middle - 8.0, x + w - 7.0, middle + 8.0);
        let dots = button(below + self.look.size * 0.67);
        below = list.bottom;
        let header = (l.count > 0).then(|| { let r = rect(x, below, x + w, below + HEAD); (r, button(below + HEAD / 2.0)) });
        below += HEAD;
        let done = (l.tall.1 > 0).then(|| rect(left, below, right, below + l.tall.1 as f32 / s));
        Some(Parts { frame, dots, list, header, done })
    }
    /// The checklist on the line at a point.
    pub(crate) fn checklist_at(&self, x: f32, y: f32) -> Option<(usize, Parts)> {
        let b = self.bounds();
        if self.checklists.is_empty() || y < b.top || y >= b.bottom || x > b.right { return None; }
        self.checklists.keys().find_map(|at| { let p = self.checklist_parts(*at)?; (y >= p.frame.top - GAP && y < p.frame.bottom + GAP).then_some((*at, p)) })
    }
    /// Puts the views of those on screen, and the one the keyboard's in, where they are now.
    pub fn place_checklists(&mut self) -> Result<()> {
        if self.checklists.is_empty() { return Ok(()); }
        let (b, scale) = (self.bounds(), self.scale);
        let room = (self.look.size * 1.5 * scale) as i32;
        for at in self.checklists.keys().copied().collect::<Vec<_>>() {
            let Some(p) = self.checklist_parts(at) else { continue };
            if self.inside != Some(at) && (p.frame.bottom < b.top || p.frame.top > b.bottom) { continue; }
            let l = self.checklists.get_mut(&at).unwrap();
            let (width, tall) = (l.width, [l.tall.0, l.tall.1]);
            let places = [Some(p.list), p.done];
            for (n, v) in l.texts().enumerate() {
                let Some(r) = places[n] else { continue };
                let (left, top) = ((r.left * scale).round() as i32, (r.top * scale).round() as i32);
                let (was, caret) = (v.shared.area.get(), v.shared.caret.get());
                // (Room for another line, so RichEdit never scrolls it.)
                v.place(RECT { left, top, right: left + width, bottom: top + tall[n] + room })?;
                // (RichEdit doesn't always say where the caret is when only its box moved.)
                if v.shared.caret.get() == caret { v.shared.caret.set((caret.0 + left - was.left, caret.1 + top - was.top, caret.2)); }
                v.within = Some((b.top, b.bottom));
                if v.scroll_at().y != 0 { v.scroll_to(POINT::default()); }
            }
        }
        Ok(())
    }
    /// Scrolls the note so the list's caret shows.
    pub(crate) fn reveal_in_list(&mut self) -> Result<()> {
        self.place_checklists()?;
        let Some(v) = self.inside.and_then(|at| self.list_at(at)) else { return Ok(()) };
        let at = v.ends().1;
        if let (Some(top), Some(bottom)) = (v.top(at), v.bottom(at)) { self.show_between(top, bottom); self.place_checklists()?; }
        Ok(())
    }

    // MARK: Going in and out

    /// Whether the caret would be beside a checklist there, where it can't be: the checklist, and whether it's before it.
    pub(crate) fn beside_checklist(&self, at: usize) -> Option<(usize, bool)> {
        if self.checklists.is_empty() || self.folds.iter().any(|f| at > f.0 && at < f.1) { return None; }
        let c = &self.ed.content;
        let start = c.content_start(c.line_of(at));
        self.checklists.contains_key(&start).then_some((start, at <= start))
    }
    /// Takes the note's caret into the list it's beside.
    pub(crate) fn settle_beside(&mut self) -> Result<()> {
        if self.is_cell || self.inside.is_some() || self.cell.is_some() || self.chosen.is_some() || !self.extra.is_empty() { return Ok(()); }
        let (from, to) = self.ends();
        match self.beside_checklist(to) { Some((at, before)) if from == to => self.enter_checklist(at, before, None), _ => Ok(()) }
    }
    /// Goes into a list, to its start or its end; `x`: where the caret was, when it went up or down.
    pub fn enter_checklist(&mut self, at: usize, from_above: bool, x: Option<f32>) -> Result<()> {
        self.place_checklists()?;
        let Some(v) = self.list_at(at) else { return Ok(()) };
        let mut to = if from_above { v.ed.content.content_start(0) } else { v.ed.content.text.len() };
        if let Some(x) = x && let (Some(top), Some(bottom)) = (v.top(to), v.bottom(to)) { to = v.settled(v.character(x, (top + bottom) / 2.0), to, false); }
        self.enter_list(at, &[(to, to)])
    }
    /// Puts the keyboard in a list, with these cursors.
    pub(crate) fn enter_list(&mut self, at: usize, cursors: &[Ends]) -> Result<()> {
        if !self.checklists.contains_key(&at) { return Ok(()); }
        if self.inside != Some(at) {
            self.leave_table()?;
            self.leave_checklist()?;
            self.close_list();
            self.extra.clear();
            // The note's own cursor waits at the widget. (Which RichEdit would scroll to the bottom of.)
            let was = self.scroll_at();
            self.select(at, at)?;
            self.scroll_to(was);
            self.inside = Some(at);
        }
        let on = self.focused;
        let v = &mut self.checklists.get_mut(&at).unwrap().list;
        v.focus(on)?;
        v.set_cursors(cursors)?;
        self.lit = true;
        self.say_item(Some("Checklist"));
        self.reveal_in_list()
    }
    /// The keyboard goes back to the note.
    pub fn leave_checklist(&mut self) -> Result<()> {
        let Some(at) = self.inside.take() else { return Ok(()) };
        if let Some(l) = self.checklists.get_mut(&at) {
            l.list.close_list();
            l.list.extra.clear();
            l.list.ed.break_run();
            let to = l.list.ends().1;
            l.list.select(to, to)?;
            l.list.focus(false)?;
        }
        self.ed.break_run();
        self.focus(self.focused)
    }
    /// Has a screen reader say the item the caret's on.
    fn say_item(&mut self, first: Option<&str>) {
        let Some(v) = self.inside.and_then(|at| self.list_at(at)) else { return };
        let c = &v.ed.content;
        let k = c.line_of(v.ends().1);
        let state = if !c.lines[k].is_checkbox() { "" } else if v.is_checked(k) { ", checked" } else { ", not checked" };
        let text = String::from_utf16_lossy(&c.text[c.content_start(k)..c.end(k)]);
        self.say = Some(format!("{}{}{state}", first.map_or(String::new(), |f| format!("{f}: ")), if text.is_empty() { "Empty item" } else { &text }));
    }

    // MARK: Editing

    /// Does `input` in the list at `at`, at its cursors.
    pub(crate) fn act_in_checklist(&mut self, at: usize, input: Input) -> Result<()> {
        if self.refuses(&input) { unsafe { let _ = windows::Win32::System::Diagnostics::Debug::MessageBeep(windows::Win32::UI::WindowsAndMessaging::MB_OK); } return Ok(()); }
        let Some(mut l) = self.checklists.remove(&at) else { return Ok(()) };
        let was_in = self.inside == Some(at);
        // (The core has to know where it is now.)
        if l.editor.at() != at { l.refresh(&self.ed, at)?; }
        let spans = l.list.spans();
        let step = l.with(|editor, _| self.ed.input_at_checklist(editor, input, &spans));
        if !step.inside {
            // Out into the note; what's left of the widget is shown afresh.
            drop(l);
            self.inside = None;
            self.focus(self.focused)?;
            return self.apply_and(step.edit, true);
        }
        l.list.apply_and(step.list, false)?;
        l.own = true;
        let was = self.scroll_at();
        if step.edit.changes.is_empty() {
            self.checklists.insert(step.at, l);
            // (An item to type in that isn't the widget's yet may have come or gone.)
            self.changing(&[])?;
            self.apply_and(Edit { effects: step.edit.effects, ..Default::default() }, false)?;
        } else {
            self.held = Some((vec![(step.at, l)], was_in.then_some(Some(step.at))));
            self.apply_and(Edit { selection: vec![], cells: vec![], ..step.edit }, false)?;
        }
        self.scroll_to(was);
        if was_in { self.reveal_in_list() } else { Ok(()) }
    }
    /// Does what a list's view was asked to.
    pub(crate) fn take_wanted(&mut self) -> Result<()> {
        while let Some(at) = self.inside && let Some(l) = self.checklists.get_mut(&at) && !l.list.wanted.is_empty() {
            let input = l.list.wanted.remove(0);
            self.act_in_checklist(at, input)?;
        }
        Ok(())
    }
    /// Does something to a checklist from its buttons or menus, the cursor staying where it is.
    pub fn act_on_checklist(&mut self, at: usize, input: Input) -> Result<()> {
        if matches!(input, Input::DissolveChecklist { .. }) {
            self.leave_checklist()?;
            let edit = self.does(input, &[Span::new(at, 0)]);
            return self.apply_and(edit, true);
        }
        let (was, cursors) = (self.scroll_at(), self.cursors());
        let edit = self.does(input, &[Span::new(at, 0)]);
        self.apply_and(Edit { selection: vec![], cells: vec![], ..edit }, false)?;
        // (Putting it in place of itself takes it out of what's selected.)
        if self.inside.is_none() && self.cursors() != cursors { self.set_cursors(&cursors)?; }
        self.scroll_to(was);
        self.place_checklists()
    }
    /// Whether it has a Done section.
    pub fn has_done(&self, at: usize) -> bool { self.ed.checklist(at).is_some_and(|c| c.has_done()) }
    /// Whether Make Checklist Widget has something to make one of.
    pub fn can_make_checklist(&self) -> bool {
        let c = &self.ed.content;
        self.inside.is_none() && self.cell.is_none() && self.chosen.is_none()
            && self.spans().iter().any(|s| (c.line_of(s.location)..=c.line_of(s.location + s.length)).any(|k| c.lines[k].is_checkbox()))
    }

    // MARK: Keys

    /// The keys a list takes before its text does. False for the rest.
    pub(crate) fn checklist_key(&mut self, key: VIRTUAL_KEY, m: &Mods) -> Result<bool> {
        let Some((at, v)) = self.inside.and_then(|at| Some((at, self.list_at(at)?))) else { return Ok(false) };
        let (from, to) = v.ends();
        match (key, m.ctrl, m.shift, m.alt) {
            (VK_ESCAPE, ..) if !v.extra.is_empty() => self.inner_mut().unwrap().extra.clear(),
            // The whole widget, as one thing.
            (VK_ESCAPE, ..) => { self.leave_checklist()?; let was = self.scroll_at(); self.select(at, at + 1)?; self.scroll_to(was); }
            (VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN, false, false, false) if from == to && v.extra.is_empty() && v.at_edge(key) => {
                let x = if matches!(key, VK_UP | VK_DOWN) { v.point(to).map(|p| p.0) } else { None };
                self.leave_checklist()?;
                self.go_beyond(at, matches!(key, VK_RIGHT | VK_DOWN), true, 0, x)?;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
    /// A key that moves or selects, in the list.
    pub(crate) fn go_in_list(&mut self, key: VIRTUAL_KEY, m: &Mods) -> Result<()> {
        let Some(v) = self.inner_mut() else { return Ok(()) };
        let was = v.ed.content.line_of(v.ends().1);
        v.go(key, m)?;
        v.widen()?;
        if v.ed.content.line_of(v.ends().1) != was { self.say_item(None); }
        self.reveal_in_list()
    }
    /// A selection from one item to another takes both whole, and every line between.
    pub(crate) fn widen(&mut self) -> Result<()> {
        let all: Vec<Ends> = self.cursors().iter().map(|e| self.whole(*e)).collect();
        if all != self.cursors() { self.set_cursors(&all)?; }
        Ok(())
    }
    pub(crate) fn whole(&self, e: Ends) -> Ends {
        if !self.is_list { return e; }
        let (a, b) = ends(&whole_items(&self.ed.content, span(e)));
        if e.1 < e.0 { (b, a) } else { (a, b) }
    }

    // MARK: The mouse

    /// The button going down on a checklist, or off the one the keyboard's in, which it leaves.
    pub(crate) fn checklist_down(&mut self, x: f32, y: f32, clicks: u32, m: &Mods) -> Result<bool> {
        self.place_checklists()?;
        let Some((at, p)) = self.checklist_at(x, y) else { self.leave_checklist()?; return Ok(false) };
        if has(&p.dots, x, y) { self.ask = Some(crate::window::Ask::Checklist(at)); return Ok(true); }
        if let Some((header, dots)) = &p.header && has(header, x, y) {
            if has(dots, x, y) { self.ask = Some(crate::window::Ask::ChecklistDone(at)); return Ok(true); }
            self.act_on_checklist(at, Input::ToggleFold { recursive: false })?;
            return Ok(true);
        }
        if let Some(r) = &p.done && y >= r.top {
            // shortcut: its text can't be selected; give its view the keyboard when that's wanted.
            let d = self.done_at(at).unwrap();
            let k = d.line_at(x, y);
            let Some(&(line, _)) = d.rows.get(k) else { return Ok(true) };
            let op = if d.cross(k).is_some_and(|r| has(&r, x, y)) { ChecklistOp::Delete { line } }
                else if d.circle(k).is_some_and(|r| has(&r, x, y)) { ChecklistOp::Toggle { line } }
                else { return Ok(true) };
            self.act_on_checklist(at, Input::Checklist { at, op })?;
            return Ok(true);
        }
        // Ticking an item leaves the cursor where it is, wherever that is.
        let v = self.list_at(at).unwrap();
        let k = v.line_at(x, y);
        if !m.alt && v.circle(k).is_some_and(|r| has(&r, x, y)) {
            let start = v.ed.content.start(k);
            self.act_in_checklist(at, Input::ToggleChecked { nested: m.shift, at: Some(start) })?;
            return Ok(true);
        }
        if self.inside != Some(at) { let was = v.ends().1; self.enter_list(at, &[(was, was)])?; }
        self.inner_mut().unwrap().down(x, y, clicks, m)?;
        self.take_wanted()?;
        Ok(true)
    }
    /// Whether the list has the mouse: the button went down in it.
    pub(crate) fn list_pressed(&self) -> bool { self.inside.is_some() && self.inner().is_some_and(|v| v.press != Press::None) }
    pub(crate) fn list_up(&mut self, x: f32, y: f32, m: &Mods) -> Result<()> {
        let v = self.inner_mut().unwrap();
        v.up(x, y, m)?;
        v.widen()?;
        self.take_wanted()?;
        self.reveal_in_list()
    }
    /// Shows the ✕ of the item in Done that the pointer's on.
    pub(crate) fn hover_done(&mut self, x: f32, y: f32) -> Result<()> {
        let on = self.checklist_at(x, y).filter(|(_, p)| p.done.is_some_and(|r| y >= r.top && y < r.bottom)).map(|(at, _)| at);
        for (at, l) in &mut self.checklists {
            if let Some(d) = &mut l.done { if on == Some(*at) { d.moved(x, y, &Mods::default())?; } else { d.hovered = None; } }
        }
        Ok(())
    }
    /// The right button going down on a checklist: into its list there.
    pub(crate) fn checklist_right_down(&mut self, x: f32, y: f32) -> Result<bool> {
        self.place_checklists()?;
        let Some((at, p)) = self.checklist_at(x, y) else { self.leave_checklist()?; return Ok(false) };
        if self.inside != Some(at) { let was = self.list_at(at).unwrap().ends().1; self.enter_list(at, &[(was, was)])?; }
        if y < p.list.bottom { self.inner_mut().unwrap().right_down(x, y)?; }
        Ok(true)
    }
    /// Whether a point on a checklist is over its list's text; none off one.
    pub(crate) fn is_list_text(&self, x: f32, y: f32) -> Option<bool> {
        let (at, p) = self.checklist_at(x, y)?;
        Some(!has(&p.dots, x, y) && y < p.list.bottom && self.list_at(at)?.is_text(x, y))
    }

    // MARK: Drawing

    pub(crate) fn draw_checklist(&mut self, to: &ID2D1RenderTarget, pen: &Pen, at: usize) -> Result<()> {
        let Some(p) = self.checklist_parts(at) else { return Ok(()) };
        let (l, s, lit) = (self.look, self.selected(), self.lit);
        let whole = self.inside.is_none() && s.location <= at && s.location + s.length > at;
        let c = &self.checklists[&at];
        pen.points(true);
        if whole { pen.round(p.frame, 8.0, (l.selected(), 1.0)); }
        pen.ring(p.frame, 8.0, (l.ink(), 0.28), 1.0);
        let dots = |r: &D2D_RECT_F| for n in 0..3 { pen.dot((r.left + r.right) / 2.0 + 5.0 * (n as f32 - 1.0), (r.top + r.bottom) / 2.0, 1.4, l.faint(), true); };
        // (Only to be looked at, on a card in All Notes: no buttons.)
        if !self.is_cell { dots(&p.dots); }
        if let Some((r, more)) = &p.header {
            let (x, m) = (r.left + LEFT + MARKER / 2.0 - 1.0, (r.top + r.bottom) / 2.0);
            let shape = if c.folded { [(x - 2.0, m - 4.0), (x + 2.0, m), (x - 2.0, m + 4.0)] } else { [(x - 4.0, m - 2.0), (x, m + 2.0), (x + 4.0, m - 2.0)] };
            pen.line(&shape, l.faint(), 1.2);
            let t = self.gfx.line(&format!("Done  {}", c.count), w!("Segoe UI"), l.size, 400, 1e4)?;
            pen.text(&t, r.left + LEFT + MARKER, m - measure(&t).1 / 2.0, l.faint());
            if !self.is_cell { dots(more); }
        }
        pen.points(false);
        let c = self.checklists.get_mut(&at).unwrap();
        c.list.lit = lit;
        c.list.draw(to)?;
        if p.done.is_some() && let Some(d) = &mut c.done { d.draw(to)?; }
        Ok(())
    }

    /// Room for the caret between two heights on the screen.
    pub(crate) fn show_between(&self, top: f32, bottom: f32) {
        let b = rect(0.0, self.under_stuck(), 0.0, self.bounds().bottom);
        let by = if bottom + 4.0 > b.bottom && top - 4.0 > b.top { (bottom + 4.0 - b.bottom).min(top - 4.0 - b.top) } else if top - 4.0 < b.top && bottom < b.bottom { top - 4.0 - b.top } else { return };
        let mut p = self.scroll_at();
        p.y = (p.y + (by * self.scale).round() as i32).max(0);
        self.scroll_to(p);
    }
    pub(crate) fn scroll_at(&self) -> POINT {
        let mut p = POINT::default();
        let _ = self.send(EM_GETSCROLLPOS, 0, &mut p as *mut _ as isize);
        p
    }
    pub(crate) fn scroll_to(&self, p: POINT) { let _ = self.send(EM_SETSCROLLPOS, 0, &p as *const _ as isize); }
}
