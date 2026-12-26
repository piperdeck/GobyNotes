//! The clipboard: Goby's own format (a note holding what was copied), HTML, and text.
use goby_core::editor::html_in::{as_format, copied_part};
use goby_core::editor::paste_widget::CopiedItem;
use goby_core::note::Note;
use windows::Win32::Foundation::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::core::*;

fn own() -> u32 { unsafe { RegisterClipboardFormatW(w!("application/x-goby-note")) } }

fn html() -> u32 { unsafe { RegisterClipboardFormatW(w!("HTML Format")) } }

/// What's there, as each of the formats it has.
#[derive(Default)]
pub struct Held { pub note: Option<String>, pub html: Option<String>, pub text: Option<String> }

impl Held {
    /// Its text with the formatting it has in another app. (A web address on its own is just that, whatever it was a link in.)
    pub fn rich(&self) -> Option<Note> {
        let is_address = self.text.as_ref().is_some_and(|t| crate::links::is_web(t.trim()) && !t.trim().contains(char::is_whitespace));
        self.html.as_deref().filter(|_| !is_address).and_then(goby_core::editor::html_in::read)
    }
    /// As a `:paste` writes it.
    // shortcut: a picture isn't written yet, only text; add it here once images can be pasted.
    pub fn item(self) -> Option<CopiedItem> {
        if let Some(n) = self.note.as_deref().and_then(|n| goby_core::note::load(n).ok()) { return Some(CopiedItem::Note(n)); }
        self.rich().map(CopiedItem::Rich).or(self.text.map(CopiedItem::Text))
    }
}

/// Whether there's something to paste.
pub fn has() -> bool { unsafe { IsClipboardFormatAvailable(own()).is_ok() || IsClipboardFormatAvailable(CF_UNICODETEXT.0 as u32).is_ok() } }

/// Puts text there, with nothing else.
pub fn put(window: HWND, text: &str) -> Result<()> { put_all(window, None, None, text) }
/// Puts text there, with the note it came from and what it is as HTML.
pub fn put_all(window: HWND, note: Option<&str>, rich: Option<&str>, text: &str) -> Result<()> {
    let text: Vec<u8> = text.replace("\r\n", "\n").replace('\n', "\r\n").encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
    unsafe {
        OpenClipboard(Some(window))?;
        let done = (|| {
            EmptyClipboard()?;
            let set = |format: u32, bytes: &[u8]| -> Result<()> {
                let h = GlobalAlloc(GMEM_MOVEABLE, bytes.len())?;
                std::ptr::copy_nonoverlapping(bytes.as_ptr(), GlobalLock(h) as *mut u8, bytes.len());
                let _ = GlobalUnlock(h);
                SetClipboardData(format, Some(HANDLE(h.0))).map(|_| ())
            };
            if let Some(note) = note { set(own(), note.as_bytes())?; }
            if let Some(rich) = rich { set(html(), &[as_format(rich).as_bytes(), &[0]].concat())?; }
            set(CF_UNICODETEXT.0 as u32, &text)
        })();
        let _ = CloseClipboard();
        done
    }
}

pub fn get(window: HWND) -> Held {
    let read = |format: u32| unsafe {
        let h = HGLOBAL(GetClipboardData(format).ok()?.0);
        let p = GlobalLock(h) as *const u8;
        if p.is_null() { return None; }
        let bytes = std::slice::from_raw_parts(p, GlobalSize(h)).to_vec();
        let _ = GlobalUnlock(h);
        Some(bytes)
    };
    unsafe {
        if OpenClipboard(Some(window)).is_err() { return Held::default(); }
        // (What Windows gives back can be longer than what was put there.)
        let utf8 = |b: Vec<u8>| String::from_utf8_lossy(&b).trim_end_matches('\0').to_string();
        let note = read(own()).map(utf8);
        let html = read(html()).map(utf8).map(|t| copied_part(&t).to_string());
        let text = read(CF_UNICODETEXT.0 as u32).map(|b| {
            let t: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
            String::from_utf16_lossy(&t)
        });
        let _ = CloseClipboard();
        Held { note, html, text }
    }
}
