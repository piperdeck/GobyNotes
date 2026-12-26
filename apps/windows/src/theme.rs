//! How Goby's own windows look (All Notes, Settings, questions): Windows 11's colours, light or dark, its Mica and menus.
use crate::draw::Rgb;
use crate::prefs;
use windows::UI::ViewManagement::{UIColorType, UISettings};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Registry::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

/// Whether Goby is dark: as Settings say, or as Windows is.
pub fn is_dark() -> bool {
    match prefs::text("theme").as_str() { "dark" => return true, "light" => return false, _ => {} }
    let (mut light, mut size) = (1u32, 4u32);
    let key = w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    unsafe { let _ = RegGetValueW(HKEY_CURRENT_USER, key, w!("AppsUseLightTheme"), RRF_RT_REG_DWORD, None, Some(&mut light as *mut _ as _), Some(&mut size)); }
    light == 0
}

/// How many pixels a point is in a window: its screen's scale, and Windows' own text size over that (everything grows with it).
pub fn scale(window: HWND) -> f32 {
    let text = UISettings::new().and_then(|s| s.TextScaleFactor()).unwrap_or(1.0).clamp(1.0, 2.25) as f32;
    unsafe { GetDpiForWindow(window) as f32 / 96.0 * text }
}
/// A window's gone to a screen with another scale: it takes the place Windows gives it there. (Not while it's borrowed.)
pub fn take_place(window: HWND, to: LPARAM) {
    unsafe { if let Some(r) = (to.0 as *const RECT).as_ref() { let _ = SetWindowPos(window, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE); } }
}

/// The colours of the contrast theme that's on in Windows, which are used in place of notes' and Goby's own.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Contrast { pub paper: Rgb, pub ink: Rgb, pub chosen: Rgb, pub link: Rgb }
thread_local! { /** For the checks: as if this one were on. */ pub static PRETEND: std::cell::Cell<Option<Contrast>> = const { std::cell::Cell::new(None) }; }
impl Contrast {
    pub fn now() -> Option<Contrast> {
        if let Some(c) = PRETEND.get() { return Some(c); }
        let mut h = HIGHCONTRASTW { cbSize: size_of::<HIGHCONTRASTW>() as u32, ..Default::default() };
        unsafe { SystemParametersInfoW(SPI_GETHIGHCONTRAST, h.cbSize, Some(&mut h as *mut _ as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)).ok()?; }
        if h.dwFlags.0 & HCF_HIGHCONTRASTON.0 == 0 { return None; }
        let get = |which| crate::draw::bgr(unsafe { GetSysColor(which) });
        Some(Contrast { paper: get(COLOR_WINDOW), ink: get(COLOR_WINDOWTEXT), chosen: get(COLOR_HIGHLIGHT), link: get(COLOR_HOTLIGHT) })
    }
    pub fn is_dark(&self) -> bool { let part = |by: u32| (self.paper >> by & 255) * if by == 8 { 6 } else if by == 16 { 3 } else { 1 }; part(16) + part(8) + part(0) < 1280 }
}

/// The window's colours: Windows 11's own (WinUI's `Common_themeresources`), and the accent the person chose.
#[derive(Clone, Copy, PartialEq)]
pub struct Theme { pub dark: bool, pub ink: Rgb, pub faint: Rgb, pub accent: Rgb, pub over: Rgb, pub contrast: Option<Contrast> }
impl Theme {
    /// As the person has it now.
    pub fn now() -> Theme { Theme::new(is_dark()) }
    pub fn new(dark: bool) -> Theme {
        if let Some(c) = Contrast::now() { return Theme { dark: c.is_dark(), ink: c.ink, faint: c.ink, accent: c.link, over: c.ink, contrast: Some(c) }; }
        let accent = UISettings::new().and_then(|s| s.GetColorValue(if dark { UIColorType::AccentLight2 } else { UIColorType::AccentDark1 }))
            .map_or(if dark { 0x60CDFF } else { 0x005FB8 }, |c| (c.R as u32) << 16 | (c.G as u32) << 8 | c.B as u32);
        if dark { Theme { dark, ink: 0xFFFFFF, faint: 0xC5C5C5, accent, over: 0xFFFFFF, contrast: None } } else { Theme { dark, ink: 0x1B1B1B, faint: 0x5D5D5D, accent, over: 0, contrast: None } }
    }
    pub fn hover(&self) -> (Rgb, f32) { if let Some(c) = self.contrast { return (c.chosen, 0.3); } (self.over, if self.dark { 0.06 } else { 0.04 }) }
    pub fn chosen(&self) -> (Rgb, f32) { if let Some(c) = self.contrast { return (c.chosen, 0.45); } (self.over, if self.dark { 0.09 } else { 0.06 }) }
    /// What the notes are on, over the window's Mica.
    pub fn layer(&self) -> (Rgb, f32) { if let Some(c) = self.contrast { (c.paper, 1.0) } else if self.dark { (0x3A3A3A, 0.3) } else { (0xFFFFFF, 0.5) } }
    pub fn control(&self) -> (Rgb, f32) { if let Some(c) = self.contrast { return (c.paper, 1.0); } (0xFFFFFF, if self.dark { 0.06 } else { 0.7 }) }
    pub fn edge(&self) -> (Rgb, f32) { if let Some(c) = self.contrast { return (c.ink, 1.0); } (self.over, if self.dark { 0.1 } else { 0.08 }) }
    /// In place of Mica, where there's none (a picture).
    pub fn solid(&self) -> Rgb { if let Some(c) = self.contrast { c.paper } else if self.dark { 0x202020 } else { 0xF3F3F3 } }
}

/// Light or dark: a window's frame, the Mica behind it, and the app's menus.
pub fn dress(window: HWND, dark: bool) {
    unsafe {
        let on = BOOL::from(dark);
        let _ = DwmSetWindowAttribute(window, DWMWA_USE_IMMERSIVE_DARK_MODE, &on as *const _ as _, 4);
        let _ = DwmSetWindowAttribute(window, DWMWA_SYSTEMBACKDROP_TYPE, &DWMSBT_MAINWINDOW as *const _ as _, 4);
        let _ = DwmExtendFrameIntoClientArea(window, &MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 });
    }
    menus(dark);
}

/// Windows has no documented way to ask for dark menus: these are `SetPreferredAppMode` and `FlushMenuThemes`, which many
/// apps use. Without them the menus are light.
pub fn menus(dark: bool) {
    unsafe {
        let Ok(dll) = LoadLibraryW(w!("uxtheme.dll")) else { return };
        let (Some(mode), Some(flush)) = (GetProcAddress(dll, PCSTR(135 as _)), GetProcAddress(dll, PCSTR(136 as _))) else { return };
        let mode: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(mode);
        mode(if dark { 2 } else { 3 });
        flush();
    }
}
