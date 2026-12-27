//! A form as screen readers find it: its sections, words and controls, in order.
#![allow(non_snake_case)]
use crate::access::nothing;
use crate::form::{Control, Form, Spot};
use std::cell::{Cell, Ref, RefCell};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::{Rc, Weak};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::Com::SAFEARRAY;
use windows::Win32::System::Ole::{SafeArrayCreateVector, SafeArrayPutElement};
use windows::Win32::System::Variant::{VARIANT, VT_I4};
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

/// Weak, as the form holds on to its boxes' elements.
type Shared = Weak<RefCell<Form>>;

#[implement(IRawElementProviderSimple, IRawElementProviderFragment, IRawElementProviderFragmentRoot)]
struct Root { form: Shared, window: HWND }
#[implement(IRawElementProviderSimple, IRawElementProviderFragment, IInvokeProvider, IToggleProvider, ISelectionItemProvider, IExpandCollapseProvider, IValueProvider)]
struct Element { form: Shared, window: HWND, spot: Spot }

pub fn root(form: &Rc<RefCell<Form>>, window: HWND) -> IRawElementProviderSimple { Root { form: Rc::downgrade(form), window }.into() }
fn element(form: &Shared, window: HWND, spot: Spot) -> IRawElementProviderFragment { Element { form: form.clone(), window, spot }.into() }
fn number(spot: &Spot) -> u64 { let mut h = DefaultHasher::new(); spot.hash(&mut h); h.finish() }

/// Something to do with the form, if it's there and free.
fn with<T>(form: &Shared, f: impl FnOnce(Ref<Form>) -> Result<T>) -> Result<T> { let it = form.upgrade().ok_or(E_FAIL)?; let r = it.try_borrow().map_err(|_| Error::from(E_FAIL))?; f(r) }

/// Tells screen readers when the focus is somewhere new.
pub fn tell(form: &Rc<RefCell<Form>>, window: HWND, told: &Cell<u64>) {
    let Ok(Some(spot)) = form.try_borrow().map(|f| f.focus.clone()) else { return };
    // (And when a calendar's on another day.)
    let day = match &spot { Spot::Part(id) => form.try_borrow().ok().and_then(|f| match f.part(id)?.control { Control::Calendar { chosen: (y, m, d), .. } => Some(y as u64 * 512 + m as u64 * 32 + d as u64), _ => None }), _ => None };
    let now = number(&spot) ^ window.0 as u64 ^ day.unwrap_or(0) << 32;
    if told.replace(now) == now || !unsafe { UiaClientsAreListening() }.as_bool() { return; }
    let _ = (|| unsafe { UiaRaiseAutomationEvent(&deepest(&Rc::downgrade(form), window, spot)?.cast::<IRawElementProviderSimple>()?, UIA_AutomationFocusChangedEventId) })();
}
/// The control itself, or a box's own text.
fn deepest(form: &Shared, window: HWND, spot: Spot) -> Result<IRawElementProviderFragment> {
    let it = element(form, window, spot.clone());
    let Spot::Part(id) = &spot else { return Ok(it) };
    let form = form.upgrade().ok_or(E_FAIL)?;
    let mut f = form.try_borrow_mut().map_err(|_| Error::from(E_FAIL))?;
    if !matches!(f.part(id).map(|p| &p.control), Some(Control::Text(_))) { return Ok(it); }
    f.field_element(id, it)
}

impl IRawElementProviderSimple_Impl for Root_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> { Ok(ProviderOptions_ServerSideProvider | ProviderOptions_UseComThreading) }
    fn GetPatternProvider(&self, _: UIA_PATTERN_ID) -> Result<IUnknown> { nothing() }
    fn GetPropertyValue(&self, _: UIA_PROPERTY_ID) -> Result<VARIANT> { Ok(VARIANT::default()) }
    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> { unsafe { UiaHostProviderFromHwnd(self.window) } }
}
impl IRawElementProviderFragment_Impl for Root_Impl {
    fn Navigate(&self, to: NavigateDirection) -> Result<IRawElementProviderFragment> {
        let spots = with(&self.form, |f| Ok(f.spots()))?;
        let spot = if to == NavigateDirection_FirstChild { spots.first() } else if to == NavigateDirection_LastChild { spots.last() } else { None };
        spot.map_or_else(nothing, |s| Ok(element(&self.form, self.window, s.clone())))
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
    fn ElementProviderFromPoint(&self, x: f64, y: f64) -> Result<IRawElementProviderFragment> {
        let mut at = POINT::default();
        unsafe { let _ = ClientToScreen(self.window, &mut at); }
        let spot = with(&self.form, |f| Ok(f.hit((x as f32 - at.x as f32) / f.scale, (y as f32 - at.y as f32) / f.scale)))?;
        spot.map_or_else(nothing, |s| deepest(&self.form, self.window, s))
    }
    fn GetFocus(&self) -> Result<IRawElementProviderFragment> { with(&self.form, |f| Ok(f.focus.clone()))?.map_or_else(nothing, |s| deepest(&self.form, self.window, s)) }
}

impl Element_Impl {
    /// Done once the caller has its answer, as it may open a window or a menu.
    fn act(&self, how: impl FnOnce(&mut Form)) -> Result<()> {
        let form = self.form.upgrade().ok_or(E_FAIL)?;
        how(&mut *form.try_borrow_mut().map_err(|_| Error::from(E_FAIL))?);
        unsafe { PostMessageW(Some(self.window), WM_NULL, WPARAM(0), LPARAM(0)) }
    }
    fn control(&self) -> Result<Option<Control>> { with(&self.form, |f| Ok(match &self.spot { Spot::Part(id) => f.part(id).map(|p| p.control.clone()), _ => None })) }
}

impl IRawElementProviderSimple_Impl for Element_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> { Ok(ProviderOptions_ServerSideProvider | ProviderOptions_UseComThreading) }
    fn GetPatternProvider(&self, what: UIA_PATTERN_ID) -> Result<IUnknown> {
        match (what, self.control()?) {
            (UIA_InvokePatternId, Some(Control::Button { .. } | Control::Item { .. })) => Ok(self.to_interface::<IInvokeProvider>().into()),
            (UIA_TogglePatternId, Some(Control::Switch(_))) => Ok(self.to_interface::<IToggleProvider>().into()),
            (UIA_ExpandCollapsePatternId, Some(Control::Choice { .. })) => Ok(self.to_interface::<IExpandCollapseProvider>().into()),
            (UIA_ValuePatternId, Some(Control::Choice { .. } | Control::Calendar { .. })) => Ok(self.to_interface::<IValueProvider>().into()),
            (UIA_SelectionItemPatternId, None) if matches!(self.spot, Spot::Section(_)) => Ok(self.to_interface::<ISelectionItemProvider>().into()),
            _ => nothing(),
        }
    }
    fn GetPropertyValue(&self, what: UIA_PROPERTY_ID) -> Result<VARIANT> {
        let control = self.control()?;
        with(&self.form, |f| Ok(match what {
            UIA_NamePropertyId => VARIANT::from(match &self.spot { Spot::Section(n) => f.sections().get(*n).unwrap_or(&"").to_string(), Spot::Words(n) => f.rows.get(*n).map_or(String::new(), |r| r.label.clone()), Spot::Part(id) => f.name_of(id) }.as_str()),
            UIA_HelpTextPropertyId => match &self.spot { Spot::Part(id) => VARIANT::from(f.row_of(id).map_or("", |r| &r.help)), _ => VARIANT::default() },
            UIA_ControlTypePropertyId => VARIANT::from(match (&self.spot, control) {
                (Spot::Section(_), _) => UIA_ListItemControlTypeId, (Spot::Words(_), _) => UIA_TextControlTypeId,
                (_, Some(Control::Switch(_))) => UIA_CheckBoxControlTypeId, (_, Some(Control::Choice { .. })) => UIA_ComboBoxControlTypeId, (_, Some(Control::Button { .. })) => UIA_ButtonControlTypeId,
                (_, Some(Control::Item { .. })) => UIA_ListItemControlTypeId, (_, Some(Control::Calendar { .. })) => UIA_CalendarControlTypeId,
                _ => UIA_GroupControlTypeId,
            }.0),
            UIA_HasKeyboardFocusPropertyId => VARIANT::from(f.focus.as_ref() == Some(&self.spot)),
            UIA_IsKeyboardFocusablePropertyId => VARIANT::from(!matches!(self.spot, Spot::Words(_)) && !matches!(control, Some(Control::Text(_)))),
            UIA_IsEnabledPropertyId => VARIANT::from(match &self.spot { Spot::Part(id) => f.part(id).is_some_and(|p| p.on), _ => true }),
            UIA_IsControlElementPropertyId | UIA_IsContentElementPropertyId => VARIANT::from(true),
            UIA_PositionInSetPropertyId => match &self.spot { Spot::Section(n) => VARIANT::from(*n as i32 + 1), _ => VARIANT::default() },
            UIA_SizeOfSetPropertyId => match &self.spot { Spot::Section(_) => VARIANT::from(f.sections().len() as i32), _ => VARIANT::default() },
            _ => VARIANT::default(),
        }))
    }
    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> { nothing() }
}
impl IRawElementProviderFragment_Impl for Element_Impl {
    fn Navigate(&self, to: NavigateDirection) -> Result<IRawElementProviderFragment> {
        if to == NavigateDirection_Parent { return Ok(Root { form: self.form.clone(), window: self.window }.into()); }
        if to == NavigateDirection_FirstChild || to == NavigateDirection_LastChild { return if matches!(self.control()?, Some(Control::Text(_))) { deepest(&self.form, self.window, self.spot.clone()) } else { nothing() }; }
        let spots = with(&self.form, |f| Ok(f.spots()))?;
        let at = spots.iter().position(|s| *s == self.spot).ok_or(E_FAIL)?;
        let next = if to == NavigateDirection_NextSibling { spots.get(at + 1) } else { at.checked_sub(1).map(|n| &spots[n]) };
        next.map_or_else(nothing, |s| Ok(element(&self.form, self.window, s.clone())))
    }
    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        let n = number(&self.spot);
        unsafe {
            let id = SafeArrayCreateVector(VT_I4, 0, 3);
            for (k, v) in [UiaAppendRuntimeId as i32, n as i32, (n >> 32) as i32].iter().enumerate() { SafeArrayPutElement(id, &(k as i32), v as *const i32 as _)?; }
            Ok(id)
        }
    }
    fn BoundingRectangle(&self) -> Result<UiaRect> {
        let (r, s) = with(&self.form, |f| Ok((f.place_of(&self.spot).ok_or(E_FAIL)?, f.scale)))?;
        let mut at = POINT::default();
        unsafe { let _ = ClientToScreen(self.window, &mut at); }
        Ok(UiaRect { left: (at.x as f32 + r.left * s) as f64, top: (at.y as f32 + r.top * s) as f64, width: ((r.right - r.left) * s) as f64, height: ((r.bottom - r.top) * s) as f64 })
    }
    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> { nothing() }
    fn SetFocus(&self) -> Result<()> { if matches!(self.spot, Spot::Words(_)) { Ok(()) } else { self.act(|f| f.focus_on(Some(self.spot.clone()))) } }
    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> { Ok(Root { form: self.form.clone(), window: self.window }.into()) }
}
impl IInvokeProvider_Impl for Element_Impl { fn Invoke(&self) -> Result<()> { self.act(|f| f.invoke(&self.spot)) } }
impl IToggleProvider_Impl for Element_Impl {
    fn Toggle(&self) -> Result<()> { self.act(|f| f.invoke(&self.spot)) }
    fn ToggleState(&self) -> Result<ToggleState> { Ok(if self.control()? == Some(Control::Switch(true)) { ToggleState_On } else { ToggleState_Off }) }
}
impl ISelectionItemProvider_Impl for Element_Impl {
    fn Select(&self) -> Result<()> { self.act(|f| f.invoke(&self.spot)) }
    fn AddToSelection(&self) -> Result<()> { self.Select() }
    fn RemoveFromSelection(&self) -> Result<()> { Ok(()) }
    fn IsSelected(&self) -> Result<BOOL> { with(&self.form, |f| Ok((self.spot == Spot::Section(f.section)).into())) }
    fn SelectionContainer(&self) -> Result<IRawElementProviderSimple> { nothing() }
}
impl IExpandCollapseProvider_Impl for Element_Impl {
    fn Expand(&self) -> Result<()> { self.act(|f| f.invoke(&self.spot)) }
    fn Collapse(&self) -> Result<()> { Ok(()) }
    fn ExpandCollapseState(&self) -> Result<ExpandCollapseState> { Ok(ExpandCollapseState_Collapsed) }
}
/// A choice's value: the one that's chosen, by name.
impl IValueProvider_Impl for Element_Impl {
    fn SetValue(&self, value: &PCWSTR) -> Result<()> {
        let (Spot::Part(id), Some(Control::Choice { all, .. }), wanted) = (&self.spot, self.control()?, unsafe { value.to_string()? }) else { return Err(E_FAIL.into()) };
        let n = all.iter().position(|a| a.0 == wanted).ok_or(E_INVALIDARG)?;
        self.act(|f| f.choose(id, n))
    }
    fn Value(&self) -> Result<BSTR> { Ok(match self.control()? { Some(Control::Choice { all, at }) => all.get(at).map_or(BSTR::new(), |a| BSTR::from(&a.0)), Some(Control::Calendar { chosen, .. }) => BSTR::from(crate::stamps::day_name(chosen)), _ => BSTR::new() }) }
    fn IsReadOnly(&self) -> Result<BOOL> { Ok(matches!(self.control()?, Some(Control::Calendar { .. })).into()) }
}
