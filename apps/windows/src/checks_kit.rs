//! What the checks share.
use goby_win32::draw::Gfx;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Imaging::*;
use windows::core::Result;

/// A picture of something this big, and its pixels (blue, green, red and how solid, a byte each).
pub fn picture(g: &Gfx, w: f32, h: f32, scale: f32, mut draw: impl FnMut(&ID2D1RenderTarget) -> Result<()>) -> Result<(IWICBitmap, Vec<u8>)> {
    let (w, h) = ((w * scale) as u32, (h * scale) as u32);
    unsafe {
        let made = g.wic.CreateBitmap(w, h, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad)?;
        let how = D2D1_RENDER_TARGET_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0, ..Default::default() };
        draw(&g.d2d.CreateWicBitmapRenderTarget(&made, &how)?)?;
        let mut bytes = vec![0u8; (w * h * 4) as usize];
        made.CopyPixels(std::ptr::null(), w * 4, &mut bytes)?;
        Ok((made, bytes))
    }
}

/// Runs the checks, or the ones with what's asked for in their name, each on settings nobody's changed.
#[allow(dead_code)]
pub fn run(g: &std::rc::Rc<Gfx>, key: &'static str, checks: &[(&str, fn(&std::rc::Rc<Gfx>) -> std::result::Result<(), Box<dyn std::error::Error>>)]) {
    use goby_win32::{places, prefs};
    let _ = places::KEY.set(key);
    let only = std::env::args().nth(1).unwrap_or_default();
    let mut failed = 0;
    for (name, check) in checks.iter().filter(|c| c.0.contains(&only)) {
        places::forget_everything();
        prefs::read_again();
        match check(g) { Ok(()) => println!("ok    {name}"), Err(e) => { failed += 1; println!("FAIL  {name}: {e}"); } }
    }
    places::forget_everything();
    println!("{}", if failed == 0 { "All passed.".into() } else { format!("{failed} failed.") });
    if failed > 0 { std::process::exit(1); }
}
