//! Sticky headings (specs/features/headings.md): the headings that what's at the note's top is under stay there, one
//! under another, over what scrolls beneath.
use crate::draw::*;
use crate::table::Text;
use crate::view::{MARGIN, View};
use goby_core::editor::Cell as Held;
use goby_core::parse::Span;
use windows::core::*;

/// Room above and below a stuck heading.
const PAD: f32 = 3.0;

pub struct Stuck { pub line: usize, level: usize, pub top: f32, pub height: f32, text: Text }

impl View {
    /// The headings stuck at the note's top, outermost first.
    pub fn stuck(&self) -> Vec<Stuck> {
        if self.is_cell || self.is_list || !self.look.sticks { return vec![]; }
        let (c, b) = (&self.ed.content, self.bounds());
        let first = c.line_of(self.character(b.left, b.top + 1.0));
        // Those the first line showing is under, and then any that have scrolled up under them.
        let (mut around, mut under) = (vec![], usize::MAX);
        for k in (0..=first).rev() {
            let level = c.lines[k].heading();
            if level > 0 && level < under { around.push(k); under = level; }
            if under == 1 { break; }
        }
        let mut all: Vec<Stuck> = vec![];
        let below = (first + 1..c.line_count()).filter(|k| c.lines[*k].heading() > 0);
        for k in around.into_iter().rev().chain(below).filter(|k| !self.is_hidden(*k)) {
            let level = c.lines[k].heading();
            let kept = all.iter().take_while(|s| s.level < level).count();
            let top = b.top + all[..kept].iter().map(|s| s.height).sum::<f32>();
            if self.top(c.start(k)).is_none_or(|y| y >= top) { break; }
            all.truncate(kept);
            if c.lines[k].folded { continue; }
            let Ok(text) = self.heading_text(k) else { break };
            all.push(Stuck { line: k, level, top, height: (text.size.1 + 2.0 * PAD).ceil(), text });
        }
        // Where its section ends, a heading's pushed up, with those under it.
        let (foot, mut up) = (all.last().map_or(0.0, |s| s.top + s.height), 0.0f32);
        for s in &mut all {
            let next = (s.line + 1..c.line_count()).find(|k| (1..=s.level).contains(&c.lines[*k].heading()));
            let end = match next { Some(k) => self.top(c.start(k)), None => self.bottom(c.text.len()) };
            up = up.min(end.unwrap_or(f32::MAX) - foot);
            s.top += up;
        }
        all
    }
    fn heading_text(&self, k: usize) -> Result<Text> {
        let (c, b) = (&self.ed.content, self.bounds());
        let from = c.content_start(k);
        let cell = Held { text: c.fragment(Span::new(from, c.end(k) - from)), style: c.lines[k].style.clone(), image: None };
        Text::new(&self.gfx, self.look, &cell, b.right - b.left - self.left(self.place_of(k)) + 2.0 * crate::table::PAD.0)
    }
    /// Where what isn't under a stuck heading starts.
    pub(crate) fn under_stuck(&self) -> f32 { self.stuck().last().map_or(self.bounds().top, |s| (s.top + s.height).max(self.bounds().top)) }
    /// Scrolls the line at `at` out from under the headings that stick once it's at the top.
    pub(crate) fn uncover(&self, at: usize) {
        // (Scrolling can bring another heading in, so it's looked at again.)
        for _ in 0..3 {
            let (Some(y), top) = (self.top(at), self.under_stuck()) else { return };
            if y >= top - 0.5 { return; }
            self.scroll_by(y - top);
        }
    }
    pub(crate) fn stuck_at(&self, y: f32) -> Option<Stuck> {
        if y < self.bounds().top { return None; }
        self.stuck().into_iter().find(|s| y >= s.top && y < s.top + s.height)
    }
    /// The button going down on a stuck heading, which only its chevron does anything with. False: there's none there.
    pub(crate) fn stuck_down(&mut self, x: f32, y: f32, recursive: bool) -> Result<bool> {
        let left = self.bounds().left;
        let Some(s) = self.stuck_at(y).filter(|_| x >= left - MARGIN) else { return Ok(false) };
        if x >= left || !self.foldable.contains(&s.line) { return Ok(true); }
        self.toggle_fold(s.line, recursive)?;
        // It stays where it is on the screen.
        if let Some(now) = self.top(self.ed.content.start(s.line)) { self.scroll_by(now - s.top); }
        Ok(true)
    }
    pub(crate) fn draw_stuck(&self, pen: &Pen, all: &[Stuck]) -> Result<()> {
        let (b, page) = (self.bounds(), self.page());
        for s in all.iter().rev() {
            let x = b.left + self.left(self.place_of(s.line));
            pen.fill(rect(page.left - MARGIN, s.top, page.right + 8.0, s.top + s.height), self.look.paper);
            s.text.draw(&self.gfx, pen, (x, s.top + PAD), self.look)?;
            if self.foldable.contains(&s.line) {
                let (l, m) = (b.left - MARGIN / 2.0, s.top + PAD + s.text.baseline() - self.look.at(s.level) * 0.27);
                pen.line(&[(l - 4.0, m - 2.0), (l, m + 2.0), (l + 4.0, m - 2.0)], self.look.faint(), 1.2);
            }
        }
        Ok(())
    }
}
