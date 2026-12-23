//! The note as screen readers find it: the window, with RichEdit's text in it.
//! shortcut: chips are blank to one, and a table's cells aren't there; give each its own element with the real editor.
#![allow(non_snake_case)]
use std::cell::RefCell;
use std::ffi::c_void;
use std::rc::Rc;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::SAFEARRAY;
use windows::Win32::System::Ole::{SafeArrayCreateVector, SafeArrayPutElement};
use windows::Win32::System::Variant::{VARIANT, VT_I4};
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Controls::RichEdit::ITextServices2;
use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;
use windows::core::*;

/// `IRicheditWindowlessAccessibility` (TextServ.h), which the crate hasn't got.
#[interface("983e572d-20cd-460b-9104-83111592dd10")]
unsafe trait WindowlessAccess: IUnknown {
    fn CreateProvider(&self, site: *mut c_void, out: *mut *mut c_void) -> HRESULT;
}

type Text = Rc<RefCell<Option<IRawElementProviderFragment>>>;

#[implement(IRawElementProviderSimple, IRawElementProviderFragment, IRawElementProviderFragmentRoot)]
struct Root { window: HWND, text: Text }
/// Where RichEdit is among the elements.
#[implement(IRawElementProviderWindowlessSite)]
struct Site(IRawElementProviderFragment);

/// RichEdit's own element, inside `parent`.
pub fn inside(parent: IRawElementProviderFragment, services: &ITextServices2) -> Result<IRawElementProviderFragment> {
    let site: IRawElementProviderWindowlessSite = Site(parent).into();
    let mut made = std::ptr::null_mut();
    unsafe {
        services.cast::<WindowlessAccess>()?.CreateProvider(site.as_raw(), &mut made).ok()?;
        IRawElementProviderSimple::from_raw(made).cast()
    }
}

pub fn nothing<T>() -> Result<T> { Err(Error::empty()) }
impl Root { fn text(&self) -> Result<IRawElementProviderFragment> { self.text.borrow().clone().ok_or_else(Error::empty) } }

impl IRawElementProviderSimple_Impl for Root_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> { Ok(ProviderOptions_ServerSideProvider | ProviderOptions_UseComThreading) }
    fn GetPatternProvider(&self, _: UIA_PATTERN_ID) -> Result<IUnknown> { nothing() }
    fn GetPropertyValue(&self, _: UIA_PROPERTY_ID) -> Result<VARIANT> { Ok(VARIANT::default()) }
    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> { unsafe { UiaHostProviderFromHwnd(self.window) } }
}
impl IRawElementProviderFragment_Impl for Root_Impl {
    fn Navigate(&self, to: NavigateDirection) -> Result<IRawElementProviderFragment> {
        if to == NavigateDirection_FirstChild || to == NavigateDirection_LastChild { self.text() } else { nothing() }
    }
    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> { nothing() }
    fn BoundingRectangle(&self) -> Result<UiaRect> {
        let mut r = RECT::default();
        unsafe { GetWindowRect(self.window, &mut r)?; }
        Ok(UiaRect { left: r.left as f64, top: r.top as f64, width: (r.right - r.left) as f64, height: (r.bottom - r.top) as f64 })
    }
    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> { nothing() }
    fn SetFocus(&self) -> Result<()> { Ok(()) }
    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> { Ok(self.to_interface()) }
}
impl IRawElementProviderFragmentRoot_Impl for Root_Impl {
    fn ElementProviderFromPoint(&self, _: f64, _: f64) -> Result<IRawElementProviderFragment> { self.text() }
    fn GetFocus(&self) -> Result<IRawElementProviderFragment> { self.text() }
}
impl IRawElementProviderWindowlessSite_Impl for Site_Impl {
    fn GetAdjacentFragment(&self, to: NavigateDirection) -> Result<IRawElementProviderFragment> {
        if to == NavigateDirection_Parent { Ok(self.0.clone()) } else { nothing() }
    }
    fn GetRuntimeIdPrefix(&self) -> Result<*mut SAFEARRAY> {
        unsafe {
            let id = SafeArrayCreateVector(VT_I4, 0, 2);
            for (k, v) in [UiaAppendRuntimeId as i32, 1].iter().enumerate() { SafeArrayPutElement(id, &(k as i32), v as *const i32 as _)?; }
            Ok(id)
        }
    }
}

pub fn root(window: HWND, services: &ITextServices2) -> Result<IRawElementProviderSimple> {
    let text = Text::default();
    let root: IRawElementProviderFragment = Root { window, text: text.clone() }.into();
    // shortcut: these two keep each other, so neither is freed with the window; let go of the text when it closes.
    let made = inside(root.clone(), services)?;
    *text.borrow_mut() = Some(made);
    root.cast()
}
