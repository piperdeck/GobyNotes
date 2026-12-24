//! Pinned notes float above other apps' windows, always. So that Goby's other windows still stack with them as in any app,
//! each one used floats too, until Goby is left (specs/features/pinning.md).
use std::cell::RefCell;
use std::collections::HashSet;
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::BOOL;

const LEFT: u32 = WM_APP + 4;
const STAY: SET_WINDOW_POS_FLAGS = SET_WINDOW_POS_FLAGS(SWP_NOMOVE.0 | SWP_NOSIZE.0 | SWP_NOACTIVATE.0);
thread_local! { static PINNED: RefCell<HashSet<isize>> = RefCell::default(); }

pub fn floats(window: HWND) -> bool { unsafe { GetWindowLongPtrW(window, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0 } }
fn put(window: HWND, after: HWND) { unsafe { let _ = SetWindowPos(window, Some(after), 0, 0, 0, 0, STAY); } }
fn ours(window: HWND) -> bool { unsafe { GetWindowThreadProcessId(window, None) == GetCurrentThreadId() } }

pub fn pin(window: HWND, on: bool) {
    let others = PINNED.with_borrow_mut(|p| { if on { p.insert(window.0 as isize); } else { p.remove(&(window.0 as isize)); } !p.is_empty() });
    // (Unpinned while it's being used, it still stacks with the others that are pinned.)
    put(window, if on || (others && unsafe { GetForegroundWindow() } == window) { HWND_TOPMOST } else { HWND_NOTOPMOST });
}

/// What each of Goby's windows is told, before it does anything with it.
pub fn hear(window: HWND, message: u32, w: WPARAM) {
    match message {
        WM_ACTIVATE if w.0 & 0xFFFF != 0 && !floats(window) && PINNED.with_borrow(|p| !p.is_empty()) => put(window, HWND_TOPMOST),
        // (Once the window that was gone to is in front.)
        WM_ACTIVATEAPP if w.0 == 0 => unsafe { let _ = PostMessageW(Some(window), LEFT, WPARAM(0), LPARAM(0)); },
        LEFT => left(),
        WM_NCDESTROY => PINNED.with_borrow_mut(|p| { p.remove(&(window.0 as isize)); }),
        _ => {}
    }
}

/// Goby was left: the windows that floated for being used go behind the one gone to, in the order they were in.
fn left() {
    unsafe extern "system" fn each(window: HWND, all: LPARAM) -> BOOL {
        unsafe {
            let mut class = [0; 16];
            let n = GetClassNameW(window, &mut class) as usize;
            if ours(window) && floats(window) && matches!(String::from_utf16_lossy(&class[..n]).as_str(), "GobyNote" | "GobyHome") { (*(all.0 as *mut Vec<HWND>)).push(window); }
        }
        true.into()
    }
    let front = unsafe { GetForegroundWindow() };
    if ours(front) { return; }
    let mut all: Vec<HWND> = vec![];
    unsafe { let _ = EnumWindows(Some(each), LPARAM(&mut all as *mut _ as isize)); }
    all.retain(|w| PINNED.with_borrow(|p| !p.contains(&(w.0 as isize))));
    let mut after = if front.is_invalid() || floats(front) { HWND_NOTOPMOST } else { front };
    for w in all { put(w, after); after = w; }
}
