//! A note's window: no frame of Windows', but still its shadow, resizing and snapping.
use crate::draw::*;
use crate::cells::TableAct;
use crate::clip;
use crate::field::Field;
use crate::host::FOCUS_ME;
use crate::view::{MARGIN, Mods, View};
use goby_core::editor::ffi::Bound;
use goby_core::editor::{ChecklistOp, Editor, Input, Settings};
use std::cell::RefCell;
use std::rc::Rc;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
use windows::Win32::UI::Accessibility::*;
use windows::Win32::System::Diagnostics::Debug::MessageBeep;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::Ime::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

const BAR: f32 = 30.0;
const BLINK: usize = 0x60B1;

/// shortcut: the defaults, until there are settings.
pub fn settings() -> Settings {
    let mut zone = TIME_ZONE_INFORMATION::default();
    // 2: it's summer time.
    let extra = if unsafe { GetTimeZoneInformation(&mut zone) } == 2 { zone.DaylightBias } else { zone.StandardBias };
    Settings { utc_offset_minutes: -(zone.Bias + extra), auto_checklist_widgets: true, ..Default::default() }
}

/// What the box at the top of the note asks for.
#[derive(Clone, Copy, PartialEq)]
enum Question { Link, Size { columns: bool, first: usize, last: usize } }
impl Question {
    fn text(&self) -> &'static str {
        match self {
            Question::Link => "Link address (Enter to insert, Esc to cancel)",
            Question::Size { columns: true, .. } => "Maximum width (Enter to set, Esc to cancel)",
            Question::Size { .. } => "Maximum height (Enter to set, Esc to cancel)",
        }
    }
}

/// What's done once the window isn't busy with a message, since a menu runs messages of its own.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Ask {
    /// The right-click menu, at a place on the screen.
    Menu(i32, i32),
    /// The menu of the Done section whose header line starts there.
    Done(usize),
    /// The menu of the checklist widget there, and its Done's.
    Checklist(usize),
    ChecklistDone(usize),
}

#[derive(Clone, PartialEq, Debug)]
enum Command { Table(TableAct), None, Undo, Redo, Cut, Copy, Paste, SelectAll, MakeChecklist, Checklist(usize, Input), Uncheck(usize), Delete(usize) }

/// Before anything else on the thread.
pub fn start() -> Result<Rc<Gfx>> {
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    Ok(Rc::new(Gfx::new()?))
}

/// The app's icon, at the size for a window or (`small`) the one for the taskbar's corner. The checks have none.
pub fn icon(small: bool) -> HICON {
    let (w, h) = if small { (SM_CXSMICON, SM_CYSMICON) } else { (SM_CXICON, SM_CYICON) };
    unsafe { GetModuleHandleW(None).and_then(|m| LoadImageW(Some(m.into()), PCWSTR(1 as _), IMAGE_ICON, GetSystemMetrics(w), GetSystemMetrics(h), LR_SHARED)).map_or(HICON::default(), |i| HICON(i.0)) }
}

pub fn is_dark() -> bool {
    let (mut light, mut size) = (1u32, 4u32);
    unsafe { let _ = RegGetValueW(HKEY_CURRENT_USER, w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"), w!("AppsUseLightTheme"), RRF_RT_REG_DWORD, None, Some(&mut light as *mut _ as _), Some(&mut size)); }
    light == 0
}

/// The note's own paper and size.
pub fn look(ed: &Editor, dark: bool) -> Look {
    let note = ed.content.to_note();
    Look::new(note.get("color").and_then(|v| v.as_str()).unwrap_or(""), note.get("fontSize").and_then(|v| v.as_f64()).unwrap_or(14.0) as f32, dark)
}

/// The text's place in a window this big.
pub fn text_area(width: i32, height: i32, scale: f32) -> RECT {
    let p = |v: f32| (v * scale).round() as i32;
    RECT { left: p(MARGIN), top: p(BAR + 4.0), right: (width - p(14.0)).max(p(MARGIN) + 40), bottom: height.max(p(BAR + 4.0) + 20) }
}

/// The paper, the bar and the text.
pub fn draw(view: &mut View, to: &ID2D1RenderTarget, scale: f32, width: i32) -> Result<()> {
    unsafe {
        to.BeginDraw();
        to.SetTransform(&windows_numerics::Matrix3x2::identity());
        to.Clear(Some(&color(view.look.paper, 1.0)));
        let done = view.draw(to);
        let pen = Pen::new(to, scale)?;
        pen.points(true);
        let x = width as f32 / scale - 20.0;
        for s in [1.0, -1.0] { pen.line(&[(x - 5.0, 15.0 - 5.0 * s), (x + 5.0, 15.0 + 5.0 * s)], view.look.ink(), 1.0); }
        pen.points(false);
        to.EndDraw(None, None)?;
        done
    }
}

pub struct NoteWindow { pub view: View, pub handle: HWND, gfx: Rc<Gfx>, scale: f32, target: Option<ID2D1HwndRenderTarget>, high: Option<u16>, access: Option<IRawElementProviderSimple>,
    /// The box a link's address is typed in (Ctrl+K), or a table's size, and which.
    link: Option<Field>,
    question: Question,
    /// The last double-click, to tell a triple-click by: when and where.
    double: Option<(u32, i32, i32)>,
    fixed_theme: bool,
    /// Done as it closes.
    pub closing: Option<Box<dyn FnOnce()>> }

pub fn held(key: VIRTUAL_KEY) -> bool { unsafe { GetKeyState(key.0 as i32) < 0 } }

impl NoteWindow {
    /// `dark`: always, or never (none: as Windows is).
    pub fn open(ed: Editor, bound: Option<Bound>, gfx: Rc<Gfx>, dark: Option<bool>, size: (f32, f32)) -> Result<&'static RefCell<NoteWindow>> {
        unsafe {
            let module = GetModuleHandleW(None)?;
            let class = WNDCLASSW { lpfnWndProc: Some(procedure), hInstance: module.into(), lpszClassName: w!("GobyNote"), style: CS_DBLCLKS, hIcon: icon(false), ..Default::default() };
            RegisterClassW(&class);
            let handle = CreateWindowExW(WINDOW_EX_STYLE(0), w!("GobyNote"), w!("Goby"), WS_OVERLAPPEDWINDOW, CW_USEDEFAULT, CW_USEDEFAULT, 460, 640, None, None, Some(module.into()), None)?;
            let scale = GetDpiForWindow(handle) as f32 / 96.0;
            let look = look(&ed, dark.unwrap_or_else(is_dark));
            let view = View::new(ed, bound, gfx.clone(), look, scale, handle, text_area(460, 640, scale))?;
            // shortcut: never freed; the window lives as long as the app, or a check.
            let it: &'static RefCell<NoteWindow> = Box::leak(Box::new(RefCell::new(NoteWindow { view, handle, gfx, scale, target: None, high: None, access: None, link: None, question: Question::Link, double: None, fixed_theme: dark.is_some(), closing: None })));
            SetWindowLongPtrW(handle, GWLP_USERDATA, it as *const _ as isize);
            it.borrow().frame();
            SetWindowPos(handle, None, 0, 0, (size.0 * scale) as i32, (size.1 * scale) as i32, SWP_NOMOVE | SWP_NOZORDER | SWP_FRAMECHANGED)?;
            let _ = ShowWindow(handle, SW_SHOW);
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
    fn redraw(&self) { unsafe { let _ = InvalidateRect(Some(self.handle), None, false); } }

    pub fn paint(&mut self) -> Result<()> {
        let (w, h) = self.size();
        if w == 0 || h == 0 { return Ok(()); }
        if self.target.is_none() {
            let how = D2D1_RENDER_TARGET_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE }, dpiX: 96.0, dpiY: 96.0, ..Default::default() };
            let on = D2D1_HWND_RENDER_TARGET_PROPERTIES { hwnd: self.handle, pixelSize: D2D_SIZE_U { width: w as u32, height: h as u32 }, presentOptions: D2D1_PRESENT_OPTIONS_IMMEDIATELY };
            self.target = Some(unsafe { self.gfx.d2d.CreateHwndRenderTarget(&how, &on)? });
        }
        let to = self.target.clone().unwrap();
        let done = self.show(&to, w);
        // The graphics card went away (a sleep, a driver's update): another is made next time.
        if done.is_err() { self.target = None; }
        done
    }

    fn show(&mut self, to: &ID2D1RenderTarget, w: i32) -> Result<()> {
        draw(&mut self.view, to, self.scale, w)?;
        let Some(link) = &self.link else { return Ok(()) };
        let (r, l) = (self.link_box(), self.view.look);
        unsafe { to.BeginDraw(); }
        let pen = Pen::new(to, self.scale)?;
        pen.points(true);
        pen.round(r, 7.0, (mix(l.paper, if l.dark { 0 } else { 0xFFFFFF }, 130), 1.0));
        pen.ring(r, 7.0, (l.answer(), 1.0), 1.5);
        pen.text(&self.gfx.line(self.question.text(), w!("Segoe UI"), 11.5, 400, r.right - r.left - 20.0)?, r.left + 10.0, r.top + 6.0, l.ink());
        pen.points(false);
        let done = link.draw(to);
        if let Some((x, y, h)) = link.caret() { pen.fill(rect(x as f32, y as f32, x as f32 + self.scale, (y + h) as f32), l.ink()); }
        unsafe { to.EndDraw(None, None)?; }
        done
    }
    fn link_box(&self) -> D2D_RECT_F { rect(10.0, BAR, self.size().0 as f32 / self.scale - 10.0, BAR + 54.0) }
    fn link_area(&self) -> RECT {
        let (r, p) = (self.link_box(), |v: f32| (v * self.scale).round() as i32);
        RECT { left: p(r.left + 10.0), top: p(r.top + 26.0), right: p(r.right - 10.0), bottom: p(r.bottom - 4.0) }
    }
    /// shortcut: an address only, its title the address, until links' titles and icons are fetched (decision 18).
    fn ask(&mut self, question: Question, now: &str) -> Result<()> {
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
    fn end_link(&mut self, insert: bool) -> Result<()> {
        let Some(mut field) = self.link.take() else { return Ok(()) };
        let url = field.text().trim().to_string();
        field.focus(false);
        self.view.focus_all(true)?;
        if !insert || url.is_empty() { return Ok(()); }
        if let Question::Size { columns, first, last } = self.question {
            return match url.parse::<u32>() { Ok(size) => self.view.set_most(columns, first, last, size as f64), Err(_) => { unsafe { let _ = MessageBeep(MB_OK); } Ok(()) } };
        }
        let json = [("url", &url), ("title", &url)].into_iter().map(|(k, v)| (k.to_string(), v.as_str().into())).collect();
        self.view.act(Input::InsertObject { list: "links".into(), json })
    }

    fn resized(&mut self) -> Result<()> {
        let (w, h) = self.size();
        if let Some(t) = &self.target { unsafe { if t.Resize(&D2D_SIZE_U { width: w as u32, height: h as u32 }).is_err() { self.target = None; } } }
        self.view.place(text_area(w, h, self.scale))?;
        if let Some(link) = &self.link { link.place(self.link_area())?; }
        self.redraw();
        Ok(())
    }

    fn paste(&mut self, plain: bool) -> Result<()> { let (note, text) = clip::get(self.handle); self.view.paste(note.as_deref(), text, plain) }
    /// False: nothing's selected.
    fn copy(&self, plain: bool) -> Result<bool> {
        let Some(c) = self.view.copied() else { return Ok(false) };
        let note = (!plain && !c.note.is_empty()).then(|| serde_json::Value::Object(c.note).to_string());
        clip::put(self.handle, note.as_deref(), if plain { &c.plain } else { &c.markdown })?;
        Ok(true)
    }
    fn cut(&mut self) -> Result<()> { if self.view.answer_chosen.is_none() && self.copy(false)? { self.view.act(Input::DeleteSelection)?; } Ok(()) }

    /// A menu's rows: what each says, what it does, whether it can and whether it's ticked. (`None` does nothing: a line.)
    fn rows(&self, ask: Ask) -> Vec<(&'static str, Command, bool, bool)> {
        let v = &self.view;
        let line = ("", Command::None, true, false);
        let checklist = |at: usize| {
            let on = v.has_done(at);
            vec![("Done Section", Command::Checklist(at, Input::Checklist { at, op: ChecklistOp::SetDone { on: !on } }), true, on), line.clone(),
                ("Dissolve Checklist Widget", Command::Checklist(at, Input::DissolveChecklist { at }), true, false)]
        };
        let done = |at: usize| vec![("Uncheck All Items", Command::Checklist(at, Input::Checklist { at, op: ChecklistOp::UncheckDone }), true, false),
            ("Delete Checked Items", Command::Checklist(at, Input::Checklist { at, op: ChecklistOp::DeleteDone }), true, false)];
        match ask {
            Ask::Menu(..) => {}
            Ask::Done(at) => return vec![("Uncheck All Items", Command::Uncheck(at), true, false), ("Delete Checked Items", Command::Delete(at), true, false)],
            Ask::Checklist(at) => return checklist(at),
            Ask::ChecklistDone(at) => return done(at),
        }
        let (table, only) = v.table_menu();
        let table = table.into_iter().map(|row| match row { Some((name, act, can, ticked)) => (name, Command::Table(act), can, ticked), None => ("", Command::None, true, false) });
        if only { return table.collect(); }
        let selected = v.copied().is_some();
        let mut rows = vec![
            ("Undo\tCtrl+Z", Command::Undo, v.ed.can_undo(), false), ("Redo\tCtrl+Y", Command::Redo, v.ed.can_redo(), false), ("", Command::None, true, false),
            ("Cut\tCtrl+X", Command::Cut, selected && v.answer_chosen.is_none(), false), ("Copy\tCtrl+C", Command::Copy, selected, false), ("Paste\tCtrl+V", Command::Paste, clip::has(), false), ("", Command::None, true, false),
            ("Select All\tCtrl+A", Command::SelectAll, true, false), line.clone(),
        ];
        // (The keyboard's way to a checklist's buttons.)
        match v.inside() {
            Some(at) => { if v.done_count(at) > 0 { rows.extend(done(at)); } rows.extend(checklist(at)); }
            None => rows.push(("Make Checklist Widget", Command::MakeChecklist, v.can_make_checklist(), false)),
        }
        if table.len() > 0 { rows.push(("", Command::None, true, false)); rows.extend(table); }
        rows
    }
    fn command(&mut self, command: Command) -> Result<()> {
        match command {
            Command::None => {}
            Command::Table(TableAct::Size { columns, first, last, now }) => self.ask(Question::Size { columns, first, last }, &now.to_string())?,
            Command::Table(act) => self.view.table_act(act)?,
            Command::Undo => self.view.undo()?,
            Command::Redo => self.view.redo()?,
            Command::Cut => self.cut()?,
            Command::Copy => { self.copy(false)?; }
            Command::Paste => self.paste(false)?,
            Command::SelectAll => { self.view.key(VK_A, &Mods { ctrl: true, ..Default::default() })?; }
            Command::MakeChecklist => self.view.act(Input::MakeChecklist)?,
            Command::Checklist(at, input) => self.view.act_on_checklist(at, input)?,
            Command::Uncheck(at) => self.view.act(Input::UncheckDone { at })?,
            Command::Delete(at) => self.view.act(Input::DeleteDone { at })?,
        }
        self.redraw();
        Ok(())
    }
    /// Where a menu goes, on the screen.
    fn menu_place(&self, ask: Ask) -> POINT {
        let mut at = match ask {
            Ask::Menu(x, y) if (x, y) != (-1, -1) => return POINT { x, y },
            // From the keyboard: under the caret.
            Ask::Menu(..) => { let (x, y, h) = self.view.caret_place(); POINT { x, y: y + h } }
            Ask::Checklist(at) | Ask::ChecklistDone(at) => self.view.checklist_parts(at).map(|p| if ask == Ask::Checklist(at) { p.dots } else { p.header.map_or(p.dots, |h| h.1) })
                .map_or(POINT::default(), |r| POINT { x: (r.left * self.scale) as i32, y: ((r.bottom + 2.0) * self.scale) as i32 }),
            Ask::Done(at) => self.view.dots(self.view.ed.content.line_of(at)).map_or(POINT::default(), |r| POINT { x: (r.left * self.scale) as i32, y: ((r.bottom + 2.0) * self.scale) as i32 }),
        };
        unsafe { let _ = ClientToScreen(self.handle, &mut at); }
        at
    }

    /// Some: Windows needn't do anything more with it.
    fn message(&mut self, message: u32, w: WPARAM, l: LPARAM) -> Result<Option<LRESULT>> {
        let at = || ((l.0 & 0xFFFF) as i16 as i32, (l.0 >> 16 & 0xFFFF) as i16 as i32);
        const DONE: Option<LRESULT> = Some(LRESULT(0));
        Ok(match message {
            WM_PAINT => {
                self.paint()?;
                unsafe { let _ = ValidateRect(Some(self.handle), None); }
                DONE
            }
            WM_ERASEBKGND => Some(LRESULT(1)),
            WM_SIZE => { self.resized()?; DONE }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                let m = mods();
                let key = VIRTUAL_KEY(w.0 as u16);
                if let Some(accent) = waiting(self.handle, key, &m) {
                    match &self.link { Some(link) => { link.send(WM_CHAR, accent as usize, 0); } None => self.view.typed(&String::from_utf16_lossy(&[accent]))? }
                }
                if let Some(link) = &self.link {
                    match key { VK_RETURN => self.end_link(true)?, VK_ESCAPE => self.end_link(false)?, _ if m.alt => return Ok(None), _ => { link.send(message, w.0, l.0); } }
                    self.redraw();
                    return Ok(DONE);
                }
                match (key, m.ctrl, m.shift, m.alt) {
                    (VK_W, true, false, false) => unsafe { PostMessageW(Some(self.handle), WM_CLOSE, WPARAM(0), LPARAM(0))?; }
                    (VK_C, true, plain, false) => if !self.copy(plain)? { unsafe { let _ = MessageBeep(MB_OK); } }
                    (VK_X, true, false, false) => self.cut()?,
                    (VK_V, true, plain, false) => self.paste(plain)?,
                    (VK_K, true, false, false) => self.ask(Question::Link, "")?,
                    _ => if !self.view.key(key, &m)? { return Ok(None); }
                }
                self.redraw();
                DONE
            }
            WM_CHAR => {
                let c = w.0 as u16;
                if let Some(link) = &self.link { if !matches!(c, 13 | 27) { link.send(message, w.0, l.0); self.redraw(); } return Ok(DONE); }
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
                self.redraw();
                (how == S_OK).then_some(out)
            }
            WM_IME_STARTCOMPOSITION..=WM_IME_KEYLAST | WM_IME_SETCONTEXT..=WM_IME_KEYUP => { let out = self.view.message(message, w, l)?; self.redraw(); out }
            WM_SETFOCUS | WM_KILLFOCUS => {
                let on = message == WM_SETFOCUS;
                match &mut self.link { Some(link) => link.focus(on), None => self.view.focus_all(on)? }
                unsafe { if on { SetTimer(Some(self.handle), BLINK, GetCaretBlinkTime(), None); } else { let _ = KillTimer(Some(self.handle), BLINK); } }
                self.redraw();
                DONE
            }
            WM_TIMER if w.0 == BLINK => { self.view.lit = !self.view.lit; if let Some(link) = &mut self.link { link.lit = self.view.lit; } self.redraw(); DONE }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                let (px, py) = at();
                let (x, y) = (px as f32 / self.scale, py as f32 / self.scale);
                if self.link.is_some() {
                    let r = self.link_box();
                    if x >= r.left && x < r.right && y >= r.top && y < r.bottom { self.link.as_ref().unwrap().send(message, w.0, l.0); self.redraw(); return Ok(DONE); }
                    self.end_link(false)?;
                }
                if y < BAR { if x > self.size().0 as f32 / self.scale - 40.0 { unsafe { PostMessageW(Some(self.handle), WM_CLOSE, WPARAM(0), LPARAM(0))?; } } return Ok(DONE); }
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
                if let Some(link) = &self.link { link.send(message, w.0, l.0); self.redraw(); return Ok(DONE); }
                self.view.up(x as f32 / self.scale, y as f32 / self.scale, &mods())?;
                unsafe { let _ = ReleaseCapture(); }
                self.redraw();
                DONE
            }
            WM_MOUSEMOVE => {
                let (x, y) = at();
                match &self.link { Some(link) => { link.send(message, w.0, l.0); } None => self.view.moved(x as f32 / self.scale, y as f32 / self.scale, &mods())? }
                self.redraw();
                DONE
            }
            // The caret goes where it's clicked, unless that's in what's selected.
            WM_RBUTTONDOWN => {
                let (x, y) = at();
                let (x, y) = (x as f32 / self.scale, y as f32 / self.scale);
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
            WM_MOUSEWHEEL | WM_TIMER | WM_CAPTURECHANGED => { self.view.send(message, w.0, l.0); self.redraw(); DONE }
            WM_SETCURSOR if l.0 & 0xFFFF == HTCLIENT as isize => {
                let mut p = POINT::default();
                unsafe {
                    GetCursorPos(&mut p)?;
                    let _ = ScreenToClient(self.handle, &mut p);
                    let (x, y) = (p.x as f32 / self.scale, p.y as f32 / self.scale);
                    SetCursor(LoadCursorW(None, if y < BAR { IDC_ARROW } else { self.view.table_cursor(x, y).unwrap_or(if self.view.is_text(x, y) { IDC_IBEAM } else { IDC_ARROW }) }).ok());
                }
                Some(LRESULT(1))
            }
            WM_SETTINGCHANGE if !self.fixed_theme => {
                let now = Look::new(self.view.ed.content.to_note().get("color").and_then(|v| v.as_str()).unwrap_or(""), self.view.look.size, is_dark());
                if now != self.view.look { self.view.paint_with(now)?; self.frame(); self.redraw(); }
                None
            }
            // The whole window is ours but for the borders that resize it, which Windows keeps outside what shows.
            WM_NCCALCSIZE if w.0 != 0 => unsafe {
                let r = l.0 as *mut RECT;
                let top = (*r).top;
                DefWindowProcW(self.handle, message, w, l);
                (*r).top = top + if IsZoomed(self.handle).as_bool() { GetSystemMetricsForDpi(SM_CYSIZEFRAME, GetDpiForWindow(self.handle)) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, GetDpiForWindow(self.handle)) } else { 0 };
                DONE
            },
            WM_NCHITTEST => unsafe {
                let found = DefWindowProcW(self.handle, message, w, l);
                if found.0 != HTCLIENT as isize { return Ok(Some(found)); }
                let (x, y) = at();
                let mut p = POINT { x, y };
                let _ = ScreenToClient(self.handle, &mut p);
                let (x, y) = (p.x as f32 / self.scale, p.y as f32 / self.scale);
                Some(LRESULT(if y < 5.0 && !IsZoomed(self.handle).as_bool() { HTTOP } else if y < BAR && x < self.size().0 as f32 / self.scale - 40.0 { HTCAPTION } else { HTCLIENT } as isize))
            },
            WM_GETOBJECT if l.0 as i32 == UiaRootObjectId => {
                if let Some(link) = &self.link { return Ok(Some(unsafe { UiaReturnRawElementProvider(self.handle, w, l, &link.root(self.handle)?) })); }
                if self.access.is_none() { self.access = Some(self.view.automation()?); }
                Some(unsafe { UiaReturnRawElementProvider(self.handle, w, l, self.access.as_ref()) })
            }
            WM_DESTROY => { if let Some(f) = self.closing.take() { f(); } DONE }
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

fn answer(it: &RefCell<NoteWindow>, ask: Ask) -> Result<()> {
    let (rows, at, handle) = { let w = it.borrow(); (w.rows(ask), w.menu_place(ask), w.handle) };
    let picked = unsafe {
        let menu = CreatePopupMenu()?;
        for (n, (name, command, can, ticked)) in rows.iter().enumerate() {
            let how = if *can { MF_ENABLED } else { MF_GRAYED } | if *ticked { MF_CHECKED } else { MF_UNCHECKED };
            match command {
                Command::None => AppendMenuW(menu, MF_SEPARATOR, 0, None)?,
                _ => AppendMenuW(menu, how, n + 1, &HSTRING::from(*name))?,
            }
        }
        let picked = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, at.x, at.y, None, handle, None).0 as usize;
        DestroyMenu(menu)?;
        picked
    };
    if picked > 0 { it.borrow_mut().command(rows[picked - 1].1.clone())?; }
    Ok(())
}

extern "system" fn procedure(handle: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if message == FOCUS_ME { let _ = SetFocus(Some(handle)); return LRESULT(0); }
        finish_word(handle, message);
        let it = GetWindowLongPtrW(handle, GWLP_USERDATA) as *const RefCell<NoteWindow>;
        // Busy: this came from inside another message (RichEdit capturing the mouse), and isn't one the view needs.
        let (mut done, mut ask) = (None, None);
        if !it.is_null() && let Ok(mut it) = (*it).try_borrow_mut() {
            match it.message(message, w, l) {
                Ok(out) => done = out,
                Err(e) => eprintln!("Goby: message {message:#x}: {e}"),
            }
            let v = &mut it.view;
            let inner = v.editing().map(|c| (c.ask.take(), c.say.take())).unwrap_or_default();
            ask = v.ask.take().or(inner.0);
            let say = v.say.take().or(inner.1);
            if let (Some(text), Some(from)) = (&say, &it.access) {
                // (Nobody's listening if nothing ever asked for the window's elements.)
                let _ = UiaRaiseNotificationEvent(from, NotificationKind_Other, NotificationProcessing_MostRecent, &BSTR::from(text), &BSTR::from("Goby"));
            }
        }
        if let Some(ask) = ask && let Err(e) = answer(&*it, ask) { eprintln!("Goby: a menu: {e}"); }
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
