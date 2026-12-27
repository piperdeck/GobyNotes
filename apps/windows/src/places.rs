//! What this device keeps of each note's window (decision 15): where it is, whether it's pinned, whether it's collapsed.
//! In the registry by note ID, never in the note.
use serde_json::{Value, json};
use std::sync::OnceLock;
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::*;
use windows::core::*;

/// The app's own key; the checks, and an app on a folder of its own, have another.
pub static KEY: OnceLock<&'static str> = OnceLock::new();
fn app() -> String { format!(r"Software\{}", KEY.get().unwrap_or(&"Goby-checks")) }
fn key() -> HSTRING { HSTRING::from(app() + r"\Notes") }

/// `at`: in the screen's pixels (none: wherever Windows puts it). `size`: in points, and open even if it's collapsed.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Kept { pub at: Option<(i32, i32)>, pub size: (f32, f32), pub pinned: bool, pub collapsed: bool, /** Its headings aren't listed in its margin. */ pub no_contents: bool }
impl From<(f32, f32)> for Kept { fn from(size: (f32, f32)) -> Kept { Kept { at: None, size, pinned: false, collapsed: false, no_contents: false } } }

pub fn read(id: &str) -> Option<Kept> {
    let mut text = [0u16; 512];
    let mut size = size_of_val(&text) as u32;
    if unsafe { RegGetValueW(HKEY_CURRENT_USER, &key(), &HSTRING::from(id), RRF_RT_REG_SZ, None, Some(text.as_mut_ptr() as _), Some(&mut size)) } != ERROR_SUCCESS { return None; }
    let v: Value = serde_json::from_str(String::from_utf16_lossy(&text[..size as usize / 2]).trim_end_matches('\0')).ok()?;
    let side = |k: &str| v[k].as_f64().filter(|s| (1.0..=20000.0).contains(s)).map(|s| s as f32);
    let at = |k: &str| v[k].as_i64().and_then(|n| i32::try_from(n).ok());
    Some(Kept { at: at("x").zip(at("y")), size: (side("width")?, side("height")?), pinned: v["pinned"] == true, collapsed: v["collapsed"] == true, no_contents: v["noContents"] == true })
}
pub fn write(id: &str, k: &Kept) {
    let v = json!({ "x": k.at.map(|a| a.0), "y": k.at.map(|a| a.1), "width": k.size.0, "height": k.size.1, "pinned": k.pinned, "collapsed": k.collapsed, "noContents": k.no_contents });
    let text = HSTRING::from(v.to_string());
    let bytes = (text.len() + 1) * 2;
    let done = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &key(), &HSTRING::from(id), REG_SZ.0, Some(text.as_ptr() as _), bytes as u32) };
    if done != ERROR_SUCCESS { eprintln!("Goby: a window's place wasn't kept: {done:?}"); }
}
pub fn forget(id: &str) { unsafe { let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, &key(), &HSTRING::from(id)); } }

/// A value of any length in the app's own key.
pub fn text(name: &str) -> Option<String> {
    let (key, name, mut size) = (HSTRING::from(app()), HSTRING::from(name), 0u32);
    let read = |to: Option<*mut core::ffi::c_void>, size: &mut u32| unsafe { RegGetValueW(HKEY_CURRENT_USER, &key, &name, RRF_RT_REG_SZ, None, to, Some(size)) } == ERROR_SUCCESS;
    if !read(None, &mut size) { return None; }
    let mut text = vec![0u16; size as usize / 2 + 1];
    if !read(Some(text.as_mut_ptr() as _), &mut size) { return None; }
    Some(String::from_utf16_lossy(&text).trim_end_matches('\0').into())
}
pub fn keep_text(name: &str, text: &str) {
    let text = HSTRING::from(text);
    let done = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(app()), &HSTRING::from(name), REG_SZ.0, Some(text.as_ptr() as _), ((text.len() + 1) * 2) as u32) };
    if done != ERROR_SUCCESS { eprintln!("Goby: {name} wasn't kept: {done:?}"); }
}

/// How All Notes was, as `Home::keep` kept it.
pub fn home() -> Option<Value> { serde_json::from_str(&text("AllNotes")?).ok() }
pub fn keep_home(v: &Value) { keep_text("AllNotes", &v.to_string()); }

const ALL_NOTES: PCWSTR = w!("AllNotesOpen");
/// Whether All Notes was showing when Goby last ended: yes, unless it was closed by hand.
pub fn all_notes_open() -> bool {
    let (mut on, mut size) = (1u32, 4);
    let read = unsafe { RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(app()), ALL_NOTES, RRF_RT_REG_DWORD, None, Some(&mut on as *mut _ as _), Some(&mut size)) };
    read != ERROR_SUCCESS || on != 0
}
pub fn keep_all_notes(open: bool) {
    let done = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(app()), ALL_NOTES, REG_DWORD.0, Some(&(open as u32) as *const _ as _), 4) };
    if done != ERROR_SUCCESS { eprintln!("Goby: whether All Notes is open wasn't kept: {done:?}"); }
}

const RUN: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
/// Where Task Manager and Windows' Settings keep that something was turned off there: an odd first byte.
const ALLOWED: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run");
/// Whether Windows starts Goby when the person signs in. None: this isn't the installed app.
pub fn starts_with_windows() -> Option<bool> {
    let name = HSTRING::from(*KEY.get()?);
    let there = unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN, &name, RRF_RT_REG_SZ, None, None, None) } == ERROR_SUCCESS;
    let (mut set, mut size) = ([0u8; 12], 12);
    let off = unsafe { RegGetValueW(HKEY_CURRENT_USER, ALLOWED, &name, RRF_RT_REG_BINARY, None, Some(set.as_mut_ptr() as _), Some(&mut size)) } == ERROR_SUCCESS && set[0] & 1 == 1;
    Some(there && !off)
}
pub fn start_with_windows(on: bool) {
    let (Some(name), Ok(exe)) = (KEY.get().map(|k| HSTRING::from(*k)), std::env::current_exe()) else { return };
    let run = HSTRING::from(format!("\"{}\" start", exe.display()));
    unsafe {
        let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, ALLOWED, &name);
        let done = if on { RegSetKeyValueW(HKEY_CURRENT_USER, RUN, &name, REG_SZ.0, Some(run.as_ptr() as _), ((run.len() + 1) * 2) as u32) } else { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, &name) };
        if done != ERROR_SUCCESS { eprintln!("Goby: starting with Windows: {done:?}"); }
    }
}

/// Goby's being uninstalled: Windows no longer starts it, if this is the copy it starts.
pub fn forget_start() {
    let Ok(exe) = std::env::current_exe() else { return };
    let (mut text, mut size) = ([0u16; 1024], 2048);
    unsafe {
        if RegGetValueW(HKEY_CURRENT_USER, RUN, w!("Goby"), RRF_RT_REG_SZ, None, Some(text.as_mut_ptr() as _), Some(&mut size)) != ERROR_SUCCESS || !String::from_utf16_lossy(&text).contains(&*exe.to_string_lossy()) { return; }
        for key in [RUN, ALLOWED] { let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, key, w!("Goby")); }
    }
}

/// Everything the checks kept. Never the app's own.
pub fn forget_everything() { if app() != r"Software\Goby" { unsafe { let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(app())); } } }
