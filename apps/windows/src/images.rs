//! Notes' images (specs/features/images.md): their files, reading and decoding them, and drawing them. What's done with
//! one in a note is in `image_view.rs`.
//!
//! An image is a file named by its contents, so it never changes. Its size is read once; its pixels are decoded on a
//! thread of their own, about as big as they're shown, and the windows waiting for them are told (`READY`).
use crate::draw::{Gfx, Pen, Rgb, rect, write_png};
use goby_core::crop::{self, Rect, WHOLE};
use goby_core::library::{LibraryHost, NoteLibrary};
use goby_core::note::Note;
use serde_json::Value as Json;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash};
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

/// Sent to a window when an image it draws has been decoded.
pub const READY: u32 = WM_APP + 8;
/// The most pixels kept decoded, in bytes, and copied for the graphics card.
const KEPT: usize = 128 << 20;
/// Decoded sizes go up in steps of this many pixels, so resizing a window doesn't decode an image at every width.
const STEP: u32 = 256;
/// A stand-in for an image that can't be shown is this big.
const STAND_IN: (f32, f32) = (160.0, 90.0);

// MARK: Files

/// A kind of image notes hold: its file's ending, and its type on the web.
const KINDS: [(&str, &str); 8] = [("png", "image/png"), ("jpeg", "image/jpeg"), ("gif", "image/gif"), ("heic", "image/heic"), ("webp", "image/webp"), ("tiff", "image/tiff"), ("pdf", "application/pdf"), ("svg", "image/svg+xml")];

/// What kind of image these bytes are, by how they start.
pub fn kind(b: &[u8]) -> Option<&'static str> {
    let starts = |s: &[u8]| b.starts_with(s);
    let at = |n: usize, s: &[u8]| b.get(n..n + s.len()) == Some(s);
    Some(if starts(b"\x89PNG\r\n\x1a\n") { "png" } else if starts(&[0xFF, 0xD8, 0xFF]) { "jpeg" } else if starts(b"GIF8") { "gif" }
        else if starts(b"RIFF") && at(8, b"WEBP") { "webp" } else if starts(b"II*\0") || starts(b"MM\0*") { "tiff" } else if starts(b"%PDF-") { "pdf" }
        else if at(4, b"ftyp") && [&b"heic"[..], b"heix", b"hevc", b"heim", b"heis", b"mif1", b"msf1"].iter().any(|k| at(8, k)) { "heic" }
        else if String::from_utf8_lossy(&b[..b.len().min(2048)]).trim_start_matches(['\u{FEFF}', ' ', '\r', '\n', '\t']).starts_with('<') && svg_tag(b).is_some() { "svg" } else { return None })
}
/// Only a name of an image file: what a note says, which someone else may have written, never leads out of the folder.
fn is_name(file: &str) -> bool { !file.starts_with('.') && file.contains('.') && !file.contains("..") && file.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_')) }
fn key(file: &str) -> String { format!("Images/{file}") }

#[derive(Default)]
struct Known {
    files: Option<(Arc<dyn LibraryHost>, PathBuf)>,
    /// Each image's size in points and its pixels, once read.
    sizes: HashMap<String, Size>,
    /// Decoded, the one used last at the end; and those being decoded, with who waits for them.
    ready: Vec<(Key, Rc<Decoded>)>,
    making: HashMap<Key, HashSet<isize>>,
    /// The same, as each window's target draws them.
    drawn: Vec<(ID2D1RenderTarget, Key, usize, ID2D1Bitmap)>,
}
// (Never dropped: Direct2D's pictures can't be let go of while the program ends, and Windows takes it all back.)
thread_local! { static KNOWN: RefCell<std::mem::ManuallyDrop<Known>> = RefCell::default(); }

/// An image, decoded so its longer side is about this many pixels.
type Key = (String, u32);
#[derive(Clone, Copy, Debug, PartialEq)]
struct Size { points: (f32, f32), pixels: (u32, u32) }
/// Its frames, each with when it ends, in milliseconds from the start: one, unless it plays.
struct Decoded { width: u32, height: u32, frames: Vec<(u32, Vec<u8>)> }
impl Decoded { fn bytes(&self) -> usize { self.frames.iter().map(|f| f.1.len()).sum() } }
/// Decoded on their threads, for this one to take.
static MADE: Mutex<Vec<(Key, Option<Decoded>)>> = Mutex::new(vec![]);

/// Where images are kept: `Images` in the notes' folder.
pub fn know(files: Arc<dyn LibraryHost>, notes: &std::path::Path) { KNOWN.with_borrow_mut(|k| **k = Known { files: Some((files, notes.join("Images"))), ..Known::default() }); }
fn files() -> Option<(Arc<dyn LibraryHost>, PathBuf)> { KNOWN.with_borrow(|k| k.files.clone()) }
pub fn path(file: &str) -> Option<PathBuf> { files().filter(|_| is_name(file)).map(|f| f.1.join(file)) }
pub fn read(file: &str) -> Option<Vec<u8>> { if !path(file)?.is_file() { return None; } files()?.0.load(key(file)) }

/// Keeps an image, exactly as it is, and gives its file's name. One in a format notes don't have (a BMP) becomes a PNG.
pub fn add(gfx: &Gfx, bytes: &[u8]) -> Option<String> {
    let Some(kind) = kind(bytes) else { return add(gfx, &png_of(gfx, bytes, WHOLE).ok()?) };
    let (files, folder) = files()?;
    let mut hash = [0u8; 32];
    unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, bytes, &mut hash).ok().ok()?; }
    let file = hash[..16].iter().map(|b| format!("{b:02x}")).collect::<String>() + "." + kind;
    if !folder.join(&file).is_file() { files.put(key(&file), bytes.to_vec()); }
    Some(file)
}
/// Deletes the images no note uses. Only as Goby starts, when nothing can be undone back into one.
pub fn tidy(library: &NoteLibrary) {
    let Some((files, folder)) = files() else { return };
    let used: HashSet<String> = library.ids().into_iter().filter_map(|id| serde_json::from_str::<Note>(&library.note(id)?).ok()).flat_map(|n| goby_core::engine::images(&n)).collect();
    for f in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = f.file_name().to_string_lossy().into_owned();
        // (Only what Goby names: nothing else someone put there.)
        let ours = name.split_once('.').is_some_and(|(n, end)| n.len() == 32 && n.chars().all(|c| c.is_ascii_hexdigit()) && KINDS.iter().any(|k| k.0 == end));
        if ours && !used.contains(&name) { files.remove(key(&name)); }
    }
}

// MARK: Sizes

fn factory() -> Result<IWICImagingFactory> { unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) } }
fn decoder(wic: &IWICImagingFactory, bytes: &[u8]) -> Result<IWICBitmapDecoder> {
    unsafe { wic.CreateDecoderFromStream(&SHCreateMemStream(Some(bytes)).ok_or(E_OUTOFMEMORY)?, std::ptr::null(), WICDecodeMetadataCacheOnDemand) }
}
/// How a photo was turned when it was taken, as its EXIF has it (1: it wasn't).
fn turned(frame: &IWICBitmapFrameDecode) -> WICBitmapTransformOptions {
    let how = unsafe { frame.GetMetadataQueryReader().and_then(|m| { let mut v = Default::default(); m.GetMetadataByName(w!("/app1/ifd/{ushort=274}"), &mut v)?; u16::try_from(&v) }) };
    match how.unwrap_or(1) {
        2 => WICBitmapTransformFlipHorizontal, 3 => WICBitmapTransformRotate180, 4 => WICBitmapTransformFlipVertical,
        5 => WICBitmapTransformOptions(WICBitmapTransformRotate90.0 | WICBitmapTransformFlipHorizontal.0), 6 => WICBitmapTransformRotate90,
        7 => WICBitmapTransformOptions(WICBitmapTransformRotate270.0 | WICBitmapTransformFlipHorizontal.0), 8 => WICBitmapTransformRotate270, _ => WICBitmapTransformRotate0,
    }
}
fn is_sideways(t: WICBitmapTransformOptions) -> bool { t.0 & 1 != 0 }

/// The start tag of an SVG's root.
fn svg_tag(bytes: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(&bytes[..bytes.len().min(1 << 16)]).into_owned();
    let from = text.match_indices("<svg").find(|(at, _)| text[at + 4..].starts_with(|c: char| c.is_whitespace() || c == '>'))?.0;
    Some(text[from..from + text[from..].find('>')? + 1].to_string())
}
fn svg_size(bytes: &[u8]) -> Option<(f32, f32)> {
    let tag = svg_tag(bytes)?;
    let get = |name: &str| -> Option<String> {
        let (at, _) = tag.match_indices(name).find(|(at, _)| tag[..*at].ends_with(char::is_whitespace) && tag[at + name.len()..].trim_start().starts_with('='))?;
        let rest = tag[at + name.len()..].trim_start()[1..].trim_start();
        let quote = rest.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        rest[1..].split(quote).next().map(String::from)
    };
    // (In points or pixels: the units nearly every SVG has.)
    let length = |name: &str| get(name).filter(|v| !v.contains('%')).and_then(|v| v.trim().trim_end_matches(|c: char| c.is_ascii_alphabetic()).parse::<f32>().ok()).filter(|v| *v > 0.0);
    let view: Vec<f32> = get("viewBox").unwrap_or_default().split([' ', ',', '\n', '\t']).filter_map(|v| v.parse().ok()).collect();
    let view = if let [_, _, w, h] = view[..] && w > 0.0 && h > 0.0 { Some((w, h)) } else { None };
    Some(match (length("width"), length("height"), view) {
        (Some(w), Some(h), _) => (w, h), (Some(w), None, Some(v)) => (w, w * v.1 / v.0), (None, Some(h), Some(v)) => (h * v.0 / v.1, h),
        (_, _, Some(v)) => v, _ => (300.0, 150.0),
    })
}

fn size(file: &str) -> Option<Size> {
    if let Some(s) = KNOWN.with_borrow(|k| k.sizes.get(file).copied()) { return Some(s); }
    let found = size_of(&read(file)?)?;
    KNOWN.with_borrow_mut(|k| k.sizes.insert(file.into(), found));
    Some(found)
}
fn size_of(bytes: &[u8]) -> Option<Size> {
    if kind(bytes) == Some("svg") { let (w, h) = svg_size(bytes)?; return Some(Size { points: (w, h), pixels: (u32::MAX, u32::MAX) }); }
    unsafe {
        let frame = decoder(&factory().ok()?, bytes).ok()?.GetFrame(0).ok()?;
        let (mut w, mut h, mut dx, mut dy) = (0, 0, 0.0, 0.0);
        frame.GetSize(&mut w, &mut h).ok()?;
        let _ = frame.GetResolution(&mut dx, &mut dy);
        if w == 0 || h == 0 { return None; }
        if is_sideways(turned(&frame)) { (w, h, dx, dy) = (h, w, dy, dx); }
        // A picture of a sharp screen says so, 72 to the inch being a pixel a point, as on the Mac. (96 is also what
        // Windows makes of one that doesn't say.)
        let points = |n: u32, dpi: f64| if dpi > 97.0 { (n as f64 * 72.0 / dpi) as f32 } else { n as f32 };
        Some(Size { points: (points(w, dx), points(h, dy)), pixels: (w, h) })
    }
}
/// How big an image is, in points; a stand-in's size if it can't be shown.
pub fn points(file: &str) -> (f32, f32) { size(file).map_or(STAND_IN, |s| s.points) }
/// Whether there's a picture to show.
pub fn is_there(file: &str) -> bool { size(file).is_some() }

// MARK: Decoding

/// `longest`: about how many pixels its longer side is wanted.
fn decode(bytes: &[u8], longest: u32) -> Result<Decoded> {
    let wic = factory()?;
    if kind(bytes) == Some("svg") { return svg(&wic, bytes, longest); }
    unsafe {
        let all = decoder(&wic, bytes)?;
        if kind(bytes) == Some("gif") && all.GetFrameCount()? > 1 && let Ok(playing) = gif(&wic, &all, longest) { return Ok(playing); }
        let frame = all.GetFrame(0)?;
        let (width, height, pixels) = smaller(&wic, &frame.cast()?, longest, turned(&frame))?;
        Ok(Decoded { width, height, frames: vec![(0, pixels)] })
    }
}
/// A picture's pixels, no bigger than wanted, the right way up.
fn smaller(wic: &IWICImagingFactory, from: &IWICBitmapSource, longest: u32, turn: WICBitmapTransformOptions) -> Result<(u32, u32, Vec<u8>)> {
    unsafe {
        let (mut w, mut h) = (0, 0);
        from.GetSize(&mut w, &mut h)?;
        let converted = wic.CreateFormatConverter()?;
        converted.Initialize(from, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let mut now: IWICBitmapSource = converted.cast()?;
        if w.max(h) > longest {
            let by = longest as f64 / w.max(h) as f64;
            (w, h) = (((w as f64 * by).round() as u32).max(1), ((h as f64 * by).round() as u32).max(1));
            let scaler = wic.CreateBitmapScaler()?;
            scaler.Initialize(&now, w, h, WICBitmapInterpolationModeFant)?;
            now = scaler.cast()?;
        }
        if turn != WICBitmapTransformRotate0 {
            let turner = wic.CreateBitmapFlipRotator()?;
            // (Turning asks for pixels all over the picture, so it has them all first.)
            turner.Initialize(&wic.CreateBitmapFromSource(&now, WICBitmapCacheOnLoad)?, turn)?;
            now = turner.cast()?;
            if is_sideways(turn) { (w, h) = (h, w); }
        }
        let mut pixels = vec![0u8; w as usize * h as usize * 4];
        now.CopyPixels(std::ptr::null(), w * 4, &mut pixels)?;
        Ok((w, h, pixels))
    }
}
fn svg(wic: &IWICImagingFactory, bytes: &[u8], longest: u32) -> Result<Decoded> {
    let (w, h) = svg_size(bytes).ok_or(E_FAIL)?;
    let by = longest as f32 / w.max(h);
    let (width, height) = (((w * by).round() as u32).max(1), ((h * by).round() as u32).max(1));
    unsafe {
        let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let made = wic.CreateBitmap(width, height, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad)?;
        let how = D2D1_RENDER_TARGET_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0, ..Default::default() };
        let to: ID2D1DeviceContext5 = d2d.CreateWicBitmapRenderTarget(&made, &how)?.cast()?;
        let picture = to.CreateSvgDocument(&SHCreateMemStream(Some(bytes)).ok_or(E_OUTOFMEMORY)?, D2D_SIZE_F { width: w, height: h })?;
        to.BeginDraw();
        to.Clear(None);
        to.SetTransform(&windows_numerics::Matrix3x2 { M11: by, M12: 0.0, M21: 0.0, M22: by, M31: 0.0, M32: 0.0 });
        to.DrawSvgDocument(&picture);
        to.EndDraw(None, None)?;
        let mut pixels = vec![0u8; width as usize * height as usize * 4];
        made.CopyPixels(std::ptr::null(), width * 4, &mut pixels)?;
        Ok(Decoded { width, height, frames: vec![(0, pixels)] })
    }
}
/// A GIF that plays: each frame is drawn over what the ones before it left.
/// shortcut: PNGs and WebPs that play show their first picture, as Windows gives no way to their timing; and so does a GIF
/// too big to keep whole. Read those files' own frames, and decode a GIF's as they show, when someone misses it.
fn gif(wic: &IWICImagingFactory, all: &IWICBitmapDecoder, longest: u32) -> Result<Decoded> {
    unsafe {
        let number = |m: &IWICMetadataQueryReader, name: PCWSTR| -> Option<u32> { let mut v = Default::default(); m.GetMetadataByName(name, &mut v).ok()?; u32::try_from(&v).ok() };
        let whole = all.GetMetadataQueryReader()?;
        let (w, h) = (number(&whole, w!("/logscrdesc/Width")).ok_or(E_FAIL)?, number(&whole, w!("/logscrdesc/Height")).ok_or(E_FAIL)?);
        let count = all.GetFrameCount()?;
        let by = (longest as f64 / w.max(h) as f64).min(1.0);
        if (w as f64 * by * h as f64 * by * 4.0 * count as f64) as usize > KEPT / 2 { return Err(E_OUTOFMEMORY.into()); }
        // (A file can claim any size.)
        if w as usize * h as usize * 4 > KEPT { return Err(E_OUTOFMEMORY.into()); }
        let (row, mut canvas) = (w as usize * 4, vec![0u8; w as usize * h as usize * 4]);
        let (mut frames, mut ends, mut size) = (vec![], 0, (0, 0));
        for n in 0..count {
            let frame = all.GetFrame(n)?;
            let m = frame.GetMetadataQueryReader()?;
            let at = (number(&m, w!("/imgdesc/Left")).unwrap_or(0) as usize, number(&m, w!("/imgdesc/Top")).unwrap_or(0) as usize);
            let (fw, fh, pixels) = smaller(wic, &frame.cast()?, u32::MAX, WICBitmapTransformRotate0)?;
            let before = canvas.clone();
            let wide = (fw as usize).min((w as usize).saturating_sub(at.0));
            for y in 0..(fh as usize).min((h as usize).saturating_sub(at.1)) {
                for x in 0..wide {
                    let from = (y * fw as usize + x) * 4;
                    if pixels[from + 3] > 0 { let to = (y + at.1) * row + (x + at.0) * 4; canvas[to..to + 4].copy_from_slice(&pixels[from..from + 4]); }
                }
            }
            // As browsers have it: one that's hardly there is shown for a tenth of a second.
            let delay = number(&m, w!("/grctlext/Delay")).unwrap_or(0) * 10;
            ends += if delay < 20 { 100 } else { delay };
            let picture = wic.CreateBitmapFromMemory(w, h, &GUID_WICPixelFormat32bppPBGRA, row as u32, &canvas)?;
            let (sw, sh, shown) = smaller(wic, &picture.cast()?, longest, WICBitmapTransformRotate0)?;
            size = (sw, sh);
            frames.push((ends, shown));
            match number(&m, w!("/grctlext/Disposal")).unwrap_or(0) {
                2 => for y in at.1..(at.1 + fh as usize).min(h as usize) { canvas[y * row + at.0 * 4..y * row + (at.0 + wide) * 4].fill(0); },
                3 => canvas = before,
                _ => {}
            }
        }
        Ok(Decoded { width: size.0, height: size.1, frames })
    }
}

/// The part of an image that's kept, as a PNG, at its full size.
pub fn png_of(gfx: &Gfx, bytes: &[u8], part: Rect) -> Result<Vec<u8>> {
    let longest = if kind(bytes) == Some("svg") { let (w, h) = svg_size(bytes).ok_or(E_FAIL)?; (w.max(h) * 2.0) as u32 } else { u32::MAX };
    let d = decode(bytes, longest)?;
    let at = |v: f64, of: u32| ((v * of as f64).round() as u32).min(of);
    let (l, t) = (at(part.x, d.width).min(d.width - 1), at(part.y, d.height).min(d.height - 1));
    let (w, h) = ((at(part.right(), d.width) - l).max(1), (at(part.bottom(), d.height) - t).max(1));
    let from = (t as usize * d.width as usize + l as usize) * 4;
    unsafe {
        let made = gfx.wic.CreateBitmapFromMemory(w, h, &GUID_WICPixelFormat32bppPBGRA, d.width * 4, &d.frames[0].1[from..])?;
        // (PNGs hold colors that aren't multiplied by how solid they are; the encoder sees to it, given the format.)
        let clear = gfx.wic.CreateFormatConverter()?;
        clear.Initialize(&made, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let made = gfx.wic.CreateBitmapFromSource(&clear, WICBitmapCacheOnLoad)?;
        let stream = SHCreateMemStream(None).ok_or(E_OUTOFMEMORY)?;
        write_png(&gfx.wic, &stream, &made)?;
        let mut length = 0;
        stream.Seek(0, STREAM_SEEK_CUR, Some(&mut length))?;
        stream.Seek(0, STREAM_SEEK_SET, None)?;
        let mut out = vec![0; length as usize];
        stream.Read(out.as_mut_ptr() as *mut _, out.len() as u32, None).ok()?;
        Ok(out)
    }
}

/// An image as other apps get it: the file itself, or a PNG of the part that shows if it's cropped, or `common` and not a
/// format every app reads. With its ending and its type.
pub fn given(gfx: &Gfx, image: &Note, common: bool) -> Option<(Vec<u8>, &'static str, &'static str)> {
    let bytes = read(text(image, "file"))?;
    let kind = kind(&bytes)?;
    let part = crop::of(image);
    if part.is_some() || common && matches!(kind, "heic" | "tiff" | "pdf") { return Some((png_of(gfx, &bytes, part.unwrap_or(WHOLE)).ok()?, "png", "image/png")); }
    Some((bytes, kind, KINDS.iter().find(|k| k.0 == kind)?.1))
}

// MARK: Drawing

pub fn text<'a>(image: &'a Note, key: &str) -> &'a str { image.get(key).and_then(Json::as_str).unwrap_or("") }
/// What's behind an image that's clear in places.
pub fn behind(image: &Note) -> Option<Rgb> { BACKGROUNDS.iter().find(|b| b.0 == text(image, "background")).map(|b| b.1) }
pub const BACKGROUNDS: [(&str, Rgb); 5] = [("white", 0xFFFFFF), ("light", 0xE5E5E5), ("gray", 0x8C8C8C), ("dark", 0x404040), ("black", 0x000000)];
/// How big the part of it that shows is, in points.
pub fn shown_size(image: &Note, crop: Option<Rect>) -> (f32, f32) {
    let (w, h) = points(text(image, "file"));
    let c = crop.unwrap_or(WHOLE);
    ((w * c.width as f32).max(1.0), (h * c.height as f32).max(1.0))
}

/// The square in the middle of the part that shows.
pub fn square(image: &Note) -> Rect {
    let (c, (w, h)) = (crop::of(image).unwrap_or(WHOLE), shown_size(image, crop::of(image)));
    let (wide, high) = (c.width * (h / w).min(1.0) as f64, c.height * (w / h).min(1.0) as f64);
    Rect::new(c.x + (c.width - wide) / 2.0, c.y + (c.height - high) / 2.0, wide, high)
}

fn decoded(file: &str, longest: u32, window: HWND) -> Option<Rc<Decoded>> {
    let s = size(file)?;
    let most = s.pixels.0.max(s.pixels.1).min(8192);
    let key = (file.to_string(), longest.div_ceil(STEP).max(1).saturating_mul(STEP).min(most));
    take();
    let found = KNOWN.with_borrow_mut(|k| { let at = k.ready.iter().position(|r| r.0 == key)?; let it = k.ready.remove(at); k.ready.push(it.clone()); Some(it.1) });
    if found.is_some() { return found; }
    let bytes = || read(file);
    // Drawn into a picture, there's no window to tell.
    if window.is_invalid() { let d = Rc::new(decode(&bytes()?, key.1).ok()?); keep(key, d.clone()); return Some(d); }
    let first = KNOWN.with_borrow_mut(|k| { let to = k.making.entry(key.clone()).or_default(); to.insert(window.0 as isize); to.len() == 1 });
    if first {
        let Some(bytes) = bytes() else { KNOWN.with_borrow_mut(|k| k.making.remove(&key)); return None };
        let thread = unsafe { windows::Win32::System::Threading::GetCurrentThreadId() };
        std::thread::spawn(move || {
            let made = unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); let made = decode(&bytes, key.1); CoUninitialize(); made };
            if let Err(e) = &made { eprintln!("Goby: image {}: {e}", key.0); }
            MADE.lock().unwrap().push((key, made.ok()));
            crate::prefs::tell_windows(thread, READY);
        });
    }
    // Until it's ready, another size of it does.
    KNOWN.with_borrow(|k| k.ready.iter().rev().find(|r| r.0.0 == file).map(|r| r.1.clone()))
}
/// Takes what's been decoded.
fn take() {
    for (key, made) in std::mem::take(&mut *MADE.lock().unwrap()) {
        KNOWN.with_borrow_mut(|k| k.making.remove(&key));
        // (One that can't be decoded isn't tried over and over.)
        keep(key, Rc::new(made.unwrap_or(Decoded { width: 0, height: 0, frames: vec![] })));
    }
}
fn keep(key: Key, d: Rc<Decoded>) {
    KNOWN.with_borrow_mut(|k| {
        k.ready.push((key, d));
        while k.ready.len() > 1 && k.ready.iter().map(|r| r.1.bytes()).sum::<usize>() > KEPT { k.ready.remove(0); }
    });
}

/// Draws the `crop` of an image in `r`, which is in points. False: a stand-in was drawn.
pub fn draw(gfx: &Gfx, pen: &Pen, image: &Note, crop: Option<Rect>, r: D2D_RECT_F, alpha: f32, window: HWND, faint: Rgb) -> bool {
    let file = text(image, "file");
    let part = crop.unwrap_or(WHOLE);
    if let Some(c) = behind(image) { unsafe { pen.to.FillRectangle(&r, pen.ink(c, alpha)); } }
    let wide = (r.right - r.left) * pen.scale / part.width as f32;
    let high = (r.bottom - r.top) * pen.scale / part.height as f32;
    let bitmap = decoded(file, wide.max(high).ceil() as u32, window).filter(|d| !d.frames.is_empty()).and_then(|d| on(pen.to, file, &d));
    if let Some((b, w, h)) = bitmap {
        let from = rect(part.x as f32 * w, part.y as f32 * h, part.right() as f32 * w, part.bottom() as f32 * h);
        unsafe { pen.to.DrawBitmap(&b, Some(&r), alpha, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, Some(&from)); }
        return true;
    }
    // Being decoded: only its place, for a moment. One that can't be shown says what it is.
    pen.round(r, 4.0, (faint, 0.12 * alpha));
    let waits = KNOWN.with_borrow(|k| k.making.keys().any(|m| m.0 == file));
    if !waits && let Ok(name) = gfx.line(if file.is_empty() { "Image" } else { file }, w!("Segoe UI"), 11.0, 400, r.right - r.left - 12.0) {
        let (_, h, _) = crate::draw::measure(&name);
        pen.text(&name, r.left + 6.0, (r.top + r.bottom - h) / 2.0, faint);
    }
    false
}
/// The picture as this target draws it, the frame that shows now, and its size.
fn on(to: &ID2D1RenderTarget, file: &str, d: &Rc<Decoded>) -> Option<(ID2D1Bitmap, f32, f32)> {
    let n = frame(d, now());
    let key = (file.to_string(), d.width);
    KNOWN.with_borrow_mut(|k| {
        if let Some(at) = k.drawn.iter().position(|b| b.0.as_raw() == to.as_raw() && b.1 == key && b.2 == n) { let it = k.drawn.remove(at); let b = it.3.clone(); k.drawn.push(it); return Some(b); }
        let how = D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0 };
        let made = unsafe { to.CreateBitmap(D2D_SIZE_U { width: d.width, height: d.height }, Some(d.frames[n].1.as_ptr() as *const _), d.width * 4, &how).ok()? };
        // (Of one that plays, only the frame that shows.)
        k.drawn.retain(|b| !(b.0.as_raw() == to.as_raw() && b.1 == key));
        k.drawn.push((to.clone(), key, n, made.clone()));
        let bytes = |b: &ID2D1Bitmap| { let s = unsafe { b.GetPixelSize() }; s.width as usize * s.height as usize * 4 };
        while k.drawn.len() > 1 && k.drawn.iter().map(|b| bytes(&b.3)).sum::<usize>() > KEPT { k.drawn.remove(0); }
        Some(made)
    }).map(|b| (b, d.width as f32, d.height as f32))
}
/// A window's target went: what was made for it goes too.
pub fn forget(target: &ID2D1RenderTarget) { let _ = KNOWN.try_with(|k| k.borrow_mut().drawn.retain(|b| b.0.as_raw() != target.as_raw())); }

// MARK: Playing

fn now() -> u32 { unsafe { windows::Win32::System::SystemInformation::GetTickCount64() as u32 } }
fn frame(d: &Decoded, now: u32) -> usize {
    let all = d.frames.last().map_or(0, |f| f.0);
    if all == 0 { return 0; }
    d.frames.iter().position(|f| now % all < f.0).unwrap_or(0)
}
/// How soon an image that plays shows its next picture, in milliseconds. None: it's still.
pub fn plays(file: &str) -> Option<u32> {
    KNOWN.with_borrow(|k| {
        let d = &k.ready.iter().rev().find(|r| r.0.0 == file)?.1;
        if d.frames.len() < 2 { return None; }
        let now = now();
        Some(d.frames[frame(d, now)].0 - now % d.frames.last()?.0)
    })
}

/// What the checks look at.
pub fn first_frames(bytes: &[u8]) -> Option<(u32, u32, Vec<(u32, [u8; 4])>)> {
    let d = decode(bytes, u32::MAX).ok()?;
    Some((d.width, d.height, d.frames.iter().map(|f| (f.0, f.1[..4].try_into().unwrap())).collect()))
}
