//! How Goby's own windows look (All Notes, Settings, questions): Windows 11's colours, light or dark, its Mica and menus.
use crate::draw::Rgb;
use crate::prefs;
use windows::UI::ViewManagement::{UIColorType, UISettings};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Controls::MARGINS;
use windows::core::*;

/// Whether Goby is dark: as Settings say, or as Windows is.
pub fn is_dark() -> bool {
    match prefs::text("theme").as_str() { "dark" => return true, "light" => return false, _ => {} }
    let (mut light, mut size) = (1u32, 4u32);
    let key = w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    unsafe { let _ = RegGetValueW(HKEY_CURRENT_USER, key, w!("AppsUseLightTheme"), RRF_RT_REG_DWORD, None, Some(&mut light as *mut _ as _), Some(&mut size)); }
    light == 0
}

/// The window's colours: Windows 11's own (WinUI's `Common_themeresources`), and the accent the person chose.
#[derive(Clone, Copy)]
pub struct Theme { pub dark: bool, pub ink: Rgb, pub faint: Rgb, pub accent: Rgb, pub over: Rgb }
impl Theme {
    /// As the person has it now.
    pub fn now() -> Theme { Theme::new(is_dark()) }
    pub fn new(dark: bool) -> Theme {
        let accent = UISettings::new().and_then(|s| s.GetColorValue(if dark { UIColorType::AccentLight2 } else { UIColorType::AccentDark1 }))
            .map_or(if dark { 0x60CDFF } else { 0x005FB8 }, |c| (c.R as u32) << 16 | (c.G as u32) << 8 | c.B as u32);
        if dark { Theme { dark, ink: 0xFFFFFF, faint: 0xC5C5C5, accent, over: 0xFFFFFF } } else { Theme { dark, ink: 0x1B1B1B, faint: 0x5D5D5D, accent, over: 0 } }
    }
    pub fn hover(&self) -> (Rgb, f32) { (self.over, if self.dark { 0.06 } else { 0.04 }) }
    pub fn chosen(&self) -> (Rgb, f32) { (self.over, if self.dark { 0.09 } else { 0.06 }) }
    /// What the notes are on, over the window's Mica.
    pub fn layer(&self) -> (Rgb, f32) { if self.dark { (0x3A3A3A, 0.3) } else { (0xFFFFFF, 0.5) } }
    pub fn control(&self) -> (Rgb, f32) { (0xFFFFFF, if self.dark { 0.06 } else { 0.7 }) }
    pub fn edge(&self) -> (Rgb, f32) { (self.over, if self.dark { 0.1 } else { 0.08 }) }
    /// In place of Mica, where there's none (a picture).
    pub fn solid(&self) -> Rgb { if self.dark { 0x202020 } else { 0xF3F3F3 } }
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
