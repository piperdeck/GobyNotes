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
