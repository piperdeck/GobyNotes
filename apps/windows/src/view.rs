//! A note's text, edited through the core. The core owns the note: this view sends it what the person typed or pressed,
//! with the selection, and puts the changes it gives back into RichEdit. Text RichEdit changes by itself (what an input
//! method composes) is taken back out and sent through the core like the rest.
//!
//! RichEdit's text is the core's, character for character: `\r` for `\n`, `\v` for a line break in a line, and a picture
//! (a U+FFFC of its own) for an object, clear and the size of what Goby draws there.
use crate::code::Code;
use crate::syntax::Kind;
use crate::draw::*;
use crate::host::{Shared, services};
use crate::links;
use crate::list::List;
use crate::stamps;
use crate::pointer::{Ends, Press, span};
use crate::cells::{Cell, Chosen};
use crate::checklist::{Checklist, is_checklist};
use crate::table::{Drawn, Hit};
use goby_core::editor::paste_widget::CopiedItem;
use goby_core::editor::content::{Change, LINE_BREAK, NEWLINE, Placed};
use goby_core::editor::ffi::{Bound, structure};
use goby_core::open_note::{NumberedItem, TocEntry, WidgetDisplay, WidgetHighlight, WidgetTableHighlight};
use goby_core::editor::{CellCursor, Copied, Edit, Editor, Input, Settings};
use goby_core::parse::{Span, code_parser::inline_spans};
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
pub struct Face { pub level: usize, pub bold: bool, pub italic: bool, pub strike: bool, pub faint: bool, pub back: Option<Rgb>, pub hidden: bool, pub code: bool, /** What it is in the code it's in. */ pub part: Option<Kind> }

/// A line's indent: its tabs, whether it has a marker, whether there's room above it, and whether it's code.
type Place = (usize, bool, bool, bool);

/// What a line of math comes to, drawn after it, and the room it's given there.
#[derive(Clone, PartialEq, Debug)]
pub struct Answer { pub text: String, room: i32 }

pub struct View {
    // In this order: they're let go of from the top, and RichEdit crashes if what's its own outlives it.
    pub(crate) cell: Option<Cell>,
    /// Checklist widgets, by where each is; and the one whose list the keyboard's in.
    pub(crate) checklists: BTreeMap<usize, Checklist>,
    pub(crate) inside: Option<usize>,
    /// Those to put back in while a change is applied, where they are after it, and what `inside` is then (none: what it was).
    pub(crate) held: Option<(Vec<(usize, Checklist)>, Option<Option<usize>>)>,
    selection: ITextSelection2,
    faces: HashMap<Face, ITextFont>,
    places: HashMap<(Place, i32), ITextPara>,
    pub doc: ITextDocument2,
    services: ITextServices2,
    _host: ITextHost2,
    pub shared: Rc<Shared>,
    pub ed: Editor,
    bound: Option<Bound>,
    pub(crate) gfx: Rc<Gfx>,
    pub look: Look,
    pub scale: f32,
    /// How much of `scale` RichEdit doesn't get from the screen's own. It scales text by it, but not indents.
    zoom: f32,
    /// A table's cell, or a checklist's list or Done: no chevrons, scrollbar or tables of its own.
    pub(crate) is_cell: bool,
    /// A checklist's list, whose inputs wait here for the note's view to do.
    pub(crate) is_list: bool,
    pub(crate) wanted: Vec<Input>,
    /// A checklist's Done: each line's in the whole list, and whether it's only there for those nested under it.
    pub(crate) rows: Vec<(usize, bool)>,
    /// The note's top and bottom, in points, past which none of a list shows.
    pub(crate) within: Option<(f32, f32)>,
    pub focused: bool,
    /// The caret's in the on half of its blink.
    pub lit: bool,
    composing: bool,
    /// The change being put in is beside an emoji, or in place of one.
    by_emoji: bool,
    /// Code blocks, and what's in them.
    pub(crate) code: Code,
    /// The size of the picture on each object.
    pub(crate) sizes: BTreeMap<usize, (i32, i32)>,
    /// What each fold hides: from the end of its line to the end of the last line in it.
    pub folds: Vec<(usize, usize)>,
    pub foldable: BTreeSet<usize>,
    pub numbers: HashMap<usize, NumberedItem>,
    pub headings: Vec<TocEntry>,
    pub reader: crate::reader::Reader,
    /// Where the headings stuck at the top ended, when it was last drawn.
    pub(crate) stuck_to: std::cell::Cell<f32>,
    /// Where what's being dragged over it would go.
    pub dropping: Option<crate::drag::Place>,
    /// The numbers sums add up, and the sum the pointer's on.
    pub found: crate::find::Found,
    pub(crate) summed: Vec<WidgetHighlight>, pub(crate) summed_inside: Vec<WidgetTableHighlight>, pub(crate) over_sum: Option<usize>,
    /// The chip or line a form was opened about.
    pub asked: Option<usize>,
    /// An image being cropped, and one being made another width: where it is, and how wide it is now.
    pub(crate) cropping: Option<crate::image_view::Cropping>, pub(crate) sizing: Option<(usize, f32)>,
    pub(crate) widgets: HashMap<usize, WidgetDisplay>,
    pub tables: BTreeMap<usize, Drawn>,
    /// A table's cells that are selected, and what in one the right button went down on.
    pub chosen: Option<Chosen>,
    pub(crate) menu_for: Option<(usize, Hit)>,
    /// The cursors but for RichEdit's own, which is the main one; and the column each keeps to, going up and down.
    pub(crate) extra: Vec<Ends>,
    pub(crate) goals: Vec<f32>,
    /// Someone else's note that this person can only look at (specs/features/sharing.md, "Receiving one").
    pub read_only: bool,
    /// Who else is in the note, and where (`peers.rs`).
    pub others: Vec<crate::peers::Other>,
    pub(crate) press: Press,
    /// The line under the pointer whose ✕ shows (in a checklist widget's Done).
    pub(crate) hovered: Option<usize>,
    /// Math's answers, by the character each is drawn after, its numbers and names, and the answer that's selected.
    pub answers: BTreeMap<usize, Answer>,
    pub(crate) terms: Vec<Span>,
    pub answer_chosen: Option<usize>,
    pub list: List,
    /// For the window to do, and to have a screen reader say.
    pub ask: Option<crate::window::Ask>,
    pub say: Option<String>,
}

fn px(v: f32, scale: f32) -> i32 { (v * scale).round() as i32 }
/// Goby's points (1/96 inch) in RichEdit's (1/72).
fn pt(v: f32) -> f32 { v * 0.75 }
fn himetric(v: i32) -> i32 { (v as f32 * 2540.0 / 96.0).round() as i32 }

/// The kind of highlight the highlighter makes: the color picked last.
pub fn highlighter() -> String { format!("highlight-{}", crate::prefs::text("highlightColor")) }

impl View {
    pub fn new(ed: Editor, bound: Option<Bound>, gfx: Rc<Gfx>, look: Look, scale: f32, window: HWND, area: RECT) -> Result<View> { View::make(ed, bound, gfx, look, scale, window, area, false) }

    #[allow(clippy::too_many_arguments)]
    fn make(ed: Editor, bound: Option<Bound>, gfx: Rc<Gfx>, look: Look, scale: f32, window: HWND, area: RECT, is_cell: bool) -> Result<View> {
        let shared = Rc::new(Shared::new(look.size, look.ink(), look.face, false));
        shared.window.set(window);
        shared.area.set(area);
        let (services, host) = services(shared.clone())?;
        let doc: ITextDocument2 = services.cast()?;
        // (Both before asking for the selection: it has none until then, and crashes.)
        unsafe { services.OnTxInPlaceActivate(&mut { area })?; services.OnTxUIActivate()?; }
        let selection = unsafe { doc.GetSelection2()? };
        let mut v = View {
            services, _host: host, shared, doc, selection, ed, bound, gfx, look, scale, zoom: 1.0, is_cell, is_list: false, wanted: vec![], rows: vec![], within: None, focused: false, lit: true, composing: false, by_emoji: false,
            code: Code::default(), faces: HashMap::new(), places: HashMap::new(), sizes: BTreeMap::new(), folds: vec![], foldable: BTreeSet::new(),
            numbers: HashMap::new(), found: Default::default(), headings: vec![], reader: Default::default(), stuck_to: Default::default(), dropping: None, summed: vec![], summed_inside: vec![], over_sum: None, asked: None, cropping: None, sizing: None, widgets: HashMap::new(), tables: BTreeMap::new(), chosen: None, menu_for: None, cell: None, checklists: BTreeMap::new(), inside: None, held: None,
            extra: vec![], goals: vec![], read_only: false, others: vec![], press: Press::None, hovered: None, answers: BTreeMap::new(), terms: vec![], answer_chosen: None, list: List::default(), ask: None, say: None,
        };
        v.send(EM_SETUNDOLIMIT, 0, 0);
        v.send(EM_SETTYPOGRAPHYOPTIONS, TO_DISPLAYFONTCOLOR, TO_DISPLAYFONTCOLOR as isize);
        v.send(EM_SETEVENTMASK, 0, ENM_CHANGE as isize);
        v.zoom = crate::host::zoom(&v.services, scale);
        v.reload()?;
        Ok(v)
    }

    pub fn send(&self, message: u32, w: usize, l: isize) -> (bool, LRESULT) { crate::host::send(&self.services, message, w, l) }

    pub(crate) fn range(&self, a: usize, b: usize) -> Result<ITextRange2> { unsafe { self.doc.Range2(a as i32, b as i32) } }

    /// RichEdit's text, as the core has it. (RichEdit ends with a `\r` of its own.)
    pub fn text(&self) -> Result<Vec<u16>> {
        let mut t = unsafe { self.range(0, i32::MAX as usize)?.GetText2(0)? }.to_vec();
        t.pop();
        for c in &mut t { *c = match *c { 0x0D => NEWLINE, 0x0B => LINE_BREAK, c => c }; }
        Ok(t)
    }

    // MARK: Applying changes

    /// Everything again from the core.
    pub(crate) fn reload(&mut self) -> Result<()> {
        let was = self.selected();
        self.sizes.clear();
        self.folds.clear();
        self.tables.clear();
        self.answers.clear();
        self.faces.clear();
        self.places.clear();
        self.shared.ink.set(bgr(self.look.ink()));
        self.shared.selected.set(bgr(self.look.selected()));
        let had = self.text()?.len();
        self.held = Some((std::mem::take(&mut self.checklists).into_iter().collect(), Some(self.inside)));
        let whole = Change { at: 0, removed: had, text: self.ed.content.text.clone(), marks: vec![], objects: vec![], lines: vec![] };
        self.apply(Edit { changes: vec![whole], selection: vec![was], ..Default::default() })
    }

    pub(crate) fn changing(&mut self, changes: &[Change]) -> Result<()> {
        self.shared.applying.set(true);
        unsafe { let _ = self.doc.Freeze(); }
        let done = self.put_in(changes);
        unsafe { let _ = self.doc.Unfreeze(); }
        self.shared.applying.set(false);
        self.shared.strayed.set(false);
        done
    }

    fn apply(&mut self, edit: Edit) -> Result<()> {
        for (_, o) in edit.changes.iter().flat_map(|c| &c.objects) { if o.list == "links" { links::look_up(&o.json, self.shared.window.get()); } }
        self.apply_and(edit, true)
    }
    pub(crate) fn apply_and(&mut self, edit: Edit, scroll: bool) -> Result<()> {
        if let Some(b) = &self.bound { b.write(&mut self.ed); }
        if !edit.effects.is_empty() { unsafe { let _ = MessageBeep(MB_OK); } }
        if !edit.changes.is_empty() {
            self.changing(&edit.changes)?;
            self.extra = self.extra.iter().map(|c| edit.changes.iter().fold(*c, |c, e| (e.map(c.0), e.map(c.1)))).collect();
            // (The note changed under an image being cropped, or sized: that's given up.)
            (self.cropping, self.sizing) = (None, None);
            for r in self.others.iter_mut().flat_map(|o| &mut o.ranges) { *r = edit.changes.iter().fold(*r, |c, e| (e.map(c.0), e.map(c.1))); }
        }
        if !edit.selection.is_empty() {
            let all: Vec<Ends> = edit.selection.iter().map(|s| (s.location, s.location + s.length)).collect();
            // (RichEdit would scroll to the bottom of a checklist, which scrolls itself to the caret in it.)
            let was = self.beside_checklist(all[0].1).map(|_| self.scroll_at());
            // (Not only when it's elsewhere: RichEdit's may have been left anywhere in what changed.)
            self.select(all[0].0, all[0].1)?;
            self.set_cursors(&all)?;
            match was { Some(was) => self.scroll_to(was), None => if scroll { self.show_caret(); } }
            self.settle_beside()?;
        }
        if !edit.changes.is_empty() { self.find_again(); }
        self.goals.clear();
        self.list.picking = None;
        self.update_list();
        self.lit = true;
        if !self.shared.window.get().is_invalid() { unsafe { let _ = InvalidateRect(Some(self.shared.window.get()), None, false); } }
        Ok(())
    }

    fn put_in(&mut self, changes: &[Change]) -> Result<()> {
        // What was touched, where it is once every change is in.
        let mut touched: Vec<(usize, usize)> = vec![];
        self.by_emoji = false;
        for c in changes {
            // (Only what's beside an emoji, or where one was, can have taken its font; asking RichEdit about every line is slow.)
            let around = unsafe { self.range(c.at.saturating_sub(2), c.at + c.removed + 2)?.GetText()? };
            self.by_emoji |= [&*around, &c.text[..]].iter().any(|t| (0..t.len()).any(|at| is_emoji(t, at)));
            let text: Vec<u16> = c.text.iter().map(|c| match *c { NEWLINE => 0x0D, LINE_BREAK => 0x0B, c => c }).collect();
            unsafe { self.range(c.at, c.at + c.removed)?.SetText2(0, &BSTR::from_wide(&text))?; }
            for t in &mut touched { *t = (c.map(t.0), c.map(t.1)); }
            touched.push((c.at, c.at + c.text.len()));
            let gone = |at: usize| at >= c.at && at < c.at + c.removed;
            self.sizes = std::mem::take(&mut self.sizes).into_iter().filter(|(at, _)| !gone(*at)).map(|(at, s)| (c.map(at), s)).collect();
            self.answers = std::mem::take(&mut self.answers).into_iter().filter(|(at, _)| !gone(*at)).map(|(at, a)| (c.map(at), a)).collect();
            for f in &mut self.folds { *f = (c.map(f.0), c.map(f.1)); }
            self.code.follow(c);
            // (A table with a change in it is put in place of itself.)
            let table = |at: usize| if !gone(at) { Some(c.map(at)) } else { c.objects.iter().any(|(o, p)| c.at + o == at && p.list == "tables").then_some(at) };
            self.tables = std::mem::take(&mut self.tables).into_iter().filter_map(|(at, d)| Some((table(at)?, d))).collect();
            self.cell = self.cell.take().and_then(|mut cell| { cell.at = table(cell.at)?; Some(cell) });
            self.chosen = self.chosen.and_then(|s| Some(Chosen { at: table(s.at)?, ..s }));
            self.asked = self.asked.and_then(|at| if !gone(at) { Some(c.map(at)) } else { c.objects.iter().any(|(o, _)| c.at + o == at).then_some(at) });
            let list = |at: usize| if !gone(at) { Some(c.map(at)) } else { c.objects.iter().any(|(o, p)| c.at + o == at && is_checklist(p)).then_some(at) };
            self.checklists = std::mem::take(&mut self.checklists).into_iter().filter_map(|(at, l)| Some((list(at)?, l))).collect();
            self.inside = self.inside.and_then(list);
        }
        if let Some((lists, inside)) = self.held.take() { self.checklists.extend(lists); if let Some(inside) = inside { self.inside = inside; } }
        let c = &self.ed.content;
        let mut dirty: BTreeSet<usize> = touched.iter().flat_map(|(a, b)| c.line_of(*a)..=c.line_of(*b)).collect();

        let now = structure(&self.ed, &|o| label(o, None));
        // (Nothing in a checklist folds.)
        self.foldable = if self.is_cell { BTreeSet::new() } else { now.foldable.iter().map(|at| c.line_of(*at as usize)).collect() };
        self.numbers = now.numbers.into_iter().map(|n| (c.line_of(n.location as usize), n)).collect();
        (self.headings, self.summed, self.summed_inside, self.over_sum) = (now.headings, now.summed, now.summed_inside, None);
        // (The core lists them for a contents widget; the margin's list is there without one.)
        if self.headings.is_empty() && !self.is_cell {
            self.headings = goby_core::editor::headings::headings(c, &|o| Some(label(o, None))).into_iter()
                .map(|h| goby_core::open_note::TocEntry { level: h.level as u32, text: h.text, location: h.location as u32 }).collect();
        }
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

        dirty.extend(self.find_code());
        let c = &self.ed.content;

        // A line keeps room at its right for its answer, so it wraps before it.
        let math = self.ed.math();
        self.terms = math.terms.iter().map(|t| t.range).collect();
        let most = (self.bounds().right - self.bounds().left) / 2.0;
        let mut answers = BTreeMap::new();
        for a in math.answers {
            let t = self.gfx.text(&a.text.encode_utf16().collect::<Vec<_>>(), self.look.face, self.look.at(c.lines[c.line_of(a.location)].heading()), false, 1e6)?;
            answers.insert(a.location, Answer { text: a.text, room: (measure(&t).0 + 16.0).min(most).ceil() as i32 });
        }
        let room = |of: &BTreeMap<usize, Answer>, at: &usize| of.get(at).map(|a| a.room);
        dirty.extend(self.answers.keys().chain(answers.keys()).filter(|at| room(&self.answers, at) != room(&answers, at)).map(|at| c.line_of(*at)));
        self.answers = answers;
        self.answer_chosen = None;
        self.hovered = None;

        // The room for each object that's new or another size.
        self.tables.retain(|at, _| c.objects.get(at).is_some_and(|o| o.list == "tables"));
        self.checklists.retain(|at, _| c.objects.get(at).is_some_and(is_checklist));
        self.inside = self.inside.filter(|at| self.checklists.contains_key(at));
        for at in c.objects.keys().copied().collect::<Vec<_>>() {
            let (w, h, ascent) = match self.ed.table(at) {
                Some(t) => {
                    if self.tables.get(&at).is_none_or(|d| d.table != t || d.look != self.look || d.stale) { let d = Drawn::new(&self.gfx, self.look, t, self.tables.get(&at))?; self.tables.insert(at, d); }
                    // (A little under, so it always fits on its line.)
                    let (b, page) = (self.bounds(), self.page());
                    let (w, h) = self.tables.get_mut(&at).unwrap().fit((page.right - page.left - 8.0).max(60.0));
                    // (One wider than the column is drawn over the margins.)
                    (w.min((b.right - b.left - 8.0).max(60.0)), h, h)
                }
                None if is_checklist(&self.ed.content.objects[&at]) => { let (w, h) = self.fit_checklist(at)?; (w, h, h) }
                None if self.is_image_at(at) => { let (w, h) = self.fit_image(at); (w, h, h) }
                None => { let (_, w, h, ascent) = self.chip(at)?; (w, h, ascent) }
            };
            let size = (w.ceil() as i32, h.ceil() as i32);
            if self.sizes.get(&at) == Some(&size) { continue; }
            let label = self.label(at);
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

    pub fn is_checked(&self, k: usize) -> bool {
        let l = &self.ed.content.lines[k];
        l.is_checkbox() && l.style.as_ref().and_then(|s| s.get("checked")).and_then(|v| v.as_bool()) == Some(true)
    }
    /// The looks of line `k`'s runs, in order, up to the start of the next line.
    pub fn runs(&self, k: usize) -> Vec<(usize, usize, Face)> {
        let c = &self.ed.content;
        let (start, text, next) = (c.start(k), c.content_start(k), c.end(k) + 1);
        let done = self.is_checked(k) || !self.rows.is_empty();
        let block = self.code.block(k);
        let plain = Face { level: c.lines[k].heading(), bold: c.lines[k].heading() > 0, faint: done || block.is_some_and(|b| b.0 == k || b.1 == k), code: block.is_some(), ..Default::default() };
        let mut cuts = BTreeSet::from([start, text, next]);
        let inline = if block.is_some() { vec![] } else { inline_spans(&c.text, Span::new(text, c.end(k) - text)) };
        for s in &inline { cuts.extend([s.location, s.location + s.length]); }
        let parts = self.code.parts(start, next);
        for p in parts { cuts.extend([p.0.max(start), p.1.min(next)]); }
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
            let mut f = Face { hidden: w[0] < text, code: plain.code || inline.iter().any(|s| s.location <= w[0] && s.location + s.length >= w[1]), part: parts.iter().find(|p| p.0 <= w[0] && p.1 >= w[1]).map(|p| p.2), ..plain };
            for (kind, ..) in found.iter().filter(|(_, a, b)| *a <= w[0] && *b >= w[1]) {
                match kind.as_str() { "bold" => f.bold = true, "italic" => f.italic = true, "strikethrough" => f.strike = true, _ => f.back = self.look.highlight(kind) }
            }
            (w[0], w[1], f)
        }).collect()
    }

    fn style(&mut self, k: usize) -> Result<()> {
        let c = &self.ed.content;
        let place = self.place_of(k);
        let (start, end) = (c.start(k), c.end(k) + 1);
        let room = self.answers.range(start..end).next().map_or(0, |a| a.1.room);
        let runs = self.runs(k);
        // (`SetPara2` and `SetFont2` aren't implemented in Windows' own RichEdit.)
        unsafe {
            let whole = self.range(start, end)?;
            if !self.places.contains_key(&(place, room)) {
                let p = whole.GetPara()?.GetDuplicate()?;
                p.SetIndents(0.0, pt(self.left(place)) * self.zoom, pt(room as f32) * self.zoom)?;
                p.SetSpaceBefore(if place.2 { pt(6.0) } else { 0.0 })?;
                if place.3 { let tab = pt(self.tab()) * self.zoom; for n in 1..=24 { p.AddTab(tab * n as f32, 0, 0)?; } }
                self.places.insert((place, room), p);
            }
            whole.SetPara(&self.places[&(place, room)])?;
            for &(a, b, face) in &runs {
                if !self.faces.contains_key(&face) {
                    let f = whole.GetFont()?.GetDuplicate()?;
                    // Only what's set here is put on the text: its font stays, which RichEdit picks for each script.
                    f.Reset(tomUndefined)?;
                    f.SetSize(pt(self.look.at(face.level)))?;
                    f.SetBold(if face.bold { ON } else { OFF })?;
                    f.SetItalic(if face.italic { ON } else { OFF })?;
                    f.SetStrikeThrough(if face.strike { ON } else { OFF })?;
                    f.SetHidden(if face.hidden { ON } else { OFF })?;
                    f.SetForeColor(bgr(if face.faint { self.look.faint() } else { face.part.map_or(self.look.ink(), |p| self.look.code(p)) }) as i32)?;
                    f.SetBackColor(face.back.map_or(tomAutoColor.0, |c| bgr(c) as i32))?;
                    self.faces.insert(face, f);
                }
                self.range(a, b)?.SetFont(&self.faces[&face])?;
            }
        }
        self.style_emoji(start, end)?;
        self.style_code(&runs)
    }

    /// RichEdit gives most emoji a font without colours. And what's typed after one would take its font, so that goes back.
    fn style_emoji(&self, start: usize, end: usize) -> Result<()> {
        const EMOJI: &str = "Segoe UI Emoji";
        let text = &self.ed.content.text;
        let mut at = start;
        while at < end {
            if at >= text.len() && !self.by_emoji { break; }
            let is_emoji = |at: usize| at < text.len() && is_emoji(text, at);
            let on = is_emoji(at);
            let mut to = at + 1;
            while to < end && is_emoji(to) == on { to += 1; }
            unsafe {
                if on { let f = self.range(at, to)?.GetFont()?; if f.GetName()? != EMOJI { f.SetName(&BSTR::from(EMOJI))?; } }
                else if self.by_emoji && self.range(at, to)?.GetFont()?.GetName().is_ok_and(|n| n.is_empty() || n == EMOJI) {
                    // One font, or several: each run of one in turn.
                    let mut a = at;
                    while a < to {
                        let r = self.range(a, a)?;
                        r.MoveEnd(tomCharFormat.0, 1)?;
                        let b = (r.GetEnd()? as usize).clamp(a + 1, to);
                        let r = self.range(a, b)?;
                        if r.GetFont()?.GetName()? == EMOJI { r.GetFont()?.SetName(&BSTR::from(self.look.face))?; }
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
        let was = self.shared.area.replace(area);
        // (With only the first, it goes on telling where things were at the old width until it's drawn.)
        let bits = TXTBIT_CLIENTRECTCHANGE | TXTBIT_EXTENTCHANGE;
        unsafe { self.services.OnTxPropertyBitsChange(bits, bits)?; }
        // Rules, long chips and answers are as wide as there's room for.
        if was.right - was.left == area.right - area.left || (self.ed.content.objects.is_empty() && self.answers.is_empty()) { return Ok(()); }
        let (from, to) = self.ends();
        self.changing(&[])?;
        self.select(from, to)
    }
    /// Settings changed: what's typed from here on goes by them.
    pub fn obey(&mut self, settings: &Settings) {
        self.ed.settings = settings.clone();
        if let Some(c) = &mut self.cell { c.view.obey(settings); }
        for l in self.checklists.values_mut() { l.list.obey(settings); if let Some(d) = &mut l.done { d.obey(settings); } }
    }
    /// What its links to notes show is something else now.
    pub fn relabel(&mut self) -> Result<()> {
        if let Some(c) = &mut self.cell { c.view.relabel()?; }
        for l in self.checklists.values_mut() { l.list.relabel()?; if let Some(d) = &mut l.done { d.relabel()?; } }
        for d in self.tables.values_mut() { d.stale = true; }
        let objects = &self.ed.content.objects;
        if objects.is_empty() { return Ok(()); }
        self.sizes.retain(|at, _| objects.get(at).is_some_and(|o| o.list != "links"));
        let (from, to) = self.ends();
        self.changing(&[])?;
        self.select(from, to)
    }
    /// An input method is composing: the text's better left alone.
    pub(crate) fn is_composing(&self) -> bool { self.composing || self.inner().is_some_and(|v| v.composing) }
    /// What a page is called, and its icon, for the links to it: in what's being edited, then everywhere else.
    pub fn take_page(&mut self, input: Input) -> Result<()> {
        // shortcut: dropped while an input method is composing, and looked up again when the link's next changed.
        if self.read_only || self.is_composing() { return Ok(()); }
        if self.cell.is_some() { self.in_cell(|v| { let edit = v.ed.input(input.clone(), &v.spans()); v.apply_and(edit, false) })?; }
        if let Some(at) = self.inside { return self.act_in_checklist(at, input); }
        let edit = self.ed.input(input, &self.spans());
        self.apply_and(edit, false)
    }
    /// On a screen with another scale, or with Windows' text another size: everything's laid out again.
    pub fn rescale(&mut self, scale: f32) -> Result<()> {
        self.leave_checklist()?;
        self.leave_table()?;
        self.scale = scale;
        self.zoom = crate::host::zoom(&self.services, scale);
        // (They're made again, at the new scale.)
        self.checklists.clear();
        let (from, to) = self.ends();
        self.reload()?;
        self.select(from, to)
    }
    pub fn paint_with(&mut self, look: Look) -> Result<()> {
        let was = std::mem::replace(&mut self.look, look);
        self.shared.cf.set(Shared::format(look.size, look.ink(), look.face));
        unsafe { self.services.OnTxPropertyBitsChange(TXTBIT_CHARFORMATCHANGE, TXTBIT_CHARFORMATCHANGE)?; }
        if let Some(c) = &mut self.cell { c.view.paint_with(look)?; }
        let (from, to) = self.ends();
        // The text goes in again in the new font, so that RichEdit picks one itself for each script that font hasn't got.
        if was.face != look.face {
            self.shared.applying.set(true);
            unsafe { self.range(0, self.text()?.len())?.SetText2(0, &BSTR::new())?; }
            for whose in [SCF_DEFAULT, SCF_ALL] { self.send(EM_SETCHARFORMAT, whose as usize, self.shared.cf.as_ptr() as isize); }
            self.shared.applying.set(false);
        }
        for l in self.checklists.values_mut() { l.list.paint_with(look)?; if let Some(d) = &mut l.done { d.paint_with(look)?; } }
        self.reload()?;
        self.select(from, to)
    }

    // MARK: Input

    /// Where this device's cursors are, for others in the note: in a table or a checklist, that's what's selected.
    pub fn present(&self) -> Vec<goby_core::session::TextRange> {
        let one = |s: Span| goby_core::session::TextRange { location: s.location as u32, length: s.length as u32 };
        match self.cell.as_ref().map(|c| c.at).or(self.chosen.map(|c| c.at)).or(self.inside) { Some(at) => vec![one(Span::new(at, 1))], None => self.spans().into_iter().map(one).collect() }
    }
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

    pub fn act(&mut self, input: Input) -> Result<()> { self.answer_chosen = None; self.act_at(input, self.spans()) }
    pub(crate) fn act_at(&mut self, input: Input, at: Vec<Span>) -> Result<()> {
        if self.is_list { self.wanted.push(input); return Ok(()); }
        if self.refuses(&input) { unsafe { let _ = MessageBeep(MB_OK); } return Ok(()); }
        // (Its editor is only what's looked at.)
        if !self.rows.is_empty() { return Ok(()); }
        if let Some(at) = self.inside { return self.act_in_checklist(at, input); }
        if self.chosen.is_some() { return self.act_on_cells(input); }
        if self.several() { return self.act_at_spots(input); }
        if self.cell.is_some() {
            self.cell.as_mut().unwrap().view.act(input)?;
            return self.put_cell();
        }
        let makes = matches!(input, Input::Type { .. } | Input::Complete { .. });
        let edit = self.does(input, &at);
        // A table just made is gone into.
        let table = if makes { edit.changes.iter().flat_map(|c| c.objects.iter().filter(|(_, o)| o.list == "tables").map(|(at, _)| c.at + at)).next() } else { None };
        let list = edit.selection.first().map(|s| s.location).filter(|_| !edit.cells.is_empty());
        let cursors: Vec<Ends> = edit.cells.iter().map(|c| (c.span.location, c.span.location + c.span.length)).collect();
        self.apply(edit)?;
        // Into a checklist just made, or one that a line beside it was deleted from.
        if let Some(at) = list { self.enter_list(at, &cursors)?; }
        if let Some(at) = table && self.ed.table(at).is_some() { self.edit_cell(at, 0, 0)?; }
        Ok(())
    }
    /// Whether the note's only to look at, and `input` would change it. (Folds are each person's own.)
    pub(crate) fn refuses(&self, input: &Input) -> bool { self.read_only && !matches!(input, Input::ToggleFold { .. } | Input::Reveal) }
    /// What an input does to the note.
    pub(crate) fn does(&mut self, input: Input, at: &[Span]) -> Edit {
        if self.refuses(&input) { Edit { effects: vec![goby_core::editor::Effect::Beep], ..Default::default() } } else { self.ed.input(input, at) }
    }
    /// A tag added, renamed or deleted everywhere in the note, which stays where it was.
    pub fn edit_tags(&mut self, op: goby_core::editor::TagOp) -> Result<()> {
        self.leave_checklist()?;
        self.leave_table()?;
        let (was, at) = (self.scroll_at(), self.spans());
        let edit = self.does(Input::Tags(op), &at);
        self.apply_and(edit, false)?;
        self.scroll_to(was);
        self.place_checklists()
    }
    pub fn undo(&mut self) -> Result<()> { if self.read_only { return Ok(()); } self.break_run(); let e = self.ed.undo(); self.stepped(e) }
    pub fn redo(&mut self) -> Result<()> { if self.read_only { return Ok(()); } self.break_run(); let e = self.ed.redo(); self.stepped(e) }
    fn break_run(&mut self) { self.ed.break_run(); }
    /// The note as it now is, with changes from elsewhere in it: the cursors and the scrolling stay. False, with nothing
    /// done, while an input method is composing: try again once it's finished.
    pub fn receive(&mut self, file: &str) -> Result<bool> {
        let note = goby_core::note::load(file).map_err(|e| Error::new(E_INVALIDARG, e.0))?;
        self.take_in(|ed, _, at, table| Ok(ed.receive(note, at, table)))
    }
    /// `receive`, from the library the note's in.
    pub fn catch_up(&mut self) -> Result<bool> {
        self.take_in(|ed, bound, at, table| bound.map_or(Ok(Edit::default()), |b| b.catch_up(ed, at, table).map_err(|e| Error::new(E_FAIL, e.to_string()))))
    }
    /// Writes something copied into every `:paste` there is, showing where if `show`. None: it can't be just now, while a
    /// word's being composed; false: there was nothing to write, or nowhere.
    pub fn write_copied(&mut self, item: CopiedItem, show: bool) -> Result<Option<bool>> {
        if self.read_only { return Ok(Some(false)); }
        let mut wrote = false;
        let took = self.take_in(|ed, _, at, table| {
            let written = ed.write_copied(item, at);
            wrote = !written.is_empty();
            let mut out = Edit { selection: at.to_vec(), ..Default::default() };
            // The cell being edited keeps its place in its table, as rows and columns go in.
            let (mut place, mut cells) = (table.map(|t| t.0), table.map_or(vec![], |t| t.1.to_vec()));
            for w in written {
                if let Some((at, step)) = &w.table && Some(*at) == place { for c in &mut cells { (c.row, c.column) = step.map((c.row, c.column)); } }
                if w.table.is_none() { place = w.edit.selection.first().filter(|_| place.is_some()).map(|s| s.location); }
                out.changes.extend(w.edit.changes);
                out.selection = w.edit.selection;
            }
            out.cells = cells;
            Ok(out)
        })?;
        if !took { return Ok(None); }
        if wrote && show && let Some(at) = self.ed.first_paste_widget() { unsafe { let _ = self.range(at, at + 1)?.ScrollIntoView(tomStart.0); } }
        Ok(Some(wrote))
    }
    pub fn delete_paste_widgets(&mut self) -> Result<bool> {
        if self.read_only { return Ok(true); }
        self.leave_table()?;
        self.take_in(|ed, _, at, _| Ok(ed.delete_paste_widgets(at)))
    }
    fn take_in(&mut self, how: impl FnOnce(&mut Editor, Option<&Bound>, &[Span], Option<(usize, &[CellCursor])>) -> Result<Edit>) -> Result<bool> {
        if self.is_composing() { return Ok(false); }
        let (spots, selection) = (self.spots(), self.spans());
        let listed = self.inside.and(self.inner()).map(|v| v.cursors());
        let at: Vec<CellCursor> = match &listed {
            Some(all) => all.iter().map(|e| CellCursor { row: 0, column: 0, span: span(*e) }).collect(),
            None => spots.iter().map(|s| CellCursor { row: s.0, column: s.1, span: span(s.2) }).collect(),
        };
        let table = self.cell.as_ref().map(|c| c.at).or(self.inside).map(|t| (t, &at[..]));
        let edit = how(&mut self.ed, self.bound.as_ref(), &selection, table)?;
        if edit.changes.is_empty() { return Ok(true); }
        // (What's being dragged may be somewhere else now.)
        if matches!(self.press, Press::Table { .. } | Press::Spots { .. }) { self.press = Press::None; }
        let cells = edit.cells.clone();
        let table = edit.selection.first().map(|s| s.location);
        let first = self.character(self.bounds().left, self.bounds().top + 1.0);
        let was = self.top(first);
        let now = edit.changes.iter().fold(first, |at, c| c.map(at));
        self.apply_and(edit, false)?;
        if let (Some(was), Some(now)) = (was, self.top(now)) {
            let mut at = POINT::default();
            self.send(EM_GETSCROLLPOS, 0, &mut at as *mut _ as isize);
            at.y = (at.y + ((now - was) * self.scale).round() as i32).max(0);
            self.send(EM_SETSCROLLPOS, 0, &at as *const _ as isize);
        }
        if let Some(was) = listed {
            // (Gone, or the cursors' places in it are: back in the note.)
            match table.filter(|at| !cells.is_empty() && self.inside == Some(*at)) {
                Some(at) => {
                    let back = |k: usize| cells.len() == was.len() && was[k].1 < was[k].0;
                    let next: Vec<Ends> = cells.iter().enumerate().map(|(k, c)| { let (a, b) = (c.span.location, c.span.location + c.span.length); if back(k) { (b, a) } else { (a, b) } }).collect();
                    self.checklists.get_mut(&at).unwrap().list.set_cursors(&next)?;
                }
                None if self.inside.is_some() => self.leave_checklist()?,
                None => self.focus(self.focused)?,
            }
            return Ok(true);
        }
        if spots.is_empty() { self.show_cell()?; return Ok(true); }
        match table {
            Some(at) if !cells.is_empty() => {
                // (Each goes the way it did.)
                let back = |k: usize| cells.len() == spots.len() && spots[k].2.1 < spots[k].2.0;
                let next = cells.iter().enumerate().map(|(k, c)| { let (a, b) = (c.span.location, c.span.location + c.span.length); (c.row, c.column, if back(k) { (b, a) } else { (a, b) }) }).collect();
                self.show_cell()?;
                self.set_spots(at, next)?;
            }
            _ => { self.cell = None; self.focus(self.focused)?; }
        }
        Ok(true)
    }
    pub fn typed(&mut self, text: &str) -> Result<()> {
        if self.narrow(Some(text)) { return Ok(()); }
        self.act(Input::Type { text: text.into(), kinds: None })
    }

    /// True when the key was Goby's to act on. RichEdit gets only what moves and selects; the rest does nothing.
    pub fn key(&mut self, key: VIRTUAL_KEY, m: &Mods) -> Result<bool> {
        if matches!(key, VK_CONTROL | VK_SHIFT | VK_MENU | VK_LWIN | VK_RWIN) { return Ok(false); }
        if self.crop_key(key, m)? { return Ok(true); }
        if let Some(c) = &mut self.cell && !m.ctrl && !m.alt && !c.view.list.rows.is_empty() && c.view.list_key(key)? { self.put_cell()?; return Ok(true); }
        if self.cell.is_some() && self.cell_key(key, m)? { return Ok(true); }
        if self.inside.is_some() {
            if !m.ctrl && !m.alt && !self.inner().unwrap().list.rows.is_empty() && self.inner_mut().unwrap().list_key(key)? { self.take_wanted()?; return Ok(true); }
            if self.checklist_key(key, m)? { return Ok(true); }
        }
        if self.chosen.is_some() && self.chosen_key(key, m)? { return Ok(true); }
        // A selected answer isn't text: Backspace and Delete only let go of it.
        if self.answer_chosen.take().is_some() && matches!(key, VK_BACK | VK_DELETE | VK_ESCAPE) { return Ok(true); }
        if self.list.picking.is_some() && !matches!(key, VK_UP | VK_DOWN | VK_RETURN | VK_TAB | VK_ESCAPE) {
            if key == VK_BACK && !m.ctrl { if self.narrow(None) { return Ok(true); } }
            // (Letters come as text, after their key.)
            else if m.ctrl || m.alt || matches!(key, VK_BACK | VK_DELETE | VK_LEFT | VK_RIGHT | VK_HOME | VK_END | VK_PRIOR | VK_NEXT) { self.close_list(); }
        }
        if !self.extra.is_empty() && (key == VK_ESCAPE || (key == VK_A && m.ctrl)) {
            self.extra.clear();
            if key == VK_ESCAPE { return Ok(true); }
        }
        if !m.ctrl && !m.alt && self.list_key(key)? { return Ok(true); }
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
            (VK_H, true, true, false) => format(&highlighter()),
            (VK_E, true, true, false) => Input::ToggleCode,
            (VK_OEM_5, true, false, false) => Input::ClearFormatting,
            (VIRTUAL_KEY(n @ 0x31..=0x36), true, false, false) => Input::SetHeading((n - 0x30) as usize),
            (VK_N, true, true, false) => Input::SetTextStyle("body".into()),
            (VK_L, true, true, false) => list("bullet"),
            (VK_O, true, true, false) => list("numbered"),
            (VK_Q, true, true, false) => list("quote"),
            (VK_OEM_PERIOD, true, false, false) if self.cell.is_none() && self.chosen.is_none() && self.inside.is_none() => { self.pick_operation(); return Ok(true); }
            (VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN | VK_HOME | VK_END | VK_PRIOR | VK_NEXT, _, _, false) | (VK_A, true, false, false) => { self.go(key, m)?; return Ok(true); }
            _ => return Ok(false),
        };
        self.act(input)?;
        Ok(true)
    }

    pub(crate) fn go(&mut self, key: VIRTUAL_KEY, m: &Mods) -> Result<()> {
        if let Some(c) = &mut self.cell { return c.view.go(key, m); }
        if self.inside.is_some() { return self.go_in_list(key, m); }
        let was = self.ends();
        if self.extra.is_empty() { self.move_one(key, m)?; } else { self.move_all(key, m)?; }
        // The list is about what's typed at the caret, so moving away from it puts it away.
        if self.ends() != was { self.close_list(); if !self.is_cell { self.enter_from(was.1, key)?; } }
        Ok(())
    }
    pub(crate) fn move_one(&mut self, key: VIRTUAL_KEY, m: &Mods) -> Result<()> {
        let (from, was) = self.ends();
        // (RichEdit reads Shift and Ctrl off the keyboard; the checks press none, so extending is done here.)
        if m.shift && from != was && !crate::window::held(VK_SHIFT) { self.select(was, was)?; }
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
        let next = if key == VK_A { (0, self.ed.content.text.len()) } else { (if m.shift { from } else { to }, to) };
        // (Only when it isn't there already, since it forgets the column it's going up or down in.)
        if self.ends() != next { self.select(next.0, next.1)?; }
        Ok(())
    }

    /// Whether an arrow can take the caret no further that way in the text.
    pub(crate) fn at_edge(&self, key: VIRTUAL_KEY) -> bool {
        let (at, end) = (self.ends().1, self.ed.content.text.len());
        match key { VK_LEFT => at == 0, VK_RIGHT => at == end, VK_UP => self.top(at) == self.top(0), _ => self.top(at) == self.top(end) }
    }
    /// The caret's left, top and height, in pixels: a cell's, when one's being edited.
    pub fn caret_place(&self) -> (i32, i32, i32) { self.inner().unwrap_or(self).caret() }
    /// The caret's place and height, in pixels: what RichEdit last said, unless that's from before a change it didn't speak
    /// up about, or before its box moved.
    pub(crate) fn caret(&self) -> (i32, i32, i32) {
        let said = self.shared.caret.get();
        let at = self.ends().1;
        let (Some(p), Some(top), Some(bottom)) = (self.point(at), self.top(at), self.bottom(at)) else { return said };
        if self.composing { return said; }
        let (x, y) = (said.0 as f32 / self.scale, (said.1 as f32 + said.2 as f32 / 2.0) / self.scale);
        if (x - p.0).abs() < 2.0 && y > top && y < bottom { return said; }
        // At the end of a wrapped line, which is also the start of the next.
        if at > 0 && let (Some(b), Some(t), Some(l)) = (self.point(at - 1), self.top(at - 1), self.bottom(at - 1)) && t < top - 1.0 && y > t && y < l && x >= b.0 { return said; }
        let now = (px(p.0, self.scale), px(top, self.scale), px(bottom - top, self.scale));
        self.shared.caret.set(now);
        // (Where input methods and screen readers look for it.)
        if self.focused && !self.shared.window.get().is_invalid() { unsafe { let _ = SetCaretPos(now.0, now.1); } }
        now
    }

    pub fn show_caret(&self) { self.send(EM_SCROLLCARET, 0, 0); self.uncover(self.ends().1); }

    /// The nearest place to `at` a caret can be, coming from `was`: past a line's tabs, and beside what a fold hides.
    pub(crate) fn settled(&self, at: usize, was: usize, left: bool) -> usize {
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
        // (Windows composes the word in a box of its own, and it's refused as it's typed.)
        if self.read_only && matches!(message, WM_IME_STARTCOMPOSITION..=WM_IME_KEYLAST | WM_IME_SETCONTEXT..=WM_IME_KEYUP) { return Ok(None); }
        if let Some(c) = &mut self.cell && matches!(message, WM_IME_STARTCOMPOSITION..=WM_IME_KEYLAST | WM_IME_SETCONTEXT..=WM_IME_KEYUP) {
            let out = c.view.composed(message, w, l)?;
            if let Some(input) = c.view.stray()? { self.act(input)?; }
            return Ok(out);
        }
        if self.inside.is_some() && matches!(message, WM_IME_STARTCOMPOSITION..=WM_IME_KEYLAST | WM_IME_SETCONTEXT..=WM_IME_KEYUP) {
            let v = self.inner_mut().unwrap();
            let out = v.composed(message, w, l)?;
            if let Some(input) = v.stray()? { self.act(input)?; }
            return Ok(out);
        }
        if message == WM_IME_STARTCOMPOSITION && self.chosen.is_some() { self.enter_first()?; return self.message(message, w, l); }
        let out = self.composed(message, w, l)?;
        self.reconcile()?;
        Ok(out)
    }
    fn composed(&mut self, message: u32, w: WPARAM, l: LPARAM) -> Result<Option<LRESULT>> {
        match message { WM_IME_STARTCOMPOSITION => self.composing = true, WM_IME_ENDCOMPOSITION => self.composing = false, _ => {} }
        // (It doesn't tell of everything it changes.)
        if message == WM_IME_ENDCOMPOSITION { self.shared.strayed.set(true); }
        let (how, out) = self.send(message, w.0, l.0);
        Ok(how.then_some(out))
    }

    // MARK: Screen readers (`access.rs`)

    /// Where each chip and table is, but for those folded away. (A checklist's a list of its own.)
    pub(crate) fn things(&self) -> Vec<usize> {
        self.ed.content.objects.keys().copied().filter(|at| !self.checklists.contains_key(at) && !self.folds.iter().any(|f| *at >= f.0 && *at < f.1)).collect()
    }
    pub(crate) fn grid(&self, at: usize) -> Option<(usize, usize)> { self.tables.get(&at).map(|d| (d.table.rows(), d.table.columns())) }
    pub(crate) fn is_link_at(&self, at: usize) -> bool { self.ed.content.objects.get(&at).is_some_and(|o| o.list == "links") }
    pub(crate) fn focused_cell(&self) -> Option<(usize, (usize, usize))> { self.cell.as_ref().map(|c| (c.at, (c.row, c.column))) }
    pub(crate) fn thing_name(&self, at: usize, cell: Option<(usize, usize)>) -> String {
        let Some(d) = self.tables.get(&at) else { return self.label(at) };
        let Some((row, column)) = cell else { return format!("Table, {} rows, {} columns", d.table.rows(), d.table.columns()) };
        let Some(c) = d.table.cells.get(row).and_then(|r| r.get(column)) else { return String::new() };
        if c.image.is_some() { return "Image".into(); }
        let mut out = String::new();
        for (n, u) in char::decode_utf16(c.text.text.iter().copied()).scan(0, |at, u| { let u = u.unwrap_or('\u{FFFD}'); let was = *at; *at += u.len_utf16(); Some((was, u)) }) {
            match c.text.objects.iter().find(|o| o.0 == n) { Some((_, o)) => out += &crate::table::chip_text(o), None => out.push(if u == '\u{2028}' { ' ' } else { u }) }
        }
        out
    }
    /// Where it is, in points.
    pub(crate) fn thing_box(&self, at: usize, cell: Option<(usize, usize)>) -> Option<D2D_RECT_F> {
        if let Some((row, column)) = cell {
            // (No more of it than its part of the table shows.)
            let (r, part) = (self.cell_rect(at, row, column)?, self.cell_of(at, row, column)?);
            return Some(rect(r.left.max(part.left), r.top.max(part.top), r.right.min(part.right), r.bottom.min(part.bottom)));
        }
        if self.tables.contains_key(&at) { let ((x, y), (w, h)) = (self.table_place(at)?, *self.sizes.get(&at)?); return Some(rect(x, y, x + w as f32, y + h as f32)); }
        if !self.ed.content.objects.contains_key(&at) { return None; }
        if self.is_image_at(at) { return self.image_place(at); }
        let ((x, y), (_, w, h, ascent)) = (self.point(at)?, self.chip(at).ok()?);
        Some(rect(x, y - ascent, x + w, y - ascent + h))
    }
    pub fn automation(&self) -> Result<IRawElementProviderSimple> { crate::access::root(self.shared.window.get(), &self.services, true) }

    /// Text RichEdit put in itself is the core's to put in: taken out, then typed.
    pub fn reconcile(&mut self) -> Result<()> { match self.stray()? { Some(input) => self.act(input), None => Ok(()) } }
    /// Takes it out, selecting what it was in place of; and what puts it back.
    fn stray(&mut self) -> Result<Option<Input>> {
        if self.composing || !self.shared.strayed.replace(false) { return Ok(None); }
        let (now, core) = (self.text()?, self.ed.content.text.clone());
        if now == core { return Ok(None); }
        let same = now.iter().zip(&core).take_while(|(a, b)| a == b).count();
        let after = now[same..].iter().rev().zip(core[same..].iter().rev()).take_while(|(a, b)| a == b).count();
        let (typed, gone) = (now[same..now.len() - after].to_vec(), core.len() - after - same);
        let back = Change { at: same, removed: typed.len(), text: core[same..same + gone].to_vec(), marks: vec![], objects: vec![], lines: vec![] };
        // (The other cursors are where they are in the core's text, which this gets back to.)
        let extra = self.extra.clone();
        self.apply(Edit { changes: vec![back], ..Default::default() })?;
        self.extra = extra;
        self.select(same, same + gone)?;
        let input = if typed.is_empty() { Input::DeleteSelection } else { Input::Type { text: String::from_utf16_lossy(&typed), kinds: None } };
        Ok(Some(input))
    }

    /// What Copy puts on the clipboard: the selections, one a line, or the selected answer. (An answer has no note.)
    /// The text that's selected, without what isn't text in it.
    pub fn selected_text(&self) -> String { let s = self.selected(); String::from_utf16_lossy(&self.ed.content.text[s.location..s.location + s.length]).replace('\u{FFFC}', "").replace(['\n', '\u{2028}'], " ") }
    pub fn copied(&self) -> Option<Copied> {
        if self.chosen.is_some() || self.several() { return self.copied_cells(); }
        if let Some(v) = self.inner() { return v.copied(); }
        if let Some(a) = self.answer_chosen.and_then(|at| self.answers.get(&at)) { return Some(Copied { note: Default::default(), markdown: a.text.clone(), plain: a.text.clone() }); }
        let all: Vec<Span> = self.cursors().into_iter().map(|e| span(self.whole(e))).collect();
        if all.iter().all(|s| s.length == 0) { return None; }
        let note = self.ed.content.to_note();
        Some(self.ed.copy(&all, note.get("id").and_then(|i| i.as_str()).unwrap_or(""), &stamps::written, &|id| crate::links::library()?.summary(id.into()).map(|s| s.title)))
    }
    /// What's selected, to go in a note of its own; none with nothing selected, or (they don't come apart as text) cells.
    pub fn breaks_out(&self) -> Option<goby_core::note::Note> {
        if self.read_only || self.chosen.is_some() || self.several() || self.inner().unwrap_or(self).answer_chosen.is_some() || !self.rows.is_empty() { return None; }
        self.copied().map(|c| c.note)
    }
    /// What another app copied with its formatting; `text`, the same without.
    pub fn paste_rich(&mut self, note: goby_core::note::Note, text: Option<String>) -> Result<()> {
        if (self.chosen.is_some() || (self.cell.is_some() && !self.several())) && let Some(cells) = self.ed.pasted_cells(note.clone(), true) { return self.put_cells(cells); }
        // (Into code, exactly as it is.)
        let v = self.inner().unwrap_or(self);
        if v.has("code") { return self.paste(None, text, false); }
        // (Undoing it gives the text as it was copied first.)
        let plain = text.map(|t| goby_core::editor::content::Content::plain(&t.replace("\r\n", "\n")).to_note());
        self.act(Input::PasteRich { note, plain })
    }
    /// `note`: Goby's own format, everything kept. Otherwise the text, its Markdown made structure unless it's `plain`.
    pub fn paste(&mut self, note: Option<&str>, text: Option<String>, plain: bool) -> Result<()> {
        let note = note.filter(|_| !plain).and_then(|n| match serde_json::from_str(n) { Ok(serde_json::Value::Object(n)) => Some(n), _ => None });
        if !plain && self.paste_cells(note.as_ref(), text.as_deref().unwrap_or(""))? { return Ok(()); }
        // shortcut: images aren't pasted yet (they need the note's Images folder).
        match (note, text) {
            (Some(note), _) => self.act(Input::PasteNote { note }),
            (None, Some(text)) if !text.is_empty() => self.act(Input::Paste { text, plain }),
            _ => Ok(()),
        }
    }
    /// Whether the selection (or what's typed next) is bold, say; and the style of the line the caret's in.
    pub fn has(&self, kind: &str) -> bool {
        if let Some(v) = self.inner() { return v.has(kind); }
        let at = self.selected();
        match kind {
            "code" => self.ed.code_around(at).is_some() || self.ed.text_style(at.location) == "codeBlock",
            _ if at.length == 0 => self.ed.typing_kinds(at.location).iter().any(|k| k.starts_with(kind)),
            _ => self.ed.is_applied(if kind == "highlight" { "highlight-yellow" } else { kind }, &[at]),
        }
    }
    pub fn line_style(&self) -> String { self.inner().map_or_else(|| self.ed.text_style(self.selected().location), |v| v.line_style()) }
    /// The font of a character, for the checks.
    pub fn doc_font(&self, at: usize) -> Result<String> { unsafe { Ok(self.range(at, at + 1)?.GetFont()?.GetName()?.to_string()) } }
    /// The note's closed: its library writes its cache.
    pub fn let_go(&mut self) { self.bound = None; }

    pub fn toggle_fold(&mut self, line: usize, recursive: bool) -> Result<()> {
        let (was, extra) = (self.selected(), self.extra.clone());
        let edit = self.ed.input(Input::ToggleFold { recursive }, &[Span::new(self.ed.content.start(line), 0)]);
        self.apply(edit)?;
        // The caret stays where it was, unless that's hidden now.
        let end = self.ed.content.end(line);
        let hidden = self.folds.iter().any(|f| was.location + was.length > f.0 && was.location < f.1);
        if hidden { self.select(end, end)?; } else { self.select(was.location, was.location + was.length)?; }
        // So do the others, less any it hides.
        self.extra = extra.into_iter().filter(|c| !self.folds.iter().any(|f| c.0.max(c.1) > f.0 && c.0.min(c.1) < f.1)).collect();
        Ok(())
    }
    pub fn is_hidden(&self, line: usize) -> bool { self.folds.iter().any(|f| self.ed.content.start(line) > f.0 && self.ed.content.end(line) <= f.1) }

    /// An editor for a table's cell, to be put over it.
    pub(crate) fn for_cell(&self, ed: Editor) -> Result<View> {
        View::make(ed, None, self.gfx.clone(), self.look, self.scale, self.shared.window.get(), RECT { right: 100, bottom: 40, ..Default::default() }, true)
    }
    pub(crate) fn focus(&mut self, on: bool) -> Result<()> {
        self.send(if on { WM_SETFOCUS } else { WM_KILLFOCUS }, 0, 0);
        self.focused = on;
        Ok(())
    }
    /// Only to be looked at: nothing to fold, and no scrollbar.
    pub fn for_show(&mut self) { self.foldable.clear(); self.is_cell = true; }
    pub fn focus_all(&mut self, on: bool) -> Result<()> {
        self.focused = on;
        if let Some(v) = self.inner_mut() { return v.focus(on); }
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
    pub fn top(&self, at: usize) -> Option<f32> {
        let (mut x, mut y) = (0, 0);
        unsafe { self.range(at, at).ok()?.GetPoint(tomConstants(tomStart.0 | tomClientCoord.0 | tomAllowOffClient.0), &mut x, &mut y).ok()?; }
        Some(y as f32 / self.scale)
    }
    /// The character at a point, in points.
    pub(crate) fn character(&self, x: f32, y: f32) -> usize {
        let p = POINTL { x: px(x, self.scale), y: px(y, self.scale) };
        (self.send(EM_CHARFROMPOS, 0, &p as *const _ as isize).1.0.max(0) as usize).min(self.ed.content.text.len())
    }
    pub(crate) fn bounds(&self) -> D2D_RECT_F {
        let (a, s) = (self.shared.area.get(), self.scale);
        rect(a.left as f32 / s, a.top as f32 / s, a.right as f32 / s, a.bottom as f32 / s)
    }
    pub(crate) fn bottom(&self, at: usize) -> Option<f32> {
        let (mut x, mut y) = (0, 0);
        unsafe { self.range(at, at).ok()?.GetPoint(tomConstants(tomStart.0 | tomClientCoord.0 | tomAllowOffClient.0 | TA_BOTTOM.0 as i32), &mut x, &mut y).ok()?; }
        Some(y as f32 / self.scale)
    }
    /// How tall all of its text is.
    pub(crate) fn height(&self) -> f32 { self.bottom(self.ed.content.text.len()).unwrap_or(0.0) - self.top(0).unwrap_or(0.0) }
    /// The part of it on screen.
    pub(crate) fn showing(&self) -> D2D_RECT_F {
        let b = self.bounds();
        self.within.map_or(b, |(top, bottom)| rect(b.left, b.top.max(top), b.right, b.bottom.min(bottom)))
    }
    /// The boxes a run of text takes up, one a line, where it's on screen.
    pub fn boxes(&self, from: usize, to: usize) -> Vec<D2D_RECT_F> {
        let b = self.showing();
        let (first, last) = (self.character(b.left, b.top + 1.0), self.character(b.right, b.bottom - 1.0) + 1);
        let mut out: Vec<D2D_RECT_F> = vec![];
        for at in from.max(first)..to.min(last) {
            if self.folds.iter().any(|f| at >= f.0 && at < f.1) { continue; }
            let (Some((x, _)), Some(top), Some(bottom)) = (self.point(at), self.top(at), self.bottom(at)) else { continue };
            let (mut right, mut y) = (0, 0);
            unsafe { if let Ok(r) = self.range(at, at + 1) { let _ = r.GetPoint(tomConstants(tomEnd.0 | tomClientCoord.0 | tomAllowOffClient.0), &mut right, &mut y); } }
            // (A line's end shows as a little of a space.)
            let right = if self.ed.content.text.get(at) == Some(&NEWLINE) { x + 5.0 } else { (right as f32 / self.scale).max(x) };
            match out.last_mut() { Some(r) if r.top == top => r.right = r.right.max(right), _ => out.push(rect(x, top, right, bottom)) }
        }
        out
    }
    /// Where the answer after the character at `at` is.
    pub fn answer_box(&self, at: usize) -> Option<D2D_RECT_F> {
        let a = self.answers.get(&at)?;
        if self.folds.iter().any(|f| at >= f.0 && at < f.1) { return None; }
        let (x, _) = self.point(at + 1)?;
        Some(rect(x + 6.0, self.top(at + 1)?, x + a.room as f32 - 2.0, self.bottom(at + 1)?))
    }
    /// What the object at `at` says.
    pub fn label(&self, at: usize) -> String {
        let c = &self.ed.content;
        let Some(o) = c.objects.get(&at) else { return String::new() };
        if o.list == "tables" { String::new() } else { label(o, self.widgets.get(&at)) }
    }
    /// An object's text, and its width, height and baseline.
    fn chip(&self, at: usize) -> Result<(windows::Win32::Graphics::DirectWrite::IDWriteTextLayout, f32, f32, f32)> {
        let line = (self.bounds().right - self.bounds().left - 20.0).max(40.0);
        let o = &self.ed.content.objects[&at];
        // shortcut: a copy's text is one line, cut short where it doesn't fit; wrap it when long items need it.
        let (room, pad) = if is_faded(o) { ((line - 40.0).max(40.0), 2.0) } else { (line - links::room(o, self.look), 14.0 + links::room(o, self.look)) };
        if o.json.get("kind").and_then(|k| k.as_str()) == Some("toc") && o.list == "widgets" { return self.contents(at, line); }
        let t = self.gfx.text(&self.label(at).encode_utf16().collect::<Vec<_>>(), self.look.face, self.look.size, false, 1e6)?;
        let (w, h, ascent) = measure(&t);
        if is_rule(o) { return Ok((t, line, h, ascent)); }
        if w > room { unsafe {
            use windows::Win32::Graphics::DirectWrite::*;
            t.SetMaxWidth(room)?;
            t.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            t.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() }, &self.gfx.write.CreateEllipsisTrimmingSign(&t)?)?;
        } }
        Ok((t, w.min(room).ceil() + pad, h, ascent))
    }
    /// What's scrolled past, everything there is, and what shows, in points.
    fn scrolled(&self) -> (f32, f32, f32) {
        let (mut all, mut at, mut page) = (0, 0, 0);
        unsafe { let _ = self.services.TxGetVScroll(std::ptr::null_mut(), &mut all, &mut at, &mut page, std::ptr::null_mut()); }
        (at as f32 / self.scale, all as f32 / self.scale, page as f32 / self.scale)
    }

    /// Does something in the cell being edited, and puts what it changed in the note.
    pub(crate) fn in_cell(&mut self, act: impl FnOnce(&mut View) -> Result<()>) -> Result<()> {
        let Some(c) = &mut self.cell else { return Ok(()) };
        let was = c.view.ed.content.to_note();
        act(&mut c.view)?;
        if c.view.ed.content.to_note() != was { self.put_cell()?; }
        Ok(())
    }

    // MARK: Drawing

    pub fn draw(&mut self, to: &ID2D1RenderTarget) -> Result<()> {
        // (First, as tables' frozen rows go below them.)
        let stuck = self.stuck();
        self.stuck_to.set(stuck.last().map_or(0.0, |s| s.top + s.height));
        self.place_cell()?;
        self.place_checklists()?;
        let pen = Pen::new(to, self.scale)?;
        let page = self.page();
        let c = &self.ed.content;
        let b = self.showing();
        if b.bottom <= b.top { return Ok(()); }
        let (ink, faint, size) = (self.look.ink(), self.look.faint(), self.look.size);
        // The lines on screen, each with where its text starts.
        let mut lines = vec![];
        let mut k = c.line_of(self.character(b.left, b.top + 1.0));
        while k < c.line_count() {
            if let Some(f) = self.folds.iter().find(|f| c.start(k) > f.0 && c.start(k) <= f.1) { k = c.line_of(f.1) + 1; continue; }
            let Some((x, y)) = self.point(c.content_start(k)) else { break };
            // (A table's is at its bottom, and it can be taller than the window.)
            let tall = self.sizes.get(&c.content_start(k)).map_or(0.0, |s| s.1 as f32);
            if y - tall - 2.0 * size > b.bottom { break; }
            lines.push((k, x, y));
            k += 1;
        }
        pen.points(true);
        unsafe { to.PushAxisAlignedClip(&rect(page.left - MARGIN, b.top, page.right + 14.0, b.bottom), D2D1_ANTIALIAS_MODE_ALIASED); }
        for (k, x, _) in lines.iter().filter(|l| c.lines[l.0].name() == "quote") {
            let bottom = if k + 1 < c.line_count() { self.top(c.start(k + 1)) } else { self.point(c.end(*k)).map(|p| p.1 + size * 0.4) };
            if let (Some(top), Some(bottom)) = (self.top(c.content_start(*k)), bottom) { pen.fill(rect(x - MARKER / 2.0 - 1.5, top, x - MARKER / 2.0 + 1.5, bottom), faint); }
        }
        for c in &self.extra { let s = span(*c); if s.length > 0 { for r in self.boxes(s.location, s.location + s.length) { pen.fill(r, self.look.selected()); } } }
        self.draw_code(&pen, &lines);
        pen.points(false);
        self.draw_summed(&pen);
        self.draw_found(&pen);
        pen.points(true);
        self.draw_misspelled(&pen, lines.iter().map(|l| l.0));
        self.draw_drop(&pen);
        self.draw_emoji(&pen, lines.iter().map(|l| l.0))?;
        pen.points(false);
        // Of a selection from one item to another, what RichEdit doesn't show of the lines it takes whole.
        if self.is_list && self.focused {
            let (own, all) = (self.ends(), self.whole(self.ends()));
            if own != all { let s = span(all); pen.points(true); for r in self.boxes(s.location, s.location + s.length) { pen.fill(r, self.look.selected()); } pen.points(false); }
        }
        // What's beside checklists and images: what RichEdit keeps their room with is slow to draw when it's tall, and would
        // get its handles for resizing it when it's selected.
        let mut bands = vec![];
        let mut top = self.within.map(|w| w.0);
        for at in c.objects.keys().copied().filter(|at| self.checklists.contains_key(at) || self.is_image_at(*at)) {
            if self.checklist_parts(at).is_none() && self.image_place(at).is_none() { continue; }
            let (Some(above), Some(below)) = (self.top(at), self.bottom(at)) else { continue };
            if below < b.top || above > b.bottom { continue; }
            bands.push(Some((top.unwrap_or(b.top), above)));
            top = Some(below);
        }
        bands.push(match (top, self.within) { (None, _) => None, (Some(top), w) => Some((top, w.map_or(b.bottom, |w| w.1))) });
        for band in bands {
            // (A pixel off its line, or it's drawn as well.)
            let band = band.map(|(top, bottom)| (px(top, self.scale) + 1, px(bottom, self.scale) - 1));
            if band.is_some_and(|b| b.1 <= b.0) { continue; }
            crate::host::draw(&self.services, to, self.shared.area.get(), band)?;
        }
        pen.points(true);
        let mut boxes = vec![];
        for &(k, x, y) in &lines {
            let y = self.marker_y(k, y);
            let mid = (x - MARKER / 2.0 - 1.0, y - size * 0.27);
            match c.lines[k].name() {
                "bullet" => pen.dot(mid.0, mid.1, 2.6, ink, true),
                "checklist" => {
                    let done = self.is_checked(k);
                    circle(&pen, mid.0, mid.1, done, self.look);
                }
                "numbered" => {
                    self.draw_number(&pen, k)?;
                }
                _ => {}
            }
            let folded = self.folds.iter().find(|f| c.line_of(f.0) == k);
            if self.foldable.contains(&k) && !self.is_cell {
                let (l, m) = (b.left - MARGIN / 2.0, y - self.look.at(c.lines[k].heading()) * 0.27);
                let shape = if folded.is_some() { [(l - 2.0, m - 4.0), (l + 2.0, m), (l - 2.0, m + 4.0)] } else { [(l - 4.0, m - 2.0), (l, m + 2.0), (l + 4.0, m - 2.0)] };
                pen.line(&shape, faint, 1.2);
            }
            if folded.is_some() && let Some(r) = self.dots(k) {
                pen.pill(r, self.look.chip(""));
                for n in 0..3 { pen.dot(r.left + 6.0 + 5.0 * n as f32, (r.top + r.bottom) / 2.0, 1.4, faint, true); }
            }
            if self.hovered == Some(k) && let Some(r) = self.cross(k) {
                pen.line(&[(r.left + 3.0, r.top + 3.0), (r.right - 3.0, r.bottom - 3.0)], faint, 1.5);
                pen.line(&[(r.right - 3.0, r.top + 3.0), (r.left + 3.0, r.bottom - 3.0)], faint, 1.5);
            }
            for t in self.terms.iter().filter(|t| t.location >= c.start(k) && t.location <= c.end(k)) {
                // (None around one that wraps onto a second line.)
                if let [r] = self.boxes(t.location, t.location + t.length)[..] { pen.ring(rect(r.left - 1.5, r.top + 0.5, r.right + 1.5, r.bottom), 3.0, (self.look.ink(), 0.25), 1.0); }
            }
            for (at, a) in self.answers.range(c.start(k)..=c.end(k)) {
                let Some(r) = self.answer_box(*at) else { continue };
                let chosen = self.answer_chosen == Some(*at);
                if chosen { pen.round(r, 3.0, (self.look.selected(), 1.0)); }
                let t = self.gfx.line(&a.text, w!("Segoe UI"), self.look.at(c.lines[k].heading()), 400, r.right - r.left - 4.0)?;
                pen.text(&t, r.left + 4.0, y - measure(&t).2, if chosen { ink } else { self.look.answer() });
            }
            for (at, o) in c.objects.range(c.start(k)..=c.end(k)) {
                if self.checklists.contains_key(at) { boxes.push(*at); continue; }
                if o.list == "images" { self.draw_image(&pen, *at); continue; }
                let Some((x, y)) = self.point(*at) else { continue };
                if let Some(d) = self.tables.get(at) {
                    if let Some((x, y)) = self.table_place(*at) { pen.from(x, y); d.draw(&self.gfx, &pen, &self.shown(*at))?; pen.points(true); }
                } else {
                    let (t, w, h, ascent) = self.chip(*at)?;
                    if is_rule(o) { let m = y - size * 0.27; pen.line(&[(x, m), (x + w, m)], faint, 1.0); continue; }
                    if is_faded(o) { pen.text(&t, x, y - ascent, faint); continue; }
                    if self.is_contents(*at) { self.draw_contents(&pen, *at, (x, y - ascent, w, h), &t); continue; }
                    pen.pill(rect(x + 1.0, y - ascent + 0.5, x + w - 1.0, y - ascent + h - 0.5), self.look.chip_of(o));
                    links::draw(&self.gfx, &pen, o, &t, (x + 7.0, y - ascent), self.look, ink);
                    if !self.read_only { pulse(&pen, o, x + w - 4.0, y - ascent + 4.0); }
                }
            }
        }
        if self.focused && self.lit && self.cell.is_none() && self.chosen.is_none() && self.inside.is_none() {
            for (n, (from, at)) in self.cursors().into_iter().enumerate() {
                if from != at || !self.has_caret() { continue; }
                let place = if n == 0 { let (x, y, h) = self.caret(); Some((x as f32 / self.scale, y as f32 / self.scale, (y + h) as f32 / self.scale)) }
                    else { (|| Some((self.point(at)?.0, self.top(at)?, self.bottom(at)?)))() };
                let Some((x, top, bottom)) = place else { continue };
                // Past a folded line's ⋯: drawn after it.
                let x = x + if self.folds.iter().any(|f| f.1 == at) { DOTS } else { 0.0 };
                pen.fill(rect(x, top, x + 1.2, bottom), ink);
            }
        }
        if !self.is_cell {
            let (at, all, seen) = self.scrolled();
            if all > seen && seen > 0.0 {
                let h = b.bottom - b.top;
                pen.fill(rect(page.right + 9.0, b.top + h * at / all, page.right + 11.0, b.top + h * (at + seen) / all), faint);
            }
        }
        pen.points(false);
        // (Each has its own part of the note's clip.)
        let drawn = boxes.into_iter().try_for_each(|at| self.draw_checklist(to, &pen, at));
        unsafe { to.PopAxisAlignedClip(); }
        drawn?;
        let lit = self.lit;
        if let Some(clip) = self.cell_clip() && let Some(c) = &mut self.cell {
            pen.points(true);
            unsafe { to.PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_ALIASED); }
            let area = c.view.bounds();
            pen.fill(rect(area.left, area.top, area.right - 1.0, area.bottom - 1.0), self.look.paper);
            pen.points(false);
            c.view.lit = lit;
            let drawn = c.view.draw(to);
            pen.points(true);
            unsafe { to.PopAxisAlignedClip(); }
            pen.points(false);
            drawn?;
        }
        // Over everything else, a cell's too.
        if self.is_cell { return Ok(()); }
        pen.points(true);
        unsafe { to.PushAxisAlignedClip(&rect(page.left - MARGIN, b.top, page.right + 14.0, b.bottom), D2D1_ANTIALIAS_MODE_ALIASED); }
        let drawn = self.draw_stuck(&pen, &stuck).and_then(|_| self.draw_margin(&pen));
        unsafe { to.PopAxisAlignedClip(); }
        drawn?;
        let done = self.inner().unwrap_or(&*self).draw_list(&pen, self.bounds()).and_then(|_| self.cropper().map_or(Ok(()), |v| v.draw_crop(&pen, self.page())));
        pen.points(false);
        done
    }
    fn draw_emoji(&self, pen: &Pen, lines: impl Iterator<Item = usize>) -> Result<()> {
        let c = &self.ed.content;
        let chosen = self.spans();
        for k in lines {
            for at in (c.content_start(k)..c.end(k)).filter(|at| is_low_emoji(&c.text, *at)) {
                let [r] = self.boxes(at, at + 1)[..] else { continue };
                let on = chosen.iter().any(|s| at >= s.location && at < s.location + s.length);
                // shortcut: a highlight behind one isn't seen; mix it in here if that's noticed.
                pen.fill(r, if on { self.look.selected() } else { self.look.paper });
                // (As wide as its line has room for.)
                let size = self.look.at(c.lines[k].heading()).min((r.right - r.left) / 1.25);
                let t = self.gfx.text(&c.text[at..at + 1], "Segoe UI Emoji", size, false, 1e4)?;
                let (w, h, _) = measure(&t);
                pen.text(&t, (r.left + r.right - w) / 2.0, (r.top + r.bottom - h) / 2.0, self.look.ink());
            }
        }
        Ok(())
    }
}

/// A line across the note.
fn is_rule(o: &Placed) -> bool { o.list == "widgets" && o.json.get("kind").and_then(|v| v.as_str()) == Some("hr") }
/// A Done header or a copy: faded text, not a chip.
fn is_faded(o: &Placed) -> bool { o.list == "checklist" }

/// Whether the character there is part of an emoji: U+1F000 to U+1FBFF, one asked for with U+FE0F after it, or what joins them.
/// The emoji below U+3000 that are in color without U+FE0F. RichEdit won't have the font with colors for them, so they're
/// drawn over its own.
fn is_low_emoji(text: &[u16], at: usize) -> bool {
    matches!(text[at], 0x231A | 0x231B | 0x23E9..=0x23EC | 0x23F0 | 0x23F3 | 0x25FD | 0x25FE | 0x2614 | 0x2615 | 0x2648..=0x2653 | 0x267F | 0x2693 | 0x26A1 | 0x26AA | 0x26AB | 0x26BD | 0x26BE
        | 0x26C4 | 0x26C5 | 0x26CE | 0x26D4 | 0x26EA | 0x26F2 | 0x26F3 | 0x26F5 | 0x26FA | 0x26FD | 0x2705 | 0x270A | 0x270B | 0x2728 | 0x274C | 0x274E | 0x2753..=0x2755 | 0x2757 | 0x2795..=0x2797
        | 0x27B0 | 0x27BF | 0x2B1B | 0x2B1C | 0x2B50 | 0x2B55) && !matches!(text.get(at + 1), Some(0xFE0E | 0xFE0F))
}
pub(crate) fn is_emoji(text: &[u16], at: usize) -> bool {
    match text[at] {
        0xD83C..=0xD83E | 0xDB40 | 0x200D | 0x20E3 | 0xFE0F => true,
        0xDC00..=0xDFFF => at > 0 && matches!(text[at - 1], 0xD83C..=0xD83E | 0xDB40),
        _ => text.get(at + 1) == Some(&0xFE0F),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn low_emoji_are_told_from_signs() {
        let is = |t: &str| super::is_low_emoji(&t.encode_utf16().collect::<Vec<_>>(), 0);
        assert!(is("⭐") && is("✅") && is("⚡"));
        assert!(!is("✓") && !is("☺") && !is("a") && !is("⭐\u{FE0E}") && !is("⭐\u{FE0F}"));
    }
}
