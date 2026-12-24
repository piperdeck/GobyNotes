//! The list under the caret: widgets, stamps, tags, and math's operations and variables, for what's typed there.
use crate::draw::*;
use crate::view::View;
use goby_core::editor::operations;
use goby_core::editor::CompletionKind;
use goby_core::editor::Input;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::System::Diagnostics::Debug::MessageBeep;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::MB_OK;
use windows::core::Result;

const ROW: f32 = 24.0;
const MOST: usize = 8;

#[derive(Default)]
pub struct List {
    /// What each row says, and the name choosing it sends.
    pub rows: Vec<(String, String)>,
    pub at: usize,
    /// What it was put away for, with Escape: it stays away until something else is typed.
    dismissed: Option<(usize, String)>,
    /// Opened with Ctrl+. for math's operations: what's typed narrows it down, and stays out of the note.
    pub picking: Option<String>,
}

impl View {
    pub fn close_list(&mut self) { self.list.rows.clear(); self.list.picking = None; }

    fn completion_key(&self) -> Option<(usize, String)> {
        let c = self.ed.completion(self.ends().1)?;
        // Math's stay away while the word's typed on.
        let word = matches!(c.kind, CompletionKind::Operations | CompletionKind::Variables);
        Some((c.range.location, if word { c.kind.name().into() } else { c.query }))
    }

    pub(crate) fn update_list(&mut self) {
        let was = self.list.rows.get(self.list.at).cloned();
        let rows = self.listed();
        self.list.rows = rows;
        self.list.at = 0;
        if self.list.rows.first() != was.as_ref() { self.say_row(); }
    }
    fn listed(&mut self) -> Vec<(String, String)> {
        let operations = |query: &str| operations(query).into_iter().map(|(put, name)| (format!("{put}   {name}"), name.to_string())).collect();
        if let Some(filter) = &self.list.picking { return operations(filter); }
        if self.cell.is_some() || self.inside.is_some() || !self.rows.is_empty() || !self.extra.is_empty() || self.selected().length > 0 { return vec![]; }
        let at = self.ends().1;
        let Some(c) = self.ed.completion(at) else { return vec![] };
        if self.list.dismissed.is_some() && self.list.dismissed == self.completion_key() { return vec![]; }
        self.list.dismissed = None;
        match c.kind {
            CompletionKind::Operations => operations(&c.query),
            CompletionKind::Variables => self.ed.variables(at).into_iter().map(|(name, value)| (format!("{name}   = {value}"), name)).collect(),
            CompletionKind::Tags => {
                // Making a new one named what's typed, then this note's tags that start with it.
                let query = c.query.to_lowercase();
                let tags: Vec<String> = self.ed.tag_names().into_iter().filter(|t| t.to_lowercase().starts_with(&query)).collect();
                let new = !tags.iter().any(|t| t.to_lowercase() == query) && c.query.chars().any(char::is_alphabetic);
                new.then(|| (format!("Create “{}”", c.query), c.query.clone())).into_iter().chain(tags.into_iter().map(|t| (format!("#{t}"), t))).collect()
            }
            kind => self.ed.macros(&c.query, kind == CompletionKind::Stamps).into_iter().map(|(offered, name)| (format!(";{offered}"), name)).collect(),
        }
    }
    fn say_row(&mut self) {
        if let Some((row, _)) = self.list.rows.get(self.list.at) { self.say = Some(format!("{row}, {} of {}", self.list.at + 1, self.list.rows.len())); }
    }

    /// Ctrl+.: math's operations, to put one in place of what's selected.
    pub(crate) fn pick_operation(&mut self) {
        if !self.extra.is_empty() || !self.ed.takes_operation(self.selected()) { unsafe { let _ = MessageBeep(MB_OK); } return; }
        self.list.picking = Some(String::new());
        self.update_list();
    }
    /// Narrows the list of operations. False when the text is the note's instead: names start with a letter.
    pub(crate) fn narrow(&mut self, text: Option<&str>) -> bool {
        let Some(filter) = &self.list.picking else { return false };
        let next = match text {
            Some(t) if t.starts_with(char::is_alphabetic) || (!filter.is_empty() && t.starts_with(|c: char| c.is_ascii_digit() || c == ' ')) => format!("{filter}{t}"),
            None if !filter.is_empty() => { let mut f = filter.clone(); f.pop(); f }
            _ => { self.close_list(); return false; }
        };
        if operations(&next).is_empty() { unsafe { let _ = MessageBeep(MB_OK); } return true; }
        self.list.picking = Some(next);
        self.update_list();
        true
    }

    /// While it's up, it takes the arrows, Return, Tab and Escape.
    pub(crate) fn list_key(&mut self, key: VIRTUAL_KEY) -> Result<bool> {
        let n = self.list.rows.len();
        if n == 0 { return Ok(false); }
        match key {
            VK_UP | VK_DOWN => { self.list.at = (self.list.at + if key == VK_DOWN { 1 } else { n - 1 }) % n; self.say_row(); }
            VK_RETURN | VK_TAB => self.choose(self.list.at)?,
            VK_ESCAPE => { self.list.dismissed = if self.list.picking.is_none() { self.completion_key() } else { None }; self.close_list(); }
            _ => return Ok(false),
        }
        Ok(true)
    }
    pub(crate) fn choose(&mut self, row: usize) -> Result<()> {
        let Some((_, name)) = self.list.rows.get(row).cloned() else { return Ok(()) };
        let picked = self.list.picking.is_some();
        self.close_list();
        self.act(if picked { Input::InsertOperation { name } } else { Input::Complete { name } })
    }

    /// Where it's drawn in `frame`, and the first row that shows.
    fn list_place(&self, frame: D2D_RECT_F) -> Option<(D2D_RECT_F, usize)> {
        let n = self.list.rows.len();
        if n == 0 { return None; }
        let (x, y, h) = self.shared.caret.get();
        let (x, y, h) = (x as f32 / self.scale, y as f32 / self.scale, h as f32 / self.scale);
        let widest = self.list.rows.iter().filter_map(|(t, _)| Some(measure(&self.gfx.line(t, windows::core::w!("Segoe UI"), 13.0, 400, 1e4).ok()?).0)).fold(0.0, f32::max);
        let (w, tall) = ((widest + 24.0).clamp(180.0, (frame.right - frame.left).max(180.0)), n.min(MOST) as f32 * ROW + 8.0);
        let left = x.min(frame.right - w).max(frame.left);
        let below = y + h + 4.0;
        let top = if below + tall > frame.bottom && y - tall - 4.0 >= 0.0 { y - tall - 4.0 } else { below };
        Some((rect(left, top, left + w, top + tall), (self.list.at + 1).saturating_sub(MOST)))
    }
    /// The row at a point.
    pub(crate) fn list_hit(&self, frame: D2D_RECT_F, x: f32, y: f32) -> Option<usize> {
        let (r, first) = self.list_place(frame)?;
        if x < r.left || x >= r.right || y < r.top || y >= r.bottom { return None; }
        Some((first + ((y - r.top - 4.0) / ROW).max(0.0) as usize).min(self.list.rows.len() - 1))
    }
    pub(crate) fn draw_list(&self, pen: &Pen, frame: D2D_RECT_F) -> Result<()> {
        let Some((r, first)) = self.list_place(frame) else { return Ok(()) };
        let l = self.look;
        pen.round(rect(r.left - 1.0, r.top, r.right + 1.0, r.bottom + 2.0), 8.0, (0, 0.15));
        pen.round(r, 7.0, (mix(l.paper, if l.dark { 0 } else { 0xFFFFFF }, 130), 1.0));
        pen.ring(r, 7.0, (l.faint(), 0.5), 1.0);
        for (k, (text, _)) in self.list.rows.iter().enumerate().skip(first).take(MOST) {
            let top = r.top + 4.0 + (k - first) as f32 * ROW;
            if k == self.list.at { pen.round(rect(r.left + 4.0, top, r.right - 4.0, top + ROW), 4.0, (l.selected(), 1.0)); }
            let t = self.gfx.line(text, windows::core::w!("Segoe UI"), 13.0, 400, r.right - r.left - 20.0)?;
            pen.text(&t, r.left + 10.0, top + (ROW - measure(&t).1) / 2.0, l.ink());
        }
        Ok(())
    }
}
