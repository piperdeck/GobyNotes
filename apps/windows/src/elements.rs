//! All Notes as screen readers find it: the window, its sidebar and buttons, and the list with its notes.
#![allow(non_snake_case)]
use crate::access::nothing;
use crate::home::{Home, Part};
use std::cell::{Cell, RefCell};
use std::hash::{DefaultHasher, Hash, Hasher};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::Com::SAFEARRAY;
use windows::Win32::System::Ole::{SafeArrayCreateVector, SafeArrayPutElement};
use windows::Win32::System::Variant::{VARIANT, VT_I4, VT_UNKNOWN};
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;
use windows::core::*;

type Shared = &'static RefCell<Home>;

#[implement(IRawElementProviderSimple, IRawElementProviderFragment, IRawElementProviderFragmentRoot)]
struct Root { home: Shared, window: HWND }
#[implement(IRawElementProviderSimple, IRawElementProviderFragment, ISelectionItemProvider, ISelectionProvider, IInvokeProvider, IScrollItemProvider)]
struct Element { home: Shared, window: HWND, part: Part }

pub fn root(home: Shared, window: HWND) -> Option<IRawElementProviderSimple> { Some(Root { home, window }.into()) }
fn element(home: Shared, window: HWND, part: Part) -> IRawElementProviderFragment { Element { home, window, part }.into() }

fn number(part: &Part) -> u64 { let mut h = DefaultHasher::new(); part.hash(&mut h); h.finish() }

/// Tells screen readers when the focus is somewhere new.
pub fn tell(home: Shared, told: &Cell<u64>) {
    let Ok((part, window)) = home.try_borrow().map(|h| (h.focused(), h.handle)) else { return };
    if told.replace(number(&part)) == number(&part) || !unsafe { UiaClientsAreListening() }.as_bool() { return; }
    let _ = (|| unsafe { UiaRaiseAutomationEvent(&deepest(home, window, part)?.cast::<IRawElementProviderSimple>()?, UIA_AutomationFocusChangedEventId) })();
}
/// The part itself, or the search box's own text.
fn deepest(home: Shared, window: HWND, part: Part) -> Result<IRawElementProviderFragment> {
    let it = element(home, window, part.clone());
    if !matches!(part, Part::Search | Part::Name) { return Ok(it); }
    home.try_borrow_mut().map_err(|_| Error::from(E_FAIL))?.field_element(&part, it)
}
fn free(home: Shared) -> Result<std::cell::Ref<'static, Home>> { home.try_borrow().map_err(|_| Error::from(E_FAIL)) }

/// The parts beside this one, in order.
fn beside(h: &Home, part: &Part) -> Vec<Part> {
    if matches!(part, Part::Note(_)) { h.shown.iter().map(|id| Part::Note(id.clone())).collect() } else { h.parts().into_iter().map(|p| p.0).collect() }
}

impl IRawElementProviderSimple_Impl for Root_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> { Ok(ProviderOptions_ServerSideProvider | ProviderOptions_UseComThreading) }
    fn GetPatternProvider(&self, _: UIA_PATTERN_ID) -> Result<IUnknown> { nothing() }
    fn GetPropertyValue(&self, _: UIA_PROPERTY_ID) -> Result<VARIANT> { Ok(VARIANT::default()) }
    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> { unsafe { UiaHostProviderFromHwnd(self.window) } }
}
impl IRawElementProviderFragment_Impl for Root_Impl {
    fn Navigate(&self, to: NavigateDirection) -> Result<IRawElementProviderFragment> {
        let parts = free(self.home)?.parts();
        let part = if to == NavigateDirection_FirstChild { parts.first() } else if to == NavigateDirection_LastChild { parts.last() } else { None };
        part.map_or_else(nothing, |p| Ok(element(self.home, self.window, p.0.clone())))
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
        let part = {
            let h = free(self.home)?;
            let mut at = POINT::default();
            unsafe { let _ = ClientToScreen(self.window, &mut at); }
            h.hit((x as f32 - at.x as f32) / h.scale, (y as f32 - at.y as f32) / h.scale)
        };
        part.map_or_else(nothing, |p| deepest(self.home, self.window, p))
    }
    fn GetFocus(&self) -> Result<IRawElementProviderFragment> { let part = free(self.home)?.focused(); deepest(self.home, self.window, part) }
}

impl Element_Impl {
    /// Done once the caller has its answer, as it may open a window or a menu.
    fn act(&self, how: impl FnOnce(&mut Home)) -> Result<()> {
        let mut h = self.home.try_borrow_mut().map_err(|_| Error::from(E_FAIL))?;
        how(&mut h);
        drop(h);
        unsafe { windows::Win32::UI::WindowsAndMessaging::PostMessageW(Some(self.window), windows::Win32::UI::WindowsAndMessaging::WM_NULL, WPARAM(0), LPARAM(0)) }
    }
    fn chosen(&self) -> Result<bool> {
        let h = free(self.home)?;
        Ok(match &self.part { Part::Note(id) => h.chosen.contains(id), Part::Place(p) => h.place == *p, Part::Tag(t) => h.tag.as_ref() == Some(t), _ => false })
    }
}

impl IRawElementProviderSimple_Impl for Element_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> { Ok(ProviderOptions_ServerSideProvider | ProviderOptions_UseComThreading) }
    fn GetPatternProvider(&self, what: UIA_PATTERN_ID) -> Result<IUnknown> {
        let item = matches!(self.part, Part::Note(_) | Part::Place(_) | Part::Tag(_));
        match what {
            UIA_SelectionItemPatternId if item => Ok(self.to_interface::<ISelectionItemProvider>().into()),
            UIA_ScrollItemPatternId if matches!(self.part, Part::Note(_)) => Ok(self.to_interface::<IScrollItemProvider>().into()),
            UIA_SelectionPatternId if self.part == Part::List => Ok(self.to_interface::<ISelectionProvider>().into()),
            UIA_InvokePatternId if matches!(self.part, Part::Note(_) | Part::TagSort | Part::Sort | Part::Layout | Part::New | Part::Settings | Part::Yes | Part::No) => Ok(self.to_interface::<IInvokeProvider>().into()),
            _ => nothing(),
        }
    }
    fn GetPropertyValue(&self, what: UIA_PROPERTY_ID) -> Result<VARIANT> {
        let h = free(self.home)?;
        let all = || beside(&h, &self.part).into_iter().filter(|p| std::mem::discriminant(p) == std::mem::discriminant(&self.part)).collect::<Vec<_>>();
        Ok(match what {
            UIA_NamePropertyId => match &self.part {
                Part::Note(id) => {
                    let i = h.item(id).ok_or(E_FAIL)?;
                    let shared = crate::sync::with(|s| s.shared_by(id));
                    let mut name = i.title.clone().unwrap_or_default();
                    for (yes, more) in [(i.starred, "starred".to_string()), (!i.tags.is_empty(), format!("tags: {}", i.tags.join(", "))), (shared.is_some(), format!("shared by {}", shared.as_deref().unwrap_or(""))), (!i.preview.is_empty(), i.preview.chars().take(200).collect())] {
                        if yes { if !name.is_empty() { name.push_str(", "); } name.push_str(&more); }
                    }
                    VARIANT::from(if name.is_empty() { "Empty note" } else { name.as_str() })
                }
                Part::Sort => VARIANT::from("Sort"),
                Part::Layout => VARIANT::from(if h.grid { "Show as a list" } else { "Show as a grid" }),
                Part::Tag(t) => VARIANT::from(format!("Tag {t}").as_str()),
                part => h.parts().iter().find(|p| p.0 == *part).map_or(VARIANT::default(), |p| VARIANT::from(p.2.as_str())),
            },
            UIA_ControlTypePropertyId => VARIANT::from(match self.part { Part::List => UIA_ListControlTypeId, Part::Search | Part::Name => UIA_GroupControlTypeId, Part::Yes | Part::No | Part::TagSort | Part::Sort | Part::Layout | Part::New | Part::Settings => UIA_ButtonControlTypeId, _ => UIA_ListItemControlTypeId }.0),
            UIA_HasKeyboardFocusPropertyId => VARIANT::from(h.focused() == self.part),
            UIA_IsKeyboardFocusablePropertyId => VARIANT::from(!matches!(self.part, Part::Search | Part::Name | Part::Yes | Part::No)),
            UIA_IsControlElementPropertyId | UIA_IsContentElementPropertyId => VARIANT::from(true),
            UIA_IsOffscreenPropertyId => VARIANT::from(match &self.part { Part::Note(id) => !h.visible().any(|n| h.shown[n] == *id), Part::Tag(_) => !h.place_of(&self.part).is_some_and(|r| h.hit((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0).as_ref() == Some(&self.part)), _ => false }),
            UIA_PositionInSetPropertyId if matches!(self.part, Part::Note(_) | Part::Place(_) | Part::Tag(_)) => VARIANT::from(all().iter().position(|p| *p == self.part).map_or(0, |n| n as i32 + 1)),
            UIA_SizeOfSetPropertyId if matches!(self.part, Part::Note(_) | Part::Place(_) | Part::Tag(_)) => VARIANT::from(all().len() as i32),
            _ => VARIANT::default(),
        })
    }
    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> { nothing() }
}
impl IRawElementProviderFragment_Impl for Element_Impl {
    fn Navigate(&self, to: NavigateDirection) -> Result<IRawElementProviderFragment> {
        let make = |p: Option<&Part>| p.map_or_else(nothing, |p| Ok(element(self.home, self.window, p.clone())));
        if to == NavigateDirection_Parent {
            return if matches!(self.part, Part::Note(_)) { make(Some(&Part::List)) } else { Ok(Root { home: self.home, window: self.window }.into()) };
        }
        if to == NavigateDirection_FirstChild || to == NavigateDirection_LastChild {
            if matches!(self.part, Part::Search | Part::Name) { return deepest(self.home, self.window, self.part.clone()); }
            if self.part != Part::List { return nothing(); }
            let h = free(self.home)?;
            let id = if to == NavigateDirection_FirstChild { h.shown.first() } else { h.shown.last() };
            return make(id.map(|id| Part::Note(id.clone())).as_ref());
        }
        // (Not `beside`: going through thousands of notes one by one would copy them all each time.)
        let h = free(self.home)?;
        if let Part::Note(id) = &self.part {
            let at = h.shown.iter().position(|s| s == id).ok_or(E_FAIL)?;
            let next = if to == NavigateDirection_NextSibling { h.shown.get(at + 1) } else { at.checked_sub(1).map(|n| &h.shown[n]) };
            return make(next.map(|id| Part::Note(id.clone())).as_ref());
        }
        let parts = beside(&h, &self.part);
        let at = parts.iter().position(|p| *p == self.part).ok_or(E_FAIL)?;
        make(if to == NavigateDirection_NextSibling { parts.get(at + 1) } else { at.checked_sub(1).map(|n| &parts[n]) })
    }
    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        let n = number(&self.part);
        unsafe {
            let id = SafeArrayCreateVector(VT_I4, 0, 3);
            for (k, v) in [UiaAppendRuntimeId as i32, n as i32, (n >> 32) as i32].iter().enumerate() { SafeArrayPutElement(id, &(k as i32), v as *const i32 as _)?; }
            Ok(id)
        }
    }
    fn BoundingRectangle(&self) -> Result<UiaRect> {
        let h = free(self.home)?;
        let r = h.place_of(&self.part).ok_or(E_FAIL)?;
        let mut at = POINT::default();
        unsafe { let _ = ClientToScreen(self.window, &mut at); }
        let s = h.scale;
        Ok(UiaRect { left: (at.x as f32 + r.left * s) as f64, top: (at.y as f32 + r.top * s) as f64, width: ((r.right - r.left) * s) as f64, height: ((r.bottom - r.top) * s) as f64 })
    }
    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> { nothing() }
    fn SetFocus(&self) -> Result<()> {
        self.act(|h| match &self.part {
            Part::Note(id) => { h.lead = Some(id.clone()); h.focus_on(Part::List); h.reveal(id); }
            part => h.focus_on(part.clone()),
        })
    }
    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> { Ok(Root { home: self.home, window: self.window }.into()) }
}
impl ISelectionItemProvider_Impl for Element_Impl {
    fn Select(&self) -> Result<()> { if !self.chosen()? || matches!(self.part, Part::Note(_)) { self.act(|h| match &self.part { Part::Note(id) => { h.choose(id, false, false); h.reveal(id); } part => h.invoke(part) }) } else { Ok(()) } }
    fn AddToSelection(&self) -> Result<()> { if self.chosen()? { Ok(()) } else { self.act(|h| match &self.part { Part::Note(id) => h.choose(id, true, false), part => h.invoke(part) }) } }
    fn RemoveFromSelection(&self) -> Result<()> { if self.chosen()? { self.act(|h| match &self.part { Part::Note(id) => h.choose(id, true, false), Part::Tag(t) => h.pick(t), _ => {} }) } else { Ok(()) } }
    fn IsSelected(&self) -> Result<BOOL> { Ok(self.chosen()?.into()) }
    fn SelectionContainer(&self) -> Result<IRawElementProviderSimple> { if matches!(self.part, Part::Note(_)) { element(self.home, self.window, Part::List).cast() } else { nothing() } }
}
impl ISelectionProvider_Impl for Element_Impl {
    fn GetSelection(&self) -> Result<*mut SAFEARRAY> {
        let h = free(self.home)?;
        unsafe {
            let all = SafeArrayCreateVector(VT_UNKNOWN, 0, h.chosen.len() as u32);
            for (k, id) in h.chosen.iter().enumerate() { let it: IUnknown = element(self.home, self.window, Part::Note(id.clone())).cast()?; SafeArrayPutElement(all, &(k as i32), it.as_raw())?; }
            Ok(all)
        }
    }
    fn CanSelectMultiple(&self) -> Result<BOOL> { Ok(true.into()) }
    fn IsSelectionRequired(&self) -> Result<BOOL> { Ok(false.into()) }
}
impl IInvokeProvider_Impl for Element_Impl { fn Invoke(&self) -> Result<()> { self.act(|h| h.invoke(&self.part)) } }
impl IScrollItemProvider_Impl for Element_Impl { fn ScrollIntoView(&self) -> Result<()> { self.act(|h| if let Part::Note(id) = &self.part { h.reveal(id) }) } }
