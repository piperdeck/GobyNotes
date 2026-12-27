//! A box for one line of plain text: RichEdit again, but doing its own editing, undo and clipboard.
use crate::draw::Rgb;
use crate::host::{Shared, send, services, zoom};
use std::rc::Rc;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::ID2D1RenderTarget;
use windows::Win32::UI::Accessibility::IRawElementProviderFragment;
use windows::Win32::UI::Controls::RichEdit::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

pub struct Field { services: ITextServices2, _host: ITextHost2, shared: Rc<Shared>, scale: f32, pub focused: bool, pub lit: bool }

impl Field {
    /// `area` in pixels.
    pub fn new(window: HWND, area: RECT, size: f32, ink: Rgb, selected: Rgb, scale: f32) -> Result<Field> {
        let shared = Rc::new(Shared::new(size, ink, "Segoe UI", true));
        shared.window.set(window);
        shared.area.set(area);
        shared.ink.set(crate::draw::bgr(ink));
        shared.selected.set(crate::draw::bgr(selected));
        let (services, host) = services(shared.clone())?;
        unsafe { services.OnTxInPlaceActivate(&mut { area })?; services.OnTxUIActivate()?; }
        let field = Field { services, _host: host, shared, scale, focused: false, lit: true };
        field.place(area)?;
        Ok(field)
    }
    pub fn send(&self, message: u32, w: usize, l: isize) -> (bool, LRESULT) { send(&self.services, message, w, l) }
    pub fn text(&self) -> String {
        let mut out = vec![0u16; self.send(WM_GETTEXTLENGTH, 0, 0).1.0 as usize + 1];
        let n = self.send(WM_GETTEXT, out.len(), out.as_mut_ptr() as isize).1.0 as usize;
        String::from_utf16_lossy(&out[..n.min(out.len())])
    }
    pub fn set(&self, text: &str) {
        self.send(WM_SETTEXT, 0, HSTRING::from(text).as_ptr() as isize);
        self.send(windows::Win32::UI::Controls::EM_SETSEL, usize::MAX, -1);
    }
    pub fn place(&self, area: RECT) -> Result<()> {
        self.shared.area.set(area);
        let bits = TXTBIT_CLIENTRECTCHANGE | TXTBIT_EXTENTCHANGE;
        unsafe { self.services.OnTxPropertyBitsChange(bits, bits)?; }
        // (It forgets this while it has no room.)
        zoom(&self.services, self.scale);
        Ok(())
    }
    /// For a password: what's typed doesn't show, and can't be copied.
    pub fn hide(&self) { self.shared.secret.set(true); unsafe { let _ = self.services.OnTxPropertyBitsChange(TXTBIT_USEPASSWORD, TXTBIT_USEPASSWORD); } }
    pub fn focus(&mut self, on: bool) {
        if self.focused == on { return; }
        (self.focused, self.lit) = (on, true);
        self.send(if on { WM_SETFOCUS } else { WM_KILLFOCUS }, 0, 0);
    }
    /// The caret's left, top and height, in pixels.
    pub fn caret(&self) -> Option<(i32, i32, i32)> { (self.focused && self.lit).then(|| self.shared.caret.get()) }
    pub fn draw(&self, to: &ID2D1RenderTarget) -> Result<()> { crate::host::draw(&self.services, to, self.shared.area.get(), None) }
    /// On its own in a window, for screen readers.
    pub fn root(&self, window: HWND) -> Result<windows::Win32::UI::Accessibility::IRawElementProviderSimple> { crate::access::root(window, &self.services, false) }
    pub fn element(&self, parent: IRawElementProviderFragment) -> Result<IRawElementProviderFragment> { crate::access::inside(parent, &self.services) }
}
