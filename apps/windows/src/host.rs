//! RichEdit with no window of its own (`ITextServices2`), so Goby draws in the same picture as it, and what it asks of
//! the window it's in (`ITextHost2`).
#![allow(non_snake_case)]
use crate::draw::{Rgb, bgr};
use std::cell::Cell;
use std::ffi::c_void;
use std::rc::Rc;
use std::sync::OnceLock;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::ID2D1RenderTarget;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::UI::Controls::RichEdit::*;
use windows::Win32::UI::Input::Ime::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

// The crate has these three with no IID: they're only in the DLL.
const IID_HOST: GUID = GUID::from_u128(0x13e670f4_1a5a_11cf_abeb_00aa00b65ea1);
const IID_HOST2: GUID = GUID::from_u128(0x13e670f5_1a5a_11cf_abeb_00aa00b65ea1);
const IID_SERVICES2: GUID = GUID::from_u128(0x8d33f741_cf58_11ce_a89d_00aa006cadc5);

pub const FOCUS_ME: u32 = WM_APP + 1;

/// What RichEdit asks for and tells, shared with the view.
#[derive(Default)]
pub struct Shared {
    /// None: drawn into a picture (the checks).
    pub window: Cell<HWND>,
    /// Where the text goes, in the window's pixels.
    pub area: Cell<RECT>,
    /// The caret's place and height, in pixels.
    pub caret: Cell<(i32, i32, i32)>,
    /// The view is changing the text itself.
    pub applying: Cell<bool>,
    /// The text changed when it wasn't.
    pub strayed: Cell<bool>,
    pub ink: Cell<u32>,
    pub selected: Cell<u32>,
    /// One line of plain text (`Field`), which RichEdit edits itself.
    pub plain: bool,
    /// Dots show in place of what's typed.
    pub secret: Cell<bool>,
    /// An image that plays was drawn: when it shows its next picture, in milliseconds.
    pub playing: Cell<Option<u32>>,
    pub cf: Cell<CHARFORMATW>,
    pub pf: PARAFORMAT,
}

impl Shared {
    /// `size` in points of 1/96 inch.
    pub fn new(size: f32, ink: Rgb, face: &str, plain: bool) -> Shared {
        let pf = PARAFORMAT { cbSize: size_of::<PARAFORMAT>() as u32, dwMask: PFM_ALL, wAlignment: PFA_LEFT, ..Default::default() };
        Shared { cf: Cell::new(Shared::format(size, ink, face)), pf, plain, ..Default::default() }
    }
    /// What text has before anything's set on it.
    pub fn format(size: f32, ink: Rgb, face: &str) -> CHARFORMATW {
        let mut cf = CHARFORMATW { cbSize: size_of::<CHARFORMATW>() as u32, ..Default::default() };
        cf.dwMask = CFM_MASK(CFM_FACE.0 | CFM_SIZE.0 | CFM_COLOR.0 | CFM_CHARSET.0);
        cf.yHeight = (size * 0.75 * 20.0) as i32;
        cf.bCharSet = DEFAULT_CHARSET;
        cf.crTextColor = COLORREF(bgr(ink));
        for (to, c) in cf.szFaceName.iter_mut().zip(face.encode_utf16()) { *to = c; }
        cf
    }
}

/// Whether RichEdit did something with it, and its answer.
pub fn send(to: &ITextServices2, message: u32, w: usize, l: isize) -> (bool, LRESULT) {
    let mut out = LRESULT(0);
    let how = unsafe { (Interface::vtable(to).base__.TxSendMessage)(to.as_raw(), message, WPARAM(w), LPARAM(l), &mut out) };
    (how == S_OK, out)
}

/// Draws RichEdit in its `area`. It lays text out in the screen's pixels, but draws it in the target's units, so the two
/// have to be the same: Goby's targets are always at 96 to the inch, whatever the screen.
/// `within`: only what's between these heights.
pub fn draw(it: &ITextServices2, to: &ID2D1RenderTarget, area: RECT, within: Option<(i32, i32)>) -> Result<()> {
    let mut part = within.map_or(area, |(top, bottom)| RECT { top: area.top.max(top), bottom: area.bottom.min(bottom), ..area });
    unsafe {
        let dpi = screen_dpi() as f32;
        to.SetDpi(dpi, dpi);
        let done = it.TxDrawD2D(to, &mut RECTL { left: area.left, top: area.top, right: area.right, bottom: area.bottom }, &mut part, 0);
        to.SetDpi(96.0, 96.0);
        done
    }
}
fn screen_dpi() -> i32 {
    unsafe {
        let dc = GetDC(None);
        let dpi = GetDeviceCaps(Some(dc), LOGPIXELSY);
        ReleaseDC(None, dc);
        dpi
    }
}

/// Draws at `scale`, and gives how much of it RichEdit doesn't get from the screen's own.
pub fn zoom(to: &ITextServices2, scale: f32) -> f32 {
    let dpi = screen_dpi();
    send(to, EM_SETZOOM, (scale * 96.0).round() as usize, dpi as isize);
    scale * 96.0 / dpi as f32
}

#[implement(ITextHost2)]
struct Host(Rc<Shared>);

impl Host {
    fn window(&self) -> Option<HWND> { Some(self.0.window.get()).filter(|h| !h.is_invalid()) }
}

impl ITextHost_Impl for Host_Impl {
    fn TxGetDC(&self) -> HDC { unsafe { GetDC(self.window()) } }
    fn TxReleaseDC(&self, hdc: HDC) -> i32 { unsafe { ReleaseDC(self.window(), hdc) } }
    fn TxShowScrollBar(&self, _: i32, _: BOOL) -> BOOL { true.into() }
    fn TxEnableScrollBar(&self, _: SCROLLBAR_CONSTANTS, _: i32) -> BOOL { true.into() }
    fn TxSetScrollRange(&self, _: i32, _: i32, _: i32, _: BOOL) -> BOOL { true.into() }
    fn TxSetScrollPos(&self, _: i32, _: i32, _: BOOL) -> BOOL { true.into() }
    fn TxInvalidateRect(&self, _: *mut RECT, _: BOOL) { self.redraw() }
    fn TxViewChange(&self, _: BOOL) { self.redraw() }
    fn TxCreateCaret(&self, _: HBITMAP, width: i32, height: i32) -> BOOL {
        let (x, y, _) = self.0.caret.get();
        self.0.caret.set((x, y, height));
        // Never shown, as Goby draws its own: it tells screen readers and input methods where the caret is.
        if let Some(h) = self.window() { unsafe { let _ = CreateCaret(h, None, width, height); } }
        true.into()
    }
    fn TxShowCaret(&self, _: BOOL) -> BOOL { true.into() }
    fn TxSetCaretPos(&self, x: i32, y: i32) -> BOOL {
        self.0.caret.set((x, y, self.0.caret.get().2));
        if self.window().is_some() { unsafe { let _ = SetCaretPos(x, y); } }
        true.into()
    }
    fn TxSetTimer(&self, id: u32, every: u32) -> BOOL { self.window().is_some_and(|h| unsafe { SetTimer(Some(h), id as usize, every, None) != 0 }).into() }
    fn TxKillTimer(&self, id: u32) { if let Some(h) = self.window() { unsafe { let _ = KillTimer(Some(h), id as usize); } } }
    fn TxScrollWindowEx(&self, _: i32, _: i32, _: *mut RECT, _: *mut RECT, _: HRGN, _: *mut RECT, _: SCROLL_WINDOW_FLAGS) { self.redraw() }
    fn TxSetCapture(&self, on: BOOL) {
        if let Some(h) = self.window() { unsafe { if on.as_bool() { SetCapture(h); } else { let _ = ReleaseCapture(); } } }
    }
    // Posted: RichEdit asks while the view is busy with it.
    fn TxSetFocus(&self) { if let Some(h) = self.window() { unsafe { let _ = PostMessageW(Some(h), FOCUS_ME, WPARAM(0), LPARAM(0)); } } }
    fn TxSetCursor(&self, cursor: HCURSOR, _: BOOL) { unsafe { SetCursor(Some(cursor)); } }
    fn TxScreenToClient(&self, p: *mut POINT) -> BOOL { self.window().is_none_or(|h| unsafe { ScreenToClient(h, p).as_bool() }).into() }
    fn TxClientToScreen(&self, p: *mut POINT) -> BOOL { self.window().is_none_or(|h| unsafe { ClientToScreen(h, p).as_bool() }).into() }
    fn TxActivate(&self, _: *mut i32) -> Result<()> { Ok(()) }
    fn TxDeactivate(&self, _: i32) -> Result<()> { Ok(()) }
    fn TxGetClientRect(&self, r: *mut RECT) -> Result<()> { unsafe { *r = self.0.area.get() }; Ok(()) }
    fn TxGetViewInset(&self, r: *mut RECT) -> Result<()> { unsafe { *r = RECT::default() }; Ok(()) }
    fn TxGetCharFormat(&self, p: *const *const CHARFORMATW) -> Result<()> { unsafe { *(p as *mut *const CHARFORMATW) = self.0.cf.as_ptr() }; Ok(()) }
    fn TxGetParaFormat(&self, p: *const *const PARAFORMAT) -> Result<()> { unsafe { *(p as *mut *const PARAFORMAT) = &self.0.pf }; Ok(()) }
    fn TxGetSysColor(&self, n: SYS_COLOR_INDEX) -> COLORREF {
        COLORREF(match n { COLOR_WINDOWTEXT | COLOR_HIGHLIGHTTEXT => self.0.ink.get(), COLOR_HIGHLIGHT => self.0.selected.get(), _ => unsafe { GetSysColor(n) } })
    }
    fn TxGetBackStyle(&self, p: *mut TXTBACKSTYLE) -> Result<()> { unsafe { *p = TXTBACK_TRANSPARENT }; Ok(()) }
    fn TxGetMaxLength(&self, p: *mut u32) -> Result<()> { unsafe { *p = i32::MAX as u32 }; Ok(()) }
    fn TxGetScrollBars(&self, p: *mut u32) -> Result<()> { unsafe { *p = if self.0.plain { ES_AUTOHSCROLL as u32 } else { WS_VSCROLL.0 | ES_AUTOVSCROLL as u32 | ES_MULTILINE as u32 } }; Ok(()) }
    fn TxGetPasswordChar(&self) -> Result<i8> { if self.0.secret.get() { Ok(b'*' as i8) } else { Err(S_FALSE.into()) } }
    fn TxGetAcceleratorPos(&self, p: *mut i32) -> Result<()> { unsafe { *p = -1 }; Ok(()) }
    fn TxGetExtent(&self, _: *mut SIZE) -> Result<()> { Err(E_NOTIMPL.into()) }
    fn OnTxCharFormatChange(&self, _: *const CHARFORMATW) -> Result<()> { Ok(()) }
    fn OnTxParaFormatChange(&self, _: *const PARAFORMAT) -> Result<()> { Ok(()) }
    fn TxGetPropertyBits(&self, mask: u32, p: *mut u32) -> Result<()> {
        let on = TXTBIT_DISABLEDRAG | TXTBIT_D2DDWRITE | if self.0.secret.get() { TXTBIT_USEPASSWORD } else { Default::default() } | if self.0.plain { Default::default() } else { TXTBIT_RICHTEXT | TXTBIT_MULTILINE | TXTBIT_WORDWRAP };
        unsafe { *p = mask & on };
        Ok(())
    }
    fn TxNotify(&self, what: u32, _: *mut c_void) -> Result<()> {
        if what == EN_CHANGE && !self.0.applying.get() { self.0.strayed.set(true); }
        Ok(())
    }
    fn TxImmGetContext(&self) -> HIMC { self.window().map_or(HIMC::default(), |h| unsafe { ImmGetContext(h) }) }
    fn TxImmReleaseContext(&self, c: HIMC) { if let Some(h) = self.window() { unsafe { let _ = ImmReleaseContext(h, c); } } }
    fn TxGetSelectionBarWidth(&self, p: *mut i32) -> Result<()> { unsafe { *p = 0 }; Ok(()) }
}

impl ITextHost2_Impl for Host_Impl {
    fn TxIsDoubleClickPending(&self) -> BOOL { false.into() }
    fn TxGetWindow(&self, p: *mut HWND) -> Result<()> { let h = self.window().ok_or(E_FAIL)?; unsafe { *p = h }; Ok(()) }
    fn TxSetForegroundWindow(&self) -> Result<()> { Ok(()) }
    fn TxGetPalette(&self) -> HPALETTE { HPALETTE::default() }
    fn TxGetEastAsianFlags(&self, p: *mut i32) -> Result<()> { unsafe { *p = 0 }; Ok(()) }
    fn TxSetCursor2(&self, cursor: HCURSOR, _: BOOL) -> HCURSOR { unsafe { SetCursor(Some(cursor)) } }
    fn TxFreeTextServicesNotification(&self) {}
    fn TxGetEditStyle(&self, _: u32, _: *mut u32) -> Result<()> { Err(E_NOTIMPL.into()) }
    fn TxGetWindowStyles(&self, _: *mut u32, _: *mut u32) -> Result<()> { Err(E_NOTIMPL.into()) }
    fn TxShowDropCaret(&self, _: BOOL, _: HDC, _: *mut RECT) -> Result<()> { Ok(()) }
    fn TxDestroyCaret(&self) -> Result<()> { Ok(()) }
    fn TxGetHorzExtent(&self, _: *mut i32) -> Result<()> { Err(E_NOTIMPL.into()) }
}

impl Host {
    fn redraw(&self) { if let Some(h) = self.window() { unsafe { let _ = InvalidateRect(Some(h), None, false); } } }
}

type Query = unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT;
static QUERY: OnceLock<Query> = OnceLock::new();

/// Answers for the interfaces the crate knows no IID of, and leaves the rest to it.
unsafe extern "system" fn query(this: *mut c_void, iid: *const GUID, out: *mut *mut c_void) -> HRESULT {
    unsafe {
        if *iid != IID_HOST && *iid != IID_HOST2 { return QUERY.get().unwrap()(this, iid, out); }
        ((**(this as *mut *mut IUnknown_Vtbl)).AddRef)(this);
        *out = this;
        S_OK
    }
}

pub fn services(shared: Rc<Shared>) -> Result<(ITextServices2, ITextHost2)> {
    static TABLE: OnceLock<ITextHost2_Vtbl> = OnceLock::new();
    unsafe {
        let host: ITextHost2 = Host(shared).into();
        let object = host.as_raw() as *mut *const ITextHost2_Vtbl;
        *object = TABLE.get_or_init(|| {
            let mut table = std::ptr::read(*object);
            let _ = QUERY.set(table.base__.base__.QueryInterface);
            table.base__.base__.QueryInterface = query;
            table
        });
        let dll = LoadLibraryW(w!("msftedit.dll"))?;
        let create = GetProcAddress(dll, s!("CreateTextServices")).ok_or_else(Error::from_thread)?;
        let create: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut *mut c_void) -> HRESULT = std::mem::transmute(create);
        let mut made = std::ptr::null_mut();
        create(std::ptr::null_mut(), host.as_raw(), &mut made).ok()?;
        let made = IUnknown::from_raw(made);
        let mut two = std::ptr::null_mut();
        made.query(&IID_SERVICES2, &mut two).ok()?;
        Ok((ITextServices2::from_raw(two), host))
    }
}
