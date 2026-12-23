//! A note's text, edited through the core. The core owns the note: this view sends it what the person typed or pressed,
//! with the selection, and puts the changes it gives back into RichEdit. Text RichEdit changes by itself (what an input
//! method composes) is taken back out and sent through the core like the rest.
//!
//! RichEdit's text is the core's, character for character: `\r` for `\n`, `\v` for a line break in a line, and a picture
//! (a U+FFFC of its own) for an object, clear and the size of what Goby draws there.
use crate::draw::*;
use crate::host::{Shared, services};
use crate::table::{Drawn, PAD};
use goby_core::editor::content::{Change, LINE_BREAK, NEWLINE};
use goby_core::editor::ffi::{Bound, structure};
use goby_core::open_note::WidgetDisplay;
use goby_core::editor::{Edit, Editor, Input, TableOp};
use goby_core::parse::Span;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{D2D1_ANTIALIAS_MODE_ALIASED, ID2D1RenderTarget};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Diagnostics::Debug::MessageBeep;
use windows::Win32::UI::Accessibility::IRawElementProviderSimple;
use windows::Win32::UI::Controls::RichEdit::*;
use windows::Win32::UI::Controls::{EM_CHARFROMPOS, EM_SCROLLCARET};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

/// Room for the chevrons, left of the text.
pub const MARGIN: f32 = 18.0;
/// What the ⋯ after a folded line takes up.
const DOTS: f32 = 28.0;
const ON: i32 = tomTrue.0;
const OFF: i32 = tomFalse.0;
// Not in the crate: fonts' own colours, so emoji have theirs.
const TO_DISPLAYFONTCOLOR: usize = 0x2000;

#[derive(Clone, Default)]
pub struct Mods { pub ctrl: bool, pub shift: bool, pub alt: bool }

/// A run of text's looks.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default, Debug)]
pub struct Face { pub level: usize, pub bold: bool, pub italic: bool, pub strike: bool, pub faint: bool, pub back: Option<Rgb>, pub hidden: bool }

/// A line's indent: its tabs, whether it has a marker, and whether there's room above it.
type Place = (usize, bool, bool);

struct Cell { at: usize, row: usize, column: usize, view: Box<View> }

pub struct View {
    // In this order: they're let go of from the top, and RichEdit crashes if what's its own outlives it.
    cell: Option<Cell>,
    selection: ITextSelection2,
    faces: HashMap<Face, ITextFont>,
    places: HashMap<Place, ITextPara>,
    pub doc: ITextDocument2,
    services: ITextServices2,
    _host: ITextHost2,
    pub shared: Rc<Shared>,
    pub ed: Editor,
    bound: Option<Bound>,
    gfx: Rc<Gfx>,
    pub look: Look,
    scale: f32,
    /// How much of `scale` RichEdit doesn't get from the screen's own. It scales text by it, but not indents.
    zoom: f32,
    is_cell: bool,
    pub focused: bool,
    /// The caret's in the on half of its blink.
    pub lit: bool,
    composing: bool,
    /// Or had one.
    has_emoji: bool,
    /// The size of the picture on each object.
    sizes: BTreeMap<usize, (i32, i32)>,
    /// What each fold hides: from the end of its line to the end of the last line in it.
    pub folds: Vec<(usize, usize)>,
    pub foldable: BTreeSet<usize>,
    labels: HashMap<usize, String>,
    widgets: HashMap<usize, WidgetDisplay>,
    tables: BTreeMap<usize, Drawn>,
}

fn px(v: f32, scale: f32) -> i32 { (v * scale).round() as i32 }
/// Goby's points (1/96 inch) in RichEdit's (1/72).
fn pt(v: f32) -> f32 { v * 0.75 }
fn himetric(v: i32) -> i32 { (v as f32 * 2540.0 / 96.0).round() as i32 }

impl View {
    pub fn new(ed: Editor, bound: Option<Bound>, gfx: Rc<Gfx>, look: Look, scale: f32, window: HWND, area: RECT) -> Result<View> { View::make(ed, bound, gfx, look, scale, window, area, false) }

    #[allow(clippy::too_many_arguments)]
    fn make(ed: Editor, bound: Option<Bound>, gfx: Rc<Gfx>, look: Look, scale: f32, window: HWND, area: RECT, is_cell: bool) -> Result<View> {
        let shared = Rc::new(Shared::new(look.size, look.ink(), false));
        shared.window.set(window);
        shared.area.set(area);
        let (services, host) = services(shared.clone())?;
        let doc: ITextDocument2 = services.cast()?;
        // (Both before asking for the selection: it has none until then, and crashes.)
        unsafe { services.OnTxInPlaceActivate(&mut { area })?; services.OnTxUIActivate()?; }
        let selection = unsafe { doc.GetSelection2()? };
        let mut v = View {
            services, _host: host, shared, doc, selection, ed, bound, gfx, look, scale, zoom: 1.0, is_cell, focused: false, lit: true, composing: false, has_emoji: false,
            faces: HashMap::new(), places: HashMap::new(), sizes: BTreeMap::new(), folds: vec![], foldable: BTreeSet::new(),
            labels: HashMap::new(), widgets: HashMap::new(), tables: BTreeMap::new(), cell: None,
        };
        unsafe {
            v.send(EM_SETUNDOLIMIT, 0, 0);
            v.send(EM_SETTYPOGRAPHYOPTIONS, TO_DISPLAYFONTCOLOR, TO_DISPLAYFONTCOLOR as isize);
            v.send(EM_SETEVENTMASK, 0, ENM_CHANGE as isize);
            v.zoom = crate::host::zoom(&v.services, scale);
        }
        v.reload()?;
        Ok(v)
    }

    pub fn send(&self, message: u32, w: usize, l: isize) -> (HRESULT, LRESULT) { crate::host::send(&self.services, message, w, l) }

    fn range(&self, a: usize, b: usize) -> Result<ITextRange2> { unsafe { self.doc.Range2(a as i32, b as i32) } }

    /// RichEdit's text, as the core has it. (RichEdit ends with a `\r` of its own.)
    pub fn text(&self) -> Result<Vec<u16>> {
        let mut t = unsafe { self.range(0, i32::MAX as usize)?.GetText2(0)? }.to_vec();
        t.pop();
        for c in &mut t { *c = match *c { 0x0D => NEWLINE, 0x0B => LINE_BREAK, c => c }; }
        Ok(t)
    }

    // MARK: Applying changes

    /// Everything again from the core.
    fn reload(&mut self) -> Result<()> {
        let was = self.selected();
        self.sizes.clear();
        self.folds.clear();
        self.tables.clear();
        self.faces.clear();
        self.places.clear();
        self.shared.ink.set(bgr(self.look.ink()));
        self.shared.selected.set(bgr(self.look.selected()));
        let had = self.text()?.len();
        let whole = Change { at: 0, removed: had, text: self.ed.content.text.clone(), marks: vec![], objects: vec![], lines: vec![] };
        self.apply(Edit { changes: vec![whole], selection: vec![was], ..Default::default() })
    }

    fn apply(&mut self, edit: Edit) -> Result<()> {
        if let Some(b) = &self.bound { b.write(&mut self.ed); }
        if !edit.effects.is_empty() { unsafe { let _ = MessageBeep(MB_OK); } }
        if !edit.changes.is_empty() {
            self.shared.applying.set(true);
            unsafe { let _ = self.doc.Freeze(); }
            let done = self.put_in(&edit.changes);
            unsafe { let _ = self.doc.Unfreeze(); }
            self.shared.applying.set(false);
            self.shared.strayed.set(false);
            done?;
        }
        if let Some(s) = edit.selection.first() {
            self.select(s.location, s.location + s.length)?;
            self.send(EM_SCROLLCARET, 0, 0);
        }
        self.lit = true;
        if !self.shared.window.get().is_invalid() { unsafe { let _ = InvalidateRect(Some(self.shared.window.get()), None, false); } }
        Ok(())
    }

    fn put_in(&mut self, changes: &[Change]) -> Result<()> {
        // What was touched, where it is once every change is in.
        let mut touched: Vec<(usize, usize)> = vec![];
        for c in changes {
            let text: Vec<u16> = c.text.iter().map(|c| match *c { NEWLINE => 0x0D, LINE_BREAK => 0x0B, c => c }).collect();
            unsafe { self.range(c.at, c.at + c.removed)?.SetText2(0, &BSTR::from_wide(&text))?; }
            for t in &mut touched { *t = (c.map(t.0), c.map(t.1)); }
            touched.push((c.at, c.at + c.text.len()));
            let gone = |at: usize| at >= c.at && at < c.at + c.removed;
            self.sizes = std::mem::take(&mut self.sizes).into_iter().filter(|(at, _)| !gone(*at)).map(|(at, s)| (c.map(at), s)).collect();
            for f in &mut self.folds { *f = (c.map(f.0), c.map(f.1)); }
            // (A table with a change in it is put in place of itself.)
            if let Some(cell) = &mut self.cell {
                if !gone(cell.at) { cell.at = c.map(cell.at); }
                else if !c.objects.iter().any(|(at, o)| c.at + at == cell.at && o.list == "tables") { self.cell = None; }
            }
        }
        let c = &self.ed.content;
        let mut dirty: BTreeSet<usize> = touched.iter().flat_map(|(a, b)| c.line_of(*a)..=c.line_of(*b)).collect();

        let now = structure(&self.ed);
        self.foldable = now.foldable.iter().map(|at| c.line_of(*at as usize)).collect();
        self.labels = now.numbers.into_iter().map(|n| (c.line_of(n.location as usize), n.label)).collect();
        self.widgets = now.widgets.into_iter().map(|w| (w.location as usize, w)).collect();
        let mut folds: Vec<(usize, usize)> = vec![];
        for f in &now.folded {
            // One inside another's hidden lines is part of it.
            if folds.last().is_some_and(|l| f.location as usize <= l.1) { continue; }
            let start = c.end(c.line_of(f.location as usize));
            let last = (f.hidden.location + f.hidden.length).saturating_sub(1) as usize;
            let end = c.end(c.line_of(last.max(start + 1)));
            if end > start { folds.push((start, end)); }
        }
        for f in self.folds.iter().filter(|f| !folds.contains(f)) { dirty.extend(c.line_of(f.0)..=c.line_of(f.1.min(c.text.len()))); }

        // The room for each object that's new or another size.
        let objects: Vec<(usize, String)> = c.objects.iter().map(|(at, o)| (*at, if o.list == "tables" { String::new() } else { label(o, self.widgets.get(at)) })).collect();
        self.tables.retain(|at, _| c.objects.get(at).is_some_and(|o| o.list == "tables"));
        for (at, label) in objects {
            let (w, h, ascent) = match self.ed.table(at) {
                Some(t) => {
                    if self.tables.get(&at).is_none_or(|d| d.table != t || d.look != self.look) { self.tables.insert(at, Drawn::new(&self.gfx, self.look, t)?); }
                    let (w, h) = self.tables[&at].size();
                    (w + 1.0, h + 8.0, h + 8.0)
                }
                None => { let (_, w, h, ascent) = self.chip(at, &label)?; (w, h, ascent) }
            };
            let size = (w.ceil() as i32, h.ceil() as i32);
            if self.sizes.get(&at) == Some(&size) { continue; }
            let name = BSTR::from(if label.is_empty() { "Table" } else { &label });
            unsafe { self.range(at, at + 1)?.InsertImage(himetric(size.0), himetric(size.1), himetric(ascent.ceil() as i32), TA_BASELINE.0 as i32, &name, self.gfx.clear_picture().as_ref())?; }
            self.sizes.insert(at, size);
            dirty.insert(self.ed.content.line_of(at));
        }

        for k in &dirty { self.style(*k)?; }
        for f in &folds {
            let c = &self.ed.content;
            if self.folds.contains(f) && dirty.range(c.line_of(f.0)..=c.line_of(f.1)).next().is_none() { continue; }
            unsafe {
                self.range(f.0, f.1)?.GetFont2()?.SetHidden(ON)?;
                // It's one paragraph to RichEdit now, which takes after its last line: the folded one's looks instead.
                let folded = self.range(f.0, f.0)?.GetPara()?.GetDuplicate()?;
                self.range(f.1, f.1 + 1)?.SetPara(&folded)?;
            }
        }
        self.folds = folds;
        Ok(())
    }

    /// The looks of line `k`'s runs, in order, up to the start of the next line.
    pub fn runs(&self, k: usize) -> Vec<(usize, usize, Face)> {
        let c = &self.ed.content;
        let (start, text, next) = (c.start(k), c.content_start(k), c.end(k) + 1);
        let done = c.lines[k].is_checkbox() && c.lines[k].style.as_ref().and_then(|s| s.get("checked")).and_then(|v| v.as_bool()) == Some(true);
        let plain = Face { level: c.lines[k].heading(), bold: c.lines[k].heading() > 0, faint: done, ..Default::default() };
        let mut cuts = BTreeSet::from([start, text, next]);
        let mut found = vec![];
        for (kind, spans) in &c.marks {
            for s in &spans[spans.partition_point(|s| s.location + s.length <= start)..] {
                if s.location >= next { break; }
                let (a, b) = (s.location.max(start), (s.location + s.length).min(next));
                cuts.extend([a, b]);
                found.push((kind, a, b));
            }
        }
        let cuts: Vec<usize> = cuts.into_iter().collect();
        cuts.windows(2).map(|w| {
            let mut f = Face { hidden: w[0] < text, ..plain };
            for (kind, ..) in found.iter().filter(|(_, a, b)| *a <= w[0] && *b >= w[1]) {
                match kind.as_str() { "bold" => f.bold = true, "italic" => f.italic = true, "strikethrough" => f.strike = true, _ => f.back = self.look.highlight(kind) }
            }
            (w[0], w[1], f)
        }).collect()
    }

    fn style(&mut self, k: usize) -> Result<()> {
        let c = &self.ed.content;
        let place = (c.indent(k), c.lines[k].has_marker(), c.lines[k].heading() > 0 && k > 0 && !self.is_cell);
        let (start, end) = (c.start(k), c.end(k) + 1);
        let runs = self.runs(k);
        // (`SetPara2` and `SetFont2` aren't implemented in Windows' own RichEdit.)
        unsafe {
            let whole = self.range(start, end)?;
            if !self.places.contains_key(&place) {
                let p = whole.GetPara()?.GetDuplicate()?;
                p.SetIndents(0.0, pt(left(place)) * self.zoom, 0.0)?;
                p.SetSpaceBefore(if place.2 { pt(6.0) } else { 0.0 })?;
                self.places.insert(place, p);
            }
            whole.SetPara(&self.places[&place])?;
            for (a, b, face) in runs {
                if !self.faces.contains_key(&face) {
                    let f = whole.GetFont()?.GetDuplicate()?;
                    // Only what's set here is put on the text: its font stays, which RichEdit picks for each script.
                    f.Reset(tomUndefined)?;
                    f.SetSize(pt(self.look.at(face.level)))?;
                    f.SetBold(if face.bold { ON } else { OFF })?;
                    f.SetItalic(if face.italic { ON } else { OFF })?;
                    f.SetStrikeThrough(if face.strike { ON } else { OFF })?;
                    f.SetHidden(if face.hidden { ON } else { OFF })?;
                    f.SetForeColor(bgr(if face.faint { self.look.faint() } else { self.look.ink() }) as i32)?;
                    f.SetBackColor(face.back.map_or(tomAutoColor.0, |c| bgr(c) as i32))?;
                    self.faces.insert(face, f);
                }
                self.range(a, b)?.SetFont(&self.faces[&face])?;
            }
        }
        self.style_emoji(start, end)
    }

    /// RichEdit gives most emoji a font without colours. And what's typed after one would take its font, so that goes back.
    fn style_emoji(&mut self, start: usize, end: usize) -> Result<()> {
        const EMOJI: &str = "Segoe UI Emoji";
        let text = &self.ed.content.text;
        // Until the note has one, there's nothing to do (and asking takes milliseconds in a long list).
        self.has_emoji |= (start..end.min(text.len())).any(|at| is_emoji(text, at));
        if !self.has_emoji { return Ok(()); }
        let mut at = start;
        while at < end {
            let on = is_emoji(text, at);
            let mut to = at + 1;
            while to < end && is_emoji(text, to) == on { to += 1; }
            unsafe {
                if on { let f = self.range(at, to)?.GetFont()?; if f.GetName()? != EMOJI { f.SetName(&BSTR::from(EMOJI))?; } }
                else if self.range(at, to)?.GetFont()?.GetName().is_ok_and(|n| n.is_empty() || n == EMOJI) {
                    // One font, or several: each run of one in turn.
                    let mut a = at;
                    while a < to {
                        let r = self.range(a, a)?;
                        r.MoveEnd(tomCharFormat.0, 1)?;
                        let b = (r.GetEnd()? as usize).clamp(a + 1, to);
                        let r = self.range(a, b)?;
                        if r.GetFont()?.GetName()? == EMOJI { r.GetFont()?.SetName(&BSTR::from("Segoe UI"))?; }
                        a = b;
                    }
                }
            }
            at = to;
        }
        Ok(())
    }

    /// Smaller or bigger, or in another place: `area` in pixels.
    pub fn place(&mut self, area: RECT) -> Result<()> {
        if self.shared.area.get() == area { return Ok(()); }
        self.shared.area.set(area);
        // (With only the first, it goes on telling where things were at the old width until it's drawn.)
        let bits = TXTBIT_CLIENTRECTCHANGE | TXTBIT_EXTENTCHANGE;
        unsafe { self.services.OnTxPropertyBitsChange(bits, bits) }
    }
    pub fn paint_with(&mut self, look: Look) -> Result<()> {
        self.look = look;
        if let Some(c) = &mut self.cell { c.view.paint_with(look)?; }
        self.reload()
    }

    // MARK: Input

    /// The selection, start first.
    pub fn selected(&self) -> Span {
        let (a, b) = unsafe { (self.selection.GetStart().unwrap_or(0) as usize, self.selection.GetEnd().unwrap_or(0) as usize) };
        let end = self.ed.content.text.len();
        Span::new(a.min(end), b.min(end) - a.min(end))
    }
    /// Where the selection was started, and where the caret is.
    pub fn ends(&self) -> (usize, usize) {
        let s = self.selected();
        let backwards = unsafe { self.selection.GetFlags() }.is_ok_and(|f| f & tomSelStartActive.0 != 0);
        if backwards { (s.location + s.length, s.location) } else { (s.location, s.location + s.length) }
    }
    pub fn select(&self, from: usize, to: usize) -> Result<()> { unsafe { self.selection.SetRange(from as i32, to as i32) } }

    pub fn act(&mut self, input: Input) -> Result<()> { self.act_at(input, self.selected()) }
    fn act_at(&mut self, input: Input, at: Span) -> Result<()> {
        if self.cell.is_some() {
            self.cell.as_mut().unwrap().view.act(input)?;
            return self.put_cell();
        }
        let edit = self.ed.input(input, &[at]);
        self.apply(edit)
    }
    pub fn undo(&mut self) -> Result<()> { self.break_run(); let e = self.ed.undo(); self.apply(e)?; self.show_cell() }
    pub fn redo(&mut self) -> Result<()> { self.break_run(); let e = self.ed.redo(); self.apply(e)?; self.show_cell() }
    fn break_run(&mut self) { self.ed.break_run(); }
    pub fn receive(&mut self, file: &str) -> Result<()> {
        let note = goby_core::note::load(file).map_err(|e| Error::new(E_INVALIDARG, e.0))?;
        let e = self.ed.receive(note, &[self.selected()], None);
        self.apply(e)
    }
    pub fn typed(&mut self, text: &str) -> Result<()> { self.act(Input::Type { text: text.into(), kinds: None }) }

    /// True when the key was Goby's to act on. RichEdit gets only what moves and selects; the rest does nothing.
    pub fn key(&mut self, key: VIRTUAL_KEY, m: &Mods) -> Result<bool> {
        if self.cell.is_some() && self.cell_key(key, m)? { return Ok(true); }
        let format = |k: &str| Input::ToggleFormat(k.into());
        let list = |k: &str| Input::ToggleList(k.into());
        let input = match (key, m.ctrl, m.shift, m.alt) {
            (VK_Z, true, false, false) => { self.undo()?; return Ok(true); }
            (VK_Y, true, false, false) | (VK_Z, true, true, false) => { self.redo()?; return Ok(true); }
            (VK_RETURN, false, false, false) => Input::Return,
            (VK_RETURN, false, true, false) => Input::LineBreak,
            (VK_RETURN, true, nested, false) => Input::ToggleChecked { nested, at: None },
            (VK_TAB, false, false, false) => Input::Tab,
            (VK_TAB, false, true, false) => Input::Backtab,
            (VK_BACK, false, _, false) => Input::Backspace,
            (VK_BACK, true, false, false) => Input::DeleteWordBackward,
            (VK_DELETE, false, false, false) => Input::Delete,
            (VK_DELETE, true, false, false) => Input::DeleteWordForward,
            (VK_UP, false, false, true) => Input::MoveLinesUp,
            (VK_DOWN, false, false, true) => Input::MoveLinesDown,
            (VK_K, true, true, false) => Input::DeleteLines,
            (VK_OEM_6, true, false, false) => Input::Indent,
            (VK_OEM_4, true, false, false) => Input::Outdent,
            (VK_B, true, false, false) => format("bold"),
            (VK_I, true, false, false) => format("italic"),
            (VK_X, true, true, false) => format("strikethrough"),
            (VK_H, true, true, false) => format("highlight-yellow"),
            (VK_E, true, true, false) => Input::ToggleCode,
            (VK_OEM_5, true, false, false) => Input::ClearFormatting,
            (VIRTUAL_KEY(n @ 0x31..=0x36), true, false, false) => Input::SetHeading((n - 0x30) as usize),
            (VK_N, true, true, false) => Input::SetTextStyle("body".into()),
            (VK_L, true, true, false) => list("bullet"),
            (VK_O, true, true, false) => list("numbered"),
            (VK_Q, true, true, false) => list("quote"),
            (VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN | VK_HOME | VK_END | VK_PRIOR | VK_NEXT, _, _, false) | (VK_A, true, false, false) => { self.go(key, m)?; return Ok(true); }
            _ => return Ok(false),
        };
        self.act(input)?;
        Ok(true)
    }

    fn go(&mut self, key: VIRTUAL_KEY, m: &Mods) -> Result<()> {
        if let Some(c) = &mut self.cell { return c.view.go(key, m); }
        let (from, was) = self.ends();
        // (RichEdit reads Shift and Ctrl off the keyboard; the checks press none, so extending is done here.)
        self.send(WM_KEYDOWN, key.0 as usize, 0);
        let (_, mut now) = self.ends();
        // RichEdit takes a fold's two sides for one place.
        match (key, m.ctrl) {
            (VK_RIGHT, false) => if let Some(f) = self.folds.iter().find(|f| f.0 == was) { now = f.1; }
            (VK_LEFT, false) => if let Some(f) = self.folds.iter().find(|f| f.1 == was) { now = f.0; }
            _ => {}
        }
        let to = self.settled(now, was, key == VK_LEFT);
        self.ed.break_run();
        self.lit = true;
        if key == VK_A { return self.select(0, self.ed.content.text.len()); }
        self.select(if m.shift { from } else { to }, to)
    }

    /// The nearest place to `at` a caret can be, coming from `was`: past a line's tabs, and beside what a fold hides.
    fn settled(&self, at: usize, was: usize, left: bool) -> usize {
        if let Some(f) = self.folds.iter().find(|f| at > f.0 && at < f.1) { return if was <= f.0 { f.1 } else { f.0 }; }
        let c = &self.ed.content;
        let k = c.line_of(at);
        let text = c.content_start(k);
        if at >= text { return at; }
        if left && was == text && k > 0 { self.settled(c.start(k) - 1, was, false) } else { text }
    }
    /// After RichEdit moved the caret itself (a click).
    pub fn settle(&mut self) -> Result<()> {
        let (from, to) = self.ends();
        let (a, b) = (self.settled(from, from, false), self.settled(to, from, false));
        self.ed.break_run();
        if (a, b) != (from, to) { self.select(a, b)?; }
        Ok(())
    }

    pub fn message(&mut self, message: u32, w: WPARAM, l: LPARAM) -> Result<Option<LRESULT>> {
        if let Some(c) = &mut self.cell && matches!(message, WM_IME_STARTCOMPOSITION..=WM_IME_KEYLAST | WM_IME_SETCONTEXT..=WM_IME_KEYUP) {
            let out = c.view.message(message, w, l)?;
            self.put_cell()?;
            return Ok(out);
        }
        match message { WM_IME_STARTCOMPOSITION => self.composing = true, WM_IME_ENDCOMPOSITION => self.composing = false, _ => {} }
        // (It doesn't tell of everything it changes.)
        if message == WM_IME_ENDCOMPOSITION { self.shared.strayed.set(true); }
        let (how, out) = self.send(message, w.0, l.0);
        self.reconcile()?;
        Ok((how == S_OK).then_some(out))
    }

    pub fn automation(&self) -> Result<IRawElementProviderSimple> { crate::access::root(self.shared.window.get(), &self.services) }

    /// Text RichEdit put in itself is the core's to put in: taken out, then typed.
    pub fn reconcile(&mut self) -> Result<()> {
        if self.composing || !self.shared.strayed.replace(false) { return Ok(()); }
        let (now, core) = (self.text()?, self.ed.content.text.clone());
        if now == core { return Ok(()); }
        let same = now.iter().zip(&core).take_while(|(a, b)| a == b).count();
        let after = now[same..].iter().rev().zip(core[same..].iter().rev()).take_while(|(a, b)| a == b).count();
        let (typed, gone) = (now[same..now.len() - after].to_vec(), core.len() - after - same);
        let back = Change { at: same, removed: typed.len(), text: core[same..same + gone].to_vec(), marks: vec![], objects: vec![], lines: vec![] };
        self.apply(Edit { changes: vec![back], ..Default::default() })?;
        let input = if typed.is_empty() { Input::DeleteSelection } else { Input::Type { text: String::from_utf16_lossy(&typed), kinds: None } };
        let edit = self.ed.input(input, &[Span::new(same, gone)]);
        self.apply(edit)
    }

    pub fn copy(&self) -> String {
        let v = self.cell.as_ref().map_or(self, |c| &c.view);
        let s = v.selected();
        // shortcut: plain text only; Goby's own format and Markdown come with the real editor.
        String::from_utf16_lossy(&v.ed.content.text[s.location..s.location + s.length]).replace(['\n', '\u{2028}'], "\r\n")
    }

    pub fn toggle_fold(&mut self, line: usize, recursive: bool) -> Result<()> {
        let was = self.selected();
        let edit = self.ed.input(Input::ToggleFold { recursive }, &[Span::new(self.ed.content.start(line), 0)]);
        self.apply(edit)?;
        // The caret stays where it was, unless that's hidden now.
        let end = self.ed.content.end(line);
        let hidden = self.folds.iter().any(|f| was.location + was.length > f.0 && was.location < f.1);
        if hidden { self.select(end, end) } else { self.select(was.location, was.location + was.length) }
    }
    pub fn is_hidden(&self, line: usize) -> bool { self.folds.iter().any(|f| self.ed.content.start(line) > f.0 && self.ed.content.end(line) <= f.1) }

    // MARK: A table's cell

    pub fn editing(&mut self) -> Option<&mut View> { self.cell.as_mut().map(|c| &mut *c.view) }
    pub fn edit_cell(&mut self, at: usize, row: usize, column: usize) -> Result<()> {
        self.cell = None;
        let Some(ed) = self.ed.cell_editor(at, row, column) else { return Ok(()) };
        self.ed.break_run();
        let end = ed.content.text.len();
        let mut view = View::make(ed, None, self.gfx.clone(), self.look, self.scale, self.shared.window.get(), RECT { right: 100, bottom: 40, ..Default::default() }, true)?;
        view.focus(self.focused)?;
        view.select(end, end)?;
        self.cell = Some(Cell { at, row, column, view: Box::new(view) });
        self.place_cell()
    }
    pub fn leave_cell(&mut self) -> Result<()> {
        if let Some(c) = self.cell.take() { self.ed.break_run(); self.select(c.at + 1, c.at + 1)?; }
        self.focus(self.focused)
    }
    /// The cell's text changed: into the note with it.
    fn put_cell(&mut self) -> Result<()> {
        let Some(c) = &self.cell else { return Ok(()) };
        let (at, op) = (c.at, TableOp::SetCell { row: c.row, column: c.column, cell: c.view.ed.content.to_note() });
        let edit = self.ed.input(Input::Table { at, op }, &[Span::new(at, 0)]);
        self.apply(edit)?;
        self.place_cell()
    }
    /// The note changed under the cell being edited (undo): what's in it now.
    fn show_cell(&mut self) -> Result<()> {
        let Some(c) = &mut self.cell else { return Ok(()) };
        let Some(ed) = self.ed.cell_editor(c.at, c.row, c.column) else { return self.leave_cell() };
        c.view.ed = ed;
        c.view.reload()?;
        self.place_cell()
    }
    fn cell_key(&mut self, key: VIRTUAL_KEY, m: &Mods) -> Result<bool> {
        let Some(c) = &self.cell else { return Ok(false) };
        if key == VK_ESCAPE { self.leave_cell()?; return Ok(true); }
        if key != VK_TAB || m.ctrl || m.alt { return Ok(false); }
        let Some(t) = self.ed.table(c.at) else { return Ok(false) };
        let next = (c.row * t.columns() + c.column) as isize + if m.shift { -1 } else { 1 };
        if next >= 0 && (next as usize) < t.rows() * t.columns() { self.edit_cell(c.at, next as usize / t.columns(), next as usize % t.columns())?; }
        Ok(true)
    }
    fn place_cell(&mut self) -> Result<()> {
        let Some(c) = &self.cell else { return Ok(()) };
        let (Some(d), Some((x, y))) = (self.tables.get(&c.at), self.corner(c.at)) else { return Ok(()) };
        let r = d.cell(c.row, c.column);
        let s = self.scale;
        let area = RECT { left: px(x + r.left + PAD.0, s), top: px(y + r.top + PAD.1, s), right: px(x + r.right - PAD.0, s) + 1, bottom: px(y + r.bottom, s) };
        self.cell.as_mut().unwrap().view.place(area)
    }
    fn focus(&mut self, on: bool) -> Result<()> {
        self.send(if on { WM_SETFOCUS } else { WM_KILLFOCUS }, 0, 0);
        self.focused = on;
        Ok(())
    }
    /// Only to be looked at: nothing to fold, and no scrollbar.
    pub fn for_show(&mut self) { self.foldable.clear(); self.is_cell = true; }
    pub fn focus_all(&mut self, on: bool) -> Result<()> {
        self.focused = on;
        if let Some(c) = &mut self.cell { return c.view.focus(on); }
        self.focus(on)
    }

    // MARK: Places

    /// Where `at` is, in points: its left, and its line's baseline.
    pub fn point(&self, at: usize) -> Option<(f32, f32)> {
        let (mut x, mut y) = (0, 0);
        let how = tomConstants(tomStart.0 | tomClientCoord.0 | tomAllowOffClient.0 | TA_BASELINE.0 as i32);
        unsafe { self.range(at, at).ok()?.GetPoint(how, &mut x, &mut y).ok()?; }
        Some((x as f32 / self.scale, y as f32 / self.scale))
    }
    fn top(&self, at: usize) -> Option<f32> {
        let (mut x, mut y) = (0, 0);
        unsafe { self.range(at, at).ok()?.GetPoint(tomConstants(tomStart.0 | tomClientCoord.0 | tomAllowOffClient.0), &mut x, &mut y).ok()?; }
        Some(y as f32 / self.scale)
    }
    /// The top left of the object at `at`'s picture. (A table's has 4 points above and below it.)
    fn corner(&self, at: usize) -> Option<(f32, f32)> {
        let (x, y) = self.point(at)?;
        let h = self.sizes.get(&at)?.1 as f32;
        Some((x, if self.tables.contains_key(&at) { y - h + 4.0 } else { y }))
    }
    /// The character at a point, in points.
    fn character(&self, x: f32, y: f32) -> usize {
        let p = POINTL { x: px(x, self.scale), y: px(y, self.scale) };
        (self.send(EM_CHARFROMPOS, 0, &p as *const _ as isize).1.0.max(0) as usize).min(self.ed.content.text.len())
    }
    fn bounds(&self) -> D2D_RECT_F {
        let (a, s) = (self.shared.area.get(), self.scale);
        rect(a.left as f32 / s, a.top as f32 / s, a.right as f32 / s, a.bottom as f32 / s)
    }
    fn chip(&self, _at: usize, label: &str) -> Result<(windows::Win32::Graphics::DirectWrite::IDWriteTextLayout, f32, f32, f32)> {
        let room = (self.bounds().right - self.bounds().left - 20.0).max(20.0);
        let t = self.gfx.text(&label.encode_utf16().collect::<Vec<_>>(), self.look.size, false, 1e6)?;
        let (w, h, ascent) = measure(&t);
        if w > room { unsafe {
            use windows::Win32::Graphics::DirectWrite::*;
            t.SetMaxWidth(room)?;
            t.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            t.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() }, &self.gfx.write.CreateEllipsisTrimmingSign(&t)?)?;
        } }
        Ok((t, w.min(room).ceil() + 14.0, h, ascent))
    }
    /// What's scrolled past, everything there is, and what shows, in points.
    fn scrolled(&self) -> (f32, f32, f32) {
        let (mut all, mut at, mut page) = (0, 0, 0);
        unsafe { let _ = self.services.TxGetVScroll(std::ptr::null_mut(), &mut all, &mut at, &mut page, std::ptr::null_mut()); }
        (at as f32 / self.scale, all as f32 / self.scale, page as f32 / self.scale)
    }

    /// A press at a point: true when it was Goby's (a chevron, a ⋯ or a table).
    pub fn press(&mut self, x: f32, y: f32, all: bool) -> Result<bool> {
        let k = self.ed.content.line_of(self.character(self.bounds().left.max(x), y));
        let dots = |v: &View| v.folds.iter().find(|f| v.ed.content.line_of(f.0) == k).and_then(|f| v.point(f.0)).is_some_and(|(left, _)| x >= left && x < left + DOTS);
        if self.foldable.contains(&k) && (x < self.bounds().left || dots(self)) { self.toggle_fold(k, all)?; return Ok(true); }
        let hit = self.tables.iter().find_map(|(at, d)| { let (l, t) = self.corner(*at)?; Some((*at, d.hit(x - l, y - t)?)) });
        if let Some((at, (row, column))) = hit {
            if self.cell.as_ref().is_none_or(|c| (c.at, c.row, c.column) != (at, row, column)) { self.edit_cell(at, row, column)?; }
            let v = self.editing().unwrap();
            let to = v.character(x, y);
            v.select(to, to)?;
            return Ok(true);
        }
        if self.cell.is_some() { self.leave_cell()?; }
        Ok(false)
    }

    // MARK: Drawing

    pub fn draw(&mut self, to: &ID2D1RenderTarget) -> Result<()> {
        self.place_cell()?;
        let pen = Pen::new(to, self.scale)?;
        let c = &self.ed.content;
        let b = self.bounds();
        let (ink, faint, size) = (self.look.ink(), self.look.faint(), self.look.size);
        // The lines on screen, each with where its text starts.
        let mut lines = vec![];
        let mut k = c.line_of(self.character(b.left, b.top + 1.0));
        while k < c.line_count() {
            if let Some(f) = self.folds.iter().find(|f| c.start(k) > f.0 && c.start(k) <= f.1) { k = c.line_of(f.1) + 1; continue; }
            let Some((x, y)) = self.point(c.content_start(k)) else { break };
            if y - 2.0 * size > b.bottom { break; }
            lines.push((k, x, y));
            k += 1;
        }
        pen.points(true);
        unsafe { to.PushAxisAlignedClip(&rect(b.left - MARGIN, b.top, b.right + 14.0, b.bottom), D2D1_ANTIALIAS_MODE_ALIASED); }
        for (k, x, _) in lines.iter().filter(|l| c.lines[l.0].name() == "quote") {
            let bottom = if k + 1 < c.line_count() { self.top(c.start(k + 1)) } else { self.point(c.end(*k)).map(|p| p.1 + size * 0.4) };
            if let (Some(top), Some(bottom)) = (self.top(c.content_start(*k)), bottom) { pen.fill(rect(x - MARKER / 2.0 - 1.5, top, x - MARKER / 2.0 + 1.5, bottom), faint); }
        }
        pen.points(false);
        crate::host::draw(&self.services, to, self.shared.area.get())?;
        pen.points(true);
        for &(k, x, y) in &lines {
            let mid = (x - MARKER / 2.0 - 1.0, y - size * 0.27);
            match c.lines[k].name() {
                "bullet" => pen.dot(mid.0, mid.1, 2.6, ink, true),
                "checklist" => {
                    let done = self.runs(k)[0].2.faint;
                    if done { pen.dot(mid.0, mid.1, 6.5, faint, true); }
                    pen.dot(mid.0, mid.1, 6.5, if done { faint } else { ink }, false);
                }
                "numbered" => {
                    let t = self.gfx.text(&self.labels.get(&k).map(|l| l.encode_utf16().collect::<Vec<_>>()).unwrap_or_default(), size, false, 1e6)?;
                    let (w, _, ascent) = measure(&t);
                    pen.text(&t, x - 6.0 - w, y - ascent, ink);
                }
                _ => {}
            }
            let folded = self.folds.iter().find(|f| c.line_of(f.0) == k);
            if self.foldable.contains(&k) && !self.is_cell {
                let (l, m) = (b.left - MARGIN / 2.0, y - self.look.at(c.lines[k].heading()) * 0.27);
                let shape = if folded.is_some() { [(l - 2.0, m - 4.0), (l + 2.0, m), (l - 2.0, m + 4.0)] } else { [(l - 4.0, m - 2.0), (l, m + 2.0), (l + 4.0, m - 2.0)] };
                pen.line(&shape, faint, 1.2);
            }
            if let Some((x, y)) = folded.and_then(|f| self.point(f.0)) {
                let m = y - self.look.at(c.lines[k].heading()) * 0.27;
                pen.pill(rect(x + 5.0, m - 6.0, x + 27.0, m + 6.0), self.look.chip(""));
                for n in 0..3 { pen.dot(x + 11.0 + 5.0 * n as f32, m, 1.4, faint, true); }
            }
            for (at, o) in c.objects.range(c.start(k)..=c.end(k)) {
                let Some((x, y)) = self.point(*at) else { continue };
                if let Some(d) = self.tables.get(at) {
                    let editing = self.cell.as_ref().filter(|e| e.at == *at).map(|e| (e.row, e.column));
                    if let Some((x, y)) = self.corner(*at) { d.draw(&pen, x, y, editing); }
                } else {
                    let (t, w, h, ascent) = self.chip(*at, &label(o, self.widgets.get(at)))?;
                    pen.pill(rect(x + 1.0, y - ascent + 0.5, x + w - 1.0, y - ascent + h - 0.5), self.look.chip(&o.list));
                    pen.text(&t, x + 7.0, y - ascent, ink);
                }
            }
        }
        if self.focused && self.lit && self.cell.is_none() && self.selected().length == 0 {
            let (x, y, h) = self.shared.caret.get();
            let after = self.folds.iter().any(|f| f.1 == self.selected().location);
            let (x, y, h) = (x as f32 / self.scale + if after { DOTS } else { 0.0 }, y as f32 / self.scale, h as f32 / self.scale);
            pen.fill(rect(x, y, x + 1.2, y + h), ink);
        }
        if !self.is_cell {
            let (at, all, page) = self.scrolled();
            if all > page && page > 0.0 {
                let h = b.bottom - b.top;
                pen.fill(rect(b.right + 9.0, b.top + h * at / all, b.right + 11.0, b.top + h * (at + page) / all), faint);
            }
        }
        unsafe { to.PopAxisAlignedClip(); }
        pen.points(false);
        let lit = self.lit;
        if let Some(c) = &mut self.cell { c.view.lit = lit; c.view.draw(to)?; }
        Ok(())
    }
}

/// Whether the character there is drawn as an emoji: one that always is (Unicode's `Emoji_Presentation`), or is asked to be
/// (by U+FE0F after it), or is part of one.
fn is_emoji(text: &[u16], at: usize) -> bool {
    const ALWAYS: [(u16, u16); 38] = [
        (0x231A, 0x231B), (0x23E9, 0x23EC), (0x23F0, 0x23F0), (0x23F3, 0x23F3), (0x25FD, 0x25FE), (0x2614, 0x2615), (0x2648, 0x2653), (0x267F, 0x267F), (0x2693, 0x2693), (0x26A1, 0x26A1),
        (0x26AA, 0x26AB), (0x26BD, 0x26BE), (0x26C4, 0x26C5), (0x26CE, 0x26CE), (0x26D4, 0x26D4), (0x26EA, 0x26EA), (0x26F2, 0x26F3), (0x26F5, 0x26F5), (0x26FA, 0x26FA), (0x26FD, 0x26FD),
        (0x2705, 0x2705), (0x270A, 0x270B), (0x2728, 0x2728), (0x274C, 0x274C), (0x274E, 0x274E), (0x2753, 0x2755), (0x2757, 0x2757), (0x2795, 0x2797), (0x27B0, 0x27B0), (0x27BF, 0x27BF),
        (0x2B1B, 0x2B1C), (0x2B50, 0x2B50), (0x2B55, 0x2B55), (0x200D, 0x200D), (0x20E3, 0x20E3), (0xFE0F, 0xFE0F),
        // The first halves of U+1F000 to U+1FBFF, and of flags' tags.
        (0xD83C, 0xD83E), (0xDB40, 0xDB40),
    ];
    let Some(&c) = text.get(at) else { return false };
    if (0xDC00..0xE000).contains(&c) { return at > 0 && matches!(text[at - 1], 0xD83C..=0xD83E | 0xDB40); }
    ALWAYS.iter().any(|r| (r.0..=r.1).contains(&c)) || text.get(at + 1) == Some(&0xFE0F)
}

pub fn left((tabs, marker, _): Place) -> f32 { tabs as f32 * INDENT + if marker { MARKER } else { 0.0 } }
