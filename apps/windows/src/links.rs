//! What links show: what they go to as it's called now, and icons; and looking up web pages' titles and icons
//! (specs/features/links.md, heading-links.md).
use crate::draw::*;
use goby_core::display::LinkTarget;
use goby_core::editor::content::Placed;
use goby_core::editor::markdown::display_title;
use goby_core::library::NoteLibrary;
use goby_core::link_targets::Shown;
use goby_core::note::Note;
use serde_json::Value as Json;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::hash::BuildHasher;
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicU32, Ordering};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::IDWriteTextLayout;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{FileOpenDialog, IFileOpenDialog, SHCreateMemStream, SIGDN_FILESYSPATH};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

/// Sent to Goby's windows when what links to notes show may be something else.
pub const CHANGED: u32 = WM_APP + 5;
/// Sent to a note's window when something was found of a page it links to (`found`).
pub const PAGE: u32 = WM_APP + 6;
/// Icons are kept this big, as on the Mac.
const SIDE: u32 = 64;

/// `icon`: a PNG, in base64.
pub struct Found { pub url: String, pub title: Option<String>, pub icon: Option<String> }

#[derive(Default)]
struct Known {
    library: Option<Arc<NoteLibrary>>,
    /// What each link to a note shows, once it's been asked.
    shown: HashMap<String, Option<Shown>>,
    icons: HashMap<u64, Option<IWICFormatConverter>>,
    /// The pages looked up since Goby started.
    tried: HashSet<String>,
}
thread_local! { static KNOWN: RefCell<Known> = RefCell::default(); }
/// The thread the windows are on, which `KNOWN` is on.
static THREAD: AtomicU32 = AtomicU32::new(0);
/// What was found, by the window it's for.
static FOUND: Mutex<Vec<(isize, Found)>> = Mutex::new(vec![]);
pub fn found(window: HWND) -> Vec<Found> { FOUND.lock().unwrap().extract_if(.., |f| f.0 == window.0 as isize).map(|f| f.1).collect() }

/// The library links go to notes in.
pub fn know(library: &Arc<NoteLibrary>) {
    THREAD.store(unsafe { GetCurrentThreadId() }, Ordering::Relaxed);
    KNOWN.with_borrow_mut(|k| { k.library = Some(library.clone()); k.shown.clear(); });
}
pub fn library() -> Option<Arc<NoteLibrary>> { KNOWN.with_borrow(|k| k.library.clone()) }
/// From any thread: some note's title, or a heading in it, changed.
pub fn changed() { let to = THREAD.load(Ordering::Relaxed); if to != 0 { crate::prefs::tell_windows(to, CHANGED); } }
/// Everything's asked again.
pub fn forget() { KNOWN.with_borrow_mut(|k| k.shown.clear()); }

fn get<'a>(json: &'a Note, key: &str) -> &'a str { json.get(key).and_then(Json::as_str).unwrap_or("") }
pub fn is_web(url: &str) -> bool { let lower = url.to_lowercase(); lower.starts_with("https://") || lower.starts_with("http://") }

/// What a link to a note goes to, as that's called now. None: it isn't there.
pub fn shown(url: &str) -> Option<Shown> {
    if let Some(known) = KNOWN.with_borrow(|k| k.shown.get(url).cloned()) { return known; }
    // (Not borrowed meanwhile: the library asks for stamps' text.)
    let found = library().and_then(|l| l.link_shown(url));
    KNOWN.with_borrow_mut(|k| k.shown.insert(url.into(), found.clone()));
    found
}
fn is_missing(o: &Placed) -> bool { let url = get(&o.json, "url"); LinkTarget::parse(url).is_some() && shown(url).is_none() }
fn live(o: &Placed) -> Option<Shown> { let url = get(&o.json, "url"); if get(&o.json, "title").trim().is_empty() && LinkTarget::parse(url).is_some() { shown(url) } else { None } }
/// What a link's chip says.
pub fn text(o: &Placed) -> String { live(o).map_or_else(|| display_title(&o.json, &|_| None), |s| s.text()) }

// MARK: Drawing

/// The room for a chip's icon, before its text.
pub fn room(o: &Placed, look: Look) -> f32 { if o.list == "links" { (look.size * 1.35).ceil() } else { 0.0 } }

/// A chip's icon, if it's a link, and its text.
pub fn draw(gfx: &Gfx, pen: &Pen, o: &Placed, t: &IDWriteTextLayout, (x, y): (f32, f32), look: Look, ink: Rgb) {
    let room = room(o, look);
    if room == 0.0 { return pen.text(t, x, y, ink); }
    let missing = is_missing(o);
    let high = measure(t).1;
    let (side, ink) = (look.size, if missing { look.faint() } else { ink });
    let r = rect(x - 1.0, y + (high - side) / 2.0, x - 1.0 + side, y + (high + side) / 2.0);
    let note = LinkTarget::parse(get(&o.json, "url")).is_some();
    if note || !picture(gfx, pen, get(&o.json, "icon"), r) {
        let shape = if missing { "\u{E711}" } else if note { "\u{E70B}" } else { "\u{E774}" };
        if let Ok(icon) = gfx.line(shape, w!("Segoe Fluent Icons"), side * 0.9, 400, side * 2.0) { let (w, h, _) = measure(&icon); pen.text(&icon, (r.left + r.right - w) / 2.0, (r.top + r.bottom - h) / 2.0, ink); }
    }
    if let Some(note) = live(o).and_then(|s| s.note_part().map(str::to_string)) { pen.tint(t, note.encode_utf16().count() + 1, 1, look.faint()); }
    pen.text(t, x + room, y, ink);
}
/// False: there's no picture in `icon`.
pub fn picture(gfx: &Gfx, pen: &Pen, icon: &str, r: D2D_RECT_F) -> bool {
    if icon.is_empty() { return false; }
    // shortcut: as many as are met are kept, a few KB each; let the oldest go if someone has thousands.
    let key = std::hash::BuildHasherDefault::<std::hash::DefaultHasher>::default().hash_one(icon);
    let known = KNOWN.with_borrow_mut(|k| k.icons.entry(key).or_insert_with(|| goby_core::note::from_base64(icon).and_then(|b| decoded(&gfx.wic, &b).ok())).clone());
    let Some(known) = known else { return false };
    unsafe {
        let Ok(drawn) = pen.to.CreateBitmapFromWicBitmap(&known, None) else { return false };
        pen.to.DrawBitmap(&drawn, Some(&r), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
    }
    true
}

/// Someone's photo, by its path on the server, in a circle. False: it isn't a picture.
pub fn round_picture(gfx: &Gfx, pen: &Pen, (path, bytes): (&str, &[u8]), (x, y): (f32, f32), radius: f32) -> bool {
    let key = std::hash::BuildHasherDefault::<std::hash::DefaultHasher>::default().hash_one(path);
    let Some(known) = KNOWN.with_borrow_mut(|k| k.icons.entry(key).or_insert_with(|| decoded(&gfx.wic, bytes).ok()).clone()) else { return false };
    let draw = || -> Result<()> { unsafe {
        let drawn = pen.to.CreateBitmapFromWicBitmap(&known, None)?;
        let size = drawn.GetSize();
        let by = radius * 2.0 / size.width.min(size.height).max(1.0);
        let how = D2D1_BITMAP_BRUSH_PROPERTIES { extendModeX: D2D1_EXTEND_MODE_CLAMP, extendModeY: D2D1_EXTEND_MODE_CLAMP, interpolationMode: D2D1_BITMAP_INTERPOLATION_MODE_LINEAR };
        let place = D2D1_BRUSH_PROPERTIES { opacity: 1.0, transform: windows_numerics::Matrix3x2 { M11: by, M12: 0.0, M21: 0.0, M22: by, M31: x - size.width * by / 2.0, M32: y - size.height * by / 2.0 } };
        let brush = pen.to.CreateBitmapBrush(&drawn, Some(&how), Some(&place))?;
        pen.to.FillEllipse(&D2D1_ELLIPSE { point: windows_numerics::Vector2 { X: x, Y: y }, radiusX: radius, radiusY: radius }, &brush);
        Ok(())
    } };
    draw().is_ok()
}

/// A picture's biggest size (an `.ico` has several), as Direct2D takes it.
fn decoded(wic: &IWICImagingFactory, bytes: &[u8]) -> Result<IWICFormatConverter> {
    unsafe {
        let stream = SHCreateMemStream(Some(bytes)).ok_or(E_OUTOFMEMORY)?;
        let all = wic.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnLoad)?;
        let size = |f: &IWICBitmapFrameDecode| { let (mut w, mut h) = (0, 0); let _ = f.GetSize(&mut w, &mut h); w as u64 * h as u64 };
        let frame = (0..all.GetFrameCount()?).filter_map(|n| all.GetFrame(n).ok()).max_by_key(size).ok_or(E_FAIL)?;
        let out = wic.CreateFormatConverter()?;
        out.Initialize(&frame, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        Ok(out)
    }
}
/// A picture someone picks, whatever's in it; none, if they don't.
pub fn pick(over: HWND, title: PCWSTR) -> Result<Option<Vec<u8>>> {
    unsafe {
        let ask: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        ask.SetTitle(title)?;
        ask.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: w!("Pictures"), pszSpec: w!("*.png;*.jpg;*.jpeg;*.gif;*.bmp;*.ico;*.webp;*.heic;*.tif;*.tiff") }])?;
        // (Put away with Cancel or Esc.)
        if ask.Show(Some(over)).is_err() { return Ok(None); }
        let name = ask.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let path = name.to_string();
        CoTaskMemFree(Some(name.0 as *const _));
        Ok(Some(std::fs::read(path.map_err(|_| E_FAIL)?).map_err(|_| E_FAIL)?))
    }
}
/// Any picture Windows can read as an icon: a PNG, at most 64 pixels a side, on a clear square.
pub fn icon_from(wic: &IWICImagingFactory, bytes: &[u8]) -> Result<Vec<u8>> { square(wic, bytes, SIDE, false) }
/// A picture as a square PNG, `side` pixels at most: all of it on a clear one, or (`fill`) as much of its middle as fills one.
// shortcut: a camera's note of which way up it was isn't looked at, so some phones' photos are on their side; use IWICBitmapFlipRotator if they come up.
pub fn square(wic: &IWICImagingFactory, bytes: &[u8], side: u32, fill: bool) -> Result<Vec<u8>> {
    unsafe {
        let whole = decoded(wic, bytes)?;
        let (mut w, mut h) = (0, 0);
        whole.GetSize(&mut w, &mut h)?;
        // (A picture this big isn't an icon, and would take a lot of memory.)
        if w == 0 || h == 0 || w > 8192 || h > 8192 { return Err(E_FAIL.into()); }
        let by = (side as f32 / if fill { w.min(h) } else { w.max(h) } as f32).min(1.0);
        let (sw, sh) = (((w as f32 * by).round() as u32).max(1), ((h as f32 * by).round() as u32).max(1));
        let small = wic.CreateBitmapScaler()?;
        small.Initialize(&whole, sw, sh, WICBitmapInterpolationModeFant)?;
        let side = if fill { sw.min(sh) } else { sw.max(sh) } as usize;
        let mut pixels = vec![0u8; side * side * 4];
        if fill {
            let middle = WICRect { X: (sw as usize - side) as i32 / 2, Y: (sh as usize - side) as i32 / 2, Width: side as i32, Height: side as i32 };
            small.CopyPixels(&middle, side as u32 * 4, &mut pixels)?;
        } else {
            let from = ((side - sh as usize) / 2 * side + (side - sw as usize) / 2) * 4;
            small.CopyPixels(std::ptr::null(), side as u32 * 4, &mut pixels[from..])?;
        }
        // (PNGs hold colors that aren't multiplied by how solid they are.)
        for p in pixels.chunks_exact_mut(4) { let a = p[3] as u32; if a > 0 { for c in &mut p[..3] { *c = (*c as u32 * 255 / a).min(255) as u8; } } }
        let made = wic.CreateBitmapFromMemory(side as u32, side as u32, &GUID_WICPixelFormat32bppBGRA, side as u32 * 4, &pixels)?;
        let stream = SHCreateMemStream(None).ok_or(E_OUTOFMEMORY)?;
        write_png(wic, &stream, &made)?;
        let mut length = 0;
        stream.Seek(0, STREAM_SEEK_CUR, Some(&mut length))?;
        stream.Seek(0, STREAM_SEEK_SET, None)?;
        let mut out = vec![0; length as usize];
        stream.Read(out.as_mut_ptr() as *mut _, out.len() as u32, None).ok()?;
        Ok(out)
    }
}

// MARK: Pages

/// Looks up a link's page, if it's to one and lacks a title or an icon: once, unless it's asked `again`. The window is
/// told what's found.
pub fn look_up(link: &Note, window: HWND) { if get(link, "title").trim().is_empty() || get(link, "icon").is_empty() { look_up_page(get(link, "url"), window, false); } }
pub fn look_up_page(url: &str, window: HWND, again: bool) {
    if window.is_invalid() || !is_web(url) || !KNOWN.with_borrow_mut(|k| k.tried.insert(url.into())) && !again { return; }
    let (url, window) = (url.to_string(), window.0 as isize);
    std::thread::spawn(move || unsafe {
        if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() { return; }
        {
            let Ok(wic) = CoCreateInstance::<_, IWICImagingFactory>(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) else { return };
            let (title, icon) = goby_core::page::look_up(&url, |bytes| icon_from(&wic, bytes).ok());
            if title.is_some() || icon.is_some() {
                FOUND.lock().unwrap().push((window, Found { url, title, icon: icon.map(|i| goby_core::note::to_base64(&i)) }));
                let window = HWND(window as *mut _);
                // (It may have gone.)
                if PostMessageW(Some(window), PAGE, WPARAM(0), LPARAM(0)).is_err() { found(window); }
            }
        }
        CoUninitialize();
    });
}
