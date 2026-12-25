//! The clipboard: Goby's own format (a note holding what was copied), and text.
use windows::Win32::Foundation::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::core::*;

fn own() -> u32 { unsafe { RegisterClipboardFormatW(w!("application/x-goby-note")) } }

/// Whether there's something to paste.
pub fn has() -> bool { unsafe { IsClipboardFormatAvailable(own()).is_ok() || IsClipboardFormatAvailable(CF_UNICODETEXT.0 as u32).is_ok() } }

/// Puts text there, with the note it came from when there's one.
pub fn put(window: HWND, note: Option<&str>, text: &str) -> Result<()> {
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
            set(CF_UNICODETEXT.0 as u32, &text)
        })();
        let _ = CloseClipboard();
        done
    }
}

/// Goby's own format, and the text, each if it's there.
pub fn get(window: HWND) -> (Option<String>, Option<String>) {
    let read = |format: u32| unsafe {
        let h = HGLOBAL(GetClipboardData(format).ok()?.0);
        let p = GlobalLock(h) as *const u8;
        if p.is_null() { return None; }
        let bytes = std::slice::from_raw_parts(p, GlobalSize(h)).to_vec();
        let _ = GlobalUnlock(h);
        Some(bytes)
    };
    unsafe {
        if OpenClipboard(Some(window)).is_err() { return (None, None); }
        // (What Windows gives back can be longer than what was put there.)
        let note = read(own()).map(|b| String::from_utf8_lossy(&b).trim_end_matches('\0').to_string());
        let text = read(CF_UNICODETEXT.0 as u32).map(|b| {
            let t: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
            String::from_utf16_lossy(&t)
        });
        let _ = CloseClipboard();
        (note, text)
    }
}
