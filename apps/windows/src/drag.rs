//! Dragging text and images (specs/features/editing.md): within a note, into another, and to and from other apps.
use crate::clip;
use crate::draw::*;
use crate::pointer::Press;
use crate::view::{MARGIN, Mods, View};
use crate::window::{Ask, NoteWindow, of};
use goby_core::editor::Input;
use std::cell::{Cell, RefCell};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::Com::*;
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::{MK_CONTROL, MK_LBUTTON, MODIFIERKEYS_FLAGS};
use windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
use windows::Win32::UI::Shell::{HDROP, SHCreateStdEnumFmtEtc};
use windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow;
use windows::core::*;

/// What a note's window is dragging, while it does.
#[derive(Clone, Copy)]
struct Dragging {
    from: HWND,
    /// It can be moved, not only copied. shortcut: from a checklist or a table it's only copied; move it once an edit can
    /// take from one of them and put into the note as one step.
    moves: bool,
    /// Another note has it, so it's no longer wanted here.
    taken: bool,
}
thread_local! { static NOW: Cell<Option<Dragging>> = const { Cell::new(None) }; }

/// Where something dragged over the note would go, and for what goes between lines, how high the line there is.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Place { pub at: usize, pub line: Option<f32> }

impl View {
    /// The button's gone down on what's selected: from here it's dragged, or if it's let go, clicked.
    pub(crate) fn hold_selected(&mut self, x: f32, y: f32) -> bool {
        let on = self.spans().iter().filter(|s| s.length > 0).any(|s| self.boxes(s.location, s.end()).iter().any(|r| x >= r.left && x < r.right && y >= r.top && y < r.bottom));
        if on { self.press = Press::Held { from: (x, y) }; }
        on
    }
    pub(crate) fn held_moved(&mut self, x: f32, y: f32, from: (f32, f32)) {
        if (x - from.0).abs() + (y - from.1).abs() < 5.0 { return; }
        self.press = Press::None;
        self.ask = Some(Ask::Drag);
    }
    /// It was only a click.
    pub(crate) fn held_up(&mut self, x: f32, y: f32, m: &Mods) -> Result<()> {
        // (An image stays selected.)
        if self.selected().length == 1 && self.is_image_at(self.selected().location) { return Ok(()); }
        let was = self.ends();
        self.set_cursors(&[(was.1, was.1)])?;
        self.down(x, y, 1, m)?;
        // (A number in math that was selected gets the caret, rather than being selected again.)
        if let Press::Text { before, .. } = &mut self.press { *before = was; }
        self.up(x, y, m)
    }

    /// Where something dropped at a point goes; `lines`: images, which go between lines.
    pub fn drop_place(&self, x: f32, y: f32, lines: bool) -> Option<Place> {
        let (b, c) = (self.bounds(), &self.ed.content);
        if y < b.top || y >= b.bottom { return None; }
        let k = self.line_at(x, y);
        // (Nor is there anywhere for text beside a table or a widget.)
        if !lines && !self.has_line_object(k) { let at = self.character(x, y); return Some(Place { at: self.settled(at, at, false), line: None }); }
        let end = self.folds.iter().find(|f| c.line_of(f.0) == k).map_or(k, |f| c.line_of(f.1));
        let (top, bottom) = (self.top(c.start(k))?, self.bottom(c.end(k))?);
        Some(if y < (top + bottom) / 2.0 { Place { at: c.start(k), line: Some(top) } }
            else if end + 1 < c.line_count() { Place { at: c.start(end + 1), line: self.top(c.start(end + 1)) } }
            else { Place { at: c.text.len(), line: Some(bottom) } })
    }
    /// The caret, there in the note itself, whatever was being edited.
    pub(crate) fn put_caret(&mut self, at: usize) -> Result<()> {
        self.leave_checklist()?;
        self.leave_table()?;
        self.set_cursors(&[(at, at)])
    }
    fn has_line_object(&self, k: usize) -> bool { let at = self.ed.content.content_start(k); self.tables.contains_key(&at) || self.checklists.contains_key(&at) || self.is_image_at(at) }

    pub(crate) fn draw_drop(&self, pen: &Pen) {
        let Some(p) = self.dropping else { return };
        let (b, ink) = (self.bounds(), self.look.answer());
        match p.line {
            Some(y) => pen.fill(rect(b.left, y - 1.0, b.right, y + 1.0), ink),
            None => if let (Some((x, _)), Some(top), Some(bottom)) = (self.point(p.at), self.top(p.at), self.bottom(p.at)) { pen.fill(rect(x - 0.5, top, x + 1.5, bottom), ink); }
        }
    }
}

// MARK: What's dragged

/// What's dragged, in each of the clipboard's formats for it.
#[implement(IDataObject)]
pub struct Carried(pub Vec<(u32, Vec<u8>)>);

fn format(id: u32) -> FORMATETC { FORMATETC { cfFormat: id as u16, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 } }

impl Carried_Impl {
    fn find(&self, f: *const FORMATETC) -> Option<&[u8]> {
        let f = unsafe { f.as_ref()? };
        if f.tymed & TYMED_HGLOBAL.0 as u32 == 0 || f.dwAspect != DVASPECT_CONTENT.0 { return None; }
        self.0.iter().find(|d| d.0 as u16 == f.cfFormat).map(|d| &d.1[..])
    }
}
impl IDataObject_Impl for Carried_Impl {
    fn GetData(&self, f: *const FORMATETC) -> Result<STGMEDIUM> {
        let bytes = self.find(f).ok_or(DV_E_FORMATETC)?;
        unsafe {
            let h = GlobalAlloc(GMEM_MOVEABLE, bytes.len())?;
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), GlobalLock(h) as *mut u8, bytes.len());
            let _ = GlobalUnlock(h);
            Ok(STGMEDIUM { tymed: TYMED_HGLOBAL.0 as u32, u: STGMEDIUM_0 { hGlobal: h }, pUnkForRelease: std::mem::ManuallyDrop::new(None) })
        }
    }
    fn GetDataHere(&self, _: *const FORMATETC, _: *mut STGMEDIUM) -> Result<()> { Err(E_NOTIMPL.into()) }
    fn QueryGetData(&self, f: *const FORMATETC) -> HRESULT { if self.find(f).is_some() { S_OK } else { DV_E_FORMATETC } }
    fn GetCanonicalFormatEtc(&self, _: *const FORMATETC, out: *mut FORMATETC) -> HRESULT { unsafe { if let Some(out) = out.as_mut() { out.ptd = std::ptr::null_mut(); } } E_NOTIMPL }
    fn SetData(&self, _: *const FORMATETC, _: *const STGMEDIUM, _: BOOL) -> Result<()> { Err(E_NOTIMPL.into()) }
    fn EnumFormatEtc(&self, way: u32) -> Result<IEnumFORMATETC> {
        if way != DATADIR_GET.0 as u32 { return Err(E_NOTIMPL.into()); }
        unsafe { SHCreateStdEnumFmtEtc(&self.0.iter().map(|d| format(d.0)).collect::<Vec<_>>()) }
    }
    fn DAdvise(&self, _: *const FORMATETC, _: u32, _: Ref<IAdviseSink>) -> Result<u32> { Err(OLE_E_ADVISENOTSUPPORTED.into()) }
    fn DUnadvise(&self, _: u32) -> Result<()> { Err(OLE_E_ADVISENOTSUPPORTED.into()) }
    fn EnumDAdvise(&self) -> Result<IEnumSTATDATA> { Err(OLE_E_ADVISENOTSUPPORTED.into()) }
}

#[implement(IDropSource)]
struct Source;
impl IDropSource_Impl for Source_Impl {
    fn QueryContinueDrag(&self, escape: BOOL, keys: MODIFIERKEYS_FLAGS) -> HRESULT { if escape.as_bool() { DRAGDROP_S_CANCEL } else if keys.0 & MK_LBUTTON.0 == 0 { DRAGDROP_S_DROP } else { S_OK } }
    fn GiveFeedback(&self, _: DROPEFFECT) -> HRESULT { DRAGDROP_S_USEDEFAULTCURSORS }
}

/// Drags what's selected in a window, until it's let go. (Windows takes messages of its own meanwhile, so nothing's borrowed.)
pub fn drag(it: &'static RefCell<NoteWindow>) -> Result<()> {
    let (data, from, moves) = { let w = it.borrow(); (w.given(), w.handle, w.view.inside().is_none() && w.view.active().is_none() && !w.view.read_only) };
    let Some(data) = data else { return Ok(()) };
    let data: IDataObject = Carried(data).into();
    let source: IDropSource = Source.into();
    NOW.set(Some(Dragging { from, moves, taken: false }));
    let mut effect = DROPEFFECT_NONE;
    let how = unsafe { let _ = ReleaseCapture(); DoDragDrop(&data, &source, if moves { DROPEFFECT_COPY | DROPEFFECT_MOVE } else { DROPEFFECT_COPY }, &mut effect) };
    // (Another app always copies, whatever it says it's done.)
    let taken = NOW.take().is_some_and(|n| n.taken);
    if how == DRAGDROP_S_DROP && taken { let mut w = it.borrow_mut(); w.view.act(Input::DeleteSelection)?; w.redraw(); }
    how.ok()
}

// MARK: What's dropped

/// A format's bytes, if what's dragged has it.
fn read(data: &IDataObject, id: u32) -> Option<Vec<u8>> {
    unsafe {
        let mut m = data.GetData(&format(id)).ok()?;
        let h = m.u.hGlobal;
        let p = if m.tymed == TYMED_HGLOBAL.0 as u32 { GlobalLock(h) as *const u8 } else { std::ptr::null() };
        let bytes = (!p.is_null()).then(|| { let b = std::slice::from_raw_parts(p, GlobalSize(h)).to_vec(); let _ = GlobalUnlock(h); b });
        ReleaseStgMedium(&mut m);
        bytes
    }
}
fn files(data: &IDataObject) -> Option<Vec<std::path::PathBuf>> {
    unsafe {
        let mut m = data.GetData(&format(CF_HDROP.0 as u32)).ok()?;
        let all = (m.tymed == TYMED_HGLOBAL.0 as u32).then(|| crate::image_clip::paths(HDROP(m.u.hGlobal.0)));
        ReleaseStgMedium(&mut m);
        all
    }
}
/// Whether it's only images, or none if it's nothing a note takes.
fn kind(data: &IDataObject) -> Option<bool> {
    let has = |id: u32| unsafe { data.QueryGetData(&format(id)) } == S_OK;
    if has(clip::own()) { return read(data, clip::own()).map(|n| clip::note_in(&n).is_some_and(|n| !crate::image_view::only_images(&n).is_empty())); }
    if has(CF_UNICODETEXT.0 as u32) { return Some(false); }
    crate::image_clip::formats().into_iter().any(has).then_some(true)
}

/// Dragged over a window, at a point of its own: what would happen, which shows in it.
pub fn over(w: &mut NoteWindow, lines: Option<bool>, x: f32, y: f32, copy: bool) -> DROPEFFECT {
    let b = w.view.bounds();
    // Near its top or foot, it scrolls.
    if y >= b.top && y < b.top + 24.0 { w.view.scroll_by(-12.0); } else if y > b.bottom - 24.0 { w.view.scroll_by(12.0); }
    let now = NOW.get();
    let own = now.is_some_and(|n| n.from == w.handle);
    let moves = !copy && now.is_some_and(|n| n.moves);
    let place = lines.filter(|_| !w.view.read_only && x >= b.left - MARGIN && w.view.cropper().is_none()).and_then(|l| w.view.drop_place(x, y, l));
    // Nowhere, in what's being dragged.
    let place = place.filter(|p| !own || !w.view.spans().iter().any(|s| if moves { p.at >= s.location && p.at <= s.end() } else { p.at > s.location && p.at < s.end() }));
    if w.view.dropping != place { w.view.dropping = place; w.redraw(); }
    if place.is_none() { DROPEFFECT_NONE } else if moves { DROPEFFECT_MOVE } else { DROPEFFECT_COPY }
}
/// Lets it go there.
pub fn dropped(w: &mut NoteWindow, data: &IDataObject, x: f32, y: f32, copy: bool) -> Result<DROPEFFECT> {
    let effect = over(w, kind(data), x, y, copy);
    let Some(place) = w.view.dropping.take() else { return Ok(DROPEFFECT_NONE) };
    let now = NOW.get();
    // Within the note, it's one step to undo.
    if now.is_some_and(|n| n.from == w.handle && n.moves) {
        w.view.act(Input::Drag { to: place.at, copy })?;
        w.redraw();
        return Ok(effect);
    }
    w.view.put_caret(place.at)?;
    let held = clip::held(|f| read(data, f));
    let images = crate::image_clip::get(files(data), |f| read(data, f));
    w.put_in(held, || images, false)?;
    w.redraw();
    if effect == DROPEFFECT_MOVE { NOW.set(now.map(|n| Dragging { taken: true, ..n })); }
    Ok(effect)
}

/// A note's window, as somewhere to drop things.
#[implement(IDropTarget)]
pub struct Target { pub window: HWND, lines: Cell<Option<bool>> }
impl Target { pub fn new(window: HWND) -> Target { Target { window, lines: Cell::new(None) } } }
impl Target_Impl {
    /// Does something at a point of the screen's. (Not while the window's busy.)
    fn at(&self, pt: &POINTL, effect: *mut DROPEFFECT, how: impl FnOnce(&mut NoteWindow, f32, f32) -> Result<DROPEFFECT>) -> Result<()> {
        let mut p = POINT { x: pt.x, y: pt.y };
        unsafe { let _ = ScreenToClient(self.window, &mut p); }
        let done = match of(self.window).and_then(|w| w.try_borrow_mut().ok()) {
            Some(mut w) => { let s = w.scale; how(&mut w, p.x as f32 / s, p.y as f32 / s) }
            None => Ok(DROPEFFECT_NONE),
        };
        let done = done.inspect_err(|e| eprintln!("Goby: a drop: {e}"));
        if let Some(effect) = unsafe { effect.as_mut() } {
            let allowed = *effect;
            // (What can only be moved, by an app that says so, is left alone.)
            *effect = done.map_or(DROPEFFECT_NONE, |d| if allowed.contains(d) { d } else { DROPEFFECT_NONE });
        }
        Ok(())
    }
}
fn copies(keys: MODIFIERKEYS_FLAGS) -> bool { keys.0 & MK_CONTROL.0 != 0 }
impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(&self, data: Ref<IDataObject>, keys: MODIFIERKEYS_FLAGS, pt: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        self.lines.set(data.as_ref().and_then(kind));
        self.at(pt, effect, |w, x, y| Ok(over(w, self.lines.get(), x, y, copies(keys))))
    }
    fn DragOver(&self, keys: MODIFIERKEYS_FLAGS, pt: &POINTL, effect: *mut DROPEFFECT) -> Result<()> { self.at(pt, effect, |w, x, y| Ok(over(w, self.lines.get(), x, y, copies(keys)))) }
    fn DragLeave(&self) -> Result<()> {
        if let Some(mut w) = of(self.window).and_then(|w| w.try_borrow_mut().ok()) { w.view.dropping = None; w.redraw(); }
        Ok(())
    }
    fn Drop(&self, data: Ref<IDataObject>, keys: MODIFIERKEYS_FLAGS, pt: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        let Some(data) = data.as_ref() else { return Ok(()) };
        self.at(pt, effect, |w, x, y| dropped(w, data, x, y, copies(keys)))?;
        unsafe { let _ = SetForegroundWindow(self.window); }
        Ok(())
    }
}

/// For the checks: a window drags what's selected, as far as `then`.
pub fn as_if_dragged<T>(from: HWND, then: impl FnOnce() -> T) -> (T, bool) {
    NOW.set(Some(Dragging { from, moves: true, taken: false }));
    let out = then();
    (out, NOW.take().is_some_and(|n| n.taken))
}
