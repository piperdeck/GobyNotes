//! Installing and updates (specs/initiatives/ota-updates.md), by Velopack: a new version is fetched in the background and
//! goes in the next time Goby starts, or when the person says so. A copy that Velopack didn't install does none of this.
use crate::app;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use velopack::sources::{FileSource, HttpSource};
use velopack::{UpdateCheck, UpdateManager, VelopackApp};
use windows::Win32::Foundation::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

/// Where each version is put (`scripts\pack.cmd`). `GOBY_UPDATES`, a folder or an address, stands in for it in trials.
const FEED: &str = "https://github.com/piperdeck/GobyNotes/releases/download/windows-updates";
/// To the app's window: it's been looked for.
pub const LOOKED: u32 = WM_APP + 13;
/// Links to notes; `stickler` is what they started with before the rename.
const SCHEMES: [&str; 2] = ["goby", "stickler"];

/// Somebody asked, so they're told how it went; one's being looked for; and Goby's quitting for one to go in.
static ASKED: AtomicBool = AtomicBool::new(false);
static LOOKING: AtomicBool = AtomicBool::new(false);
pub static GOING_IN: AtomicBool = AtomicBool::new(false);
static FOUND: Mutex<std::result::Result<(), String>> = Mutex::new(Ok(()));

fn manager() -> Option<UpdateManager> {
    let from = std::env::var("GOBY_UPDATES").unwrap_or_else(|_| FEED.into());
    if from.contains("://") { UpdateManager::new(HttpSource::new(from), None, None) } else { UpdateManager::new(FileSource::new(from), None, None) }.ok()
}
pub fn is_installed() -> bool { manager().is_some() }
/// The version that's been fetched and isn't in yet.
pub fn waiting() -> Option<String> { Some(manager()?.get_update_pending_restart()?.Version) }

/// First of all: what the installer runs Goby for, after which it ends. True: an update's just been tried.
pub fn begin() -> bool {
    let mut tried = false;
    // (Velopack would put one in whenever Goby's started, a second copy too, and end the first with it.)
    VelopackApp::build().set_auto_apply_on_startup(false).on_restarted(|_| tried = true)
        .on_after_install_fast_callback(|_| register()).on_after_update_fast_callback(|_| register()).on_before_uninstall_fast_callback(|_| forget()).run();
    tried
}
/// Puts in what's waiting once this copy has ended, and starts Goby again with `args`. False: nothing is, or it can't be.
pub fn put_in(args: &[String]) -> bool {
    let Some(m) = manager() else { return false };
    let Some(update) = m.get_update_pending_restart() else { return false };
    m.wait_exit_then_apply_updates(&update, false, true, args).inspect_err(|e| eprintln!("Goby: an update didn't go in: {e}")).is_ok()
}

/// Looks for a new version, and fetches it. The app hears `LOOKED`.
pub fn look(window: HWND, asked: bool) {
    if asked { ASKED.store(true, SeqCst); }
    let Some(m) = manager() else { return };
    if LOOKING.swap(true, SeqCst) { return; }
    let window = window.0 as usize;
    std::thread::spawn(move || {
        let found = match m.check_for_updates() { Ok(UpdateCheck::UpdateAvailable(u)) => m.download_updates(&u, None), Ok(_) => Ok(()), Err(e) => Err(e) };
        if let Err(e) = &found { eprintln!("Goby: looking for updates: {e}"); }
        *FOUND.lock().unwrap() = found.map_err(|e| e.to_string());
        LOOKING.store(false, SeqCst);
        unsafe { let _ = PostMessageW(Some(HWND(window as _)), LOOKED, WPARAM(0), LPARAM(0)); }
    });
}
/// Says how it went, to whoever asked. True: they want the new version now.
pub fn say() -> bool {
    if !ASKED.swap(false, SeqCst) { return false; }
    if let Some(v) = waiting() {
        return unsafe { MessageBoxW(None, &HSTRING::from(format!("Goby {v} is ready.\n\nRestart Goby to update it now? Otherwise it updates the next time it starts.")), w!("Goby"), MB_YESNO | MB_ICONINFORMATION | MB_SETFOREGROUND) } == IDYES;
    }
    match &*FOUND.lock().unwrap() {
        Ok(()) => unsafe { MessageBoxW(None, w!("Goby is up to date."), w!("Goby"), MB_OK | MB_ICONINFORMATION | MB_SETFOREGROUND); },
        Err(e) => app::tell(&format!("Goby couldn't look for updates.\n\n{e}")),
    }
    false
}

// MARK: What Windows is told of an installed copy

fn command() -> Option<String> { Some(format!("\"{}\" \"%1\"", std::env::current_exe().ok()?.display())) }
fn set(key: &str, name: PCWSTR, value: &str) {
    let value = HSTRING::from(value);
    let done = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(key), name, REG_SZ.0, Some(value.as_ptr() as _), ((value.len() + 1) * 2) as u32) };
    if done != ERROR_SUCCESS { eprintln!("Goby: {key}: {done:?}"); }
}
fn get(key: &str) -> Option<String> {
    let (mut text, mut size) = ([0u16; 1024], 2048);
    (unsafe { RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(key), None, RRF_RT_REG_SZ, None, Some(text.as_mut_ptr() as _), Some(&mut size)) } == ERROR_SUCCESS)
        .then(|| String::from_utf16_lossy(&text[..(size as usize / 2).saturating_sub(1)]))
}
/// Links to notes open in this copy, from other programs too.
fn register() {
    let Some(command) = command() else { return };
    for s in SCHEMES {
        set(&format!(r"Software\Classes\{s}"), PCWSTR::null(), "URL:Goby note");
        set(&format!(r"Software\Classes\{s}"), w!("URL Protocol"), "");
        set(&format!(r"Software\Classes\{s}\shell\open\command"), PCWSTR::null(), &command);
    }
}
/// Uninstalled: what points at this copy goes. The notes and settings stay.
fn forget() {
    for s in SCHEMES {
        if get(&format!(r"Software\Classes\{s}\shell\open\command")) == command() { unsafe { let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(format!(r"Software\Classes\{s}"))); } }
    }
    crate::places::forget_start();
}
