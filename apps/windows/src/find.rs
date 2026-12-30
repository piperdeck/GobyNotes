//! Finding text in the note (Ctrl+F): what matches, and going from one match to the next.
//! shortcut: text in tables and checklists isn't looked at (nor is it on the Mac, in checklists); look there when someone misses it.
use crate::draw::*;
use crate::view::View;
use goby_core::editor::Input;
use goby_core::parse::Span;
use windows::core::Result;

/// What's looked for, where it is, and the match gone to last.
#[derive(Default)]
pub struct Found { pub text: String, pub all: Vec<Span>, pub at: Option<usize> }

/// A UTF-16 text without its capitals, as long as it was.
fn plain(text: &[u16]) -> Vec<u16> {
    char::decode_utf16(text.iter().copied()).flat_map(|c| match c {
        Ok(c) => {
            let mut low = c.to_lowercase();
            let c = match (low.next(), low.next()) { (Some(l), None) if l.len_utf16() == c.len_utf16() => l, _ => c };
            c.encode_utf16(&mut [0; 2]).to_vec()
        }
        Err(half) => vec![half.unpaired_surrogate()],
    }).collect()
}
/// Where `what` is in `text`, whatever its capitals; none overlap.
pub fn matches(text: &[u16], what: &str) -> Vec<Span> {
    let (text, what) = (plain(text), plain(&what.encode_utf16().collect::<Vec<_>>()));
    let (mut out, mut at) = (vec![], 0);
    if what.is_empty() { return out; }
    while at + what.len() <= text.len() {
        if text[at..].starts_with(&what) { out.push(Span { location: at, length: what.len() }); at += what.len(); } else { at += 1; }
    }
    out
}

impl View {
    /// Looks for `text`, from the selection on, and goes to the first match.
    pub fn find(&mut self, text: &str) -> Result<()> {
        self.leave_table()?;
        self.leave_checklist()?;
        let from = self.selected().location;
        self.found = Found { text: text.into(), all: matches(&self.ed.content.text, text), at: None };
        let next = self.found.all.iter().position(|m| m.location >= from).unwrap_or(0);
        if self.found.all.is_empty() { return Ok(()); }
        self.show_found(next)
    }
    /// Goes to the next match after the caret, or the one before it, round the note's end. False: there's none.
    pub fn find_next(&mut self, back: bool) -> Result<bool> {
        self.leave_table()?;
        self.leave_checklist()?;
        let all = &self.found.all;
        if all.is_empty() { return Ok(false); }
        let now = self.selected();
        let to = if back { all.iter().rposition(|m| m.location < now.location).unwrap_or(all.len() - 1) } else { all.iter().position(|m| m.location >= now.location + now.length.max(1) || (now.length == 0 && m.location == now.location)).unwrap_or(0) };
        self.show_found(to).map(|_| true)
    }
    fn show_found(&mut self, n: usize) -> Result<()> {
        let m = self.found.all[n];
        self.found.at = Some(n);
        self.act_at(Input::Reveal, vec![m])?;
        self.set_cursors(&[(m.location, m.location + m.length)])?;
        // Clear of the box it's typed in, and of the window's foot.
        let (b, y) = (self.bounds(), self.top(m.location).unwrap_or(0.0));
        if y < b.top + 70.0 || y > b.bottom - 40.0 { self.scroll_by(y - b.top - (b.bottom - b.top) / 3.0); }
        self.uncover(m.location);
        self.say = Some(format!("{}, {}", self.found_count(), String::from_utf16_lossy(&self.ed.content.text[self.line_around(m.location)])));
        Ok(())
    }
    fn line_around(&self, at: usize) -> std::ops::Range<usize> { let c = &self.ed.content; let k = c.line_of(at); c.content_start(k)..c.end(k) }
    /// “2 of 5”.
    pub fn found_count(&self) -> String {
        match (self.found.text.is_empty(), self.found.at) { (true, _) => String::new(), (_, Some(n)) => format!("{} of {}", n + 1, self.found.all.len()), _ => "Not found".into() }
    }
    pub fn stop_finding(&mut self) { self.found.all.clear(); self.found.at = None; }
    /// After the text changed.
    pub(crate) fn find_again(&mut self) {
        if self.found.all.is_empty() { return; }
        self.found.all = matches(&self.ed.content.text, &self.found.text);
        let now = self.selected();
        self.found.at = self.found.all.iter().position(|m| *m == now);
    }
    pub(crate) fn draw_found(&self, pen: &Pen) {
        if self.found.all.is_empty() { return; }
        let b = self.bounds();
        let (from, to) = (self.character(b.left, b.top), self.character(b.right, b.bottom));
        pen.points(true);
        for (n, m) in self.found.all.iter().enumerate().filter(|(_, m)| m.location + m.length >= from && m.location <= to) {
            if self.folds.iter().any(|f| m.location > f.0 && m.location < f.1) { continue; }
            for r in self.boxes(m.location, m.location + m.length) {
                pen.round(r, 3.0, (0xFF9500, if self.found.at == Some(n) { 0.55 } else { 0.25 }));
            }
        }
        pen.points(false);
    }
    /// Scrolls down by so many points, but not past the end: RichEdit would, and in a note that all fits, wouldn't scroll back.
    pub fn scroll_by(&self, by: f32) {
        use windows::Win32::UI::Controls::RichEdit::*;
        let mut to = windows::Win32::Foundation::POINT::default();
        self.send(EM_GETSCROLLPOS, 0, &mut to as *mut _ as isize);
        let (b, all) = (self.bounds(), self.height().max(self.scrolled().1));
        let most = ((all - (b.bottom - b.top)) * self.scale).ceil() as i32;
        to.y = (to.y + (by * self.scale).round() as i32).min(most).max(0);
        self.send(EM_SETSCROLLPOS, 0, &to as *const _ as isize);
    }
    /// The highlight around a place, if it's in one: all of it, and its color.
    pub fn highlight_at(&self, at: usize) -> Option<(Span, String)> {
        self.ed.content.marks.iter().filter_map(|(kind, all)| Some((kind.strip_prefix("highlight-")?, all)))
            .find_map(|(color, all)| all.iter().find(|s| s.location <= at && at < s.location + s.length).map(|s| (*s, color.to_string())))
    }
    /// The one the caret's in, in a cell too.
    pub fn highlight_here(&self) -> Option<(Span, String)> { match self.inner() { Some(v) => v.highlight_here(), None => self.highlight_at(self.ends().1) } }
    /// Gives all of the highlight at `at` another color, or takes it off, leaving the selection.
    pub fn rehighlight(&mut self, at: usize, color: Option<&str>) -> Result<()> {
        if self.inner().is_some() {
            // (A cell's or a checklist's change is its table's or its note's: through the selection, put back after.)
            let Some(((whole, _), was)) = self.inner().and_then(|v| Some((v.highlight_at(at)?, v.ends()))) else { return Ok(()) };
            self.select_inside(whole.location, whole.location + whole.length)?;
            self.act(Input::SetHighlight(color.map(String::from)))?;
            return self.select_inside(was.0, was.1);
        }
        let Some((whole, _)) = self.highlight_at(at) else { return Ok(()) };
        let was: Vec<_> = self.spans().iter().map(|s| (s.location, s.location + s.length)).collect();
        self.act_at(Input::SetHighlight(color.map(String::from)), vec![whole])?;
        self.set_cursors(&was)
    }
}
