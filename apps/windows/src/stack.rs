//! Pinned notes float above other apps' windows, always. So that Goby's other windows still stack with them as in any app,
//! each one used floats too, until Goby is left (specs/features/pinning.md).
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::BOOL;

const LEFT: u32 = WM_APP + 7;
const STAY: SET_WINDOW_POS_FLAGS = SET_WINDOW_POS_FLAGS(SWP_NOMOVE.0 | SWP_NOSIZE.0 | SWP_NOACTIVATE.0);
thread_local! {
    static PINNED: RefCell<HashSet<isize>> = RefCell::default();
    /// Goby's windows, the one used last first; and while Ctrl+Tab goes through them, how far it's got.
    static USED: RefCell<Vec<isize>> = RefCell::default();
    static ROUND: Cell<Option<usize>> = const { Cell::new(None) };
}

/// Goes to the window used before this one, or while Ctrl is still down, the one before that; `back`, the other way.
pub fn next(back: bool) {
    let all: Vec<HWND> = USED.with_borrow(|u| u.iter().map(|w| HWND(*w as *mut _)).filter(|w| unsafe { IsWindowVisible(*w).as_bool() }).collect());
    if all.len() < 2 { return; }
    let at = (ROUND.get().unwrap_or(0) + if back { all.len() - 1 } else { 1 }) % all.len();
    ROUND.set(Some(at));
    unsafe { if IsIconic(all[at]).as_bool() { let _ = ShowWindow(all[at], SW_RESTORE); } let _ = SetForegroundWindow(all[at]); }
}
/// Ctrl was let go: the window it stopped at is the one used last.
fn stop(window: HWND) { if ROUND.take().is_some() { used(window); } }
fn used(window: HWND) { let w = window.0 as isize; USED.with_borrow_mut(|u| { u.retain(|o| *o != w); u.insert(0, w); }); }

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
        WM_ACTIVATE if w.0 & 0xFFFF != 0 && ROUND.get().is_none() => used(window),
        WM_KEYUP if w.0 == 0x11 => stop(window),
        WM_ACTIVATEAPP if w.0 == 0 => ROUND.set(None),
        WM_NCDESTROY => USED.with_borrow_mut(|u| u.retain(|o| *o != window.0 as isize)),
        _ => {}
    }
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
