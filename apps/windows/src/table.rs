//! A table, drawn in the room RichEdit keeps for its one character.
//! shortcut: click, Tab and Escape only; no handles, selecting cells, sizes by dragging or frozen rows.
use crate::draw::*;
use goby_core::editor::Table;
use serde_json::Value as Json;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::DirectWrite::*;
use windows::core::Result;

pub const PAD: (f32, f32) = (7.0, 4.0);

pub struct Drawn {
    pub table: Table,
    pub look: Look,
    /// Where each column and row starts, and the last one ends, in points from the table's corner.
    pub xs: Vec<f32>,
    pub ys: Vec<f32>,
    cells: Vec<Vec<(IDWriteTextLayout, Vec<(DWRITE_TEXT_RANGE, Rgb)>)>>,
}

impl Drawn {
    pub fn new(gfx: &Gfx, look: Look, table: Table) -> Result<Drawn> {
        let (mut widths, mut heights) = (vec![40f32; table.columns()], vec![0f32; table.rows()]);
        let mut cells = Vec::new();
        for (r, row) in table.cells.iter().enumerate() {
            let mut drawn = Vec::new();
            for (c, cell) in row.iter().enumerate() {
                let most = table.widths.get(c).and_then(Json::as_f64).unwrap_or(200.0) as f32;
                let content = cell.content();
                let layout = gfx.text(&content.text, look.size, content.lines[0].heading() > 0, (most - 2.0 * PAD.0).max(20.0))?;
                let mut inks = Vec::new();
                for (kind, spans) in &content.marks {
                    for s in spans {
                        let range = DWRITE_TEXT_RANGE { startPosition: s.location as u32, length: s.length as u32 };
                        unsafe {
                            match kind.as_str() {
                                "bold" => layout.SetFontWeight(DWRITE_FONT_WEIGHT_BOLD, range)?,
                                "italic" => layout.SetFontStyle(DWRITE_FONT_STYLE_ITALIC, range)?,
                                "strikethrough" => layout.SetStrikethrough(true, range)?,
                                _ => inks.extend(look.highlight(kind).map(|ink| (range, ink))),
                            }
                        }
                    }
                }
                let (w, h, _) = measure(&layout);
                // (A little over, so rounding never wraps the editor's copy of it.)
                widths[c] = widths[c].max(w + 2.0 * PAD.0 + 2.0).min(most.max(40.0));
                heights[r] = heights[r].max(h + 2.0 * PAD.1);
                drawn.push((layout, inks));
            }
            cells.push(drawn);
        }
        let ends = |sizes: &[f32]| { let mut at = 0.0; std::iter::once(0.0).chain(sizes.iter().map(|s| { at += s.ceil(); at })).collect() };
        Ok(Drawn { table, look, xs: ends(&widths), ys: ends(&heights), cells })
    }
    pub fn size(&self) -> (f32, f32) { (*self.xs.last().unwrap(), *self.ys.last().unwrap()) }
    pub fn cell(&self, row: usize, column: usize) -> D2D_RECT_F { rect(self.xs[column], self.ys[row], self.xs[column + 1], self.ys[row + 1]) }
    /// The cell at a point, from the table's corner.
    pub fn hit(&self, x: f32, y: f32) -> Option<(usize, usize)> {
        let find = |ends: &[f32], v: f32| ends.windows(2).position(|e| v >= e[0] && v < e[1]);
        Some((find(&self.ys, y)?, find(&self.xs, x)?))
    }
    /// All but the text of the cell being edited.
    pub fn draw(&self, pen: &Pen, x: f32, y: f32, editing: Option<(usize, usize)>) {
        for (r, row) in self.cells.iter().enumerate() {
            for (c, (layout, inks)) in row.iter().enumerate() {
                if editing == Some((r, c)) { continue; }
                let (left, top) = (x + self.xs[c] + PAD.0, y + self.ys[r] + PAD.1);
                for (range, ink) in inks {
                    let mut boxes = [DWRITE_HIT_TEST_METRICS::default(); 16];
                    let mut n = 0;
                    unsafe { let _ = layout.HitTestTextRange(range.startPosition, range.length, left, top, Some(&mut boxes), &mut n); }
                    for b in boxes.iter().take(n as usize) { pen.fill(rect(b.left, b.top, b.left + b.width, b.top + b.height), *ink); }
                }
                pen.text(layout, left, top, self.look.ink());
            }
        }
        let (w, h) = self.size();
        for v in &self.xs { pen.line(&[(x + v, y), (x + v, y + h)], self.look.faint(), 1.0); }
        for v in &self.ys { pen.line(&[(x, y + v), (x + w, y + v)], self.look.faint(), 1.0); }
    }
}
