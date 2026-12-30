//! A note's window: no frame of Windows', but still its shadow, resizing and snapping; its bar and menus, and what they do.
use crate::bar::{self, Button};
use crate::draw::*;
use crate::cells::TableAct;
use crate::chips;
use crate::links;
use crate::clip;
use crate::field::Field;
use crate::host::FOCUS_ME;
use crate::image_view::{ImageAct, only_images};
use crate::images::{self, BACKGROUNDS};
use crate::places::{self, Kept};
use crate::prefs;
use crate::stack;
use crate::syntax;
use crate::{peers, sync};
use crate::theme;
use crate::view::{MARGIN, Mods, View};
use goby_core::display::LinkTarget;
use goby_core::editor::content::Placed;
use goby_core::link_targets::address;
use goby_core::editor::ffi::Bound;
use goby_core::editor::{ChecklistOp, Editor, Input};
use std::cell::RefCell;
use goby_core::library::NoteLibrary;
use std::rc::Rc;
use std::sync::Arc;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::System::Diagnostics::Debug::MessageBeep;
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::Ime::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

pub const BAR: f32 = 30.0;
/// One of the bar's buttons, by its number, pressed by a screen reader.
pub const PRESS: u32 = WM_APP + 3;
const WM_MOUSELEAVE: u32 = 0x02A3;
const WM_NCMOUSELEAVE: u32 = 0x02A2;
/// The caret, in every window with one, comes or goes.
pub(crate) const BLINK: usize = 0x60B1;
/// The next step of a note opening or shutting; and whether the pointer still rests on a collapsed note, or is still off it.
const GLIDE: usize = 0x60B2;
const REST: usize = 0x60B3;
/// An image that plays shows its next picture.
const PLAY: usize = 0x60B4;
/// While someone else's name shows by their cursor.
const NAMES: usize = 0x60B6;
/// While a `:paste`'s dot comes and goes.
const PULSE: usize = 0x60B5;
/// How long the pointer rests on a strip before it opens, and is off it before it shuts, in ms.
const OPENS: u32 = 150;
const SHUTS: u32 = 350;

const HIGHLIGHTS: [(&str, &str); 5] = [("yellow", "Yellow"), ("green", "Green"), ("blue", "Blue"), ("pink", "Pink"), ("purple", "Purple")];
/// What the box at the top of the note asks for.
#[derive(Clone, Copy, PartialEq)]
enum Question { Title, Find, Size { columns: bool, first: usize, last: usize }, Image }
impl Question {
    fn text(&self) -> &'static str {
        match self {
            Question::Title => "Title (Enter to set, Esc to cancel)",
            Question::Find => "Find in this note (Enter for the next, Shift+Enter for the last one, Esc to close)",
            Question::Size { columns: true, .. } | Question::Image => "Maximum width (Enter to set, Esc to cancel)",
            Question::Size { .. } => "Maximum height (Enter to set, Esc to cancel)",
        }
    }
}

/// What's done once the window isn't busy with a message, since a menu runs messages of its own.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Ask {
    /// The right-click menu, at a place on the screen.
    Menu(i32, i32),
    /// One of the bar's buttons'.
    Bar(Button),
    /// The menu of the checklist widget there, and its Done's.
    Checklist(usize),
    ChecklistDone(usize),
    /// What `View::asked` is: a chip that was clicked, and a numbered item.
    Chip,
    Numbers,
    /// The link that was clicked is opened; one is made.
    Follow,
    NewLink,
    Export,
    SaveImage,
    /// What's selected is dragged.
    Drag,
    /// Who's in the note, and pausing it.
    Sync,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Command { Share, Pause, Nothing, Table(TableAct), Chip(ChipAct), Act(Input), Image(ImageAct), Export, Reveal, Highlight(Option<&'static str>), Rehighlight(usize, Option<&'static str>), Find, FindNext { back: bool }, BreakOut, Contents, Respell(goby_core::parse::Span, String), Learn(String), PassOver(String), Link, CopyLink { heading: bool }, Key(&'static str, String), Resize(i32), Title, New, AllNotes, Star, Pin, Collapse, Archive, Trash, Close, Undo, Redo, Cut, Copy, Paste, SelectAll, MakeChecklist, Checklist(usize, Input) }

/// Something a menu does with the chip there.
#[derive(Clone, PartialEq, Debug)]
pub enum ChipAct { Options, Numbers, TagColor(Option<&'static str>), Open, CopyText(String) }

#[derive(Clone)]
enum Row { Line, /** With a dot of a color. */ Dot(String, Command, bool, Option<Rgb>), Do(String, Command, bool, bool), More(&'static str, Vec<Row>) }
/// `can` it be done, and is it `ticked`.
fn row(name: &str, command: Command, can: bool, ticked: bool) -> Row { Row::Do(name.into(), command, can, ticked) }

/// Before anything else on the thread.
pub fn start() -> Result<Rc<Gfx>> {
    unsafe {
        // (Which dragging needs, as well as COM.)
        windows::Win32::System::Ole::OleInitialize(None)?;
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    Ok(Rc::new(Gfx::new()?))
}

/// The app's icon, at the size for a window or (`small`) the one for the taskbar's corner. The checks have none.
pub fn icon(small: bool) -> HICON {
    let (w, h) = if small { (SM_CXSMICON, SM_CYSMICON) } else { (SM_CXICON, SM_CYICON) };
    unsafe { GetModuleHandleW(None).and_then(|m| LoadImageW(Some(m.into()), PCWSTR(1 as _), IMAGE_ICON, GetSystemMetrics(w), GetSystemMetrics(h), LR_SHARED)).map_or(HICON::default(), |i| HICON(i.0)) }
}

/// The note's own paper and size.
pub fn look(ed: &Editor, dark: bool) -> Look { look_of(&ed.content.to_note(), dark) }
fn look_of(note: &Keys, dark: bool) -> Look {
    let get = |key: &str| note.get(key).and_then(|v| v.as_str()).unwrap_or("");
    let size = note.get("fontSize").and_then(|v| v.as_f64()).filter(|s| *s >= 1.0).unwrap_or(14.0) as f32;
    Look { face: prefs::face(get("font")), ..Look::new(get("color"), size, dark) }
}
type Keys = serde_json::Map<String, serde_json::Value>;

/// The text's place in a window this big.
pub fn text_area(width: i32, height: i32, scale: f32) -> RECT {
    let p = |v: f32| (v * scale).round() as i32;
    RECT { left: p(MARGIN), top: p(BAR + 4.0), right: (width - p(14.0)).max(p(MARGIN) + 40), bottom: height.max(p(BAR + 4.0) + 20) }
}

/// The paper and the text.
pub fn draw(view: &mut View, to: &ID2D1RenderTarget) -> Result<()> {
    at_once(to, || lay(view, to))
}
/// Everything drawn in `how` shows together: each `EndDraw` puts what there is so far on the screen.
fn at_once(to: &ID2D1RenderTarget, how: impl FnOnce() -> Result<()>) -> Result<()> {
    unsafe {
        to.BeginDraw();
        let done = how();
        to.EndDraw(None, None)?;
        done
    }
}
fn lay(view: &mut View, to: &ID2D1RenderTarget) -> Result<()> {
    unsafe {
        to.SetTransform(&windows_numerics::Matrix3x2::identity());
        to.Clear(Some(&color(view.look.paper, 1.0)));
    }
    view.draw(to)
}

pub struct NoteWindow { pub view: View, pub handle: HWND, pub(crate) gfx: Rc<Gfx>, pub(crate) scale: f32, target: Option<ID2D1HwndRenderTarget>, high: Option<u16>, access: Option<IRawElementProviderSimple>,
    /// The box a link's address is typed in (Ctrl+K), or a table's size, and which.
    link: Option<Field>,
    question: Question,
    /// The last double-click, to tell a triple-click by: when and where.
    double: Option<(u32, i32, i32)>,
    fixed_theme: bool,
    /// What the note's called: its title, or its first line.
    pub name: String,
    /// What's kept of the window on this device.
    pub kept: Kept,
    /// A collapsed note's open, for the pointer or (`held`) for being used, until another window is.
    peeking: bool, held: bool,
    /// It was shut under the pointer: it doesn't open until that's gone away and come back.
    shut_under: bool,
    /// The pointer's on the window.
    inside: bool,
    /// It's being dragged or sized; its menu's open.
    moving: bool, menu: bool,
    /// A small form's open about something in the note.
    pub(crate) asking: bool,
    /// Its height open, in pixels; and where its strip was if it had to open upwards.
    open_height: i32, strip_top: Option<i32>,
    /// It's to open (or shut), once nothing's being done with the window; and it's on its way.
    wanted: Option<bool>, glide: Option<Glide>,
    /// The note's library and ID (a check may have none), and what the note was when last read there, but for its text.
    library: Option<(Arc<NoteLibrary>, String)>,
    pub keys: Keys,
    /// The pointer's in the bar; the button it's on, and the one pressed; and the one the keyboard's on.
    over_bar: bool, hover: Option<Button>, pressed: Option<Button>, pub bar_focus: Option<Button>,
    /// It's the window in front, where the sync indicator shows; and the pointer's on that.
    front: bool, over_sync: bool, sync_pressed: bool,
    /// Where others were last told this device's cursors are, and in which session.
    presented: Option<(u64, Vec<goby_core::session::TextRange>)>,
    /// How many `:paste`s it has, watching what's copied.
    pub pastes: usize,
    /// Done as it closes.
    pub closing: Option<Box<dyn FnOnce()>> }

pub fn held(key: VIRTUAL_KEY) -> bool { unsafe { GetKeyState(key.0 as i32) < 0 } }

impl NoteWindow {
    /// `dark`: always, or never (none: as Windows is).
    pub fn open(ed: Editor, bound: Option<Bound>, gfx: Rc<Gfx>, dark: Option<bool>, kept: impl Into<Kept>) -> Result<&'static RefCell<NoteWindow>> {
        let it = NoteWindow::hidden(ed, bound, gfx, dark, kept)?;
        let handle = it.borrow().handle;
        unsafe { let _ = ShowWindow(handle, SW_SHOW); }
        Ok(it)
    }
    /// Where it goes, but not shown yet.
    pub fn hidden(ed: Editor, bound: Option<Bound>, gfx: Rc<Gfx>, dark: Option<bool>, kept: impl Into<Kept>) -> Result<&'static RefCell<NoteWindow>> {
        unsafe {
            let kept = kept.into();
            let module = GetModuleHandleW(None)?;
            let class = WNDCLASSW { lpfnWndProc: Some(procedure), hInstance: module.into(), lpszClassName: w!("GobyNote"), style: CS_DBLCLKS, hIcon: icon(false), ..Default::default() };
            RegisterClassW(&class);
            let handle = CreateWindowExW(WINDOW_EX_STYLE(0), w!("GobyNote"), w!("Goby"), WS_OVERLAPPEDWINDOW, CW_USEDEFAULT, CW_USEDEFAULT, 460, 640, None, None, Some(module.into()), None)?;
            let scale = theme::scale(handle);
            let keys = ed.content.to_note();
            let look = look_of(&keys, dark.unwrap_or_else(theme::is_dark));
            let view = View::new(ed, bound, gfx.clone(), look, scale, handle, text_area(460, 640, scale))?;
            // shortcut: never freed; the window lives as long as the app, or a check.
            let it: &'static RefCell<NoteWindow> = Box::leak(Box::new(RefCell::new(NoteWindow { view, handle, gfx, scale, target: None, high: None, access: None, link: None, question: Question::Title, double: None, fixed_theme: dark.is_some(), name: String::new(), kept, peeking: false, held: false, shut_under: false, inside: false, moving: false, menu: false, asking: false, front: false, over_sync: false, sync_pressed: false, presented: None, pastes: 0, open_height: (kept.size.1 * scale) as i32, strip_top: None, wanted: None, glide: None, library: None, keys, over_bar: false, hover: None, pressed: None, bar_focus: None, closing: None })));
            SetWindowLongPtrW(handle, GWLP_USERDATA, it as *const _ as isize);
            let target: windows::Win32::System::Ole::IDropTarget = crate::drag::Target::new(handle).into();
            if let Err(e) = windows::Win32::System::Ole::RegisterDragDrop(handle, &target) { eprintln!("Goby: nothing can be dropped here: {e}"); }
            it.borrow().frame();
            // Its place, if there's still a screen there.
            let (wide, high) = ((kept.size.0 * scale) as i32, if kept.collapsed { it.borrow().strip_height() } else { it.borrow().open_height });
            let at = kept.at.filter(|(x, y)| on_screen(RECT { left: *x, top: *y, right: x + wide, bottom: y + (BAR * scale) as i32 }));
            let (x, y) = at.unwrap_or_default();
            SetWindowPos(handle, None, x, y, wide, high, if at.is_none() { SWP_NOMOVE } else { SET_WINDOW_POS_FLAGS(0) } | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED)?;
            if kept.pinned { stack::pin(handle, true); }
            Ok(it)
        }
    }
    fn frame(&self) {
        unsafe {
            let dark = BOOL::from(self.view.look.dark);
            let _ = DwmSetWindowAttribute(self.handle, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as _, 4);
        }
    }
    fn size(&self) -> (i32, i32) { let mut r = RECT::default(); unsafe { let _ = GetClientRect(self.handle, &mut r); } (r.right, r.bottom) }
    pub(crate) fn redraw(&self) { unsafe { let _ = InvalidateRect(Some(self.handle), None, false); } }

    pub fn paint(&mut self) -> Result<()> {
        let (w, h) = self.size();
        if w == 0 || h == 0 { return Ok(()); }
        if self.target.is_none() {
            let how = D2D1_RENDER_TARGET_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE }, dpiX: 96.0, dpiY: 96.0, ..Default::default() };
            let on = D2D1_HWND_RENDER_TARGET_PROPERTIES { hwnd: self.handle, pixelSize: D2D_SIZE_U { width: w as u32, height: h as u32 }, presentOptions: D2D1_PRESENT_OPTIONS_IMMEDIATELY };
            self.target = Some(unsafe { self.gfx.d2d.CreateHwndRenderTarget(&how, &on)? });
        }
        let to = self.target.clone().unwrap();
        self.view.shared.playing.set(None);
        let done = self.show(&to, w);
        // (Not faster than it can be drawn.)
        if let Some(soon) = self.view.shared.playing.get() { unsafe { SetTimer(Some(self.handle), PLAY, soon.max(16), None); } }
        // The graphics card went away (a sleep, a driver's update): another is made next time.
        if done.is_err() { self.forget_target(); }
        done
    }

    fn forget_target(&mut self) { if let Some(t) = self.target.take() { images::forget(&t); } }

    /// As it looks, for the checks.
    pub fn picture(&mut self) -> Result<windows::Win32::Graphics::Imaging::IWICBitmap> {
        use windows::Win32::Graphics::Imaging::*;
        let (w, h) = self.size();
        unsafe {
            let picture = self.gfx.wic.CreateBitmap(w as u32, h as u32, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad)?;
            let how = D2D1_RENDER_TARGET_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0, ..Default::default() };
            let to = self.gfx.d2d.CreateWicBitmapRenderTarget(&picture, &how)?;
            let done = self.show(&to, w);
            images::forget(&to);
            done?;
            Ok(picture)
        }
    }

    // MARK: The bar

    fn show_bar(&self, to: &ID2D1RenderTarget, w: i32) -> Result<()> {
        let (pen, l, width) = (Pen::new(to, self.scale)?, self.view.look, w as f32 / self.scale);
        pen.points(true);
        let (shows, buttons, badges) = (self.bar_shows(), self.buttons(), self.kept.pinned || self.kept.collapsed);
        if shows { bar::draw(&pen, &self.gfx, l, &buttons, &|b| self.lit(b), &self.style_name(), self.hover, self.bar_focus)?; }
        else { for (b, r) in &buttons { if matches!(b, Button::Pin | Button::Collapse) && self.lit(*b) { bar::badge(&pen, &self.gfx, *b, *r, true, l.faint())?; } } }
        // A strip always says what it is.
        if let Some(title) = if self.strip() { Some(self.name.as_str()) } else { self.title().filter(|_| !shows) } {
            let end = |b: Button| buttons.iter().find(|p| p.0 == b).map_or(D2D_RECT_F::default(), |p| p.1);
            let from = if shows || badges { end(Button::Collapse).right + 4.0 } else { MARGIN };
            let to = if shows { end(Button::Archive).left - 4.0 } else { width - MARGIN };
            if to > from {
                let t = self.gfx.line(title, w!("Segoe UI Variable Text"), 12.0, 600, to - from)?;
                pen.text(&t, from, (BAR - measure(&t).1) / 2.0, if self.strip() { l.ink() } else { l.faint() });
            }
        }
        pen.points(false);
        Ok(())
    }
    pub fn title(&self) -> Option<&str> { self.keys.get("customTitle").and_then(|t| t.as_str()).filter(|t| !t.trim().is_empty()) }
    fn has_key(&self, key: &str) -> bool { self.keys.get(key).is_some_and(|v| v != false) }
    /// The note's ID, if it's in a library.
    pub fn id(&self) -> Option<&str> { self.library.as_ref().map(|l| l.1.as_str()) }
    pub fn lit(&self, b: Button) -> bool {
        match b {
            Button::Bold => self.view.has("bold"), Button::Italic => self.view.has("italic"), Button::Strike => self.view.has("strikethrough"), Button::Code => self.view.has("code"),
            Button::Highlight => self.view.has("highlight"), Button::Archive => self.has_key("archivedAt"),
            Button::Pin => self.kept.pinned, Button::Collapse => self.kept.collapsed, _ => false,
        }
    }
    pub fn style_name(&self) -> String { let s = self.view.line_style(); bar::STYLES.iter().find(|x| x.0 == s).map_or("Body", |x| x.1).into() }
    pub fn bar_shows(&self) -> bool { !prefs::on("autoHideBars") || self.over_bar || self.bar_focus.is_some() }
    fn width(&self) -> f32 { self.size().0 as f32 / self.scale }
    /// The bar's buttons there are now, and where.
    fn buttons(&self) -> Vec<(Button, D2D_RECT_F)> { bar::places(self.width()).into_iter().filter(|p| !(self.strip() && p.0.is_for_text())).collect() }
    fn button_at(&self, x: f32, y: f32) -> Option<Button> { self.buttons().into_iter().find(|(_, r)| x >= r.left && x < r.right && y >= r.top && y < r.bottom).map(|p| p.0) }
    /// Where a button is on the screen, if there's room for it.
    /// Where a chip, a table or a cell is on the screen.
    pub fn thing_place(&self, at: usize, cell: Option<(usize, usize)>) -> Option<RECT> {
        let r = self.view.thing_box(at, cell)?;
        let mut to = POINT::default();
        unsafe { let _ = ClientToScreen(self.handle, &mut to); }
        let p = |v: f32| (v * self.scale).round() as i32;
        Some(RECT { left: to.x + p(r.left), top: to.y + p(r.top), right: to.x + p(r.right), bottom: to.y + p(r.bottom) })
    }
    pub fn thing_shows(&self, at: usize, cell: Option<(usize, usize)>) -> bool {
        let b = self.view.bounds();
        self.view.thing_box(at, cell).is_some_and(|r| r.bottom > b.top && r.top < b.bottom && r.right > b.left && r.left < b.right)
    }
    pub fn button_place(&self, b: Button) -> Option<RECT> {
        let r = self.buttons().into_iter().find(|p| p.0 == b)?.1;
        let mut at = POINT::default();
        unsafe { let _ = ClientToScreen(self.handle, &mut at); }
        let p = |v: f32| (v * self.scale).round() as i32;
        Some(RECT { left: at.x + p(r.left), top: at.y + p(r.top), right: at.x + p(r.right), bottom: at.y + p(r.bottom) })
    }
    pub fn button_at_screen(&self, x: i32, y: i32) -> Option<Button> {
        let mut p = POINT { x, y };
        unsafe { let _ = ScreenToClient(self.handle, &mut p); }
        self.button_at(p.x as f32 / self.scale, p.y as f32 / self.scale)
    }
    fn tell_when_gone(&self, how: TRACKMOUSEEVENT_FLAGS) { unsafe { let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: how, hwndTrack: self.handle, dwHoverTime: 0 }); } }
    /// The pointer went somewhere: the bar shows while it's there.
    fn look_for_pointer(&mut self) {
        let mut p = POINT::default();
        unsafe { let _ = GetCursorPos(&mut p); }
        let inside = unsafe { WindowFromPoint(p) } == self.handle;
        let hover = self.button_at_screen(p.x, p.y).filter(|_| inside);
        unsafe { let _ = ScreenToClient(self.handle, &mut p); }
        let over = inside && (p.y as f32) < BAR * self.scale;
        if inside != self.inside {
            self.inside = inside;
            if !inside { self.shut_under = false; }
            if self.kept.collapsed { unsafe { SetTimer(Some(self.handle), REST, if inside { OPENS } else { SHUTS }, None); } }
        }
        if (over, hover) != (self.over_bar, self.hover) { (self.over_bar, self.hover) = (over, hover); self.redraw(); }
    }
    /// The keyboard goes to a button (none: back to the text).
    pub fn focus_bar(&mut self, to: Option<Button>) -> Result<()> {
        if self.bar_focus == to { return Ok(()); }
        if self.link.is_some() { self.end_link(false)?; }
        if self.bar_focus.is_some() != to.is_some() { self.view.close_list(); self.view.focus_all(to.is_none())?; }
        self.bar_focus = to;
        self.redraw();
        if let Some(root) = &self.access && unsafe { UiaClientsAreListening() }.as_bool() { let _ = crate::access::tell(root, self.handle, to); }
        Ok(())
    }
    /// A key while the keyboard's in the bar. False: it isn't the bar's.
    fn bar_key(&mut self, key: VIRTUAL_KEY, m: &Mods) -> Result<bool> {
        let Some(now) = self.bar_focus else { return Ok(false) };
        if m.ctrl || m.alt { return Ok(false); }
        let all: Vec<Button> = self.buttons().into_iter().map(|p| p.0).collect();
        let (at, last) = (all.iter().position(|b| *b == now).unwrap_or(0), all.len() - 1);
        let step = |on: bool| if on { (at + 1) % all.len() } else { (at + last) % all.len() };
        match key {
            VK_LEFT => self.focus_bar(Some(all[step(false)]))?,
            VK_RIGHT => self.focus_bar(Some(all[step(true)]))?,
            VK_TAB => self.focus_bar(Some(all[step(!m.shift)]))?,
            VK_HOME => self.focus_bar(Some(all[0]))?,
            VK_END => self.focus_bar(Some(all[last]))?,
            VK_RETURN | VK_SPACE | VK_DOWN => self.press(now)?,
            VK_ESCAPE | VK_F10 => self.focus_bar(None)?,
            _ => {}
        }
        Ok(true)
    }
    fn press(&mut self, b: Button) -> Result<()> {
        let command = match b {
            Button::Bold => Command::Act(Input::ToggleFormat("bold".into())), Button::Italic => Command::Act(Input::ToggleFormat("italic".into())), Button::Strike => Command::Act(Input::ToggleFormat("strikethrough".into())),
            Button::Code => Command::Act(Input::ToggleCode), Button::Highlight => Command::Act(Input::ToggleFormat(crate::view::highlighter())),
            Button::Archive => Command::Archive, Button::Close => Command::Close, Button::Pin => Command::Pin, Button::Collapse => Command::Collapse,
            Button::Style | Button::Font | Button::Color | Button::More => { self.view.ask = Some(Ask::Bar(b)); return Ok(()); }
        };
        self.command(command)
    }

    // MARK: Collapsing

    /// It's down to its strip, or on its way there.
    pub fn strip(&self) -> bool { self.kept.collapsed && !self.peeking }
    fn strip_height(&self) -> i32 { (BAR * self.scale).round() as i32 + edge(self.handle) }
    fn go(&mut self, open: bool) {
        self.wanted = Some(open);
        if !open { (self.peeking, self.held) = (false, false); self.view.close_list(); }
        unsafe { SetTimer(Some(self.handle), GLIDE, 10, None); }
    }
    pub fn gliding(&self) -> bool { self.wanted.is_some() || self.glide.is_some() }
    /// Opens a strip for now: for the pointer, or (`held`) for being used.
    fn peek(&mut self, held: bool) {
        if self.strip() {
            self.peeking = true;
            self.go(true);
            unsafe { SetTimer(Some(self.handle), REST, SHUTS, None); }
        }
        self.held |= held && self.peeking;
    }
    fn collapse(&mut self, on: bool) -> Result<()> {
        if on == self.kept.collapsed { return Ok(()); }
        if self.link.is_some() { self.end_link(false)?; }
        if on && self.bar_focus.is_some_and(Button::is_for_text) { self.focus_bar(None)?; }
        self.look_for_pointer();
        let shut = self.strip();
        self.kept.collapsed = on;
        self.shut_under = on && self.inside;
        self.strip_top = None;
        if on { self.go(false); } else if shut { self.go(true); }
        self.peeking = false;
        self.keep();
        Ok(())
    }
    /// The pointer has rested on a collapsed note, or been off it, for as long as it takes.
    fn rested(&mut self) {
        self.look_for_pointer();
        if !self.kept.collapsed || !(self.peeking || self.inside) { unsafe { let _ = KillTimer(Some(self.handle), REST); } }
        if !self.kept.collapsed || self.moving || self.menu || self.asking { return; }
        let used = self.link.is_some() || self.bar_focus.is_some() || unsafe { GetCapture() == self.handle || (self.held && GetForegroundWindow() == self.handle) };
        if self.strip() { if self.inside && !self.shut_under { self.peek(false); } }
        else if !self.inside && !used { self.go(false); }
    }
    /// It was dragged somewhere, or only clicked.
    fn put_down(&mut self, moved: bool) {
        self.moving = false;
        self.look_for_pointer();
        if moved { self.shut_under = self.strip() && self.inside; } else { self.peek(true); }
    }
    /// The window's another size, by whatever way.
    fn grew(&mut self) {
        if self.wanted.is_some() || self.glide.is_some() || unsafe { IsIconic(self.handle).as_bool() } { return; }
        let r = place(self.handle);
        let high = r.bottom - r.top;
        // Windows made a strip bigger (snapped it, say): it's open then.
        if self.strip() { if high > self.strip_height() + 10 { self.kept.collapsed = false; self.keep(); } }
        else if !unsafe { IsZoomed(self.handle) }.as_bool() { self.open_height = high; }
    }
    /// Remembers where the window is and how, for next time.
    fn keep(&mut self) {
        let r = place(self.handle);
        if unsafe { !IsZoomed(self.handle).as_bool() && !IsIconic(self.handle).as_bool() } {
            self.kept.at = Some((r.left, self.strip_top.unwrap_or(r.top)));
            self.kept.size = ((r.right - r.left) as f32 / self.scale, self.open_height as f32 / self.scale);
        }
        if let Some((_, id)) = &self.library { places::write(id, &self.kept); }
    }

    // MARK: The note's own keys

    /// The note's in a library: what it is but for its text is kept there.
    pub fn belongs_to(&mut self, library: Arc<NoteLibrary>, id: String) -> Result<()> { self.library = Some((library, id)); self.refresh()?; self.hear_sync() }
    /// The note may have changed or gone, elsewhere. False: it can't be shown just now (a word's being composed).
    pub fn arrived(&mut self) -> Result<bool> {
        let Some((library, id)) = self.library.clone() else { return Ok(true) };
        let now: Option<Keys> = library.note(id.clone()).and_then(|n| serde_json::from_str(&n).ok());
        let state = |k: &Keys| ["archivedAt", "trashedAt", "closed"].map(|s| k.get(s).is_some_and(|v| v != false));
        // Closed, archived or trashed on another device, it's closed here too; one opened from the archive stays while it's there.
        if now.as_ref().is_none_or(|n| state(n) != [false; 3] && state(n) != state(&self.keys)) {
            // (With nothing written: it's all in the library, or gone.)
            self.keep();
            if now.is_none() { places::forget(&id); }
            (self.library, self.closing) = (None, None);
            sync::leave(&id);
            self.close()?;
            return Ok(true);
        }
        if !self.view.catch_up()? { return Ok(false); }
        self.refresh()?;
        Ok(true)
    }
    /// What the account says of the note: whether it can be changed, and who else is in it.
    fn hear_sync(&mut self) -> Result<()> {
        let Some(id) = self.id().map(String::from) else { return Ok(()) };
        // (Where others are is in the note as it is now.)
        self.view.catch_up()?;
        let peers = sync::with(|s| { self.view.read_only = s.role(&id) == Some("viewer"); s.peers.get(&id).cloned().unwrap_or_default() });
        peers::take(&mut self.view.others, &peers);
        if peers::named(&self.view.others) { unsafe { SetTimer(Some(self.handle), NAMES, 100, None); } }
        self.redraw();
        Ok(())
    }
    /// Tells others in the note where this device's cursors are, if that's changed.
    fn present(&mut self) {
        let Some((_, id)) = &self.library else { return };
        let number = sync::number();
        if number == 0 { return; }
        let now = Some((number, self.view.present()));
        if now == self.presented { return; }
        self.presented = now;
        sync::present(id, self.presented.as_ref().unwrap().1.clone());
    }
    /// Counts its `:paste`s, which the app's told of.
    fn count_pastes(&mut self) {
        let now = if self.view.read_only || self.library.is_none() { 0 } else { self.view.ed.paste_widgets() };
        if std::mem::replace(&mut self.pastes, now) == now { return; }
        unsafe { if now > 0 && moves() { SetTimer(Some(self.handle), PULSE, 100, None); } else { let _ = KillTimer(Some(self.handle), PULSE); } }
        crate::app::please("pastes");
    }
    fn sync_shown(&self) -> Option<peers::Shown> { let id = self.id().filter(|_| self.front && !self.strip())?; sync::with(|s| peers::shown(s, id)) }
    /// Whether a point's on the sync indicator.
    fn on_sync(&self, x: f32, y: f32) -> bool {
        let (w, h) = self.size();
        self.sync_shown().is_some_and(|s| { let r = peers::place(&s, (w as f32 / self.scale, h as f32 / self.scale)); x >= r.left && x < r.right && y >= r.top && y < r.bottom })
    }
    /// Shows the note's colour, font, size and title as they are now.
    pub fn refresh(&mut self) -> Result<()> {
        let mut name = self.title().map(String::from);
        if let Some((library, id)) = &self.library {
            if let Some(Ok(keys)) = library.note(id.clone()).map(|n| serde_json::from_str(&n)) { self.keys = keys; }
            name = library.summary(id.clone()).and_then(|s| s.explicit_title.filter(|t| !t.is_empty()).or_else(|| s.preview_lines.into_iter().next()));
        }
        // (What the taskbar and Alt+Tab call it.)
        self.name = name.unwrap_or_else(|| "New Note".into()).chars().take(100).collect();
        unsafe { SetWindowTextW(self.handle, &HSTRING::from(&self.name))?; }
        let now = look_of(&self.keys, if self.fixed_theme { self.view.look.dark } else { theme::is_dark() });
        if now != self.view.look { self.view.paint_with(now)?; self.view.show_caret(); self.frame(); }
        self.redraw();
        Ok(())
    }
    /// A tag added, renamed or deleted from All Notes: undone here.
    pub fn edit_tags(&mut self, op: goby_core::editor::TagOp) -> Result<()> { self.view.edit_tags(op)?; self.refresh() }
    fn change(&mut self, how: impl Fn(&mut Keys)) -> Result<()> {
        match &self.library {
            Some((library, id)) => if !crate::home::change_note(library, id, how) { return Err(Error::new(E_FAIL, "the note wasn't saved")); },
            None => how(&mut self.keys),
        }
        self.refresh()
    }
    fn close(&self) -> Result<()> { unsafe { PostMessageW(Some(self.handle), WM_CLOSE, WPARAM(0), LPARAM(0)) } }

    fn show(&mut self, to: &ID2D1RenderTarget, w: i32) -> Result<()> { at_once(to, || self.lay(to, w)) }
    fn lay(&mut self, to: &ID2D1RenderTarget, w: i32) -> Result<()> {
        lay(&mut self.view, to)?;
        peers::draw(&self.view, &self.gfx, to)?;
        self.show_sync(to)?;
        self.show_bar(to, w)?;
        let Some(link) = &self.link else { return Ok(()) };
        let (r, l) = (self.link_box(), self.view.look);
        let pen = Pen::new(to, self.scale)?;
        pen.points(true);
        pen.round(r, 7.0, (mix(l.paper, if l.dark { 0 } else { 0xFFFFFF }, 130), 1.0));
        pen.ring(r, 7.0, (l.answer(), 1.0), 1.5);
        let mut room = r.right - r.left - 20.0;
        if self.question == Question::Find {
            let count = self.gfx.line(&self.view.found_count(), w!("Segoe UI"), 11.5, 400, room)?;
            let wide = measure(&count).0;
            pen.text(&count, r.right - 10.0 - wide, r.top + 6.0, l.ink());
            room -= wide + 10.0;
        }
        pen.text(&self.gfx.line(self.question.text(), w!("Segoe UI"), 11.5, 400, room.max(0.0))?, r.left + 10.0, r.top + 6.0, l.ink());
        pen.points(false);
        let done = link.draw(to);
        if let Some((x, y, h)) = link.caret() { pen.fill(rect(x as f32, y as f32, x as f32 + self.scale, (y + h) as f32), l.ink()); }
        done
    }
    fn show_sync(&self, to: &ID2D1RenderTarget) -> Result<()> {
        let Some(s) = self.sync_shown() else { return Ok(()) };
        let (pen, (w, h)) = (Pen::new(to, self.scale)?, self.size());
        pen.points(true);
        let done = peers::draw_indicator(&self.gfx, &pen, &s, (w as f32 / self.scale, h as f32 / self.scale), self.view.look, self.over_sync);
        pen.points(false);
        done
    }
    fn link_box(&self) -> D2D_RECT_F { rect(10.0, BAR, self.size().0 as f32 / self.scale - 10.0, BAR + 54.0) }
    fn link_area(&self) -> RECT {
        let (r, p) = (self.link_box(), |v: f32| (v * self.scale).round() as i32);
        RECT { left: p(r.left + 10.0), top: p(r.top + 26.0), right: p(r.right - 10.0), bottom: p(r.bottom - 4.0) }
    }
    /// shortcut: an address only, its title the address, until links' titles and icons are fetched (decision 18).
    fn ask(&mut self, question: Question, now: &str) -> Result<()> {
        self.focus_bar(None)?;
        self.peek(true);
        self.view.close_list();
        let l = self.view.look;
        let mut field = Field::new(self.handle, self.link_area(), 14.0, l.ink(), l.selected(), self.scale)?;
        self.view.focus_all(false)?;
        if !now.is_empty() { field.set(now); field.send(windows::Win32::UI::Controls::EM_SETSEL, 0, -1); }
        field.focus(true);
        self.link = Some(field);
        self.question = question;
        self.view.say = Some(question.text().into());
        Ok(())
    }
    /// Looks for what's in the find box, once it's something else.
    fn typed_to_find(&mut self) -> Result<()> {
        let Some(link) = self.link.as_ref().filter(|_| self.question == Question::Find) else { return Ok(()) };
        let text = link.text();
        if text != self.view.found.text { self.view.find(&text)?; }
        Ok(())
    }
    fn end_link(&mut self, insert: bool) -> Result<()> {
        let Some(mut field) = self.link.take() else { return Ok(()) };
        if self.question == Question::Find { self.view.stop_finding(); }
        let url = field.text().trim().to_string();
        field.focus(false);
        self.view.focus_all(true)?;
        if !insert { return Ok(()); }
        if self.question == Question::Title {
            if url == self.title().unwrap_or("").trim() { return Ok(()); }
            return self.change(|n| { if url.is_empty() { n.remove("customTitle"); } else { n.insert("customTitle".into(), url.as_str().into()); } n.insert("modifiedAt".into(), now().into()); });
        }
        if url.is_empty() { return Ok(()); }
        if self.question == Question::Image { return match url.parse::<f32>() { Ok(wide) => self.view.set_image_width(wide), Err(_) => { unsafe { let _ = MessageBeep(MB_OK); } Ok(()) } }; }
        if let Question::Size { columns, first, last } = self.question {
            return match url.parse::<u32>() { Ok(size) => self.view.set_most(columns, first, last, size as f64), Err(_) => { unsafe { let _ = MessageBeep(MB_OK); } Ok(()) } };
        }
        Ok(())
    }

    /// The window's scale is another: its screen's changed, or Windows' text size.
    fn rescale(&mut self) -> Result<()> {
        let (was, now) = (self.scale, theme::scale(self.handle));
        if was == now { return Ok(()); }
        if self.link.is_some() { self.end_link(false)?; }
        self.scale = now;
        self.open_height = (self.open_height as f32 * now / was).round() as i32;
        self.view.rescale(now)?;
        self.forget_target();
        self.redraw();
        Ok(())
    }
    fn resized(&mut self) -> Result<()> {
        let (w, h) = self.size();
        if let Some(t) = &self.target { unsafe { if t.Resize(&D2D_SIZE_U { width: w as u32, height: h as u32 }).is_err() { self.forget_target(); } } }
        self.view.reader.hidden = self.kept.no_contents;
        self.view.lay_out_in(text_area(w, h, self.scale))?;
        if let Some(link) = &self.link { link.place(self.link_area())?; }
        self.redraw();
        Ok(())
    }

    fn paste(&mut self, plain: bool) -> Result<()> {
        let (held, handle) = (clip::get(self.handle), self.handle);
        self.put_in(held, || crate::image_clip::copied(handle), plain)
    }
    /// Puts in what was pasted or dropped, at the cursors.
    pub(crate) fn put_in(&mut self, held: clip::Held, images: impl FnOnce() -> Vec<Vec<u8>>, plain: bool) -> Result<()> {
        // Images, unless there's text with them: what's copied in Word has its picture there too.
        if !plain && held.note.is_none() && held.text.as_ref().is_none_or(|t| t.trim().is_empty()) {
            let files: Vec<String> = images().iter().filter_map(|b| crate::images::add(&self.gfx, b)).collect();
            if !files.is_empty() { return self.view.insert_images(&files); }
        }
        if !plain && held.note.is_none() && let Some(rich) = held.rich() { return self.view.paste_rich(rich, held.text); }
        self.view.paste(held.note.as_deref(), held.text, plain)
    }
    /// False: nothing's selected.
    fn copy(&self, plain: bool) -> Result<bool> {
        if plain && let Some(c) = self.view.copied() { return clip::put(self.handle, &c.plain).map(|_| true); }
        let Some(all) = self.given() else { return Ok(false) };
        clip::put_formats(self.handle, &all).map(|_| true)
    }
    /// What's selected, in every format it's copied or dragged in.
    pub(crate) fn given(&self) -> Option<Vec<(u32, Vec<u8>)>> {
        let c = self.view.copied()?;
        if c.note.is_empty() { return Some(clip::formats(None, None, &c.markdown, vec![])); }
        let rich = crate::export::copied_html(&self.gfx, &c.note);
        let images = crate::image_clip::given(&self.gfx, &only_images(&c.note));
        let text = if images.is_empty() { &c.markdown[..] } else { "" };
        Some(clip::formats(Some(&serde_json::Value::Object(c.note).to_string()), Some(&rich), text, images))
    }
    /// What's selected goes into a note of its own, which opens, with a link to it left in its place.
    fn break_out(&mut self) -> Result<()> {
        let (Some((library, _)), Some(note)) = (self.library.clone(), self.view.breaks_out()) else { unsafe { let _ = MessageBeep(MB_OK); } return Ok(()) };
        let id = format!("{:?}", GUID::new()?);
        let mut made = crate::home::blank(&id);
        for (key, value) in note { if key == "text" || !made.contains_key(&key) { made.insert(key, value); } }
        // (Before it's taken from here, so it's always somewhere.)
        if !library.save(serde_json::Value::Object(made).to_string()) { return Err(Error::new(E_FAIL, "the new note wasn't saved")); }
        // (A link with no `title` at all isn't one, and goes when it's saved; an empty one shows the note's own.)
        let link = serde_json::json!({ "url": goby_core::link_targets::address(&id, None), "title": "" }).as_object().unwrap().clone();
        self.view.act(Input::BreakOut { link })?;
        crate::app::please(&id);
        Ok(())
    }
    fn cut(&mut self) -> Result<()> { if self.view.answer_chosen.is_none() && self.copy(false)? { self.view.act(Input::DeleteSelection)?; } Ok(()) }

    fn rows(&self, ask: Ask) -> Vec<Row> {
        let v = &self.view;
        let format = |name: &str, kind: &str| row(name, Command::Act(Input::ToggleFormat(kind.into())), true, v.has(kind.split('-').next().unwrap()));
        let styles = || { let now = v.line_style(); bar::STYLES.iter().map(|(s, name, key)| row(&format!("{name}{key}"), Command::Act(Input::SetTextStyle(s.to_string())), true, *s == now)).collect::<Vec<_>>() };
        let inks = || {
            let now = prefs::text("highlightColor");
            let mut rows = HIGHLIGHTS.map(|(c, name)| Row::Dot(if c == now { format!("{name}\tCtrl+Shift+H") } else { name.into() }, Command::Highlight(Some(c)), c == now, v.look.highlight(&format!("highlight-{c}")))).to_vec();
            rows.extend([Row::Line, row("No Highlight", Command::Highlight(None), v.has("highlight"), false)]);
            rows
        };
        let formats = || vec![
            format("Bold\tCtrl+B", "bold"), format("Italic\tCtrl+I", "italic"), format("Strikethrough\tCtrl+Shift+X", "strikethrough"), row("Code\tCtrl+Shift+E", Command::Act(Input::ToggleCode), true, v.has("code")),
            Row::More("Highlight", inks()),
            Row::Line, row("Clear Formatting\tCtrl+\\", Command::Act(Input::ClearFormatting), true, false),
        ];
        let key = |k: &str, or: &'static str| self.keys.get(k).and_then(|v| v.as_str()).unwrap_or(or).to_string();
        let fonts = || { let now = key("font", "sans"); FONTS.iter().map(|(f, name)| row(name, Command::Key("font", f.to_string()), true, *f == now)).collect::<Vec<_>>() };
        let colors = || { let now = key("color", "yellow"); COLORS.iter().map(|c| row(&(c[..1].to_uppercase() + &c[1..]), Command::Key("color", c.to_string()), true, *c == now)).collect::<Vec<_>>() };
        let checklist = |at: usize| {
            let on = v.has_done(at);
            vec![row("Done Section", Command::Checklist(at, Input::Checklist { at, op: ChecklistOp::SetDone { on: !on } }), true, on), Row::Line,
                row("Dissolve Checklist Widget", Command::Checklist(at, Input::DissolveChecklist { at }), true, false)]
        };
        let done = |at: usize| vec![row("Uncheck All Items", Command::Checklist(at, Input::Checklist { at, op: ChecklistOp::UncheckDone }), true, false),
            row("Delete Checked Items", Command::Checklist(at, Input::Checklist { at, op: ChecklistOp::DeleteDone }), true, false)];
        let syncing = || {
            let Some(s) = self.id().and_then(|id| sync::with(|s| peers::shown(s, id))) else { return vec![] };
            let mut rows: Vec<Row> = s.words.split("; ").map(|w| row(w, Command::Nothing, false, false)).collect();
            rows.extend([Row::Line, row("Pause Syncing for This Note", Command::Pause, true, s.paused)]);
            rows
        };
        match ask {
            Ask::Sync => syncing(),
            Ask::Checklist(at) => checklist(at),
            Ask::ChecklistDone(at) => done(at),
            Ask::Chip | Ask::Numbers | Ask::Follow | Ask::NewLink | Ask::Export | Ask::SaveImage | Ask::Drag => v.asked_object().map_or(vec![], |(_, o)| chip_rows(o, true)),
            Ask::Bar(Button::Style) => styles(),
            Ask::Bar(Button::Highlight) => inks(),
            Ask::Bar(Button::Font) => fonts(),
            Ask::Bar(Button::Color) => colors(),
            Ask::Bar(_) => {
                let archived = self.has_key("archivedAt");
                let sync = syncing();
                let mut rows = vec![
                    row("New Note\tCtrl+N", Command::New, true, false), row("All Notes", Command::AllNotes, true, false), Row::Line,
                    row("Set Title…\tF2", Command::Title, !v.read_only, false), Row::More("Text Style", styles()), Row::More("Format", formats()), Row::More("Font", fonts()),
                    Row::More("Text Size", vec![row("Bigger\tCtrl+=", Command::Resize(1), true, false), row("Smaller\tCtrl+-", Command::Resize(-1), true, false), row("Reset\tCtrl+0", Command::Resize(0), true, false)]),
                    Row::More("Color", colors()), row("Contents in the Margin", Command::Contents, prefs::on("readerLayout") && prefs::on("readerContents"), !self.kept.no_contents), Row::Line,
                    row("Copy Link to This Note", Command::CopyLink { heading: false }, self.library.is_some(), false), row("Export…\tCtrl+E", Command::Export, self.library.is_some(), false), row("Show in File Explorer", Command::Reveal, self.library.is_some(), false), row("Star\tCtrl+Shift+S", Command::Star, !archived, self.has_key("starred")), row("Pin\tCtrl+Shift+P", Command::Pin, true, self.kept.pinned), row("Collapse\tCtrl+Shift+M", Command::Collapse, true, self.kept.collapsed), row("Archive\tCtrl+Shift+A", Command::Archive, true, archived), row("Move to Trash", Command::Trash, true, false), Row::Line,
                    row("Close\tCtrl+W", Command::Close, true, false),
                ];
                if !sync.is_empty() {
                    let at = rows.iter().position(|r| matches!(r, Row::Do(_, Command::CopyLink { .. }, ..))).unwrap_or(rows.len());
                    rows.splice(at..at, [row("Share…", Command::Share, true, false), Row::More("Sync", sync)]);
                }
                rows
            }
            Ask::Menu(..) => {
                let (table, only) = v.table_menu();
                let table = table.into_iter().map(|r| r.map_or(Row::Line, |(name, act, can, ticked)| row(name, Command::Table(act), can, ticked)));
                if only { return table.collect(); }
                let selected = v.copied().is_some();
                let mut rows = v.image_here().map_or_else(|| v.chip_here().map_or(vec![], |(_, o)| chip_rows(o, false)), |(spot, i)| image_rows(spot, &i));
                let numbered = v.inside().is_none() && v.active().is_none() && v.numbers.contains_key(&v.ed.content.line_of(v.ends().1));
                if numbered { rows.push(row("Numbered List…", Command::Chip(ChipAct::Numbers), true, false)); }
                if self.id().is_some() && v.heading_here().is_some() { rows.push(row("Copy Link to This Heading", Command::CopyLink { heading: true }, true, false)); }
                if let Some((span, now)) = v.highlight_here() {
                    let mut inks: Vec<Row> = HIGHLIGHTS.iter().map(|(c, name)| Row::Dot(name.to_string(), Command::Rehighlight(span.location, Some(c)), *c == now, v.look.highlight(&format!("highlight-{c}")))).collect();
                    inks.extend([Row::Line, row("Remove Highlight", Command::Rehighlight(span.location, None), true, false)]);
                    rows.push(Row::More("This Highlight", inks));
                }
                if self.library.is_some() && v.breaks_out().is_some() { rows.insert(0, row("Break Out to New Note", Command::BreakOut, true, false)); }
                if let Some((at, word)) = v.misspelled_here() {
                    let mut all: Vec<Row> = crate::spell::suggestions(&word).into_iter().map(|s| row(&s, Command::Respell(at, s.clone()), true, false)).collect();
                    if all.is_empty() { all.push(row("No suggestions", Command::PassOver(word.clone()), false, false)); }
                    all.extend([row("Add to Dictionary", Command::Learn(word.clone()), true, false), row("Ignore", Command::PassOver(word), true, false)]);
                    if !rows.is_empty() { all.push(Row::Line); }
                    rows.splice(0..0, all);
                }
                if !rows.is_empty() { rows.push(Row::Line); }
                rows.extend([
                    row("Undo\tCtrl+Z", Command::Undo, v.ed.can_undo(), false), row("Redo\tCtrl+Y", Command::Redo, v.ed.can_redo(), false), Row::Line,
                    row("Cut\tCtrl+X", Command::Cut, selected && v.answer_chosen.is_none(), false), row("Copy\tCtrl+C", Command::Copy, selected, false), row("Paste\tCtrl+V", Command::Paste, clip::has(), false), Row::Line,
                    Row::More("Text Style", styles()), Row::More("Format", formats()), row("Insert Link…\tCtrl+K", Command::Link, true, false), Row::Line,
                    row("Select All\tCtrl+A", Command::SelectAll, true, false), row("Find…\tCtrl+F", Command::Find, true, false),
                ]);
                // (The keyboard's way to a checklist's buttons.)
                rows.push(Row::Line);
                match v.inside() {
                    Some(at) => { if v.done_count(at) > 0 { rows.extend(done(at)); } rows.extend(checklist(at)); }
                    None => rows.push(row("Make Checklist Widget", Command::MakeChecklist, v.can_make_checklist(), false)),
                }
                if table.len() > 0 { rows.push(Row::Line); rows.extend(table); }
                rows
            }
        }
    }
    pub fn command(&mut self, command: Command) -> Result<()> {
        // (Cropping's done first, or for Undo, given up.)
        if self.view.cropper().is_some() { let undo = matches!(command, Command::Undo); self.view.end_crop(!undo)?; if undo { return Ok(()); } }
        match command {
            Command::Act(input) => { self.peek(true); self.view.act(input)? }
            Command::Pin => { self.kept.pinned = !self.kept.pinned; stack::pin(self.handle, self.kept.pinned); self.keep(); }
            Command::Collapse => self.collapse(!self.kept.collapsed)?,
            Command::Link => { self.peek(true); self.view.close_list(); self.view.ask_about(None); self.view.ask = Some(Ask::NewLink); }
            Command::Find => {
                let chosen = self.view.selected_text();
                let text = if chosen.is_empty() || chosen.len() > 200 { self.view.found.text.clone() } else { chosen };
                self.view.found.text.clear();
                self.ask(Question::Find, &text)?;
                self.typed_to_find()?;
            }
            Command::FindNext { back } => {
                if self.view.found.text.is_empty() { return self.command(Command::Find); }
                // (F3 goes on once the box is closed.)
                let shut = self.link.is_none();
                if shut { let text = self.view.found.text.clone(); self.view.found.all = crate::find::matches(&self.view.ed.content.text, &text); }
                if !self.view.find_next(back)? { unsafe { let _ = MessageBeep(MB_OK); } }
                if shut { self.view.stop_finding(); }
            }
            Command::Highlight(color) => { if let Some(c) = color { prefs::set("highlightColor", c.into()); } self.peek(true); self.view.act(Input::SetHighlight(color.map(String::from)))? }
            Command::Rehighlight(at, color) => self.view.rehighlight(at, color)?,
            Command::CopyLink { heading } => self.copy_link(heading)?,
            Command::Title => { let now = self.title().unwrap_or("").to_string(); self.ask(Question::Title, &now)? }
            Command::Key(key, value) => self.change(|n| { n.insert(key.into(), value.as_str().into()); })?,
            Command::Resize(by) => {
                let now = self.view.look.size;
                let to = match by { 0 => 14.0, 1 => SIZES.into_iter().find(|s| *s > now + 0.01).unwrap_or(now), _ => SIZES.into_iter().rev().find(|s| *s < now - 0.01).unwrap_or(now) };
                if to == now { unsafe { let _ = MessageBeep(MB_OK); } } else { self.change(|n| { n.insert("fontSize".into(), to.into()); })? }
            }
            Command::Image(act) => self.image_act(act)?,
            Command::Share => if let Some(id) = self.id() { crate::app::please(&format!("share {id}")); },
            Command::Pause => if let Some(id) = self.id() { sync::pause(id, sync::with(|s| !s.paused.contains(id))); },
            Command::Nothing => {}
            Command::New => crate::app::please("new"),
            Command::Export => self.view.ask = Some(Ask::Export),
            Command::Reveal => if let Some(id) = self.id() { crate::app::please(&format!("show {id}")); },
            Command::AllNotes => crate::app::please(""),
            // (An archived note can't be starred.)
            Command::Star => if !self.has_key("archivedAt") { let on = !self.has_key("starred"); self.change(|n| { if on { n.insert("starred".into(), true.into()); } else { n.remove("starred"); } })? },
            // An archived note is only taken out of the archive; it stays open.
            Command::Archive => {
                let archived = self.has_key("archivedAt");
                self.change(|n| { if archived { n.remove("archivedAt"); } else { n.insert("archivedAt".into(), now().into()); } })?;
                if !archived { self.close()?; }
            }
            Command::Trash => { self.change(|n| { n.insert("trashedAt".into(), now().into()); })?; self.close()?; }
            Command::Close => self.close()?,
            Command::Chip(act) => self.chip_act(act)?,
            Command::Table(TableAct::Size { columns, first, last, now }) => self.ask(Question::Size { columns, first, last }, &now.to_string())?,
            Command::Table(act) => self.view.table_act(act)?,
            Command::Undo => self.view.undo()?,
            Command::Redo => self.view.redo()?,
            Command::Cut => self.cut()?,
            Command::BreakOut => self.break_out()?,
            Command::Respell(at, word) => self.view.respell(at, &word)?,
            Command::Learn(word) => crate::spell::learn(&word),
            Command::PassOver(word) => crate::spell::ignore(&word),
            Command::Contents => { self.kept.no_contents = !self.kept.no_contents; self.keep(); self.resized()?; }
            Command::Copy => { self.copy(false)?; }
            Command::Paste => self.paste(false)?,
            Command::SelectAll => { self.view.key(VK_A, &Mods { ctrl: true, ..Default::default() })?; }
            Command::MakeChecklist => self.view.act(Input::MakeChecklist)?,
            Command::Checklist(at, input) => self.view.act_on_checklist(at, input)?,
        }
        self.redraw();
        Ok(())
    }
    /// Something about the chip that was clicked, or else the one that's selected or beside the caret.
    fn chip_act(&mut self, act: ChipAct) -> Result<()> {
        if act == ChipAct::Numbers {
            let at = self.view.ed.content.start(self.view.ed.content.line_of(self.view.ends().1));
            self.view.ask_about(Some(at));
            self.view.ask = Some(Ask::Numbers);
            return Ok(());
        }
        let Some((at, o)) = self.view.asked_object().or(self.view.chip_here()) else { return Ok(()) };
        let get = |key: &str| o.json.get(key).and_then(|v| v.as_str()).unwrap_or("").to_string();
        match act {
            ChipAct::TagColor(color) => prefs::set_tag_color(&get("name"), color),
            ChipAct::CopyText(text) => clip::put(self.handle, &text)?,
            ChipAct::Open => { let url = get("url"); self.open_link(&url); }
            _ => { self.view.ask_about(Some(at)); self.view.ask = Some(Ask::Chip); }
        }
        Ok(())
    }
    fn image_act(&mut self, act: ImageAct) -> Result<()> {
        let Some((_, image)) = self.view.image_here() else { return Ok(()) };
        match act {
            ImageAct::Width => { let now = self.view.image_width().unwrap_or(0.0); self.ask(Question::Image, &now.to_string())?; }
            ImageAct::Copy => {
                let mut held = image.clone();
                held.insert("location".into(), 0.into());
                let note = serde_json::json!({"text": "\u{FFFC}", "images": [held]});
                let rich = crate::export::copied_html(&self.gfx, note.as_object().unwrap());
                clip::put_all(self.handle, Some(&note.to_string()), Some(&rich), "", &crate::image_clip::given(&self.gfx, &[image]))?;
            }
            ImageAct::Save => self.view.ask = Some(Ask::SaveImage),
            _ => self.view.image_act(&act)?,
        }
        Ok(())
    }
    /// Opens what a link goes to: a note, or a heading, in Goby, and a page in the browser.
    pub fn open_link(&mut self, url: &str) {
        if let Some(to) = LinkTarget::parse(url) {
            match to.anchor {
                Some(heading) if self.id() == Some(&to.note) => self.go_to_heading(&heading),
                None if self.id() == Some(&to.note) => {}
                _ if links::shown(url).is_none() => unsafe { let _ = MessageBeep(MB_OK); },
                _ => crate::app::please(url),
            }
            return;
        }
        let lower = url.to_lowercase();
        if !["http://", "https://", "mailto:"].iter().any(|s| lower.starts_with(s)) { unsafe { let _ = MessageBeep(MB_OK); } return; }
        // (Another window opens: not while this one's borrowed.)
        unsafe { ShellExecuteW(Some(self.handle), w!("open"), &HSTRING::from(url), None, None, SW_SHOWNORMAL); }
    }
    /// Shows the heading a link's `#…` names, or beeps if there's none.
    pub fn go_to_heading(&mut self, heading: &str) {
        self.peek(true);
        match self.view.follow(heading) { Ok(true) => {} Ok(false) => unsafe { let _ = MessageBeep(MB_OK); }, Err(e) => eprintln!("Goby: a heading: {e}") }
        self.view.show_caret();
        self.redraw();
    }
    /// Copies a link to the note, or to the `heading` the caret's in.
    fn copy_link(&mut self, heading: bool) -> Result<()> {
        let Some(id) = self.id().map(String::from) else { return Ok(()) };
        let anchor = if heading { let Some(at) = self.view.heading_here() else { return Ok(()) }; self.view.anchor(at)? } else { None };
        clip::put(self.handle, &address(&id, anchor.as_deref()))
    }
    /// Where on the screen what a menu's of is, if that's something to click.
    fn menu_of(&self, ask: Ask) -> Option<RECT> {
        let r = match ask {
            Ask::Bar(b) => return self.button_place(b),
            Ask::Checklist(at) => self.view.checklist_parts(at)?.dots,
            Ask::ChecklistDone(at) => self.view.checklist_parts(at)?.header?.1,
            Ask::Chip => self.view.asked_place()?,
            _ => return None,
        };
        let mut to = POINT::default();
        unsafe { let _ = ClientToScreen(self.handle, &mut to); }
        let p = |v: f32| (v * self.scale).round() as i32;
        Some(RECT { left: to.x + p(r.left), top: to.y + p(r.top), right: to.x + p(r.right), bottom: to.y + p(r.bottom) })
    }
    /// Where a menu goes, on the screen.
    fn menu_place(&self, ask: Ask) -> POINT {
        let mut at = match ask {
            Ask::Menu(x, y) if (x, y) != (-1, -1) => return POINT { x, y },
            Ask::Sync => { let (w, h) = self.size(); POINT { x: w - (150.0 * self.scale) as i32, y: h - (30.0 * self.scale) as i32 } }
            // From the keyboard: under the caret.
            Ask::Menu(..) => { let (x, y, h) = self.view.caret_place(); POINT { x, y: y + h } }
            Ask::Bar(b) => return self.button_place(b).map_or(POINT::default(), |r| POINT { x: r.left, y: r.bottom + 2 }),
            Ask::Chip | Ask::Numbers | Ask::Follow | Ask::NewLink | Ask::Export | Ask::SaveImage | Ask::Drag => self.view.asked_place().map_or(POINT::default(), |r| POINT { x: (r.left * self.scale) as i32, y: ((r.bottom + 2.0) * self.scale) as i32 }),
            Ask::Checklist(at) | Ask::ChecklistDone(at) => self.view.checklist_parts(at).map(|p| if ask == Ask::Checklist(at) { p.dots } else { p.header.map_or(p.dots, |h| h.1) })
                .map_or(POINT::default(), |r| POINT { x: (r.left * self.scale) as i32, y: ((r.bottom + 2.0) * self.scale) as i32 }),
        };
        unsafe { let _ = ClientToScreen(self.handle, &mut at); }
        at
    }

    /// Some: Windows needn't do anything more with it.
    fn message(&mut self, message: u32, w: WPARAM, l: LPARAM) -> Result<Option<LRESULT>> {
        let at = || ((l.0 & 0xFFFF) as i16 as i32, (l.0 >> 16 & 0xFFFF) as i16 as i32);
        const DONE: Option<LRESULT> = Some(LRESULT(0));
        // (The note's stands for its cells' and checklists' too.)
        if is_input(message) { self.view.lit = true; if let Some(link) = &mut self.link { link.lit = true; } }
        Ok(match message {
            WM_PAINT => {
                self.paint()?;
                unsafe { let _ = ValidateRect(Some(self.handle), None); }
                DONE
            }
            WM_ERASEBKGND => Some(LRESULT(1)),
            WM_SIZE => { self.resized()?; self.grew(); DONE }
            WM_GETMINMAXINFO => {
                let p = |v: f32| (v * self.scale) as i32;
                unsafe { (*(l.0 as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: p(200.0), y: if self.kept.collapsed { self.strip_height() } else { p(120.0) } }; }
                DONE
            }
            // (Windows would keep a strip from being lower than a window with a title bar can be, whatever it's asked.)
            WM_WINDOWPOSCHANGING if self.kept.collapsed => DONE,
            WM_ENTERSIZEMOVE => { self.moving = true; None }
            WM_EXITSIZEMOVE => { self.moving = false; self.keep(); None }
            // Dragged, a collapsed note is its strip, where its bar is.
            WM_MOVING if self.kept.collapsed => {
                if !self.strip() { self.go(false); }
                (self.wanted, self.glide, self.strip_top) = (None, None, None);
                unsafe { let r = l.0 as *mut RECT; (*r).bottom = (*r).top + self.strip_height(); }
                Some(LRESULT(1))
            }
            WM_TIMER if w.0 == REST => { self.rested(); DONE }
            WM_TIMER if w.0 == PLAY => { unsafe { let _ = KillTimer(Some(self.handle), PLAY); } self.redraw(); DONE }
            syntax::READY => { self.view.recolor()?; self.redraw(); Some(LRESULT(0)) }
            images::READY | crate::spell::READY => { self.redraw(); Some(LRESULT(0)) }
            WM_TIMER if w.0 == NAMES => { if !peers::named(&self.view.others) { unsafe { let _ = KillTimer(Some(self.handle), NAMES); } } self.redraw(); DONE }
            WM_TIMER if w.0 == PULSE => { if unsafe { IsWindowVisible(self.handle).as_bool() && !IsIconic(self.handle).as_bool() } { self.redraw(); } DONE }
            sync::CHANGED => { self.hear_sync()?; DONE }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                let m = mods();
                let key = VIRTUAL_KEY(w.0 as u16);
                if self.bar_key(key, &m)? { return Ok(DONE); }
                self.held |= self.peeking;
                // The text's out of sight: a key opens the note, but for those that are about the note itself.
                if self.strip() && !matches!(key, VK_SHIFT | VK_CONTROL | VK_MENU | VK_LWIN | VK_RWIN | VK_F10) && !(m.ctrl && matches!(key, VK_W | VK_N)) && !(m.ctrl && m.shift && matches!(key, VK_A | VK_S | VK_P | VK_M)) {
                    if m.alt { return Ok(None); }
                    self.peek(true);
                    // (Not a space in the text.)
                    if key == VK_SPACE { unsafe { let _ = PeekMessageW(&mut MSG::default(), Some(self.handle), WM_CHAR, WM_CHAR, PM_REMOVE); } }
                    return Ok(DONE);
                }
                if let Some(accent) = waiting(self.handle, key, &m) {
                    match &self.link { Some(link) => { link.send(WM_CHAR, accent as usize, 0); } None => self.view.typed(&String::from_utf16_lossy(&[accent]))? }
                }
                if let Some(link) = &self.link {
                    let finding = self.question == Question::Find;
                    match key { VK_RETURN | VK_F3 if finding => self.command(Command::FindNext { back: m.shift })?, VK_F if finding && m.ctrl => link.send(windows::Win32::UI::Controls::EM_SETSEL, 0, -1).0.then_some(()).unwrap_or(()), VK_RETURN => self.end_link(true)?, VK_ESCAPE => self.end_link(false)?, _ if m.alt => return Ok(None), _ => { link.send(message, w.0, l.0); } }
                    self.typed_to_find()?;
                    self.redraw();
                    return Ok(DONE);
                }
                match (key, m.ctrl, m.shift, m.alt) {
                    (VK_W, true, false, false) => self.close()?,
                    (VK_N, true, false, false) => self.command(Command::New)?,
                    (VK_A, true, true, false) => self.command(Command::Archive)?,
                    (VK_S, true, true, false) => self.command(Command::Star)?,
                    // (Once, however long they're held.)
                    (VK_P | VK_M, true, true, false) => if l.0 >> 30 & 1 == 0 { self.command(if key == VK_P { Command::Pin } else { Command::Collapse })? }
                    (VK_F, true, false, false) => self.command(Command::Find)?,
                    (VK_F3, false, back, false) => self.command(Command::FindNext { back })?,
                    (VK_TAB, true, back, false) => stack::next(back),
                    (VK_E, true, false, false) => self.command(Command::Export)?,
                    (VK_F2, false, false, false) => self.command(Command::Title)?,
                    (VK_F10, false, false, false) => self.focus_bar(Some(self.buttons()[0].0))?,
                    (VK_OEM_PLUS | VK_ADD, true, _, false) => self.command(Command::Resize(1))?,
                    (VK_OEM_MINUS | VK_SUBTRACT, true, false, false) => self.command(Command::Resize(-1))?,
                    (VK_0 | VK_NUMPAD0, true, false, false) => self.command(Command::Resize(0))?,
                    (VK_C, true, plain, false) => if !self.copy(plain)? { unsafe { let _ = MessageBeep(MB_OK); } }
                    (VK_X, true, false, false) => self.cut()?,
                    (VK_V, true, plain, false) => self.paste(plain)?,
                    (VK_K, true, false, false) => self.command(Command::Link)?,
                    _ => if !self.view.key(key, &m)? { return Ok(None); }
                }
                self.redraw();
                DONE
            }
            WM_CHAR => {
                let c = w.0 as u16;
                if self.bar_focus.is_some() { return Ok(DONE); }
                if let Some(link) = &self.link { if !matches!(c, 13 | 27) { link.send(message, w.0, l.0); self.typed_to_find()?; self.redraw(); } return Ok(DONE); }
                let text = match (c, self.high.take()) {
                    (0xD800..=0xDBFF, _) => { self.high = Some(c); return Ok(DONE); }
                    (0xDC00..=0xDFFF, Some(high)) => String::from_utf16_lossy(&[high, c]),
                    // A key's own control character (Return, Ctrl+B): the key did it already.
                    (0..=0x1F | 0x7F, _) => return Ok(DONE),
                    _ => String::from_utf16_lossy(&[c]),
                };
                self.view.typed(&text)?;
                DONE
            }
            WM_IME_STARTCOMPOSITION..=WM_IME_KEYLAST | WM_IME_SETCONTEXT..=WM_IME_KEYUP if self.link.is_some() => {
                let (how, out) = self.link.as_ref().unwrap().send(message, w.0, l.0);
                self.typed_to_find()?;
                self.redraw();
                how.then_some(out)
            }
            WM_IME_STARTCOMPOSITION..=WM_IME_KEYLAST | WM_IME_SETCONTEXT..=WM_IME_KEYUP => { let out = self.view.message(message, w, l)?; self.redraw(); out }
            WM_SETFOCUS | WM_KILLFOCUS => {
                let on = message == WM_SETFOCUS;
                match &mut self.link { Some(link) => link.focus(on), None if self.bar_focus.is_some() => {} None => self.view.focus_all(on)? }
                unsafe { if on { SetTimer(Some(self.handle), BLINK, GetCaretBlinkTime(), None); } else { let _ = KillTimer(Some(self.handle), BLINK); } }
                self.redraw();
                DONE
            }
            WM_TIMER if w.0 == BLINK => { self.view.lit = !self.view.lit; if let Some(link) = &mut self.link { link.lit = self.view.lit; } self.redraw(); DONE }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                let (px, py) = at();
                self.held |= self.peeking;
                let (x, y) = (px as f32 / self.scale, py as f32 / self.scale);
                if self.link.is_some() {
                    let r = self.link_box();
                    if x >= r.left && x < r.right && y >= r.top && y < r.bottom { self.link.as_ref().unwrap().send(message, w.0, l.0); self.redraw(); return Ok(DONE); }
                    self.end_link(false)?;
                }
                self.focus_bar(None)?;
                if self.on_sync(x, y) { self.sync_pressed = true; unsafe { SetCapture(self.handle); } return Ok(DONE); }
                if y < BAR { self.pressed = self.button_at(x, y); if self.pressed.is_some() { unsafe { SetCapture(self.handle); } } return Ok(DONE); }
                let now = unsafe { GetMessageTime() } as u32;
                let near = |(when, a, b): (u32, i32, i32)| unsafe { now.wrapping_sub(when) < GetDoubleClickTime() && (a - px).abs() <= GetSystemMetrics(SM_CXDOUBLECLK) && (b - py).abs() <= GetSystemMetrics(SM_CYDOUBLECLK) };
                let was = self.double.take();
                let clicks = if message == WM_LBUTTONDBLCLK { self.double = Some((now, px, py)); 2 } else if was.is_some_and(near) { 3 } else { 1 };
                self.view.down(x, y, clicks, &mods())?;
                unsafe { SetCapture(self.handle); }
                self.redraw();
                DONE
            }
            WM_LBUTTONUP => {
                let (x, y) = at();
                if std::mem::take(&mut self.sync_pressed) {
                    unsafe { let _ = ReleaseCapture(); }
                    if self.on_sync(x as f32 / self.scale, y as f32 / self.scale) {
                        if self.sync_shown().is_some_and(|s| !s.people.is_empty()) { self.view.ask = Some(Ask::Sync); } else { self.command(Command::Pause)?; }
                    }
                    return Ok(DONE);
                }
                if let Some(b) = self.pressed.take() {
                    unsafe { let _ = ReleaseCapture(); }
                    if self.button_at(x as f32 / self.scale, y as f32 / self.scale) == Some(b) { self.press(b)?; }
                    return Ok(DONE);
                }
                if let Some(link) = &self.link { link.send(message, w.0, l.0); self.redraw(); return Ok(DONE); }
                self.view.up(x as f32 / self.scale, y as f32 / self.scale, &mods())?;
                unsafe { let _ = ReleaseCapture(); }
                self.redraw();
                DONE
            }
            WM_NCMOUSEMOVE | WM_NCMOUSELEAVE | WM_MOUSELEAVE => {
                self.over_sync = false;
                self.look_for_pointer();
                if message == WM_NCMOUSEMOVE { self.tell_when_gone(TME_LEAVE | TME_NONCLIENT); }
                None
            }
            WM_NCLBUTTONDBLCLK if w.0 == HTCAPTION as usize => { self.command(Command::Title)?; DONE }
            PRESS if w.0 == usize::MAX => { self.view.press_thing(l.0 as usize)?; DONE }
            PRESS => { if let Some(b) = Button::ALL.get(w.0) { self.press(*b)?; } DONE }
            WM_ACTIVATE => {
                self.front = w.0 & 0xFFFF != 0;
                self.redraw();
                match w.0 as u32 & 0xFFFF {
                    0 => (self.held, self.shut_under) = (false, false),
                    // Come to without a click (Alt+Tab, the taskbar, All Notes), a strip opens.
                    WA_ACTIVE => self.peek(true),
                    _ => {}
                }
                if w.0 & 0xFFFF != 0 && self.library.is_some() { self.refresh()?; }
                None
            }
            WM_MOUSEMOVE => {
                let (x, y) = at();
                self.look_for_pointer();
                self.tell_when_gone(TME_LEAVE);
                if self.pressed.is_some() || self.sync_pressed { return Ok(DONE); }
                let over = self.on_sync(x as f32 / self.scale, y as f32 / self.scale);
                if over != self.over_sync { self.over_sync = over; self.redraw(); }
                match &self.link { Some(link) => { link.send(message, w.0, l.0); } None => self.view.moved(x as f32 / self.scale, y as f32 / self.scale, &mods())? }
                self.redraw();
                DONE
            }
            // The caret goes where it's clicked, unless that's in what's selected.
            WM_RBUTTONDOWN => {
                let (x, y) = at();
                self.held |= self.peeking;
                let (x, y) = (x as f32 / self.scale, y as f32 / self.scale);
                if y < BAR && self.button_at(x, y) == Some(Button::Highlight) { self.view.ask = Some(Ask::Bar(Button::Highlight)); }
                if y >= BAR && self.link.is_none() { self.view.right_down(x, y)?; self.redraw(); }
                DONE
            }
            WM_CONTEXTMENU => {
                let (x, y) = at();
                let mut p = POINT { x, y };
                unsafe { let _ = ScreenToClient(self.handle, &mut p); }
                if self.link.is_some() || (l.0 as i32 != -1 && (p.y as f32) < BAR * self.scale) { return Ok(None); }
                if (x, y) == (-1, -1) { self.view.menu_for = None; }
                self.view.ask = Some(Ask::Menu(x, y));
                DONE
            }
            // Sideways, or with Shift, over a table: it scrolls.
            WM_MOUSEHWHEEL | WM_MOUSEWHEEL if message == WM_MOUSEHWHEEL || held(VK_SHIFT) => {
                let (x, y) = at();
                let mut p = POINT { x, y };
                unsafe { let _ = ScreenToClient(self.handle, &mut p); }
                let by = (w.0 >> 16) as i16 as f32 / 120.0 * 60.0;
                self.view.scroll_table(p.x as f32 / self.scale, p.y as f32 / self.scale, if message == WM_MOUSEHWHEEL { by } else { -by });
                self.redraw();
                DONE
            }
            WM_MOUSEWHEEL if held(VK_CONTROL) => { self.command(Command::Resize(if (w.0 >> 16) as i16 > 0 { 1 } else { -1 }))?; DONE }
            WM_MOUSEWHEEL if { let (x, y) = at(); let mut p = POINT { x, y }; unsafe { let _ = ScreenToClient(self.handle, &mut p); } self.view.scroll_contents(p.x as f32 / self.scale, p.y as f32 / self.scale, -((w.0 >> 16) as i16 as f32) / 120.0 * 44.0) } => { self.redraw(); DONE }
            WM_MOUSEWHEEL | WM_TIMER | WM_CAPTURECHANGED => { self.view.send(message, w.0, l.0); self.redraw(); DONE }
            WM_SETCURSOR if l.0 & 0xFFFF == HTCLIENT as isize => {
                let mut p = POINT::default();
                unsafe {
                    GetCursorPos(&mut p)?;
                    let _ = ScreenToClient(self.handle, &mut p);
                    let (x, y) = (p.x as f32 / self.scale, p.y as f32 / self.scale);
                    SetCursor(LoadCursorW(None, if y < BAR { IDC_ARROW } else if self.on_sync(x, y) { IDC_HAND } else if self.view.contents_row(x, y).is_some() { IDC_HAND } else if self.view.stuck_at(y).is_some() { IDC_ARROW } else if let Some(c) = self.view.image_cursor(x, y) { c } else if self.view.is_link(x, y) { IDC_HAND } else { self.view.table_cursor(x, y).unwrap_or(if self.view.is_text(x, y) { IDC_IBEAM } else { IDC_ARROW }) }).ok());
                }
                Some(LRESULT(1))
            }
            links::CHANGED => { links::forget(); self.view.relabel()?; self.redraw(); Some(LRESULT(0)) }
            links::PAGE => {
                for f in links::found(self.handle) { self.view.take_page(Input::SetLinkPage { url: f.url, title: f.title, icon: f.icon })?; }
                self.redraw();
                Some(LRESULT(0))
            }
            prefs::CHANGED => { self.view.obey(&prefs::editor()); self.refresh()?; self.resized()?; Some(LRESULT(0)) }
            WM_DPICHANGED => { self.rescale()?; DONE }
            WM_SETTINGCHANGE | WM_SYSCOLORCHANGE if !self.fixed_theme => {
                if theme::scale(self.handle) != self.scale { self.rescale()?; self.resized()?; }
                let now = look_of(&self.keys, theme::is_dark());
                if now != self.view.look { self.view.paint_with(now)?; self.frame(); self.redraw(); }
                None
            }
            // The whole window is ours but for the borders that resize it, which Windows keeps outside what shows.
            WM_NCCALCSIZE if w.0 != 0 => unsafe {
                let r = l.0 as *mut RECT;
                let (top, bottom) = ((*r).top, (*r).bottom);
                DefWindowProcW(self.handle, message, w, l);
                // (A strip is lower than the title bar Windows leaves room for.)
                if !IsZoomed(self.handle).as_bool() { (*r).bottom = bottom - edge(self.handle); }
                (*r).top = top + if IsZoomed(self.handle).as_bool() { GetSystemMetricsForDpi(SM_CYSIZEFRAME, GetDpiForWindow(self.handle)) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, GetDpiForWindow(self.handle)) } else { 0 };
                DONE
            },
            WM_NCHITTEST => unsafe {
                let found = DefWindowProcW(self.handle, message, w, l);
                // (A strip is sized only sideways.)
                if self.strip() { match found.0 as u32 { HTBOTTOM => return Ok(Some(LRESULT(HTCAPTION as isize))), HTBOTTOMLEFT => return Ok(Some(LRESULT(HTLEFT as isize))), HTBOTTOMRIGHT => return Ok(Some(LRESULT(HTRIGHT as isize))), _ => {} } }
                if found.0 != HTCLIENT as isize { return Ok(Some(found)); }
                let (x, y) = at();
                let mut p = POINT { x, y };
                let _ = ScreenToClient(self.handle, &mut p);
                let (x, y) = (p.x as f32 / self.scale, p.y as f32 / self.scale);
                Some(LRESULT(if y < 5.0 && !self.strip() && !IsZoomed(self.handle).as_bool() { HTTOP } else if y < BAR && self.button_at(x, y).is_none() { HTCAPTION } else { HTCLIENT } as isize))
            },
            WM_GETOBJECT if l.0 as i32 == UiaRootObjectId => {
                if let Some(link) = &self.link { return Ok(Some(unsafe { UiaReturnRawElementProvider(self.handle, w, l, &link.root(self.handle)?) })); }
                if self.access.is_none() { self.access = Some(self.view.automation()?); }
                Some(unsafe { UiaReturnRawElementProvider(self.handle, w, l, self.access.as_ref()) })
            }
            WM_DESTROY => { if let Some(id) = self.id() { sync::leave(id); } unsafe { let _ = windows::Win32::System::Ole::RevokeDragDrop(self.handle); } self.keep(); if let Some(f) = self.closing.take() { f(); } self.view.let_go(); self.forget_target(); DONE }
            _ => None,
        })
    }
}

thread_local! { /// The window an input method is composing a word in.
    static COMPOSING: std::cell::Cell<HWND> = Default::default(); }
/// Before a window handles a message that would act on the text or leave it (a click, say): a word still being composed
/// is finished, where it is. Not while the window's borrowed, since the word comes in messages of its own.
pub(crate) fn finish_word(handle: HWND, message: u32) {
    match message {
        WM_IME_STARTCOMPOSITION => COMPOSING.set(handle),
        WM_IME_ENDCOMPOSITION => COMPOSING.set(HWND::default()),
        WM_CHAR | WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_RBUTTONDOWN | WM_KILLFOCUS | WM_CLOSE if COMPOSING.get() == handle => unsafe {
            let c = ImmGetContext(handle);
            let _ = ImmNotifyIME(c, NI_COMPOSITIONSTR, CPS_COMPLETE, 0);
            let _ = ImmReleaseContext(handle, c);
        },
        _ => {}
    }
}

fn is_input(message: u32) -> bool { matches!(message, WM_KEYDOWN | WM_CHAR | WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_IME_STARTCOMPOSITION..=WM_IME_KEYLAST) }
/// Before a window handles a message: typing or clicking starts the caret's blink again, so it stays lit meanwhile.
pub(crate) fn rest_caret(handle: HWND, message: u32) { if is_input(message) { unsafe { SetTimer(Some(handle), BLINK, GetCaretBlinkTime(), None); } } }

thread_local! {
    /// When a menu was last closed without a choice, and where on the screen what opened it is.
    static SHUT: std::cell::Cell<Option<(u32, RECT)>> = const { std::cell::Cell::new(None) }; }
/// Shows a menu, until something's picked in it (0: nothing). `from`: where on the screen what it's the menu of is.
pub(crate) fn pick(menu: HMENU, how: TRACK_POPUP_MENU_FLAGS, at: POINT, handle: HWND, from: Option<RECT>) -> usize {
    let picked = unsafe { TrackPopupMenu(menu, TPM_RETURNCMD | how, at.x, at.y, None, handle, None).0 as usize };
    if picked == 0 && let Some(r) = from { shut(r); }
    picked
}
pub fn shut(from: RECT) { SHUT.set(Some((unsafe { GetTickCount() }, from))); }
/// Whether it's the click that closed a menu, on what opened it: that's all it does. Windows sends it on to the window
/// once the menu's gone, where it'd open it again.
pub(crate) fn only_shut(handle: HWND, message: u32, l: LPARAM) -> bool {
    if !matches!(message, WM_LBUTTONDOWN | WM_LBUTTONDBLCLK) { return false; }
    let Some((when, r)) = SHUT.take() else { return false };
    let mut p = POINT { x: (l.0 & 0xFFFF) as i16 as i32, y: (l.0 >> 16 & 0xFFFF) as i16 as i32 };
    unsafe {
        let _ = ClientToScreen(handle, &mut p);
        when.wrapping_sub(GetMessageTime() as u32) as i32 >= 0 && PtInRect(&r, p).as_bool()
    }
}

/// The accent that was waiting for a letter when `key` came instead, to be typed before what the key does, as in
/// Windows' own boxes. (Windows sends it as a character after the key.)
pub(crate) fn waiting(handle: HWND, key: VIRTUAL_KEY, m: &Mods) -> Option<u16> {
    if !matches!(key, VK_BACK | VK_RETURN | VK_TAB | VK_ESCAPE) && (!m.ctrl || m.alt) { return None; }
    let mut next = MSG::default();
    let mut look = |how| unsafe { PeekMessageW(&mut next, Some(handle), WM_CHAR, WM_CHAR, how).as_bool() }.then_some(next.wParam.0 as u16);
    look(PM_NOREMOVE).filter(|c| *c > 0x20 && *c != 0x7F)?;
    look(PM_REMOVE)
}
pub(crate) fn mods() -> Mods { Mods { ctrl: held(VK_CONTROL), shift: held(VK_SHIFT), alt: held(VK_MENU) } }

/// Puts rows in a menu, and what they do in `all`, by their numbers.
fn fill(menu: HMENU, rows: Vec<Row>, all: &mut Vec<Command>, dots: &mut Vec<HBITMAP>) -> Result<()> {
    for r in rows {
        unsafe {
            match r {
                Row::Line => AppendMenuW(menu, MF_SEPARATOR, 0, None)?,
                Row::More(name, rows) => { let inner = CreatePopupMenu()?; AppendMenuW(menu, MF_POPUP, inner.0 as usize, &HSTRING::from(name))?; fill(inner, rows, all, dots)?; }
                Row::Dot(name, command, ticked, dot) => {
                    all.push(command);
                    AppendMenuW(menu, if ticked { MF_CHECKED } else { MF_UNCHECKED }, all.len(), &HSTRING::from(name))?;
                    if let Some(picture) = dot.and_then(|c| crate::form::swatch(c, GetSystemMetrics(SM_CXSMICON))) {
                        dots.push(picture);
                        SetMenuItemInfoW(menu, all.len() as u32, false, &MENUITEMINFOW { cbSize: size_of::<MENUITEMINFOW>() as u32, fMask: MIIM_BITMAP, hbmpItem: picture, ..Default::default() })?;
                    }
                }
                Row::Do(name, command, can, ticked) => {
                    all.push(command);
                    AppendMenuW(menu, if can { MF_ENABLED } else { MF_GRAYED } | if ticked { MF_CHECKED } else { MF_UNCHECKED }, all.len(), &HSTRING::from(name))?;
                }
            }
        }
    }
    Ok(())
}
/// What can be done with a chip: just its colors, for a tag that was clicked.
fn image_rows(spot: crate::image_view::Spot, image: &goby_core::note::Note) -> Vec<Row> {
    let get = |key: &str| image.get(key).and_then(|v| v.as_str()).unwrap_or("").to_string();
    let act = |name: &str, act: ImageAct, ticked: bool| row(name, Command::Image(act), true, ticked);
    let cropped = goby_core::crop::of(image).is_some();
    let mut rows = vec![];
    if spot.cell.is_none() {
        let side = |name: &str, side: &'static str| act(name, ImageAct::Align(side), get("alignment") == side || side == "left" && get("alignment").is_empty());
        rows.extend([act("Maximum Width…", ImageAct::Width, false), act("Fill Width", ImageAct::Fill, !image.contains_key("maxWidth")), Row::More("Alignment", vec![side("Left", "left"), side("Center", "center"), side("Right", "right")])]);
    }
    let shades = std::iter::once(row("None", Command::Image(ImageAct::Behind(None)), true, get("background").is_empty()))
        .chain(BACKGROUNDS.iter().map(|(b, c)| Row::Dot(crate::settings::titled(b), Command::Image(ImageAct::Behind(Some(b))), get("background") == *b, Some(*c)))).collect();
    rows.push(Row::More("Background", shades));
    rows.push(act("Crop", ImageAct::Crop, false));
    if cropped { rows.push(act("Remove Crop", ImageAct::Uncrop, false)); }
    rows.extend([Row::Line, act("Copy Image", ImageAct::Copy, false), act("Save Image As…", ImageAct::Save, false)]);
    rows
}
fn chip_rows(o: &Placed, clicked: bool) -> Vec<Row> {
    let get = |key: &str| o.json.get(key).and_then(|v| v.as_str()).unwrap_or("").to_string();
    match o.list.as_str() {
        "tags" => {
            let colors = chips::tag_colors(&get("name")).into_iter().map(|(name, c, now)| Row::Dot(name, Command::Chip(ChipAct::TagColor(c)), now, c.map(prefs::tag_shade))).collect();
            if clicked { colors } else { vec![Row::More("Tag Color", colors)] }
        }
        "links" => vec![row("Open Link", Command::Chip(ChipAct::Open), true, false), row("Edit Link…", Command::Chip(ChipAct::Options), true, false), row("Copy Link", Command::Chip(ChipAct::CopyText(get("url"))), true, false)],
        "stamps" => vec![row("Change Date…", Command::Chip(ChipAct::Options), true, false), row("Copy as Text", Command::Chip(ChipAct::CopyText(format!("[{}]", crate::stamps::written(&o.json)))), true, false)],
        _ if get("kind") == "toc" => vec![],
        _ => vec![row("Widget Options…", Command::Chip(ChipAct::Options), true, false)],
    }
}
fn answer(it: &'static RefCell<NoteWindow>, ask: Ask) -> Result<()> {
    match ask {
        Ask::Export => {
            let (library, gfx, handle) = { let w = it.borrow(); (w.library.clone(), w.gfx.clone(), w.handle) };
            if let Some((library, id)) = library { crate::export::ask(&gfx, handle, &library, &[id]); }
            return Ok(());
        }
        Ask::SaveImage => {
            let (image, gfx, handle) = { let w = it.borrow(); (w.view.image_here(), w.gfx.clone(), w.handle) };
            if let Some((_, image)) = image { crate::export::save_image(&gfx, handle, &image); }
            return Ok(());
        }
        Ask::NewLink => return crate::link_form::open(it).map(|_| ()),
        Ask::Drag => return crate::drag::drag(it),
        Ask::Follow => { let done = it.borrow_mut().chip_act(ChipAct::Open); it.borrow_mut().view.ask_about(None); return done; }
        Ask::Chip | Ask::Numbers => {
            if crate::options::open(it, ask == Ask::Numbers)?.is_some() { return Ok(()); }
            // (A tag has a menu.)
            let list = it.borrow().view.asked_object().map(|(_, o)| o.list.clone());
            match list.as_deref() { Some("links") => return crate::link_form::open(it).map(|_| ()), Some("tags") => {} _ => return Ok(()) }
        }
        _ => {}
    }
    let (rows, at, from, handle) = { let mut w = it.borrow_mut(); w.menu = true; (w.rows(ask), w.menu_place(ask), w.menu_of(ask), w.handle) };
    let (mut all, mut dots) = (vec![], vec![]);
    let picked = unsafe {
        CreatePopupMenu().and_then(|menu| {
            let picked = fill(menu, rows, &mut all, &mut dots).map(|_| pick(menu, TPM_RIGHTBUTTON, at, handle, from));
            DestroyMenu(menu)?;
            picked
        })
    };
    for d in dots { unsafe { let _ = DeleteObject(d.into()); } }
    let mut w = it.borrow_mut();
    w.menu = false;
    let picked = picked?;
    if picked > 0 { w.command(all.swap_remove(picked - 1))?; }
    if ask == Ask::Chip { w.view.ask_about(None); }
    // (The pointer may be somewhere else now.)
    w.look_for_pointer();
    Ok(())
}

/// How far a window goes below what shows of it.
fn edge(window: HWND) -> i32 { unsafe { let dpi = GetDpiForWindow(window); GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi) } }
fn place(window: HWND) -> RECT { let mut r = RECT::default(); unsafe { let _ = GetWindowRect(window, &mut r); } r }
/// The part of the screen a window's on that it can have.
fn room(window: HWND) -> RECT {
    let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe { let _ = GetMonitorInfoW(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST), &mut m); }
    m.rcWork
}
/// Whether enough of a bar is on some screen to take hold of.
fn on_screen(bar: RECT) -> bool {
    let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe { if !GetMonitorInfoW(MonitorFromRect(&bar, MONITOR_DEFAULTTONEAREST), &mut m).as_bool() { return false; } }
    let r = m.rcWork;
    bar.right.min(r.right) - bar.left.max(r.left) >= 80 && bar.top >= r.top - 4 && bar.bottom.min(r.bottom) - bar.top >= (bar.bottom - bar.top) / 2
}

/// A window's top and bottom edges on their way, one at a time: from where they were, through each of the steps.
struct Glide { stops: Vec<(i32, i32)>, began: std::time::Instant, lasts: f32 }
impl Glide {
    fn at(stops: &[(i32, i32)], done: f32) -> (i32, i32) {
        let far = |p: &[(i32, i32)]| ((p[1].0 - p[0].0).abs() + (p[1].1 - p[0].1).abs()) as f32;
        let mut left = stops.windows(2).map(far).sum::<f32>() * done * done * (3.0 - 2.0 * done);
        for p in stops.windows(2) {
            let d = far(p);
            if left < d { let part = |a: i32, b: i32| a + ((b - a) as f32 * left / d).round() as i32; return (part(p[0].0, p[1].0), part(p[0].1, p[1].1)); }
            left -= d;
        }
        *stops.last().unwrap()
    }
}
/// The steps a note opens by: its bottom edge goes down, and once that's at the bottom of the screen its top edge goes up.
pub fn opening((top, bottom): (i32, i32), high: i32, (highest, lowest): (i32, i32)) -> Vec<(i32, i32)> {
    let raised = (lowest - high).max(highest).min(top);
    if top + high <= lowest || raised == top { return vec![(top, bottom), (top, top + high)]; }
    vec![(top, bottom), (top, lowest.max(bottom)), (raised, raised + high)]
}
/// And shuts by, the other way about, to where its strip was.
pub fn shutting((top, bottom): (i32, i32), strip: i32, strip_top: Option<i32>) -> Vec<(i32, i32)> {
    let to = strip_top.unwrap_or(top).max(top);
    vec![(top, bottom), (to, bottom.max(to + strip)), (to, to + strip)]
}
/// The next step of a note opening or shutting. Not while the window's borrowed, since each has messages of its own.
fn glide(it: &RefCell<NoteWindow>) {
    let Ok(mut w) = it.try_borrow_mut() else { return };
    let handle = w.handle;
    if w.wanted.is_some() && unsafe { IsZoomed(handle) }.as_bool() { drop(w); unsafe { let _ = ShowWindow(handle, SW_RESTORE); } return; }
    let r = place(handle);
    if let Some(open) = w.wanted.take() {
        let stops = if open {
            let room = room(handle);
            let stops = opening((r.top, r.bottom), w.open_height, (room.top, room.bottom + edge(handle)));
            if w.kept.collapsed && stops.last().unwrap().0 < r.top { w.strip_top.get_or_insert(r.top); }
            stops
        } else { shutting((r.top, r.bottom), w.strip_height(), w.strip_top.take()) };
        let mut moves = BOOL(1);
        unsafe { let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut moves as *mut _ as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)); }
        w.glide = Some(Glide { stops, began: std::time::Instant::now(), lasts: if moves.as_bool() { 0.18 } else { 0.0 } });
    }
    let Some(g) = &w.glide else { unsafe { let _ = KillTimer(Some(handle), GLIDE); } return };
    let done = if g.lasts > 0.0 { (g.began.elapsed().as_secs_f32() / g.lasts).min(1.0) } else { 1.0 };
    let (top, bottom) = Glide::at(&g.stops, done);
    drop(w);
    unsafe { let _ = SetWindowPos(handle, None, r.left, top, r.right - r.left, bottom - top, SWP_NOZORDER | SWP_NOACTIVATE); }
    if done < 1.0 { return; }
    let Ok(mut w) = it.try_borrow_mut() else { return };
    // (It may have been sent the other way meanwhile.)
    if w.wanted.is_none() { w.glide = None; unsafe { let _ = KillTimer(Some(handle), GLIDE); } }
    w.look_for_pointer();
    w.redraw();
}

/// The note's window a handle is of.
pub fn of(handle: HWND) -> Option<&'static RefCell<NoteWindow>> {
    let mut class = [0; 16];
    unsafe {
        let n = GetClassNameW(handle, &mut class) as usize;
        if class[..n] != *w!("GobyNote").as_wide() { return None; }
        (GetWindowLongPtrW(handle, GWLP_USERDATA) as *const RefCell<NoteWindow>).as_ref()
    }
}

extern "system" fn procedure(handle: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if message == FOCUS_ME { let _ = SetFocus(Some(handle)); return LRESULT(0); }
        finish_word(handle, message);
        rest_caret(handle, message);
        if only_shut(handle, message, l) { return LRESULT(0); }
        stack::hear(handle, message, w);
        let it = GetWindowLongPtrW(handle, GWLP_USERDATA) as *const RefCell<NoteWindow>;
        if !it.is_null() && message == WM_TIMER && w.0 == GLIDE { glide(&*it); return LRESULT(0); }
        // Windows drags the window from in here, and returns once it's let go.
        if !it.is_null() && message == WM_NCLBUTTONDOWN && w.0 == HTCAPTION as usize {
            let was = place(handle);
            if let Ok(mut it) = (*it).try_borrow_mut() { it.moving = true; }
            DefWindowProcW(handle, message, w, l);
            let now = place(handle);
            if let Ok(mut it) = (*it).try_borrow_mut() { it.put_down((was.left, was.top) != (now.left, now.top)); }
            return LRESULT(0);
        }
        // Busy: this came from inside another message (RichEdit capturing the mouse), and isn't one the view needs.
        let (mut done, mut ask) = (None, None);
        if !it.is_null() && let Ok(mut it) = (*it).try_borrow_mut() {
            match it.message(message, w, l) {
                Ok(out) => done = out,
                Err(e) => eprintln!("Goby: message {message:#x}: {e}"),
            }
            if !matches!(message, WM_PAINT | WM_ERASEBKGND | WM_NCHITTEST | WM_SETCURSOR | WM_GETOBJECT | WM_NCMOUSEMOVE | WM_DESTROY | WM_NCDESTROY | WM_CLOSE) { it.present(); it.count_pastes(); }
            let v = &mut it.view;
            let inner = v.editing().map(|c| (c.ask.take(), c.say.take())).unwrap_or_default();
            ask = v.ask.take().or(inner.0);
            let say = v.say.take().or(inner.1);
            if let (Some(text), Some(from)) = (&say, &it.access) {
                // (Nobody's listening if nothing ever asked for the window's elements.)
                let _ = UiaRaiseNotificationEvent(from, NotificationKind_Other, NotificationProcessing_MostRecent, &BSTR::from(text), &BSTR::from("Goby"));
            }
        }
        if message == WM_DPICHANGED { theme::take_place(handle, l); }
        while let Some(now) = ask {
            if let Err(e) = answer(&*it, now) { eprintln!("Goby: a menu: {e}"); }
            // (What was picked may ask something more.)
            ask = (*it).try_borrow_mut().ok().and_then(|mut w| w.view.ask.take());
        }
        if let Some(done) = done { return done; }
        DefWindowProcW(handle, message, w, l)
    }
}

/// Does what's waiting, then returns.
pub fn settle() {
    unsafe {
        let mut m = MSG::default();
        while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() { let _ = TranslateMessage(&m); DispatchMessageW(&m); }
    }
}
pub fn run() {
    unsafe {
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() { let _ = TranslateMessage(&m); DispatchMessageW(&m); }
    }
}
