//! What the checks share.
#![allow(dead_code, unused_macros)] // Each uses some of it.
use goby_core::editor::Editor;
use goby_core::editor::content::Content;
use goby_core::editor::ffi::Bound;
use goby_core::library::NoteLibrary;
use goby_win32::draw::Gfx;
use goby_win32::form::{self, Form, Spot, settle};
use goby_win32::{files::Files, links, prefs, view::Mods, window::NoteWindow};
use serde_json::{Value as Json, json};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use windows::Win32::Foundation::*;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;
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

/// Whether PDFs can be made here: WebView2 needs a desktop, which there isn't over SSH.
#[allow(dead_code)]
pub fn has_desktop() -> bool { let has = std::env::var_os("SSH_CONNECTION").is_none(); if !has { println!("(PDFs aren't checked over SSH.)"); } has }

/// Runs the checks, or the ones with what's asked for in their name, each on settings nobody's changed.
pub fn run(g: &std::rc::Rc<Gfx>, key: &'static str, checks: &[(&str, fn(&std::rc::Rc<Gfx>) -> std::result::Result<(), Box<dyn std::error::Error>>)]) {
    use goby_win32::{places, prefs};
    let _ = places::KEY.set(key);
    goby_win32::app::QUIET.store(true, std::sync::atomic::Ordering::Relaxed);
    let only = std::env::args().nth(1).unwrap_or_default();
    let mut failed = 0;
    for (name, check) in checks.iter().filter(|c| c.0.contains(&only)) {
        places::forget_everything();
        prefs::read_again();
        // A check that waits for something that never comes fails, rather than holding up everything after it.
        let (done, waiting) = std::sync::mpsc::channel::<()>();
        let what = name.to_string();
        std::thread::spawn(move || if waiting.recv_timeout(std::time::Duration::from_secs(120)) == Err(std::sync::mpsc::RecvTimeoutError::Timeout) { println!("FAIL  {what}: still going after 2 minutes"); std::process::exit(1); });
        let went = check(g);
        drop(done);
        match went { Ok(()) => println!("ok    {name}"), Err(e) => { failed += 1; println!("FAIL  {name}: {e}"); } }
    }
    places::forget_everything();
    println!("{}", if failed == 0 { "All passed.".into() } else { format!("{failed} failed.") });
    if failed > 0 { std::process::exit(1); }
}

// MARK: Notes' windows

pub type Done = std::result::Result<(), Box<dyn std::error::Error>>;
pub type Window = &'static RefCell<NoteWindow>;
pub const NONE: Mods = Mods { ctrl: false, shift: false, alt: false };

macro_rules! same { ($got:expr, $wanted:expr, $($what:tt)+) => { match (&$got, &$wanted) { (got, wanted) => if got != wanted { return Err(format!("{}: got {got:?}, wanted {wanted:?}", format!($($what)+)).into()); } } } }
macro_rules! yes { ($ok:expr, $($what:tt)+) => { if !$ok { return Err(format!($($what)+).into()); } } }

pub fn note(mut note: Json, g: &Rc<Gfx>, dark: bool) -> std::result::Result<Window, Box<dyn std::error::Error>> {
    note["id"] = json!("6F9619FF-8B86-D011-B42D-00C04FC964FF");
    note["formatVersion"] = json!(2);
    let ed = Editor::new(Content::from_note(goby_core::note::load(&note.to_string()).map_err(|e| e.0)?), prefs::editor());
    Ok(NoteWindow::hidden(ed, None, g.clone(), Some(dark), (460.0, 640.0))?)
}
pub fn part(id: &str) -> Spot { Spot::Part(id.into()) }
pub fn send(w: Window, message: u32, (x, y): (f32, f32)) {
    let (handle, s) = { let w = w.borrow(); (w.handle, w.view.scale) };
    let l = ((y * s) as i32 as u32) << 16 | ((x * s) as i32 as u32 & 0xFFFF);
    unsafe { SendMessageW(handle, message, None, Some(LPARAM(l as isize))); }
}
pub fn click(w: Window, at: (f32, f32)) { send(w, WM_LBUTTONDOWN, at); send(w, WM_LBUTTONUP, at); }
pub fn middle(r: windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F) -> (f32, f32) { ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0) }
/// The small form that's open, if there is one.
pub fn shown() -> Option<Rc<RefCell<Form>>> { unsafe { FindWindowW(w!("GobyForm"), None) }.ok().and_then(form::of) }
pub fn close(f: Rc<RefCell<Form>>, kept: bool) { let h = f.borrow().handle; if kept { unsafe { SendMessageW(h, WM_CLOSE, None, None); } } else { f.borrow_mut().key(VK_ESCAPE, &NONE); settle(&f); } }
pub fn json_of(w: Window, at: usize) -> Json { Json::Object(w.borrow().view.ed.content.objects[&at].json.clone()) }
pub fn done(w: Window) { let h = w.borrow().handle; unsafe { let _ = DestroyWindow(h); } }

pub const A: &str = "11111111-1111-4111-8111-111111111111";
pub const B: &str = "22222222-2222-4222-8222-222222222222";
pub struct Folder { pub path: std::path::PathBuf, pub library: Arc<NoteLibrary> }
impl Folder {
    pub fn new(name: &str, notes: &[Json]) -> Folder {
        let path = std::env::temp_dir().join(format!("goby-checks-links-{name}"));
        let _ = std::fs::remove_dir_all(&path);
        let library = NoteLibrary::new(Arc::new(Files::new(path.clone())));
        library.load();
        for n in notes { library.save(n.to_string()); }
        links::know(&library);
        goby_win32::images::know(Arc::new(Files::new(path.clone())), &path);
        Folder { path, library }
    }
    pub fn open(&self, g: &Rc<Gfx>, id: &str, dark: bool) -> std::result::Result<Window, Box<dyn std::error::Error>> {
        let (ed, bound) = Bound::open(&self.library, id.into(), prefs::editor()).map_err(|e| e.to_string())?;
        let w = NoteWindow::hidden(ed, Some(bound), g.clone(), Some(dark), (460.0, 640.0))?;
        w.borrow_mut().belongs_to(self.library.clone(), id.into())?;
        Ok(w)
    }
}
impl Drop for Folder { fn drop(&mut self) { self.library.ids(); let _ = std::fs::remove_dir_all(&self.path); } }
pub fn full(id: &str, mut n: Json) -> Json { n["id"] = json!(id); n["formatVersion"] = json!(2); n }
pub fn said(w: Window, at: usize) -> String { w.borrow().view.label(at) }
