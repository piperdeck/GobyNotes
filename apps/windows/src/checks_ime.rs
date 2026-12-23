//! Turning on Windows' input methods, for the checks (`checks` and `checks_home`).
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::Win32::UI::Input::KeyboardAndMouse::HKL;
use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;

type Done = Result<(), Box<dyn std::error::Error>>;
/// A language, and its input method's class and profile.
pub type Method = (u16, u128, u128);
pub const JAPANESE: Method = (0x411, 0x03b5835f_f03c_411b_9ce2_aa23e1171e36, 0xA76C93D9_5523_4E90_AAFA_4DB112F9AC76);
pub const PINYIN: Method = (0x804, 0x81d4e9c9_1d3b_41bc_9e6c_4b40bf79e35e, 0xFA550B04_5AD7_411f_A5AC_CA038EC515D7);
pub const BOPOMOFO: Method = (0x404, 0xB115690A_EA02_48D5_A231_E3578D2FDF80, 0xB2F9C502_1742_11D4_9790_0080C882687E);

/// With an input method on, for this program only. Its language has to be among the account's.
pub fn in_language((language, class, profile): Method, window: HWND, f: &mut dyn FnMut() -> Done, wait: fn(u64)) -> Done {
    use windows::Win32::UI::{Input::Ime::*, TextServices::*};
    use windows::core::GUID;
    unsafe {
        let all: ITfInputProcessorProfileMgr = CoCreateInstance(&CLSID_TF_InputProcessorProfiles, None, CLSCTX_ALL)?;
        let how = TF_IPPMF_FORPROCESS | TF_IPPMF_DONTCARECURRENTINPUTLANGUAGE;
        let mut was = TF_INPUTPROCESSORPROFILE::default();
        all.GetActiveProfile(&GUID_TFCAT_TIP_KEYBOARD, &mut was)?;
        all.ActivateProfile(TF_PROFILETYPE_INPUTPROCESSOR, language, &GUID::from_u128(class), &GUID::from_u128(profile), HKL::default(), how)?;
        wait(1200);
        let mut is = TF_INPUTPROCESSORPROFILE::default();
        all.GetActiveProfile(&GUID_TFCAT_TIP_KEYBOARD, &mut is)?;
        let done = if is.clsid != GUID::from_u128(class) { Err(format!("Windows didn't turn on the input method for {language:x}").into()) } else {
            let c = ImmGetContext(window);
            let _ = ImmSetOpenStatus(c, true);
            let _ = ImmReleaseContext(window, c);
            wait(300);
            f()
        };
        let _ = all.ActivateProfile(was.dwProfileType, was.langid, &was.clsid, &was.guidProfile, was.hkl, how);
        wait(300);
        done
    }
}

/// The screen from a window's top left corner, with whatever's over it: a list of candidates is another program's window.
pub fn on_screen(wic: &windows::Win32::Graphics::Imaging::IWICImagingFactory, window: HWND, (w, h): (i32, i32)) -> windows::core::Result<windows::Win32::Graphics::Imaging::IWICBitmap> {
    unsafe {
        let mut r = Default::default();
        GetWindowRect(window, &mut r)?;
        let screen = GetDC(None);
        let (dc, picture) = (CreateCompatibleDC(Some(screen)), CreateCompatibleBitmap(screen, w, h));
        let was = SelectObject(dc, picture.into());
        let done = BitBlt(dc, 0, 0, w, h, Some(screen), r.left, r.top, SRCCOPY | CAPTUREBLT);
        SelectObject(dc, was);
        let out = done.and_then(|_| wic.CreateBitmapFromHBITMAP(picture, HPALETTE::default(), windows::Win32::Graphics::Imaging::WICBitmapIgnoreAlpha));
        let _ = DeleteObject(picture.into());
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
        out
    }
}
