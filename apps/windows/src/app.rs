//! Goby as a program: one running copy for each notes folder, its icon by the clock, and what outlives its windows.
use crate::files::Files;
use crate::home::{self, Home};
use crate::{places, sync, updates, window};
use goby_core::display::LinkTarget;
use goby_core::library::NoteLibrary;
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use windows::Win32::Foundation::*;
use windows::Win32::System::DataExchange::{AddClipboardFormatListener, COPYDATASTRUCT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

const CLASS: PCWSTR = w!("GobyApp");
/// The icon was clicked; and something was asked for (by another copy, or at the start).
const TRAY: u32 = WM_APP + 1;
const ASKED: u32 = WM_APP + 2;
const KEEP: usize = 0x4B1;
const PURGE: usize = 0x4B2;
/// Something was copied: written into `:paste`s once whoever copied it has let go of the clipboard.
const COPIED: usize = 0x4B3;
/// A day has gone by: a new version is looked for.
const LOOK: usize = 0x4B4;
const NIN_KEYSELECT: u32 = NIN_SELECT | NINF_KEY;

pub struct App {
    handle: HWND,
    library: Arc<NoteLibrary>,
    files: Arc<Files>,
    home: &'static RefCell<Home>,
    /// How many `:paste`s are watching what's copied, and how often what was copied has been looked for.
    pastes: Cell<usize>, looked: Cell<u32>,
    asked: RefCell<Vec<String>>,
    /// A question of its own is showing; and whether it's been said that something isn't saved.
    asking: Cell<bool>,
    told: Cell<bool>,
    taskbar_made: u32,
}

/// Where the notes are: `GOBY_NOTES_DIR`, or the app's own folder.
pub fn notes_folder() -> std::io::Result<PathBuf> {
    if let Some(given) = std::env::var_os("GOBY_NOTES_DIR") { return Ok(given.into()); }
    let local = std::env::var_os("LOCALAPPDATA").ok_or_else(|| std::io::Error::other("LOCALAPPDATA isn't set"))?;
    Ok(PathBuf::from(local).join("Goby").join("Notes"))
}

/// What the copy for a folder (which is there) goes by.
pub fn name(folder: &Path) -> std::io::Result<String> { Ok(folder.canonicalize()?.to_string_lossy().to_lowercase()) }

/// Set by the checks, where there's nobody to press OK.
pub static QUIET: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Says something that can't wait to be noticed.
pub fn tell(text: &str) {
    if QUIET.load(std::sync::atomic::Ordering::Relaxed) { return eprintln!("Goby would say: {text}"); }
    unsafe { MessageBoxW(None, &HSTRING::from(text), w!("Goby"), MB_OK | MB_ICONWARNING | MB_SETFOREGROUND); }
}

/// Whether this is the folder's only copy. If not, the one that's running is asked for `what` instead: two would each
/// write over what the other did.
pub fn first(name: &str, what: &str) -> Result<bool> {
    let lock = HSTRING::from(format!("Local\\Goby {}", name.replace('\\', "/")));
    let title = HSTRING::from(name);
    let text: Vec<u16> = what.encode_utf16().collect();
    // The other may still be reading its notes, or be on its way out.
    for _ in 0..150 {
        unsafe {
            let held = CreateMutexW(None, false, &lock)?;
            // (Never closed: it's held until the program ends, with everything written.)
            if GetLastError() != ERROR_ALREADY_EXISTS { return Ok(what != "quit"); }
            CloseHandle(held)?;
            if let Ok(other) = FindWindowW(CLASS, &title) {
                let mut process = 0;
                GetWindowThreadProcessId(other, Some(&mut process));
                let _ = AllowSetForegroundWindow(process);
                let data = COPYDATASTRUCT { dwData: ASKED as usize, cbData: (text.len() * 2) as u32, lpData: text.as_ptr() as _ };
                if SendMessageTimeoutW(other, WM_COPYDATA, WPARAM(0), LPARAM(&data as *const _ as isize), SMTO_ABORTIFHUNG, 5000, None).0 != 0 { return Ok(false); }
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    Err(Error::new(E_FAIL, "Goby is already running, but isn't answering."))
}

/// Asks the running app for something, as another copy would (`App::ask`).
pub fn please(what: &str) { if let Some(app) = APP.get() { app.ask(what); } }

/// The window the note `id` is open in.
pub fn window_of(id: &str) -> Option<HWND> { APP.get()?.home.try_borrow().ok()?.window_of(id) }

thread_local! { static APP: Cell<Option<&'static App>> = const { Cell::new(None) }; }

impl App {
    pub fn start(name: &str, library: Arc<NoteLibrary>, files: Arc<Files>, home: &'static RefCell<Home>) -> Result<&'static App> {
        unsafe {
            let module = GetModuleHandleW(None)?;
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(procedure), hInstance: module.into(), lpszClassName: CLASS, ..Default::default() });
            // Never shown, but not a message-only window, which isn't told that Windows is shutting down.
            let handle = CreateWindowExW(WINDOW_EX_STYLE(0), CLASS, &HSTRING::from(name), WS_OVERLAPPED, 0, 0, 0, 0, None, None, Some(module.into()), None)?;
            home::restore(home);
            { let mut h = home.borrow_mut(); h.stays = true; h.purge(); }
            let app: &'static App = Box::leak(Box::new(App { handle, library, files, home, pastes: Cell::new(0), looked: Cell::new(0), asked: RefCell::default(), asking: Cell::new(false), told: Cell::new(false), taskbar_made: RegisterWindowMessageW(w!("TaskbarCreated")) }));
            APP.set(Some(app));
            sync::know(app.files.clone(), app.library.clone(), handle);
            sync::resume();
            app.show_icon();
            AddClipboardFormatListener(handle)?;
            SetTimer(Some(handle), KEEP, 2000, None);
            SetTimer(Some(handle), PURGE, 3_600_000, None);
            SetTimer(Some(handle), LOOK, 86_400_000, None);
            updates::look(handle, false);
            Ok(app)
        }
    }

    fn icon(&self) -> NOTIFYICONDATAW {
        let mut tip = [0; 128];
        for (to, from) in tip.iter_mut().zip(if self.pastes.get() > 0 { "Goby is watching your clipboard" } else { "Goby" }.encode_utf16()) { *to = from; }
        NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: self.handle, uID: 1, uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP, uCallbackMessage: TRAY,
            hIcon: window::icon(true), szTip: tip, Anonymous: NOTIFYICONDATAW_0 { uVersion: NOTIFYICON_VERSION_4 }, ..Default::default()
        }
    }
    fn show_icon(&self) { let i = self.icon(); unsafe { if Shell_NotifyIconW(NIM_ADD, &i).as_bool() { let _ = Shell_NotifyIconW(NIM_SETVERSION, &i); } } }

    // MARK: What `:paste`s write (specs/features/paste-widget.md)

    fn pasting(&self) -> Vec<&'static RefCell<window::NoteWindow>> {
        self.home.try_borrow().map_or(vec![], |h| h.open_notes()).into_iter().filter_map(window::of).filter(|w| w.try_borrow().is_ok_and(|w| w.pastes > 0)).collect()
    }
    /// Shows whether any are watching.
    fn count_pastes(&self) {
        let now = self.pasting().iter().map(|w| w.borrow().pastes).sum();
        if (self.pastes.replace(now) > 0) != (now > 0) { unsafe { let _ = Shell_NotifyIconW(NIM_MODIFY, &self.icon()); } }
    }
    /// Writes what was copied. An app can say it's copied something before it has: it's looked for again for 5 seconds.
    fn write_copied(&self) {
        let all = self.pasting();
        let again = |app: &App| { let n = app.looked.get() + 1; app.looked.set(n); if n < 20 { unsafe { SetTimer(Some(app.handle), COPIED, 250, None); } } };
        if all.is_empty() { return; }
        let gfx = self.home.borrow().gfx.clone();
        let images = || crate::image_clip::copied(self.handle).iter().filter_map(|b| crate::images::add(&gfx, b)).collect();
        let Some(item) = crate::clip::get(self.handle).item(images) else { return again(self) };
        let front = unsafe { GetForegroundWindow() };
        let mut wrote = false;
        for w in all {
            let Ok(mut w) = w.try_borrow_mut() else { continue };
            let shown = w.handle == front;
            // shortcut: a copy made while a word's being composed in the same note isn't written there; keep it for the note if anyone misses one.
            match w.view.write_copied(item.clone(), !shown) { Ok(done) => wrote |= done == Some(true), Err(e) => eprintln!("Goby: what was copied: {e}") }
            w.redraw();
        }
        if !wrote { return; }
        let mut i = self.icon();
        for (to, from) in i.szInfo.iter_mut().zip("Pasted from your clipboard".encode_utf16()) { *to = from; }
        i.uFlags |= NIF_INFO | NIF_REALTIME;
        i.dwInfoFlags = NIIF_NOSOUND | NIIF_RESPECT_QUIET_TIME;
        unsafe { let _ = Shell_NotifyIconW(NIM_MODIFY, &i); }
    }

    /// The start: the notes that were open (if `again`), All Notes behind them if it was too, or if there's nothing else
    /// to show, and what's asked for.
    pub fn begin(&self, what: &str, again: bool) {
        let were = if again { home::were_open(self.home) } else { vec![] };
        if what.is_empty() && (were.is_empty() || places::all_notes_open()) { home::bring(self.home); }
        home::reopen(self.home, were);
        if !what.is_empty() { self.ask(what); }
    }
    /// Opens what's asked for: a note by its ID, or a link to one (`goby://note/…`), a note file, `new`, `settings`, `quit`, or nothing for All Notes.
    pub fn ask(&self, what: &str) {
        self.asked.borrow_mut().push(what.into());
        unsafe { let _ = PostMessageW(Some(self.handle), ASKED, WPARAM(0), LPARAM(0)); }
    }
    fn open(&self, what: &str) {
        match what {
            "" => home::bring(self.home),
            // (Windows started it, and it's running already.)
            "start" => {}
            "new" => home::new_note(self.home),
            "settings" => home::settings(self.home),
            "pastes" => self.count_pastes(),
            share if share.starts_with("share ") => home::share(self.home, &share[6..]),
            "quit" => self.quit(),
            // (Put in by `main`, once everything's written.)
            "update" => { updates::GOING_IN.store(true, std::sync::atomic::Ordering::SeqCst); self.quit(); if !self.home.borrow().leaving { updates::GOING_IN.store(false, std::sync::atomic::Ordering::SeqCst); } }
            file if Path::new(file).is_file() => {
                let read = std::fs::read_to_string(file).ok().and_then(|n| Some((serde_json::from_str::<serde_json::Value>(&n).ok()?["id"].as_str()?.to_uppercase(), n)));
                let Some((id, note)) = read else { return tell(&format!("{file} isn't a note.")) };
                if self.library.note(id.clone()).is_none() && !self.library.save(note) { return tell(&format!("{file} isn't a note.")); }
                home::open_note(self.home, id);
            }
            show if show.starts_with("show ") => { if let Err(e) = crate::export::reveal(&self.files.folder(&show[5..])) { tell(&format!("That note's files couldn't be shown.\n\n{e}")); } }
            link if LinkTarget::parse(link).is_some() => home::follow(self.home, &LinkTarget::parse(link).unwrap()),
            id if self.library.note(id.into()).is_some() => home::open_note(self.home, id.to_uppercase()),
            _ => home::bring(self.home),
        }
    }

    fn menu(&self, x: i32, y: i32) -> Result<()> {
        unsafe {
            let menu = CreatePopupMenu()?;
            let pasting = self.pasting();
            let count: usize = pasting.iter().map(|w| w.borrow().pastes).sum();
            if count > 0 {
                let said = if count == 1 { "There is 1 paste widget watching your clipboard".into() } else { format!("There are {count} paste widgets watching your clipboard") };
                AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, &HSTRING::from(said))?;
                AppendMenuW(menu, MF_STRING, 5, w!("Show Their Notes"))?;
                AppendMenuW(menu, MF_STRING, 6, w!("Delete All Paste Widgets"))?;
                AppendMenuW(menu, MF_SEPARATOR, 0, None)?;
            }
            for (n, name) in [(1, w!("All Notes")), (2, w!("New Note")), (4, w!("Settings"))] { AppendMenuW(menu, MF_STRING, n, name)?; }
            let ready = updates::waiting().is_some();
            if updates::is_installed() { AppendMenuW(menu, MF_STRING, 7, if ready { w!("Restart to Update Goby") } else { w!("Check for Updates…") })?; }
            AppendMenuW(menu, MF_SEPARATOR, 0, None)?;
            AppendMenuW(menu, MF_STRING, 3, w!("Quit Goby"))?;
            // (In front, or a click elsewhere doesn't close it.)
            let _ = SetForegroundWindow(self.handle);
            let picked = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, x, y, None, self.handle, None).0;
            let _ = DestroyMenu(menu);
            match picked { 1 => self.open(""), 2 => self.open("new"), 4 => self.open("settings"), 3 => self.quit(),
                7 => if ready { self.open("update") } else { updates::look(self.handle, true) },
                5 => for w in pasting { let h = w.borrow().handle; if IsIconic(h).as_bool() { let _ = ShowWindow(h, SW_RESTORE); } let _ = SetForegroundWindow(h); },
                6 => for w in pasting { let mut w = w.borrow_mut(); w.view.delete_paste_widgets()?; w.redraw(); PostMessageW(Some(w.handle), WM_NULL, WPARAM(0), LPARAM(0))?; },
                _ => {}
            }
            Ok(())
        }
    }

    /// Everything open is closed and written, to come back next time.
    fn finish(&self) {
        { let mut h = self.home.borrow_mut(); h.leaving = true; h.keep(); }
        let open = self.home.borrow().open_notes();
        for w in open { unsafe { SendMessageW(w, WM_CLOSE, None, None); } }
        self.library.ids();
        self.files.retry();
    }
    fn quit(&self) {
        if self.asking.replace(true) { return; }
        self.finish();
        let leave = !self.files.unsaved() || unsafe {
            MessageBoxW(None, w!("Goby couldn't save your latest changes. The disk may be full, or another program may be using your notes.\n\nQuit anyway, and lose them?"), w!("Goby"), MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2 | MB_SETFOREGROUND)
        } == IDYES;
        self.asking.set(false);
        self.home.borrow_mut().leaving = leave;
        if leave { unsafe { let _ = Shell_NotifyIconW(NIM_DELETE, &self.icon()); let _ = DestroyWindow(self.handle); } }
    }

    /// Tries again to save what couldn't be, and says so once if it still can't.
    fn keep(&self) {
        if !self.files.unsaved() { self.told.set(false); return; }
        self.files.retry();
        if !self.files.unsaved() || self.told.get() || self.asking.replace(true) { return; }
        self.told.set(true);
        tell("Goby can't save your notes right now. The disk may be full, or another program may be using them.\n\nGoby keeps trying. Don't quit it until this is put right.");
        self.asking.set(false);
    }
}

extern "system" fn procedure(handle: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let Some(app) = APP.get() else { return DefWindowProcW(handle, message, w, l) };
        match message {
            WM_COPYDATA => {
                let data = &*(l.0 as *const COPYDATASTRUCT);
                if data.dwData != ASKED as usize || data.cbData > 0x10000 { return LRESULT(0); }
                let bytes = if data.cbData == 0 { &[] } else { std::slice::from_raw_parts(data.lpData as *const u8, data.cbData as usize) };
                app.ask(&String::from_utf16_lossy(&bytes.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect::<Vec<_>>()));
                return LRESULT(1);
            }
            sync::ARRIVED => home::arrived(app.home),
            // Back from sleep.
            WM_POWERBROADCAST if w.0 as u32 == PBT_APMRESUMEAUTOMATIC => sync::sync_now(),
            ASKED => { let all = app.asked.take(); for what in all { app.open(&what); } }
            TRAY => match l.0 as u32 & 0xFFFF {
                NIN_SELECT | NIN_KEYSELECT => app.open(""),
                WM_CONTEXTMENU => if let Err(e) = app.menu(w.0 as i16 as i32, (w.0 >> 16) as i16 as i32) { eprintln!("Goby: the menu: {e}"); },
                _ => {}
            },
            WM_TIMER if w.0 == KEEP => { app.keep(); home::arrived(app.home); }
            WM_CLIPBOARDUPDATE => if app.pastes.get() > 0 { app.looked.set(0); SetTimer(Some(handle), COPIED, 120, None); },
            WM_TIMER if w.0 == COPIED => { let _ = KillTimer(Some(handle), COPIED); app.write_copied(); }
            updates::LOOKED => if updates::say() { app.open("update"); },
            WM_TIMER if w.0 == LOOK => updates::look(handle, false),
            WM_TIMER if w.0 == PURGE => app.home.borrow_mut().purge(),
            WM_CLOSE => app.quit(),
            // Windows ends the program once this returns.
            WM_ENDSESSION if w.0 != 0 => app.finish(),
            WM_DESTROY => PostQuitMessage(0),
            _ if message == app.taskbar_made => app.show_icon(),
            _ => return DefWindowProcW(handle, message, w, l),
        }
        LRESULT(0)
    }
}
