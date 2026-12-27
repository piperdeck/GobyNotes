//! The note as screen readers find it: the window, with RichEdit's text in it, the bar's buttons, and what's in the text but
//! isn't text to RichEdit: chips, and tables with their cells.
//! shortcut: a cell's an element with its text as its name, not text to move through; give it its editor's own if that's missed.
#![allow(non_snake_case)]
use crate::bar::Button;
use crate::window::{self, NoteWindow, PRESS};
use std::cell::RefCell;
use std::ffi::c_void;
use std::rc::Rc;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::SAFEARRAY;
use windows::Win32::System::Ole::{SafeArrayCreateVector, SafeArrayPutElement};
use windows::Win32::System::Variant::{VARIANT, VT_I4};
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Controls::RichEdit::ITextServices2;
use windows::Win32::UI::WindowsAndMessaging::{GetWindowRect, PostMessageW};
use windows::core::*;

/// `IRicheditWindowlessAccessibility` (TextServ.h), which the crate hasn't got.
#[interface("983e572d-20cd-460b-9104-83111592dd10")]
unsafe trait WindowlessAccess: IUnknown {
    fn CreateProvider(&self, site: *mut c_void, out: *mut *mut c_void) -> HRESULT;
}

type Text = Rc<RefCell<Option<IRawElementProviderFragment>>>;

#[implement(IRawElementProviderSimple, IRawElementProviderFragment, IRawElementProviderFragmentRoot)]
struct Root { window: HWND, text: Text, bar: bool }
/// One of the bar's buttons.
#[implement(IRawElementProviderSimple, IRawElementProviderFragment, IInvokeProvider, IToggleProvider)]
struct Press { window: HWND, button: Button, root: IRawElementProviderFragment }
/// A chip or a table, by where it is in the text, or one of a table's cells.
#[implement(IRawElementProviderSimple, IRawElementProviderFragment, IInvokeProvider, IGridProvider, IGridItemProvider)]
struct Thing { window: HWND, at: usize, cell: Option<(usize, usize)>, root: IRawElementProviderFragment }
/// Where RichEdit is among the elements.
#[implement(IRawElementProviderWindowlessSite)]
struct Site { root: IRawElementProviderFragment, window: Option<HWND> }

/// RichEdit's own element, inside `parent`.
pub fn inside(parent: IRawElementProviderFragment, services: &ITextServices2) -> Result<IRawElementProviderFragment> { beside(parent, services, None) }
/// `window`: the bar's buttons are after it.
fn beside(root: IRawElementProviderFragment, services: &ITextServices2, window: Option<HWND>) -> Result<IRawElementProviderFragment> {
    let site: IRawElementProviderWindowlessSite = Site { root, window }.into();
    let mut made = std::ptr::null_mut();
    unsafe {
        services.cast::<WindowlessAccess>()?.CreateProvider(site.as_raw(), &mut made).ok()?;
        IRawElementProviderSimple::from_raw(made).cast()
    }
}

pub fn nothing<T>() -> Result<T> { Err(Error::empty()) }
fn note(window: HWND) -> Result<std::cell::Ref<'static, NoteWindow>> { window::of(window).and_then(|w| w.try_borrow().ok()).ok_or_else(|| Error::from(E_FAIL)) }
/// The window's focus went to this button (none: back to the text).
pub fn tell(root: &IRawElementProviderSimple, window: HWND, button: Option<Button>) -> Result<()> {
    let root: IRawElementProviderFragment = root.cast()?;
    let it = match button { Some(button) => Press { window, button, root }.into(), None => unsafe { root.Navigate(NavigateDirection_FirstChild)?.cast::<IRawElementProviderSimple>()? } };
    unsafe { UiaRaiseAutomationEvent(&it, UIA_AutomationFocusChangedEventId) }
}
impl Root { fn text(&self) -> Result<IRawElementProviderFragment> { self.text.borrow().clone().ok_or_else(Error::empty) } }

impl IRawElementProviderSimple_Impl for Root_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> { Ok(ProviderOptions_ServerSideProvider | ProviderOptions_UseComThreading) }
    fn GetPatternProvider(&self, _: UIA_PATTERN_ID) -> Result<IUnknown> { nothing() }
    fn GetPropertyValue(&self, _: UIA_PROPERTY_ID) -> Result<VARIANT> { Ok(VARIANT::default()) }
    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> { unsafe { UiaHostProviderFromHwnd(self.window) } }
}
impl IRawElementProviderFragment_Impl for Root_Impl {
    fn Navigate(&self, to: NavigateDirection) -> Result<IRawElementProviderFragment> {
        if to == NavigateDirection_LastChild && self.bar { return match note(self.window)?.view.things().last() { Some(at) => Ok(thing(self.window, *at, None, &self.to_interface())), None => self.button(Button::Close) }; }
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
impl Root_Impl { fn button(&self, button: Button) -> Result<IRawElementProviderFragment> { Ok(Press { window: self.window, button, root: self.to_interface() }.into()) } }
impl IRawElementProviderSimple_Impl for Press_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> { Ok(ProviderOptions_ServerSideProvider | ProviderOptions_UseComThreading) }
    fn GetPatternProvider(&self, what: UIA_PATTERN_ID) -> Result<IUnknown> {
        if what == UIA_TogglePatternId && self.button.is_switch() { Ok(self.to_interface::<IToggleProvider>().into()) }
        else if what == UIA_InvokePatternId && !self.button.is_switch() { Ok(self.to_interface::<IInvokeProvider>().into()) }
        else { nothing() }
    }
    fn GetPropertyValue(&self, what: UIA_PROPERTY_ID) -> Result<VARIANT> {
        let n = note(self.window)?;
        Ok(if what == UIA_NamePropertyId { VARIANT::from(if self.button == Button::Style { format!("Text Style: {}", n.style_name()) } else { self.button.name().into() }.as_str()) }
        else if what == UIA_ControlTypePropertyId { VARIANT::from(UIA_ButtonControlTypeId.0) }
        else if what == UIA_HasKeyboardFocusPropertyId { VARIANT::from(n.bar_focus == Some(self.button)) }
        else if what == UIA_IsOffscreenPropertyId { VARIANT::from(n.button_place(self.button).is_none()) }
        else if what == UIA_IsKeyboardFocusablePropertyId || what == UIA_IsControlElementPropertyId || what == UIA_IsContentElementPropertyId { VARIANT::from(true) }
        else { VARIANT::default() })
    }
    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> { nothing() }
}
impl IRawElementProviderFragment_Impl for Press_Impl {
    fn Navigate(&self, to: NavigateDirection) -> Result<IRawElementProviderFragment> {
        let at = Button::ALL.iter().position(|b| *b == self.button).unwrap();
        let next = if to == NavigateDirection_Parent { return Ok(self.root.clone()) } else if to == NavigateDirection_NextSibling { at + 1 }
            else if to == NavigateDirection_PreviousSibling { if at == 0 { return unsafe { self.root.Navigate(NavigateDirection_FirstChild) }; } at - 1 } else { return nothing() };
        if next == Button::ALL.len() { return note(self.window)?.view.things().first().map_or_else(nothing, |at| Ok(thing(self.window, *at, None, &self.root))); }
        Button::ALL.get(next).map_or_else(nothing, |b| Ok(Press { window: self.window, button: *b, root: self.root.clone() }.into()))
    }
    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> { runtime_id(&[2 + self.button as i32]) }
    fn BoundingRectangle(&self) -> Result<UiaRect> {
        let r = note(self.window)?.button_place(self.button).unwrap_or_default();
        Ok(UiaRect { left: r.left as f64, top: r.top as f64, width: (r.right - r.left) as f64, height: (r.bottom - r.top) as f64 })
    }
    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> { nothing() }
    fn SetFocus(&self) -> Result<()> { window::of(self.window).and_then(|w| w.try_borrow_mut().ok()).ok_or(E_FAIL)?.focus_bar(Some(self.button)) }
    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> { self.root.cast() }
}
fn thing(window: HWND, at: usize, cell: Option<(usize, usize)>, root: &IRawElementProviderFragment) -> IRawElementProviderFragment { Thing { window, at, cell, root: root.clone() }.into() }
impl Thing_Impl {
    fn beside(&self, at: usize, cell: Option<(usize, usize)>) -> Result<IRawElementProviderFragment> { Ok(thing(self.window, at, cell, &self.root)) }
    /// How many rows and columns, if it's a table or in one.
    fn grid(&self) -> Result<(usize, usize)> { note(self.window)?.view.grid(self.at).ok_or_else(Error::empty) }
}
impl IRawElementProviderSimple_Impl for Thing_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> { Ok(ProviderOptions_ServerSideProvider | ProviderOptions_UseComThreading) }
    fn GetPatternProvider(&self, what: UIA_PATTERN_ID) -> Result<IUnknown> {
        let table = self.grid().is_ok();
        if what == UIA_GridPatternId && table && self.cell.is_none() { Ok(self.to_interface::<IGridProvider>().into()) }
        else if what == UIA_GridItemPatternId && self.cell.is_some() { Ok(self.to_interface::<IGridItemProvider>().into()) }
        else if what == UIA_InvokePatternId && (!table || self.cell.is_some()) { Ok(self.to_interface::<IInvokeProvider>().into()) }
        else { nothing() }
    }
    fn GetPropertyValue(&self, what: UIA_PROPERTY_ID) -> Result<VARIANT> {
        let n = note(self.window)?;
        let table = n.view.grid(self.at).is_some();
        Ok(if what == UIA_NamePropertyId { VARIANT::from(n.view.thing_name(self.at, self.cell).as_str()) }
        else if what == UIA_ControlTypePropertyId { VARIANT::from(if self.cell.is_some() { UIA_DataItemControlTypeId } else if table { UIA_TableControlTypeId } else if n.view.is_link_at(self.at) { UIA_HyperlinkControlTypeId } else { UIA_ButtonControlTypeId }.0) }
        else if what == UIA_HasKeyboardFocusPropertyId { VARIANT::from(self.cell.is_some() && n.view.focused_cell() == self.cell.map(|c| (self.at, c))) }
        else if what == UIA_IsKeyboardFocusablePropertyId { VARIANT::from(self.cell.is_some()) }
        else if what == UIA_IsOffscreenPropertyId { VARIANT::from(!n.thing_shows(self.at, self.cell)) }
        else if what == UIA_IsControlElementPropertyId || what == UIA_IsContentElementPropertyId { VARIANT::from(true) }
        else { VARIANT::default() })
    }
    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> { nothing() }
}
impl IRawElementProviderFragment_Impl for Thing_Impl {
    fn Navigate(&self, to: NavigateDirection) -> Result<IRawElementProviderFragment> {
        let step = if to == NavigateDirection_NextSibling { 1 } else if to == NavigateDirection_PreviousSibling { -1 } else { 0isize };
        if let Some((row, column)) = self.cell {
            if to == NavigateDirection_Parent { return self.beside(self.at, None); }
            let (rows, columns) = self.grid()?;
            let next = ((row * columns + column) as isize).checked_add(step).filter(|n| step != 0 && (0..(rows * columns) as isize).contains(n));
            return next.map_or_else(nothing, |n| self.beside(self.at, Some((n as usize / columns, n as usize % columns))));
        }
        if to == NavigateDirection_Parent { return Ok(self.root.clone()); }
        if step == 0 { let (rows, columns) = self.grid()?; return self.beside(self.at, Some(if to == NavigateDirection_FirstChild { (0, 0) } else { (rows - 1, columns - 1) })); }
        let all = note(self.window)?.view.things();
        let here = all.partition_point(|at| *at < self.at) as isize;
        if here == 0 && step < 0 { return Ok(Press { window: self.window, button: Button::Close, root: self.root.clone() }.into()); }
        all.get((here + step) as usize).map_or_else(nothing, |at| self.beside(*at, None))
    }
    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        let own = [1000 + self.at as i32];
        match self.cell { Some((r, c)) => runtime_id(&[own[0], r as i32, c as i32]), None => runtime_id(&own) }
    }
    fn BoundingRectangle(&self) -> Result<UiaRect> {
        let r = note(self.window)?.thing_place(self.at, self.cell).unwrap_or_default();
        Ok(UiaRect { left: r.left as f64, top: r.top as f64, width: (r.right - r.left) as f64, height: (r.bottom - r.top) as f64 })
    }
    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> { nothing() }
    fn SetFocus(&self) -> Result<()> {
        let Some((row, column)) = self.cell else { return Ok(()) };
        window::of(self.window).and_then(|w| w.try_borrow_mut().ok()).ok_or(E_FAIL)?.view.edit_cell(self.at, row, column)
    }
    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> { self.root.cast() }
}
impl IInvokeProvider_Impl for Thing_Impl { fn Invoke(&self) -> Result<()> { if self.cell.is_some() { self.SetFocus() } else { unsafe { PostMessageW(Some(self.window), PRESS, WPARAM(usize::MAX), LPARAM(self.at as isize)) } } } }
impl IGridProvider_Impl for Thing_Impl {
    fn GetItem(&self, row: i32, column: i32) -> Result<IRawElementProviderSimple> {
        let (rows, columns) = self.grid()?;
        if row < 0 || column < 0 || row as usize >= rows || column as usize >= columns { return Err(E_INVALIDARG.into()); }
        self.beside(self.at, Some((row as usize, column as usize)))?.cast()
    }
    fn RowCount(&self) -> Result<i32> { Ok(self.grid()?.0 as i32) }
    fn ColumnCount(&self) -> Result<i32> { Ok(self.grid()?.1 as i32) }
}
impl IGridItemProvider_Impl for Thing_Impl {
    fn Row(&self) -> Result<i32> { Ok(self.cell.unwrap_or_default().0 as i32) }
    fn Column(&self) -> Result<i32> { Ok(self.cell.unwrap_or_default().1 as i32) }
    fn RowSpan(&self) -> Result<i32> { Ok(1) }
    fn ColumnSpan(&self) -> Result<i32> { Ok(1) }
    fn ContainingGrid(&self) -> Result<IRawElementProviderSimple> { self.beside(self.at, None)?.cast() }
}
// (Pressed once the caller has its answer, as it may open a menu.)
impl IInvokeProvider_Impl for Press_Impl { fn Invoke(&self) -> Result<()> { unsafe { PostMessageW(Some(self.window), PRESS, WPARAM(self.button as usize), LPARAM(0)) } } }
impl IToggleProvider_Impl for Press_Impl {
    fn Toggle(&self) -> Result<()> { unsafe { PostMessageW(Some(self.window), PRESS, WPARAM(self.button as usize), LPARAM(0)) } }
    fn ToggleState(&self) -> Result<ToggleState> { Ok(if note(self.window)?.lit(self.button) { ToggleState_On } else { ToggleState_Off }) }
}
impl IRawElementProviderFragmentRoot_Impl for Root_Impl {
    fn ElementProviderFromPoint(&self, x: f64, y: f64) -> Result<IRawElementProviderFragment> {
        if self.bar {
            let n = note(self.window)?;
            if let Some(b) = n.button_at_screen(x as i32, y as i32) { return self.button(b); }
            let holds = |cell, at| n.thing_place(at, cell).is_some_and(|r| x >= r.left as f64 && x < r.right as f64 && y >= r.top as f64 && y < r.bottom as f64);
            if let Some(at) = n.view.things().into_iter().find(|at| holds(None, *at)) {
                let (rows, columns) = n.view.grid(at).unwrap_or_default();
                return Ok(thing(self.window, at, (0..rows).flat_map(|r| (0..columns).map(move |c| (r, c))).find(|c| holds(Some(*c), at)), &self.to_interface()));
            }
        }
        self.text()
    }
    fn GetFocus(&self) -> Result<IRawElementProviderFragment> {
        if !self.bar { return self.text(); }
        let n = note(self.window)?;
        match (n.bar_focus, n.view.focused_cell()) { (Some(b), _) => self.button(b), (_, Some((at, cell))) => Ok(thing(self.window, at, Some(cell), &self.to_interface())), _ => self.text() }
    }
}
impl IRawElementProviderWindowlessSite_Impl for Site_Impl {
    fn GetAdjacentFragment(&self, to: NavigateDirection) -> Result<IRawElementProviderFragment> {
        if to == NavigateDirection_Parent { return Ok(self.root.clone()); }
        match self.window { Some(window) if to == NavigateDirection_NextSibling => Ok(Press { window, button: Button::ALL[0], root: self.root.clone() }.into()), _ => nothing() }
    }
    fn GetRuntimeIdPrefix(&self) -> Result<*mut SAFEARRAY> { runtime_id(&[1]) }
}
fn runtime_id(own: &[i32]) -> Result<*mut SAFEARRAY> {
    unsafe {
        let id = SafeArrayCreateVector(VT_I4, 0, own.len() as u32 + 1);
        for (k, v) in std::iter::once(&(UiaAppendRuntimeId as i32)).chain(own).enumerate() { SafeArrayPutElement(id, &(k as i32), v as *const i32 as _)?; }
        Ok(id)
    }
}

/// `bar`: it's a note's window, with the bar's buttons.
pub fn root(window: HWND, services: &ITextServices2, bar: bool) -> Result<IRawElementProviderSimple> {
    let text = Text::default();
    let root: IRawElementProviderFragment = Root { window, text: text.clone(), bar }.into();
    // shortcut: these two keep each other, so neither is freed with the window; let go of the text when it closes.
    let made = beside(root.clone(), services, bar.then_some(window))?;
    *text.borrow_mut() = Some(made);
    root.cast()
}
