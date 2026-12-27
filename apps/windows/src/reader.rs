//! Reader layout (specs/features/reader-layout.md): in a wide note, the text keeps to a column in the middle, with the
//! note's headings in the margin at its left.
use crate::draw::*;
use crate::prefs;
use crate::view::{MARGIN, View};
use std::cell::Cell;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_ALIASED;
use windows::core::*;

const ROW: f32 = 22.0;
/// Between the list and the note's edge, and between it and the text's chevrons.
const GAP: f32 = 16.0;
const LEAST: f32 = 120.0;
const MOST: f32 = 240.0;

#[derive(Default)]
pub struct Reader {
    /// All the room the note has, when its text has only a column of it.
    page: Option<D2D_RECT_F>,
    /// The headings are listed (Settings), but not in this note (its menu).
    lists: bool,
    pub hidden: bool,
    scroll: Cell<f32>,
}

/// The column in the middle of `area`, for lines `most` points long.
fn column(area: RECT, most: f32, scale: f32) -> RECT {
    let spare = (area.right - area.left - (most * scale).round() as i32).max(0);
    RECT { left: area.left + spare / 2, right: area.right - (spare - spare / 2), ..area }
}

impl View {
    /// All the note's room, some of which may be margins.
    pub fn page(&self) -> D2D_RECT_F { let b = self.bounds(); self.reader.page.map_or(b, |p| rect(p.left, b.top, p.right, b.bottom)) }
    /// Puts it in a window's room, as the settings have it.
    pub fn lay_out_in(&mut self, area: RECT) -> Result<()> {
        let was = self.page();
        let (on, s) = (prefs::on("readerLayout"), self.scale);
        self.reader.page = on.then(|| rect(area.left as f32 / s, 0.0, area.right as f32 / s, 0.0));
        self.reader.lists = on && prefs::on("readerContents");
        let column = if on { column(area, prefs::number("readerWidth"), s) } else { area };
        let now = self.shared.area.get();
        self.place(column)?;
        // What's as wide as the note, not the column, has another size.
        if now.right - now.left == column.right - column.left && was.right - was.left != self.page().right - self.page().left && !self.ed.content.objects.is_empty() { self.lay_out()?; }
        Ok(())
    }

    // MARK: The headings in the margin

    /// Where their list is; none when there's no room for it, or nothing to list.
    pub fn contents_place(&self) -> Option<D2D_RECT_F> {
        if !self.reader.lists || self.reader.hidden || self.headings.is_empty() { return None; }
        let (b, left) = (self.bounds(), self.page().left - MARGIN + GAP);
        let width = (b.left - MARGIN - GAP - left).min(MOST);
        let high = (ROW * self.headings.len() as f32).min(b.bottom - b.top - GAP);
        (width >= LEAST && high >= ROW).then(|| rect(left, b.top, left + width, b.top + high))
    }
    /// The heading the middle of the note is under: the last that starts above it.
    pub fn heading_at_middle(&self) -> Option<usize> {
        let (b, c) = (self.bounds(), &self.ed.content);
        let at = self.character(b.left, (b.top + b.bottom) / 2.0);
        // (Not one that's folded away.)
        self.headings.iter().rposition(|h| h.location as usize <= at && !self.is_hidden(c.line_of(h.location as usize)))
    }
    fn contents_scroll(&self, r: D2D_RECT_F) -> f32 { self.reader.scroll.get().clamp(0.0, (ROW * self.headings.len() as f32 - (r.bottom - r.top)).max(0.0)) }
    pub(crate) fn contents_row(&self, x: f32, y: f32) -> Option<usize> {
        let r = self.contents_place()?;
        if x < r.left - 8.0 || x >= r.right || y < r.top || y >= r.bottom { return None; }
        Some(((y - r.top + self.contents_scroll(r)) / ROW) as usize).filter(|n| *n < self.headings.len())
    }
    /// The wheel over the list, when there's more of it than shows. False: it's the note's.
    pub fn scroll_contents(&self, x: f32, y: f32, by: f32) -> bool {
        let Some(r) = self.contents_row(x, y).and_then(|_| self.contents_place()) else { return false };
        if ROW * self.headings.len() as f32 <= r.bottom - r.top { return false; }
        self.reader.scroll.set(self.contents_scroll(r) + by);
        self.reader.scroll.set(self.contents_scroll(r));
        true
    }
    pub(crate) fn draw_margin(&self, pen: &Pen) -> Result<()> {
        let Some(r) = self.contents_place() else { return Ok(()) };
        let (now, scroll) = (self.heading_at_middle(), self.contents_scroll(r));
        unsafe { pen.to.PushAxisAlignedClip(&rect(r.left - 8.0, r.top, r.right, r.bottom), D2D1_ANTIALIAS_MODE_ALIASED); }
        let drawn = self.headings.iter().enumerate().try_for_each(|(n, h)| {
            let y = r.top + ROW * n as f32 - scroll;
            if y + ROW < r.top || y > r.bottom { return Ok(()); }
            let x = r.left + (12.0 * h.level.saturating_sub(1) as f32).min((r.right - r.left) / 3.0);
            if now == Some(n) { pen.round(rect(x - 8.0, y, r.right, y + ROW), 4.0, (self.look.ink(), 0.08)); }
            let t = self.gfx.line(&h.text, w!("Segoe UI"), 12.0, if h.level == 1 { 600 } else { 400 }, r.right - x - 4.0)?;
            pen.text(&t, x, y + (ROW - measure(&t).1) / 2.0, if now == Some(n) { self.look.ink() } else { self.look.faint() });
            Ok(())
        });
        unsafe { pen.to.PopAxisAlignedClip(); }
        drawn
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_column_is_in_the_middle() {
        let a = |left, right| RECT { left, top: 5, right, bottom: 50 };
        assert_eq!(column(a(10, 500), 680.0, 1.0), a(10, 500));
        assert_eq!(column(a(10, 1010), 400.0, 2.0), a(110, 910));
        assert_eq!(column(a(0, 1001), 400.0, 1.0), a(300, 700));
    }
}
