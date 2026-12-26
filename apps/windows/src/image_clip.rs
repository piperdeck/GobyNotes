//! Images to and from other apps: what the clipboard has of them, and what it's given (`clip.rs` puts it there).
use crate::draw::Gfx;
use crate::images;
use goby_core::note::Note;
use std::path::PathBuf;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::BITMAPINFOHEADER;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Ole::{CF_DIB, CF_HDROP};
use windows::Win32::UI::Shell::{DROPFILES, DragQueryFileW, HDROP};
use windows::core::*;

/// As apps call the image files themselves, the best of them first.
const NAMED: [(PCWSTR, &str); 5] = [(w!("image/svg+xml"), "svg"), (w!("GIF"), "gif"), (w!("PNG"), "png"), (w!("image/png"), "png"), (w!("JFIF"), "jpeg")];
/// The most a file that's pasted can be, in bytes.
const MOST: u64 = 200 << 20;

fn named(name: PCWSTR) -> u32 { unsafe { RegisterClipboardFormatW(name) } }
pub fn formats() -> Vec<u32> { [CF_HDROP.0 as u32, CF_DIB.0 as u32].into_iter().chain(NAMED.iter().map(|n| named(n.0))).collect() }
pub fn has() -> bool { formats().into_iter().any(|f| unsafe { IsClipboardFormatAvailable(f).is_ok() }) }

/// The files' own bytes, of those that are images.
pub fn of_files(paths: &[PathBuf]) -> Vec<Vec<u8>> {
    let read = |p: &PathBuf| { if p.metadata().ok().filter(|m| m.is_file())?.len() > MOST { return None; } std::fs::read(p).ok().filter(|b| images::kind(b).is_some() || b.starts_with(b"BM")) };
    paths.iter().filter_map(read).collect()
}
pub fn paths(drop: HDROP) -> Vec<PathBuf> {
    unsafe {
        (0..DragQueryFileW(drop, u32::MAX, None)).map(|n| {
            let mut name = vec![0u16; DragQueryFileW(drop, n, None) as usize + 1];
            let length = DragQueryFileW(drop, n, Some(&mut name)) as usize;
            PathBuf::from(HSTRING::from_wide(&name[..length]).to_os_string())
        }).collect()
    }
}
/// The images there, best first: files, or one image as the best format there is. `read`: a format's bytes, if it's there.
pub fn get(files: Option<Vec<PathBuf>>, read: impl Fn(u32) -> Option<Vec<u8>>) -> Vec<Vec<u8>> {
    if let Some(all) = files.map(|f| of_files(&f)).filter(|a| !a.is_empty()) { return all; }
    if let Some(b) = NAMED.iter().find_map(|(name, kind)| read(named(*name)).filter(|b| images::kind(b) == Some(kind))) { return vec![b]; }
    read(CF_DIB.0 as u32).and_then(|b| as_bmp(&b)).into_iter().collect()
}
/// The clipboard's.
pub fn copied(window: HWND) -> Vec<Vec<u8>> {
    unsafe {
        if OpenClipboard(Some(window)).is_err() { return vec![]; }
        let files = GetClipboardData(CF_HDROP.0 as u32).ok().map(|h| paths(HDROP(h.0)));
        let all = get(files, |f| IsClipboardFormatAvailable(f).ok().and_then(|_| crate::clip::read(f)));
        let _ = CloseClipboard();
        all
    }
}

/// A picture as Windows' clipboard has it, as a BMP file: that with a header.
fn as_bmp(dib: &[u8]) -> Option<Vec<u8>> {
    let number = |at: usize| Some(u32::from_le_bytes(dib.get(at..at + 4)?.try_into().ok()?));
    let (size, bits, packed, used) = (number(0)?, number(12)? >> 16, number(16)?, number(32)?);
    if size < 40 { return None; }
    // What's between the header and the pixels: the masks of a plain header's bit fields, and the colors.
    let masks = if size == 40 && packed == 3 { 12 } else if size == 40 && packed == 6 { 16 } else { 0 };
    let colors = if used > 0 { used } else if bits <= 8 { 1 << bits } else { 0 };
    let start = 14u32.checked_add(size)?.checked_add(masks)?.checked_add(colors.checked_mul(4)?)?;
    Some([b"BM", &(dib.len() as u32 + 14).to_le_bytes()[..], &[0; 4], &start.to_le_bytes(), dib].concat())
}
/// A picture as Windows' own format, on white: most apps make nothing of how clear it is.
fn dib(gfx: &Gfx, bytes: &[u8]) -> Result<Vec<u8>> {
    unsafe {
        let stream = windows::Win32::UI::Shell::SHCreateMemStream(Some(bytes)).ok_or(E_OUTOFMEMORY)?;
        let frame = gfx.wic.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnLoad)?.GetFrame(0)?;
        let flat = gfx.wic.CreateFormatConverter()?;
        flat.Initialize(&frame, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let (mut w, mut h) = (0, 0);
        flat.GetSize(&mut w, &mut h)?;
        let row = w as usize * 4;
        let mut pixels = vec![0u8; row * h as usize];
        flat.CopyPixels(std::ptr::null(), row as u32, &mut pixels)?;
        for p in pixels.chunks_exact_mut(4) { let over = 255 - p[3]; for c in &mut p[..3] { *c = c.saturating_add(over); } p[3] = 0; }
        let head = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w as i32, biHeight: h as i32, biPlanes: 1, biBitCount: 32, biSizeImage: pixels.len() as u32, ..Default::default() };
        let mut out = std::slice::from_raw_parts(&head as *const _ as *const u8, size_of::<BITMAPINFOHEADER>()).to_vec();
        for line in pixels.chunks_exact(row).rev() { out.extend_from_slice(line); }
        Ok(out)
    }
}

/// Images as other apps take them: each as a file, and one alone as a picture too.
pub fn given(gfx: &Gfx, all: &[Note]) -> Vec<(u32, Vec<u8>)> {
    let each: Vec<_> = all.iter().filter_map(|i| images::given(gfx, i, false)).collect();
    let mut out = vec![];
    if let Some(paths) = as_files(&each.iter().map(|(b, kind, _)| (&b[..], *kind)).collect::<Vec<_>>()) { out.push((CF_HDROP.0 as u32, dropped(&paths))); }
    if let [(bytes, kind, _)] = &each[..] {
        for (name, _) in NAMED.iter().filter(|n| n.1 == *kind) { out.push((named(*name), bytes.clone())); }
        let png = if *kind == "png" { Some(bytes.clone()) } else { images::png_of(gfx, bytes, goby_core::crop::WHOLE).ok() };
        if let Some(png) = png {
            if let Ok(d) = dib(gfx, &png) { out.push((CF_DIB.0 as u32, d)); }
            if *kind != "png" { out.push((named(w!("PNG")), png)); }
        }
    }
    out
}
fn dropped(paths: &[PathBuf]) -> Vec<u8> {
    let head = DROPFILES { pFiles: size_of::<DROPFILES>() as u32, fWide: true.into(), ..Default::default() };
    let mut out = unsafe { std::slice::from_raw_parts(&head as *const _ as *const u8, size_of::<DROPFILES>()) }.to_vec();
    for p in paths { out.extend(HSTRING::from(p.as_os_str()).iter().copied().chain([0]).flat_map(u16::to_le_bytes)); }
    out.extend([0, 0]);
    out
}
/// Written where other apps can take them from: a folder of its own each time. Those from over a day ago are cleared away.
fn as_files(all: &[(&[u8], &str)]) -> Option<Vec<PathBuf>> {
    if all.is_empty() { return None; }
    let root = std::env::temp_dir().join("Goby Images");
    let day = std::time::Duration::from_secs(24 * 60 * 60);
    for old in std::fs::read_dir(&root).into_iter().flatten().flatten() {
        if old.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|e| e > day)) { let _ = std::fs::remove_dir_all(old.path()); }
    }
    let nth = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos();
    let folder = root.join(format!("{nth}"));
    std::fs::create_dir_all(&folder).ok()?;
    all.iter().enumerate().map(|(n, (bytes, kind))| {
        let path = folder.join(if all.len() == 1 { format!("Image.{kind}") } else { format!("Image {}.{kind}", n + 1) });
        std::fs::write(&path, bytes).ok().map(|_| path)
    }).collect()
}
