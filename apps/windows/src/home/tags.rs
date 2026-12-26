//! All Notes' tags (specs/features/all-notes.md, "Tags"): their order, renaming and deleting one everywhere, adding one to
//! notes, and the box that asks for a name.
use super::*;
use goby_core::editor::{Input, TagOp, tag_name};

/// Where the tags' rows start, and how far apart they are.
const ROWS: f32 = 160.0;
const STEP: f32 = 37.0;
const BOX: (f32, f32) = (340.0, 158.0);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum TagSort { Name, Count, Recent, Hand }
impl TagSort {
    pub const ALL: [(TagSort, &'static str); 4] = [(TagSort::Name, "Name"), (TagSort::Count, "Number of Notes"), (TagSort::Recent, "Last Used"), (TagSort::Hand, "By Hand")];
}

#[derive(Clone, PartialEq, Debug)]
pub enum Asking { Rename(String), Tag(Vec<String>) }
/// What a tag's called, being asked for.
pub struct Prompt { pub what: Asking, pub field: Field, element: Option<IRawElementProviderFragment> }
impl Prompt {
    pub(super) fn element(&mut self, parent: IRawElementProviderFragment) -> Result<IRawElementProviderFragment> {
        if self.element.is_none() { self.element = Some(self.field.element(parent)?); }
        Ok(self.element.clone().unwrap())
    }
    pub fn title(&self) -> String { match &self.what { Asking::Rename(t) => format!("Rename #{t}"), Asking::Tag(ids) if ids.len() == 1 => "Add a tag to the note".into(), Asking::Tag(ids) => format!("Add a tag to {} notes", ids.len()) } }
    fn detail(&self) -> &'static str { match self.what { Asking::Rename(_) => "It's renamed in every note it's in.", Asking::Tag(_) => "It goes after the tags on the first line, or on a new first line." } }
    fn yes(&self) -> &'static str { match self.what { Asking::Rename(_) => "Rename", Asking::Tag(_) => "Add" } }
}

fn low(t: &str) -> String { t.to_lowercase() }

impl Home {
    /// The tags of `found`, each spelled as in the last changed note with it, in the order chosen. The one that's picked
    /// stays in the list with no notes, so it can be let go of.
    pub(super) fn tags_of(&self, found: &[String]) -> Vec<(String, usize)> {
        let mut tags: BTreeMap<String, (String, usize, &str)> = BTreeMap::new();
        if let Some(t) = &self.tag { tags.insert(low(t), (t.clone(), 0, "")); }
        for i in found.iter().map(|id| &self.items[id]) {
            let mut once = HashSet::new();
            for t in i.tags.iter().filter(|t| once.insert(low(t))) {
                let e = tags.entry(low(t)).or_insert((t.clone(), 0, ""));
                e.1 += 1;
                if i.changed.as_str() > e.2 { (e.0, e.2) = (t.clone(), &i.changed); }
            }
        }
        let mut all: Vec<_> = tags.into_iter().collect();
        let rank: HashMap<&String, usize> = self.tag_order.iter().enumerate().map(|(n, t)| (t, n)).collect();
        match self.tag_sort {
            TagSort::Name => {}
            TagSort::Count => all.sort_by_key(|t| std::cmp::Reverse(t.1.1)),
            TagSort::Recent => all.sort_by_key(|t| std::cmp::Reverse(t.1.2)),
            TagSort::Hand => all.sort_by_key(|t| rank.get(&t.0).copied().unwrap_or(usize::MAX)),
        }
        all.into_iter().map(|(_, (name, count, _))| (name, count)).collect()
    }
    pub fn sort_tags(&mut self, by: TagSort) {
        // By hand starts from the order they're in now.
        if by == TagSort::Hand && self.tag_sort != by { self.tag_order = self.order_now(); }
        self.tag_sort = by;
        self.show();
        self.keep();
    }
    /// The tags showing, then the rest of the order by hand, so tags that aren't here now keep their places.
    fn order_now(&self) -> Vec<String> {
        let mut order: Vec<String> = self.tags.iter().map(|t| low(&t.0)).collect();
        order.extend(self.tag_order.iter().filter(|t| !self.tags.iter().any(|x| low(&x.0) == **t)).cloned());
        order
    }
    /// Puts a tag before the one that's `to`th now, or last.
    pub fn move_tag(&mut self, name: &str, to: usize) {
        let mut order = self.order_now();
        let Some(from) = order.iter().position(|t| *t == low(name)) else { return };
        let to = to.min(self.tags.len());
        let t = order.remove(from);
        order.insert(if from < to { to - 1 } else { to }, t);
        (self.tag_order, self.tag_sort) = (order, TagSort::Hand);
        self.show();
        self.keep();
    }

    // MARK: In the sidebar

    pub(super) fn tag_row(&self, n: usize) -> D2D_RECT_F { let y = ROWS + STEP * n as f32 - self.side_scroll; rect(6.0, y, SIDE - 8.0, y + 34.0) }
    /// Where the tags show, and scroll.
    pub(super) fn tags_area(&self) -> D2D_RECT_F { rect(0.0, ROWS - 4.0, SIDE, self.size.1 - FOOT) }
    pub(super) fn scroll_tags(&mut self, y: f32) {
        self.side_scroll = y.clamp(0.0, (STEP * self.tags.len() as f32 + 8.0 - (self.size.1 - FOOT - ROWS)).max(0.0));
        self.redraw();
    }
    pub(super) fn reveal_tag(&mut self, name: &str) {
        let Some(n) = self.tags.iter().position(|t| t.0 == name) else { return };
        let (r, by) = (self.tag_row(n), self.side_scroll);
        if r.top < ROWS { self.scroll_tags(by + r.top - ROWS); } else if r.bottom + 6.0 > self.size.1 - FOOT { self.scroll_tags(by + r.bottom + 6.0 - self.size.1 + FOOT); }
    }
    /// Which tag one dropped at `y` goes before.
    pub(super) fn tag_gap(&self, y: f32) -> usize { (((y - ROWS + self.side_scroll + STEP / 2.0) / STEP).max(0.0) as usize).min(self.tags.len()) }

    /// Where a dragged tag would go, and how far they're scrolled.
    pub(super) fn draw_tag_bits(&self, pen: &Pen) -> Result<()> {
        if matches!(self.press, Some(Press::Tag { dragging: true, .. })) && inside(&self.tags_area(), self.pointer) {
            let y = ROWS + STEP * self.tag_gap(self.pointer.1) as f32 - self.side_scroll - 2.0;
            pen.round(rect(10.0, y - 1.0, SIDE - 12.0, y + 1.0), 1.0, (self.theme.accent, 1.0));
        }
        let (page, whole) = (self.size.1 - FOOT - ROWS, STEP * self.tags.len() as f32 + 8.0);
        if whole > page && (0.0..SIDE).contains(&self.pointer.0) {
            let high = (page * page / whole).max(28.0);
            let y = ROWS + (page - high) * self.side_scroll / (whole - page);
            pen.round(rect(SIDE - 6.0, y, SIDE - 3.0, y + high), 1.5, (self.theme.faint, 0.7));
        }
        Ok(())
    }

    // MARK: In every note

    /// The notes with a tag, wherever they are.
    pub fn with_tag(&self, name: &str) -> Vec<String> { self.items.values().filter(|i| i.tags.iter().any(|t| low(t) == low(name))).map(|i| i.id.clone()).collect() }
    /// An edit to the notes' text: in a note's window if it has one, so it can be undone there.
    fn edit_tags(&mut self, ids: &[String], op: TagOp) {
        for id in ids {
            if let Some(w) = self.window_of(id).and_then(window::of) {
                if let Err(e) = w.borrow_mut().edit_tags(op.clone()) { eprintln!("Goby: note {id}'s tags: {e}"); }
                self.library.touch(id.clone(), now());
                continue;
            }
            let (mut ed, bound) = match Bound::open(&self.library, id.clone(), prefs::editor()) { Ok(b) => b, Err(e) => { eprintln!("Goby: note {id}'s tags: {e}"); continue; } };
            if ed.input(Input::Tags(op.clone()), &[goby_core::parse::Span::new(0, 0)]).changes.is_empty() { continue; }
            bound.write(&mut ed);
            // (Before the editor's let go of, as that's what it's compared with.)
            self.library.touch(id.clone(), now());
            self.library.ids();
        }
        self.reload(ids);
    }
    /// A tag as it's spelled already, if it's used anywhere.
    fn spelled(&self, name: &str) -> String { self.items.values().flat_map(|i| &i.tags).find(|t| low(t) == low(name)).cloned().unwrap_or(name.into()) }
    pub fn add_tag(&mut self, ids: &[String], name: &str) {
        let name = self.spelled(name);
        self.edit_tags(ids, TagOp::Add(name));
    }
    pub fn rename_tag(&mut self, old: &str, new: &str) {
        let new = &if low(old) == low(new) { new.to_string() } else { self.spelled(new) };
        if old == new { return; }
        let focused = matches!(&self.focus, Part::Tag(t) if low(t) == low(old));
        let ids = self.with_tag(old);
        for t in &mut self.tag_order { if *t == low(old) { *t = low(new); } }
        let mut once = HashSet::new();
        self.tag_order.retain(|t| once.insert(t.clone()));
        if self.tag.as_ref().is_some_and(|t| low(t) == low(old)) { self.tag = Some(new.clone()); }
        prefs::rename_tag(old, new);
        self.edit_tags(&ids, TagOp::Rename { old: old.into(), new: new.clone() });
        if focused && let Some(t) = self.tags.iter().find(|t| low(&t.0) == low(new)) { self.focus = Part::Tag(t.0.clone()); }
        self.keep();
    }
    /// Out of every note: only after asking.
    pub fn delete_tag(&mut self, name: &str) {
        let ids = self.with_tag(name);
        self.tag_order.retain(|t| *t != low(name));
        if self.tag.as_ref().is_some_and(|t| low(t) == low(name)) { self.tag = None; }
        self.edit_tags(&ids, TagOp::Delete(name.into()));
        self.keep();
    }

    // MARK: Asking for a name

    pub fn ask_for(&mut self, what: Asking) -> Result<()> {
        let t = self.theme;
        let mut field = Field::new(self.handle, self.pixels(self.prompt_places()[0]), 14.0, t.ink, mix(t.solid(), t.accent, 110), self.scale)?;
        if let Asking::Rename(old) = &what { field.set(old); field.send(windows::Win32::UI::Controls::EM_SETSEL, 0, -1); }
        self.field.focus(false);
        field.focus(self.active || self.handle.is_invalid());
        self.press = None;
        self.prompt = Some(Prompt { what, field, element: None });
        self.redraw();
        Ok(())
    }
    /// With `yes`, does it, unless what's typed can't be a tag.
    pub fn answer_prompt(&mut self, yes: bool) {
        let Some(p) = &self.prompt else { return };
        let name = tag_name(&p.field.text());
        if yes && name.is_none() { unsafe { let _ = windows::Win32::System::Diagnostics::Debug::MessageBeep(MB_OK); } return; }
        let what = self.prompt.take().unwrap().what;
        self.field.focus(self.active && self.focus == Part::Search);
        if yes && let Some(name) = name { match what { Asking::Rename(old) => self.rename_tag(&old, &name), Asking::Tag(ids) => self.add_tag(&ids, &name) } }
        self.redraw();
    }
    fn prompt_box(&self) -> D2D_RECT_F { let x = ((self.size.0 - BOX.0) / 2.0).max(8.0); rect(x, 72.0, x + BOX.0, 72.0 + BOX.1) }
    /// The text's place, and the buttons': the one that does it, and Cancel.
    pub(super) fn prompt_places(&self) -> [D2D_RECT_F; 3] {
        let r = self.prompt_box();
        [rect(r.left + 26.0, r.top + 72.0, r.right - 26.0, r.top + 94.0), rect(r.right - 202.0, r.bottom - 44.0, r.right - 112.0, r.bottom - 14.0), rect(r.right - 106.0, r.bottom - 44.0, r.right - 16.0, r.bottom - 14.0)]
    }
    pub(super) fn pixels(&self, r: D2D_RECT_F) -> RECT { let p = |v: f32| (v * self.scale).round() as i32; RECT { left: p(r.left), top: p(r.top), right: p(r.right), bottom: p(r.bottom) } }

    /// What's sent to the window while the box is open. None: it's nothing to do with it.
    pub(super) fn prompt_message(&mut self, message: u32, w: WPARAM, l: LPARAM) -> Option<Option<LRESULT>> {
        const DONE: Option<LRESULT> = Some(LRESULT(0));
        let mods = Mods { ctrl: held(VK_CONTROL), shift: held(VK_SHIFT), alt: held(VK_MENU) };
        let at = (((l.0 & 0xFFFF) as i16) as f32 / self.scale, ((l.0 >> 16 & 0xFFFF) as i16) as f32 / self.scale);
        let [text, yes, no] = self.prompt_places();
        let outside = !inside(&self.prompt_box(), at);
        let around = inside(&rect(text.left - 10.0, text.top - 8.0, text.right + 10.0, text.bottom + 8.0), at);
        let field = &mut self.prompt.as_mut()?.field;
        let pass = |f: &mut Field| { f.lit = true; let (how, out) = f.send(message, w.0, l.0); (how == S_OK).then_some(out) };
        let out = match message {
            WM_KEYDOWN => {
                if let Some(accent) = window::waiting(self.handle, VIRTUAL_KEY(w.0 as u16), &mods) { field.send(WM_CHAR, accent as usize, 0); }
                match VIRTUAL_KEY(w.0 as u16) { VK_ESCAPE => self.answer_prompt(false), VK_RETURN => self.answer_prompt(true), VK_TAB => {} _ => { pass(field); } }
                DONE
            }
            WM_CHAR if matches!(w.0, 9 | 13 | 27) => DONE,
            WM_CHAR | WM_KEYUP | WM_IME_STARTCOMPOSITION..=WM_IME_KEYLAST | WM_IME_SETCONTEXT..=WM_IME_KEYUP => pass(field),
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK if inside(&yes, at) => { self.answer_prompt(true); DONE }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK if inside(&no, at) => { self.answer_prompt(false); DONE }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK if around => { pass(field); DONE }
            WM_LBUTTONDOWN if outside => { self.answer_prompt(false); DONE }
            WM_MOUSEMOVE => { if w.0 & 1 != 0 { pass(field); } DONE }
            WM_LBUTTONUP => { pass(field); DONE }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_RBUTTONDOWN | WM_RBUTTONUP | WM_CONTEXTMENU | WM_MOUSEWHEEL => DONE,
            WM_SETFOCUS | WM_KILLFOCUS => { field.focus(message == WM_SETFOCUS); return None; }
            WM_TIMER if w.0 == BLINK => { field.lit = !field.lit; DONE }
            _ => return None,
        };
        self.redraw();
        Some(out)
    }
    pub(super) fn prompt_parts(&self) -> Option<Vec<(Part, D2D_RECT_F, String)>> {
        let (p, [text, yes, no]) = (self.prompt.as_ref()?, self.prompt_places());
        Some(vec![(Part::Name, text, p.title()), (Part::Yes, yes, p.yes().into()), (Part::No, no, "Cancel".into())])
    }
    pub(super) fn draw_prompt(&self, pen: &Pen, p: &Prompt) -> Result<()> {
        let (t, r, [text, yes, no]) = (&self.theme, self.prompt_box(), self.prompt_places());
        pen.round(rect(0.0, 0.0, self.size.0, self.size.1), 0.0, (0, if t.dark { 0.4 } else { 0.2 }));
        pen.round(r, 8.0, (if t.dark { 0x2B2B2B } else { 0xFFFFFF }, 1.0));
        pen.ring(r, 8.0, t.edge(), 1.0);
        pen.text(&self.gfx.line(&p.title(), TEXT, 16.0, 600, BOX.0 - 32.0)?, r.left + 16.0, r.top + 12.0, t.ink);
        pen.text(&self.gfx.line(p.detail(), TEXT, 12.0, 400, BOX.0 - 32.0)?, r.left + 16.0, r.top + 38.0, t.faint);
        let around = rect(text.left - 10.0, text.top - 6.0, text.right + 10.0, text.bottom + 6.0);
        pen.round(around, 4.0, t.control());
        pen.ring(around, 4.0, t.edge(), 1.0);
        pen.fill(rect(around.left + 2.0, around.bottom - 2.0, around.right - 2.0, around.bottom), t.accent);
        for (r, name, accent) in [(yes, p.yes(), true), (no, "Cancel", false)] {
            if accent { pen.round(r, 4.0, (t.accent, 1.0)); } else { pen.round(r, 4.0, t.control()); pen.ring(r, 4.0, t.edge(), 1.0); }
            let line = self.gfx.line(name, TEXT, 14.0, 400, 90.0)?;
            let (w, h, _) = measure(&line);
            pen.text(&line, (r.left + r.right - w) / 2.0, (r.top + r.bottom - h) / 2.0, if !accent { t.ink } else if t.dark { 0 } else { 0xFFFFFF });
        }
        Ok(())
    }
}
