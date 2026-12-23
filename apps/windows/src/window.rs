//! A note's window: no frame of Windows', but still its shadow, resizing and snapping.
use crate::draw::*;
use crate::host::FOCUS_ME;
use crate::view::{MARGIN, Mods, View};
use goby_core::editor::ffi::Bound;
use goby_core::editor::{Editor, Input, Settings};
use std::cell::RefCell;
use std::rc::Rc;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Accessibility::{IRawElementProviderSimple, UiaReturnRawElementProvider, UiaRootObjectId};
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

const BAR: f32 = 30.0;
const BLINK: usize = 0x60B1;

/// shortcut: the defaults, until there are settings.
pub fn settings() -> Settings { Settings { auto_pairs: "([{<\"'`".encode_utf16().collect(), ..Default::default() } }

/// Before anything else on the thread.
pub fn start() -> Result<Rc<Gfx>> {
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    Ok(Rc::new(Gfx::new()?))
}

pub fn is_dark() -> bool {
    let (mut light, mut size) = (1u32, 4u32);
    unsafe { let _ = RegGetValueW(HKEY_CURRENT_USER, w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"), w!("AppsUseLightTheme"), RRF_RT_REG_DWORD, None, Some(&mut light as *mut _ as _), Some(&mut size)); }
    light == 0
}

/// The note's own paper and size.
pub fn look(ed: &Editor, dark: bool) -> Look {
    let note = ed.content.to_note();
    Look::new(note.get("color").and_then(|v| v.as_str()).unwrap_or(""), note.get("fontSize").and_then(|v| v.as_f64()).unwrap_or(14.0) as f32, dark)
}

/// The text's place in a window this big.
pub fn text_area(width: i32, height: i32, scale: f32) -> RECT {
    let p = |v: f32| (v * scale).round() as i32;
    RECT { left: p(MARGIN), top: p(BAR + 4.0), right: (width - p(14.0)).max(p(MARGIN) + 40), bottom: height.max(p(BAR + 4.0) + 20) }
}

/// The paper, the bar and the text.
pub fn draw(view: &mut View, to: &ID2D1RenderTarget, scale: f32, width: i32) -> Result<()> {
    unsafe {
        to.BeginDraw();
        to.SetTransform(&windows_numerics::Matrix3x2::identity());
        to.Clear(Some(&color(view.look.paper, 1.0)));
        let done = view.draw(to);
        let pen = Pen::new(to, scale)?;
        pen.points(true);
        let x = width as f32 / scale - 20.0;
        for s in [1.0, -1.0] { pen.line(&[(x - 5.0, 15.0 - 5.0 * s), (x + 5.0, 15.0 + 5.0 * s)], view.look.ink(), 1.0); }
        pen.points(false);
        to.EndDraw(None, None)?;
        done
    }
}

pub struct NoteWindow { pub view: View, pub handle: HWND, gfx: Rc<Gfx>, scale: f32, target: Option<ID2D1HwndRenderTarget>, high: Option<u16>, access: Option<IRawElementProviderSimple>, fixed_theme: bool, ends_app: bool,
    /// Done as it closes.
    pub closing: Option<Box<dyn FnOnce()>> }

pub fn held(key: VIRTUAL_KEY) -> bool { unsafe { GetKeyState(key.0 as i32) < 0 } }

impl NoteWindow {
    /// `dark`: always, or never (none: as Windows is).
    pub fn open(ed: Editor, bound: Option<Bound>, gfx: Rc<Gfx>, dark: Option<bool>, size: (f32, f32), ends_app: bool) -> Result<&'static RefCell<NoteWindow>> {
        unsafe {
            let module = GetModuleHandleW(None)?;
            let class = WNDCLASSW { lpfnWndProc: Some(procedure), hInstance: module.into(), lpszClassName: w!("GobyNote"), style: CS_DBLCLKS, ..Default::default() };
            RegisterClassW(&class);
            let handle = CreateWindowExW(WINDOW_EX_STYLE(0), w!("GobyNote"), w!("Goby"), WS_OVERLAPPEDWINDOW, CW_USEDEFAULT, CW_USEDEFAULT, 460, 640, None, None, Some(module.into()), None)?;
            let scale = GetDpiForWindow(handle) as f32 / 96.0;
            let look = look(&ed, dark.unwrap_or_else(is_dark));
            let view = View::new(ed, bound, gfx.clone(), look, scale, handle, text_area(460, 640, scale))?;
            // shortcut: never freed; the window lives as long as the app, or a check.
            let it: &'static RefCell<NoteWindow> = Box::leak(Box::new(RefCell::new(NoteWindow { view, handle, gfx, scale, target: None, high: None, access: None, fixed_theme: dark.is_some(), ends_app, closing: None })));
            SetWindowLongPtrW(handle, GWLP_USERDATA, it as *const _ as isize);
            it.borrow().frame();
            SetWindowPos(handle, None, 0, 0, (size.0 * scale) as i32, (size.1 * scale) as i32, SWP_NOMOVE | SWP_NOZORDER | SWP_FRAMECHANGED)?;
            let _ = ShowWindow(handle, SW_SHOW);
            Ok(it)
        }
    }
    fn frame(&self) {
        unsafe {
            let dark = BOOL::from(self.view.look.dark);
            let _ = DwmSetWindowAttribute(self.handle, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as _, 4);
        }
    }
    fn size(&self) -> (i32, i32) { let mut r = RECT::default(); unsafe { let _ = GetClientRect(self.handle, &mut r); } (r.right, r.bottom) }
    fn redraw(&self) { unsafe { let _ = InvalidateRect(Some(self.handle), None, false); } }

    pub fn paint(&mut self) -> Result<()> {
        let (w, h) = self.size();
        if w == 0 || h == 0 { return Ok(()); }
        if self.target.is_none() {
            let how = D2D1_RENDER_TARGET_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE }, dpiX: 96.0, dpiY: 96.0, ..Default::default() };
            let on = D2D1_HWND_RENDER_TARGET_PROPERTIES { hwnd: self.handle, pixelSize: D2D_SIZE_U { width: w as u32, height: h as u32 }, presentOptions: D2D1_PRESENT_OPTIONS_IMMEDIATELY };
            self.target = Some(unsafe { self.gfx.d2d.CreateHwndRenderTarget(&how, &on)? });
        }
        let to = self.target.clone().unwrap();
        let done = draw(&mut self.view, &to, self.scale, w);
        // The graphics card went away (a sleep, a driver's update): another is made next time.
        if done.is_err() { self.target = None; }
        done
    }

    fn resized(&mut self) -> Result<()> {
        let (w, h) = self.size();
        if let Some(t) = &self.target { unsafe { if t.Resize(&D2D_SIZE_U { width: w as u32, height: h as u32 }).is_err() { self.target = None; } } }
        self.view.place(text_area(w, h, self.scale))?;
        self.redraw();
        Ok(())
    }

    fn pasted(&self) -> Option<String> {
        unsafe {
            OpenClipboard(Some(self.handle)).ok()?;
            let text = GetClipboardData(CF_UNICODETEXT.0 as u32).ok().and_then(|h| {
                let h = HGLOBAL(h.0);
                let p = GlobalLock(h) as *const u16;
                if p.is_null() { return None; }
                let most = GlobalSize(h) / 2;
                let all = std::slice::from_raw_parts(p, most);
                let text = String::from_utf16_lossy(&all[..all.iter().position(|c| *c == 0).unwrap_or(most)]);
                let _ = GlobalUnlock(h);
                Some(text)
            });
            let _ = CloseClipboard();
            text
        }
    }
    fn copy(&self) -> Result<bool> {
        let text = self.view.copy();
        if text.is_empty() { return Ok(false); }
        let text: Vec<u16> = text.encode_utf16().chain([0]).collect();
        unsafe {
            OpenClipboard(Some(self.handle))?;
            let put = (|| {
                EmptyClipboard()?;
                let h = GlobalAlloc(GMEM_MOVEABLE, text.len() * 2)?;
                std::ptr::copy_nonoverlapping(text.as_ptr(), GlobalLock(h) as *mut u16, text.len());
                let _ = GlobalUnlock(h);
                SetClipboardData(CF_UNICODETEXT.0 as u32, Some(HANDLE(h.0)))
            })();
            let _ = CloseClipboard();
            put.map(|_| true)
        }
    }

    /// Some: Windows needn't do anything more with it.
    fn message(&mut self, message: u32, w: WPARAM, l: LPARAM) -> Result<Option<LRESULT>> {
        let at = || ((l.0 & 0xFFFF) as i16 as i32, (l.0 >> 16 & 0xFFFF) as i16 as i32);
        const DONE: Option<LRESULT> = Some(LRESULT(0));
        Ok(match message {
            WM_PAINT => {
                self.paint()?;
                unsafe { let _ = ValidateRect(Some(self.handle), None); }
                DONE
            }
            WM_ERASEBKGND => Some(LRESULT(1)),
            WM_SIZE => { self.resized()?; DONE }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                let m = Mods { ctrl: held(VK_CONTROL), shift: held(VK_SHIFT), alt: held(VK_MENU) };
                let key = VIRTUAL_KEY(w.0 as u16);
                match (key, m.ctrl, m.shift, m.alt) {
                    (VK_W, true, false, false) => unsafe { PostMessageW(Some(self.handle), WM_CLOSE, WPARAM(0), LPARAM(0))?; }
                    (VK_C, true, false, false) => { self.copy()?; }
                    (VK_X, true, false, false) => if self.copy()? { self.view.act(Input::DeleteSelection)?; }
                    (VK_V, true, shift, false) => if let Some(text) = self.pasted() { self.view.act(Input::Paste { text, plain: shift })?; }
                    _ => if !self.view.key(key, &m)? { return Ok(None); }
                }
                self.redraw();
                DONE
            }
            WM_CHAR => {
                let c = w.0 as u16;
                let text = match (c, self.high.take()) {
                    (0xD800..=0xDBFF, _) => { self.high = Some(c); return Ok(DONE); }
                    (0xDC00..=0xDFFF, Some(high)) => String::from_utf16_lossy(&[high, c]),
                    // A key's own control character (Return, Ctrl+B): the key did it already.
                    (0..=0x1F | 0x7F, _) => return Ok(DONE),
                    _ => String::from_utf16_lossy(&[c]),
                };
                self.view.typed(&text)?;
                DONE
            }
            WM_IME_STARTCOMPOSITION..=WM_IME_KEYLAST | WM_IME_SETCONTEXT..=WM_IME_KEYUP => { let out = self.view.message(message, w, l)?; self.redraw(); out }
            WM_SETFOCUS | WM_KILLFOCUS => {
                let on = message == WM_SETFOCUS;
                self.view.focus_all(on)?;
                unsafe { if on { SetTimer(Some(self.handle), BLINK, GetCaretBlinkTime(), None); } else { let _ = KillTimer(Some(self.handle), BLINK); } }
                self.redraw();
                DONE
            }
            WM_TIMER if w.0 == BLINK => { self.view.lit = !self.view.lit; self.redraw(); DONE }
            WM_LBUTTONDOWN => {
                let (x, y) = at();
                let (x, y) = (x as f32 / self.scale, y as f32 / self.scale);
                if y < BAR { if x > self.size().0 as f32 / self.scale - 40.0 { unsafe { PostMessageW(Some(self.handle), WM_CLOSE, WPARAM(0), LPARAM(0))?; } } return Ok(DONE); }
                if !self.view.press(x, y, held(VK_MENU))? { self.view.message(message, w, l)?; }
                self.redraw();
                DONE
            }
            WM_LBUTTONUP | WM_LBUTTONDBLCLK => {
                if self.view.editing().is_none() { self.view.message(message, w, l)?; self.view.settle()?; }
                self.redraw();
                DONE
            }
            WM_MOUSEMOVE | WM_MOUSEWHEEL | WM_TIMER | WM_CAPTURECHANGED => { if self.view.editing().is_none() || message == WM_MOUSEWHEEL { self.view.send(message, w.0, l.0); self.redraw(); } DONE }
            WM_SETCURSOR if l.0 & 0xFFFF == HTCLIENT as isize => { unsafe { SetCursor(LoadCursorW(None, IDC_IBEAM).ok()); } Some(LRESULT(1)) }
            WM_SETTINGCHANGE if !self.fixed_theme => {
                let now = Look::new(self.view.ed.content.to_note().get("color").and_then(|v| v.as_str()).unwrap_or(""), self.view.look.size, is_dark());
                if now != self.view.look { self.view.paint_with(now)?; self.frame(); self.redraw(); }
                None
            }
            // The whole window is ours but for the borders that resize it, which Windows keeps outside what shows.
            WM_NCCALCSIZE if w.0 != 0 => unsafe {
                let r = l.0 as *mut RECT;
                let top = (*r).top;
                DefWindowProcW(self.handle, message, w, l);
                (*r).top = top + if IsZoomed(self.handle).as_bool() { GetSystemMetricsForDpi(SM_CYSIZEFRAME, GetDpiForWindow(self.handle)) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, GetDpiForWindow(self.handle)) } else { 0 };
                DONE
            },
            WM_NCHITTEST => unsafe {
                let found = DefWindowProcW(self.handle, message, w, l);
                if found.0 != HTCLIENT as isize { return Ok(Some(found)); }
                let (x, y) = at();
                let mut p = POINT { x, y };
                let _ = ScreenToClient(self.handle, &mut p);
                let (x, y) = (p.x as f32 / self.scale, p.y as f32 / self.scale);
                Some(LRESULT(if y < 5.0 && !IsZoomed(self.handle).as_bool() { HTTOP } else if y < BAR && x < self.size().0 as f32 / self.scale - 40.0 { HTCAPTION } else { HTCLIENT } as isize))
            },
            WM_GETOBJECT if l.0 as i32 == UiaRootObjectId => {
                if self.access.is_none() { self.access = Some(self.view.automation()?); }
                Some(unsafe { UiaReturnRawElementProvider(self.handle, w, l, self.access.as_ref()) })
            }
            WM_DESTROY => { if let Some(f) = self.closing.take() { f(); } if self.ends_app { unsafe { PostQuitMessage(0) } } DONE }
            _ => None,
        })
    }
}

extern "system" fn procedure(handle: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if message == FOCUS_ME { let _ = SetFocus(Some(handle)); return LRESULT(0); }
        let it = GetWindowLongPtrW(handle, GWLP_USERDATA) as *const RefCell<NoteWindow>;
        // Busy: this came from inside another message (RichEdit capturing the mouse), and isn't one the view needs.
        if !it.is_null() && let Ok(mut it) = (*it).try_borrow_mut() {
            match it.message(message, w, l) {
                Ok(Some(out)) => return out,
                Ok(None) => {}
                Err(e) => eprintln!("Goby: message {message:#x}: {e}"),
            }
        }
        DefWindowProcW(handle, message, w, l)
    }
}

/// Does what's waiting, then returns.
pub fn settle() {
    unsafe {
        let mut m = MSG::default();
        while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() { let _ = TranslateMessage(&m); DispatchMessageW(&m); }
    }
}
pub fn run() {
    unsafe {
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() { let _ = TranslateMessage(&m); DispatchMessageW(&m); }
    }
}
