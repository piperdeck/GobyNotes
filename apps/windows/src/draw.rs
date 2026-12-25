//! Fonts, colours and Direct2D: what a note and its tables' cells share.
use goby_core::editor::content::Placed;
use goby_core::open_note::WidgetDisplay;
use serde_json::Value as Json;
use windows::Win32::Foundation::*;
use windows::Win32::Globalization::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Time::*;
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::core::*;
use windows_numerics::{Matrix3x2, Vector2};

pub const INDENT: f32 = 24.0;
pub const MARKER: f32 = 26.0;
const SCALE: [f32; 6] = [1.8, 1.5, 1.3, 1.15, 1.05, 1.0];

/// Red, green and blue, as 0xRRGGBB.
pub type Rgb = u32;
pub fn mix(under: Rgb, over: Rgb, much: u32) -> Rgb {
    [16, 8, 0].iter().fold(0, |out, s| out | ((((under >> s & 255) * (255 - much) + (over >> s & 255) * much) / 255) << s))
}
/// As Windows' `COLORREF`.
pub fn bgr(c: Rgb) -> u32 { (c & 255) << 16 | c & 0xFF00 | c >> 16 }
pub fn color(c: Rgb, alpha: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: (c >> 16 & 255) as f32 / 255.0, g: (c >> 8 & 255) as f32 / 255.0, b: (c & 255) as f32 / 255.0, a: alpha }
}
pub fn rect(left: f32, top: f32, right: f32, bottom: f32) -> D2D_RECT_F { D2D_RECT_F { left, top, right, bottom } }

/// Light and dark paper, the Mac's (NoteStyle.swift).
fn paper(name: &str, dark: bool) -> Rgb {
    let (light, night) = match name {
        "coral" => (0xFAAFA8, 0x77172E), "peach" => (0xF8C5A4, 0x692B17), "mint" => (0xE2F6D3, 0x264D3B), "sage" => (0xB4DDD3, 0x0C625D),
        "fog" => (0xD4E4ED, 0x256377), "storm" => (0xAECCDC, 0x284255), "dusk" => (0xD3BFDB, 0x472E5B), "blossom" => (0xF6E2DD, 0x6C394F),
        "clay" => (0xE9E3D4, 0x4B443A), "chalk" => (0xEFEFF1, 0x2D2E30), _ => (0xFFF29E, 0x4A4220),
    };
    if dark { night } else { light }
}

/// The eleven papers, by the format's names.
pub const COLORS: [&str; 11] = ["yellow", "coral", "peach", "mint", "sage", "fog", "storm", "dusk", "blossom", "clay", "chalk"];
/// The sizes Bigger and Smaller go through, as on the Mac.
pub const SIZES: [f32; 20] = [9.0, 10.0, 11.0, 12.0, 13.0, 14.0, 15.0, 16.0, 18.0, 20.0, 22.0, 24.0, 28.0, 32.0, 36.0, 42.0, 48.0, 56.0, 64.0, 72.0];
/// The note's font, by the format's name for it.
/// shortcut: decision 14's fonts, until Settings can choose others (sans is Segoe UI, as RichEdit has no variable fonts).
pub const FONTS: [(&str, &str, &str); 3] = [("sans", "Sans", "Segoe UI"), ("serif", "Serif", "Georgia"), ("mono", "Mono", "Cascadia Mono")];

#[derive(Clone, Copy, PartialEq)]
pub struct Look { pub size: f32, pub dark: bool, pub paper: Rgb, pub face: &'static str }

impl Look {
    pub fn new(name: &str, size: f32, dark: bool) -> Look { Look { size, dark, paper: paper(name, dark), face: FONTS[0].2 } }
    fn against(&self) -> Rgb { if self.dark { 0xFFFFFF } else { 0 } }
    pub fn ink(&self) -> Rgb { mix(self.paper, self.against(), if self.dark { 235 } else { 225 }) }
    pub fn faint(&self) -> Rgb { mix(self.paper, self.against(), if self.dark { 120 } else { 115 }) }
    /// What math comes to: Windows' blue, dark or light enough to read on the paper.
    pub fn answer(&self) -> Rgb { if self.dark { 0x7CC4FF } else { 0x004E8C } }
    pub fn selected(&self) -> Rgb { mix(self.paper, 0x3D7DD8, 90) }
    pub fn at(&self, level: usize) -> f32 { if level > 0 { self.size * SCALE[level - 1] } else { self.size } }
    pub fn highlight(&self, kind: &str) -> Option<Rgb> {
        let c = match kind.strip_prefix("highlight-")? { "green" => 0x8FDC82, "blue" => 0x8FC1FF, "pink" => 0xFF9CC6, "purple" => 0xC9A6FF, _ => 0xFFD21F };
        Some(mix(self.paper, c, if self.dark { 90 } else { 170 }))
    }
    pub fn chip(&self, list: &str) -> (Rgb, f32) {
        (match list { "tags" => 0x3D7DD8, "links" => 0x2F9E8F, "widgets" => 0xC98A16, _ => 0x7A8699 }, if self.dark { 0.35 } else { 0.18 })
    }
}

/// What drawing needs, made once.
pub struct Gfx { pub d2d: ID2D1Factory, pub write: IDWriteFactory, pub wic: IWICImagingFactory, png: Vec<u8> }

impl Gfx {
    pub fn new() -> Result<Gfx> {
        unsafe {
            let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            // One clear pixel: what RichEdit holds the room for a chip or a table with, for Goby to draw in.
            let stream = SHCreateMemStream(None).ok_or(E_OUTOFMEMORY)?;
            let clear = wic.CreateBitmap(1, 1, &GUID_WICPixelFormat32bppBGRA, WICBitmapCacheOnLoad)?;
            write_png(&wic, &stream, &clear)?;
            let mut length = 0;
            stream.Seek(0, STREAM_SEEK_CUR, Some(&mut length))?;
            stream.Seek(0, STREAM_SEEK_SET, None)?;
            let mut png = vec![0u8; length as usize];
            stream.Read(png.as_mut_ptr() as _, length as u32, None).ok()?;
            Ok(Gfx { d2d: D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?, write: DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?, wic, png })
        }
    }
    pub fn clear_picture(&self) -> Option<IStream> { unsafe { SHCreateMemStream(Some(&self.png)) } }

    /// One line of the interface's text, ending in … where it doesn't fit; or Windows' icons (`Segoe Fluent Icons`).
    pub fn line(&self, text: &str, font: PCWSTR, size: f32, weight: i32, width: f32) -> Result<IDWriteTextLayout> {
        unsafe {
            let format = self.write.CreateTextFormat(font, None, DWRITE_FONT_WEIGHT(weight), DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!(""))?;
            format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            format.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() }, &self.write.CreateEllipsisTrimmingSign(&format)?)?;
            self.write.CreateTextLayout(&text.encode_utf16().collect::<Vec<_>>(), &format, width.max(0.0), 1e4)
        }
    }

    pub fn text(&self, text: &[u16], face: &str, size: f32, bold: bool, width: f32) -> Result<IDWriteTextLayout> {
        unsafe {
            let weight = if bold { DWRITE_FONT_WEIGHT_BOLD } else { DWRITE_FONT_WEIGHT_NORMAL };
            let format = self.write.CreateTextFormat(&HSTRING::from(face), None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!(""))?;
            self.write.CreateTextLayout(text, &format, width, 1e6)
        }
    }
}

fn write_png(wic: &IWICImagingFactory, stream: &IStream, picture: &IWICBitmap) -> Result<()> {
    unsafe {
        let png = wic.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        png.Initialize(stream, WICBitmapEncoderNoCache)?;
        let mut frame = None;
        png.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
        let frame = frame.ok_or(E_FAIL)?;
        frame.Initialize(None)?;
        frame.WriteSource(picture, std::ptr::null())?;
        frame.Commit()?;
        png.Commit()
    }
}
pub fn save(gfx: &Gfx, picture: &IWICBitmap, path: &str) -> Result<()> {
    unsafe {
        let file = gfx.wic.CreateStream()?;
        file.InitializeFromFilename(&HSTRING::from(path), GENERIC_WRITE.0)?;
        write_png(&gfx.wic, &file.cast()?, picture)
    }
}

/// Text's size, and where its first line's baseline is.
pub fn measure(t: &IDWriteTextLayout) -> (f32, f32, f32) {
    unsafe {
        let mut m = DWRITE_TEXT_METRICS::default();
        let _ = t.GetMetrics(&mut m);
        // (It fills in none when there isn't room for all of them.)
        let mut line = vec![DWRITE_LINE_METRICS::default(); m.lineCount.max(1) as usize];
        let _ = t.GetLineMetrics(Some(&mut line), &mut 0);
        (m.widthIncludingTrailingWhitespace, m.height, line[0].baseline)
    }
}

/// A place to draw, in points (1/96 inch), whatever the screen's scale.
pub struct Pen<'a> { pub to: &'a ID2D1RenderTarget, pub scale: f32, brush: ID2D1SolidColorBrush }

impl<'a> Pen<'a> {
    pub fn new(to: &'a ID2D1RenderTarget, scale: f32) -> Result<Pen<'a>> {
        let brush = unsafe { to.CreateSolidColorBrush(&color(0, 1.0), None)? };
        Ok(Pen { to, scale, brush })
    }
    /// In points from here on, or in the screen's own pixels (as RichEdit draws).
    pub fn points(&self, on: bool) {
        let s = if on { self.scale } else { 1.0 };
        unsafe { self.to.SetTransform(&Matrix3x2 { M11: s, M12: 0.0, M21: 0.0, M22: s, M31: 0.0, M32: 0.0 }) }
    }
    /// In points from a place, which is where 0, 0 is from here on.
    pub fn from(&self, x: f32, y: f32) {
        let s = self.scale;
        unsafe { self.to.SetTransform(&Matrix3x2 { M11: s, M12: 0.0, M21: 0.0, M22: s, M31: x * s, M32: y * s }) }
    }
    pub fn ink(&self, c: Rgb, alpha: f32) -> &ID2D1SolidColorBrush { unsafe { self.brush.SetColor(&color(c, alpha)) }; &self.brush }
    pub fn fill(&self, r: D2D_RECT_F, c: Rgb) { unsafe { self.to.FillRectangle(&r, self.ink(c, 1.0)) } }
    pub fn pill(&self, r: D2D_RECT_F, (c, alpha): (Rgb, f32)) {
        let radius = (r.bottom - r.top) / 2.6;
        unsafe { self.to.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: radius, radiusY: radius }, self.ink(c, alpha)) }
    }
    pub fn round(&self, r: D2D_RECT_F, radius: f32, (c, alpha): (Rgb, f32)) {
        unsafe { self.to.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: radius, radiusY: radius }, self.ink(c, alpha)) }
    }
    pub fn ring(&self, r: D2D_RECT_F, radius: f32, (c, alpha): (Rgb, f32), width: f32) {
        unsafe { self.to.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: radius, radiusY: radius }, self.ink(c, alpha), width, None) }
    }
    pub fn dot(&self, x: f32, y: f32, r: f32, c: Rgb, filled: bool) {
        let e = D2D1_ELLIPSE { point: Vector2 { X: x, Y: y }, radiusX: r, radiusY: r };
        unsafe { if filled { self.to.FillEllipse(&e, self.ink(c, 1.0)) } else { self.to.DrawEllipse(&e, self.ink(c, 1.0), 1.3, None) } }
    }
    pub fn line(&self, points: &[(f32, f32)], c: Rgb, width: f32) {
        for p in points.windows(2) {
            unsafe { self.to.DrawLine(Vector2 { X: p[0].0, Y: p[0].1 }, Vector2 { X: p[1].0, Y: p[1].1 }, self.ink(c, 1.0), width, None) }
        }
    }
    pub fn text(&self, t: &IDWriteTextLayout, x: f32, y: f32, c: Rgb) {
        unsafe { self.to.DrawTextLayout(Vector2 { X: x, Y: y }, t, self.ink(c, 1.0), D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT) }
    }
}

/// A checklist item's circle.
pub fn circle(pen: &Pen, x: f32, y: f32, done: bool, look: Look) {
    if done { pen.dot(x, y, 6.5, look.faint(), true); }
    pen.dot(x, y, 6.5, if done { look.faint() } else { look.ink() }, false);
}

/// What a chip says.
pub fn label(o: &Placed, widget: Option<&WidgetDisplay>) -> String {
    let get = |key: &str| o.json.get(key).and_then(Json::as_str).unwrap_or("");
    match o.list.as_str() {
        "tags" => format!("#{}", get("name")),
        "stamps" => stamp(get("date"), get("kind") == "today").unwrap_or_else(|| get("date").into()),
        "links" => (if get("title").is_empty() { get("url") } else { get("title") }).into(),
        // (An old Done section's marks, in a note that can only be read.)
        "checklist" => (if get("kind") == "done" { "Done" } else { get("text") }).into(),
        "images" => format!("Image: {}", get("file")),
        "widgets" => match widget {
            None => get("kind").into(),
            Some(w) if !w.known => format!("Unknown Widget: {}", w.kind),
            Some(w) => {
                let name = w.kind[..1].to_uppercase() + &w.kind[1..];
                let arrow = match w.direction.as_deref() { Some("up") => "↑", Some("down") => "↓", _ => "" };
                [&name, &w.detail, &w.value, arrow].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ")
            }
        },
        other => other.into(),
    }
}

fn utc(iso: &str) -> Option<SYSTEMTIME> {
    let part = |r: std::ops::Range<usize>| iso.get(r)?.parse::<u16>().ok();
    Some(SYSTEMTIME { wYear: part(0..4)?, wMonth: part(5..7)?, wDay: part(8..10)?, wHour: part(11..13)?, wMinute: part(14..16)?, ..Default::default() })
}
/// Now, as notes write dates.
pub fn now() -> String {
    let t = unsafe { windows::Win32::System::SystemInformation::GetSystemTime() };
    format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}
/// Days from one date to another.
pub fn days(from: &str, to: &str) -> Option<f64> {
    let ticks = |iso: &str| {
        let mut f = FILETIME::default();
        unsafe { SystemTimeToFileTime(&utc(iso)?, &mut f).ok()?; }
        Some(((f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64) as f64)
    };
    Some((ticks(to)? - ticks(from)?) / 864e9)
}

/// A stamp's UTC date in the person's own time zone and format.
pub fn stamp(iso: &str, day_only: bool) -> Option<String> {
    let utc = utc(iso)?;
    unsafe {
        let mut local = SYSTEMTIME::default();
        SystemTimeToTzSpecificLocalTime(None, &utc, &mut local).ok()?;
        let mut text = [0u16; 80];
        let n = GetDateFormatEx(PCWSTR::null(), DATE_SHORTDATE, Some(&local), PCWSTR::null(), Some(&mut text), PCWSTR::null());
        let mut out = String::from_utf16_lossy(&text[..(n - 1).max(0) as usize]);
        if !day_only {
            let n = GetTimeFormatEx(PCWSTR::null(), TIME_NOSECONDS, Some(&local), PCWSTR::null(), Some(&mut text));
            out = out + " " + &String::from_utf16_lossy(&text[..(n - 1).max(0) as usize]);
        }
        Some(out)
    }
}
