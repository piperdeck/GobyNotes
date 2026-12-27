//! A table, drawn in the room RichEdit keeps for its one character: its cells, the handles beside its rows and columns, and
//! what's where in it. Places are in points, from the corner of that room. What's done to one is in `cells.rs`.
use crate::draw::*;
use crate::images;
use crate::links;
use crate::pointer::span;
use goby_core::crop;
use goby_core::parse::{Span, code_parser::inline_spans};
use goby_core::editor::content::Placed;
use goby_core::editor::{Cell as Held, CellRange, Table};
use serde_json::Value as Json;
use std::cell::Cell;
use std::ffi::c_void;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_ALIASED;
use windows::Win32::Graphics::DirectWrite::*;
use windows::core::*;

pub const PAD: (f32, f32) = (7.0, 4.0);
/// A handle's thickness, where the cells start, the room under them, and how much of a handle's end is its edge.
const HANDLE: f32 = 8.0;
pub const LEFT: f32 = HANDLE + 3.0;
pub const TOP: f32 = 4.0 + HANDLE + 3.0;
const BOTTOM: f32 = 6.0;
const EDGE: f32 = 4.0;
/// The most a column or row can be made.
pub const MOST: f32 = 2000.0;

/// A cursor in a cell: its row and column, where its selection was started and where its caret is.
pub type Spot = (usize, usize, (usize, usize));

/// What's at a point.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hit { Cell(usize, usize), Column(usize), Row(usize), ColumnEdge(usize), RowEdge(usize) }

/// What's shown besides what the table holds.
#[derive(Default)]
pub struct Shown<'a> {
    pub handles: bool,
    /// The cell being edited, and the column Return goes back to.
    pub active: Option<(usize, usize)>,
    pub start: Option<usize>,
    pub more: &'a [Spot],
    pub chosen: Option<CellRange>,
    /// The whole table's selected, as a character of the note.
    pub whole: bool,
    /// What's told when an image is ready to draw.
    pub window: windows::Win32::Foundation::HWND,
    /// Where what's dragged would go, or how big it would be.
    pub drag: Option<(Hit, Option<usize>, Option<f32>)>,
}

/// The room a chip takes up in a cell's text; it's drawn afterwards.
#[implement(IDWriteInlineObject)]
struct Room { width: f32, height: f32, baseline: f32 }
impl IDWriteInlineObject_Impl for Room_Impl {
    fn Draw(&self, _: *const c_void, _: Ref<IDWriteTextRenderer>, _: f32, _: f32, _: BOOL, _: BOOL, _: Ref<IUnknown>) -> Result<()> { Ok(()) }
    fn GetMetrics(&self) -> Result<DWRITE_INLINE_OBJECT_METRICS> { Ok(DWRITE_INLINE_OBJECT_METRICS { width: self.width, height: self.height, baseline: self.baseline, supportsSideways: false.into() }) }
    fn GetOverhangMetrics(&self) -> Result<DWRITE_OVERHANG_METRICS> { Ok(Default::default()) }
    fn GetBreakConditions(&self, before: *mut DWRITE_BREAK_CONDITION, after: *mut DWRITE_BREAK_CONDITION) -> Result<()> {
        unsafe { *before = DWRITE_BREAK_CONDITION_NEUTRAL; *after = DWRITE_BREAK_CONDITION_NEUTRAL; }
        Ok(())
    }
}

#[derive(Clone)]
pub(crate) struct Text {
    layout: IDWriteTextLayout,
    /// As wide as it wants to be, up to the most its column was.
    pub(crate) size: (f32, f32),
    most: f32,
    /// Where it starts, past its marker.
    indent: f32,
    marker: String,
    done: bool,
    image: bool,
    inks: Vec<(DWRITE_TEXT_RANGE, Rgb)>,
    chips: Vec<(usize, Placed)>,
}

pub struct Drawn {
    pub table: Table,
    pub look: Look,
    /// Where each column and row starts, and the last one ends, from the first cell's corner.
    pub xs: Vec<f32>,
    pub ys: Vec<f32>,
    cells: Vec<Vec<Text>>,
    /// How far it's scrolled sideways, and how much of its width shows.
    scroll: f32,
    room: f32,
    /// How far down the frozen rows are, to stay in sight as the table scrolls up past the note's top.
    pub sticky: Cell<f32>,
    /// What its links go to is called something else now, so its cells are measured again.
    pub stale: bool,
}

pub(crate) fn chip_text(o: &Placed) -> String { if o.list == "widgets" { "Paste".into() } else { label(o, None) } }

impl Text {
    pub(crate) fn new(gfx: &Gfx, look: Look, cell: &Held, most: f32) -> Result<Text> {
        let content = cell.content();
        let line = &content.lines[0];
        let size = look.at(line.heading());
        let image = cell.image.as_ref();
        let indent = if line.has_marker() && image.is_none() { MARKER } else { 0.0 };
        let width = (most - 2.0 * PAD.0 - indent).max(20.0);
        let text = if image.is_some() { vec![] } else { content.text.clone() };
        let layout = gfx.text(&text, look.face, size, line.heading() > 0, width)?;
        let (mut inks, mut chips) = (vec![], vec![]);
        if image.is_none() {
            for s in inline_spans(&text, Span::new(0, text.len())) {
                let range = DWRITE_TEXT_RANGE { startPosition: s.location as u32, length: s.length as u32 };
                unsafe { layout.SetFontFamilyName(&HSTRING::from(look.code), range)?; }
                inks.push((range, look.behind_code()));
            }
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
            for (at, o) in &content.objects {
                let (w, h, ascent) = measure(&gfx.line(&chip_text(o), w!("Segoe UI"), look.size, 400, width - 14.0 - links::room(o, look))?);
                let w = w + links::room(o, look);
                let room: IDWriteInlineObject = Room { width: w.min(width - 14.0).ceil() + 14.0, height: h.ceil(), baseline: ascent.ceil() }.into();
                unsafe { layout.SetInlineObject(&room, DWRITE_TEXT_RANGE { startPosition: *at as u32, length: 1 })?; }
                chips.push((*at, o.clone()));
            }
        }
        let (w, mut h, _) = measure(&layout);
        // An image fills its cell from edge to edge, so its column's width is what makes it bigger.
        if let Some(i) = image { let (iw, ih) = images::shown_size(i, crop::of(i)); h = (most.ceil() * ih / iw - 2.0 * PAD.1).max(1.0); }
        let done = line.is_checkbox() && line.style.as_ref().and_then(|s| s.get("checked")).and_then(Json::as_bool) == Some(true);
        Ok(Text { layout, size: (if image.is_some() { MOST } else { w + indent }, h), most, indent, marker: line.name().to_string(), done: done || image.is_some(), image: image.is_some(), inks, chips })
    }
    fn boxes(&self, from: usize, length: usize, (l, t): (f32, f32)) -> Vec<D2D_RECT_F> {
        let mut found = [DWRITE_HIT_TEST_METRICS::default(); 32];
        let mut n = 0;
        unsafe { let _ = self.layout.HitTestTextRange(from as u32, length as u32, l, t, Some(&mut found), &mut n); }
        found.iter().take(n as usize).map(|b| rect(b.left, b.top, b.left + b.width, b.top + b.height)).collect()
    }
    pub(crate) fn baseline(&self) -> f32 { measure(&self.layout).2 }
    /// Highlights and code's background, which go under what's selected.
    fn draw_behind(&self, pen: &Pen, at: (f32, f32)) {
        for (range, ink) in &self.inks { for b in self.boxes(range.startPosition as usize, range.length as usize, at) { pen.fill(b, *ink); } }
    }
    fn draw_text(&self, gfx: &Gfx, pen: &Pen, at: (f32, f32), look: Look) -> Result<()> {
        let ink = if self.done { look.faint() } else { look.ink() };
        pen.text(&self.layout, at.0, at.1, ink);
        for (o_at, o) in &self.chips {
            for b in self.boxes(*o_at, 1, at) {
                let text = gfx.line(&chip_text(o), w!("Segoe UI"), look.size, 400, b.right - b.left - 13.0 - links::room(o, look))?;
                let top = b.bottom - measure(&text).1;
                pen.pill(rect(b.left + 1.0, top + 0.5, b.right - 1.0, b.bottom - 0.5), look.chip_of(o));
                links::draw(gfx, pen, o, &text, (b.left + 7.0, top), look, ink);
                pulse(pen, o, b.right - 4.0, top + 4.0);
            }
        }
        Ok(())
    }
    pub(crate) fn draw(&self, gfx: &Gfx, pen: &Pen, at: (f32, f32), look: Look) -> Result<()> { self.draw_behind(pen, at); self.draw_text(gfx, pen, at, look) }
}

impl Drawn {
    /// `was`: the table before, for what's still as it was.
    pub fn new(gfx: &Gfx, look: Look, table: Table, was: Option<&Drawn>) -> Result<Drawn> {
        let was = was.filter(|w| w.look == look);
        let least = (look.size * 3.0).round();
        let line = measure(&gfx.text(&[32], look.face, look.size, false, 1e4)?).1;
        let limit = |sizes: &[Json], k: usize| sizes.get(k).and_then(Json::as_f64).map(|v| v as f32);
        let mut xs = vec![0.0f32];
        let mut cells: Vec<Vec<Text>> = vec![vec![]; table.rows()];
        for c in 0..table.columns() {
            let most = limit(&table.widths, c).unwrap_or((look.size * 16.0).round()).max(least);
            let mut widest = least;
            for (r, row) in table.cells.iter().enumerate() {
                let same = was.filter(|w| !w.stale).and_then(|w| (w.table.cells.get(r)?.get(c)? == &row[c]).then(|| &w.cells[r][c])).filter(|t| t.most == most);
                let text = match same { Some(t) => t.clone(), None => Text::new(gfx, look, &row[c], most)? };
                // (A little over, so rounding never wraps the editor's copy of it.)
                widest = widest.max(text.size.0 + 2.0 * PAD.0 + 2.0);
                cells[r].push(text);
            }
            xs.push(xs[c] + widest.min(most).ceil());
        }
        let mut ys = vec![0.0f32];
        for (r, row) in cells.iter().enumerate() {
            let tall = row.iter().map(|t| t.size.1).fold(line, f32::max) + 2.0 * PAD.1;
            ys.push(ys[r] + limit(&table.heights, r).map_or(tall, |most| tall.min(most.max(line + 2.0 * PAD.1))).ceil());
        }
        Ok(Drawn { table, look, xs, ys, cells, scroll: was.map_or(0.0, |w| w.scroll), room: 0.0, sticky: Cell::new(0.0), stale: false })
    }

    // MARK: Places

    /// How wide it shows.
    pub fn room(&self) -> f32 { self.room }
    fn full(&self) -> f32 { LEFT + self.xs.last().unwrap() + 1.0 }
    /// How much of `most` it takes up, and its height.
    pub fn fit(&mut self, most: f32) -> (f32, f32) {
        self.room = self.full().min(most);
        self.scroll_to(self.scroll);
        (self.room, TOP + self.ys.last().unwrap() + 1.0 + BOTTOM)
    }
    pub fn scroll_to(&mut self, x: f32) { self.scroll = x.min(self.full() - self.room).max(0.0); }
    pub fn scroll_by(&mut self, x: f32) { self.scroll_to(self.scroll + x); }
    /// Scrolled so that a column shows, past the frozen ones.
    pub fn reveal(&mut self, column: usize) {
        if column < self.table.frozen_columns { return; }
        let (left, right, frozen) = (self.xs[column], self.xs[column + 1] + 1.0, self.xs[self.table.frozen_columns]);
        let x = self.scroll.max(LEFT + right - self.room);
        self.scroll_to(x.min(left - frozen));
    }
    /// The note's top is this far below the table's room.
    pub fn stick(&self, past: f32) {
        let n = self.table.frozen_rows;
        self.sticky.set(if n == 0 { 0.0 } else { (past - TOP).clamp(0.0, self.ys.last().unwrap() - self.ys[n]) });
    }
    pub fn cell(&self, row: usize, column: usize) -> D2D_RECT_F {
        let x = LEFT - if column < self.table.frozen_columns { 0.0 } else { self.scroll };
        let y = TOP + if row < self.table.frozen_rows { self.sticky.get() } else { 0.0 };
        rect(x + self.xs[column], y + self.ys[row], x + self.xs[column + 1], y + self.ys[row + 1])
    }
    /// What shows of the part a cell is in: the frozen ones are over the rest.
    pub fn part(&self, row: usize, column: usize) -> D2D_RECT_F {
        let left = if column < self.table.frozen_columns { 0.0 } else { LEFT + self.xs[self.table.frozen_columns] - 1.0 };
        let top = if row < self.table.frozen_rows || self.table.frozen_rows == 0 { 0.0 } else { TOP + self.sticky.get() + self.ys[self.table.frozen_rows] };
        rect(left, top, self.room, TOP + self.ys.last().unwrap() + 1.0 + BOTTOM)
    }
    pub fn handle(&self, hit: Hit) -> D2D_RECT_F {
        match hit {
            Hit::Column(c) | Hit::ColumnEdge(c) => { let r = self.cell(0, c); let y = 4.0 + if self.table.frozen_rows > 0 { self.sticky.get() } else { 0.0 }; rect(r.left, y, r.right, y + HANDLE) }
            Hit::Row(r) | Hit::RowEdge(r) | Hit::Cell(r, _) => { let r = self.cell(r, 0); rect(0.0, r.top, HANDLE, r.bottom) }
        }
    }
    /// How tall a cell's text is, which can be more than its row was made.
    pub fn tall(&self, row: usize, column: usize) -> f32 { self.cells[row][column].size.1 }
    pub fn is_image(&self, row: usize, column: usize) -> bool { self.cells[row][column].image }
    pub fn is_empty(&self, row: usize, column: usize) -> bool { let c = &self.table.cells[row][column]; c.is_empty() && c.style.is_none() }
    pub fn length(&self, row: usize, column: usize) -> usize { self.table.cells[row][column].text.text.len() }

    /// The row or column at a place along it.
    pub fn along(&self, columns: bool, v: f32) -> Option<usize> {
        let n = if columns { self.table.columns() } else { self.table.rows() };
        (0..n).find(|k| { let r = if columns { self.cell(0, *k) } else { self.cell(*k, 0) }; let (a, b) = if columns { (r.left, r.right) } else { (r.top, r.bottom) }; v >= a && v < b })
    }
    pub fn nearest(&self, columns: bool, v: f32) -> usize {
        self.along(columns, v).unwrap_or(if v < if columns { LEFT } else { TOP } { 0 } else if columns { self.table.columns() - 1 } else { self.table.rows() - 1 })
    }
    pub fn hit(&self, x: f32, y: f32) -> Option<Hit> {
        if x < 0.0 || x >= self.room || y < 0.0 { return None; }
        let (c, r) = (self.along(true, x), self.along(false, y));
        let top = if self.table.frozen_rows > 0 { self.sticky.get() } else { 0.0 };
        if x >= LEFT && y >= top && y < TOP + top {
            let c = c?;
            let h = self.handle(Hit::Column(c));
            // The start of a handle is also the end of the one before it.
            return Some(if x > h.right - EDGE { Hit::ColumnEdge(c) } else if c > 0 && x < h.left + EDGE / 2.0 { Hit::ColumnEdge(c - 1) } else { Hit::Column(c) });
        }
        if x < LEFT { let r = r?; return Some(if y > self.handle(Hit::Row(r)).bottom - EDGE { Hit::RowEdge(r) } else { Hit::Row(r) }); }
        Some(Hit::Cell(r?, c?))
    }
    /// Where a cell's text starts.
    fn text_at(&self, row: usize, column: usize) -> (f32, f32) { let r = self.cell(row, column); (r.left + PAD.0 + self.cells[row][column].indent, r.top + PAD.1) }
    pub fn is_circle(&self, row: usize, column: usize, x: f32, y: f32) -> bool {
        let (l, t) = self.text_at(row, column);
        let c = &self.cells[row][column];
        c.marker == "checklist" && c.indent > 0.0 && x >= l - MARKER && x < l - 1.0 && y >= t && y < t + self.look.size * 1.4
    }
    /// The place in a cell's text nearest a point.
    pub fn character(&self, row: usize, column: usize, x: f32, y: f32) -> usize {
        let (l, t) = self.text_at(row, column);
        let (mut after, mut inside, mut m) = (BOOL(0), BOOL(0), DWRITE_HIT_TEST_METRICS::default());
        unsafe { let _ = self.cells[row][column].layout.HitTestPoint(x - l, y - t, &mut after, &mut inside, &mut m); }
        ((m.textPosition + if after.as_bool() { m.length } else { 0 }) as usize).min(self.length(row, column))
    }

    // MARK: Drawing

    fn boxes(&self, row: usize, column: usize, from: usize, length: usize) -> Vec<D2D_RECT_F> {
        self.cells[row][column].boxes(from, length, self.text_at(row, column))
    }
    /// In points, from the corner of the table's room.
    pub fn draw(&self, gfx: &Gfx, pen: &Pen, s: &Shown) -> Result<()> {
        let (rows, columns, fr, fc) = (self.table.rows(), self.table.columns(), self.table.frozen_rows, self.table.frozen_columns);
        let clip = |r: D2D_RECT_F| unsafe { pen.to.PushAxisAlignedClip(&r, D2D1_ANTIALIAS_MODE_ALIASED) };
        let done = || unsafe { pen.to.PopAxisAlignedClip() };
        let (ink, faint, accent) = (self.look.ink(), self.look.faint(), self.look.answer());
        let all = rect(0.0, 0.0, self.room, TOP + self.ys.last().unwrap() + 1.0 + BOTTOM);
        clip(all);
        // The frozen cells last, over what scrolls under them.
        for (r, c) in [(fr..rows, fc..columns), (fr..rows, 0..fc), (0..fr, fc..columns), (0..fr, 0..fc)] {
            if r.is_empty() || c.is_empty() { continue; }
            if r.start == 0 && fr > 0 && self.sticky.get() > 0.0 { pen.fill(rect(0.0, self.sticky.get(), self.room, TOP + self.sticky.get()), self.look.paper); }
            clip(self.part(r.start, c.start));
            for r in r { for c in c.clone() { self.draw_cell(gfx, pen, r, c, s)?; } }
            done();
        }
        if s.handles {
            // Darker beside the cell being edited and over the lines selected, and a little where Return goes back to.
            let handle = |hit: Hit| {
                let on = match hit {
                    Hit::Column(c) => s.active.is_some_and(|a| a.1 == c) || s.chosen.is_some_and(|s| c >= s.columns.0 && c <= s.columns.1),
                    Hit::Row(r) => s.active.is_some_and(|a| a.0 == r) || s.chosen.is_some_and(|s| r >= s.rows.0 && r <= s.rows.1),
                    _ => false,
                };
                let h = self.handle(hit);
                let much = if on { 0.45 } else if matches!(hit, Hit::Column(c) if s.start == Some(c)) { 0.27 } else { 0.13 };
                pen.round(rect(h.left + 1.0, h.top + 1.0, h.right - 1.0, h.bottom - 1.0), 3.0, (ink, much));
            };
            for frozen in [false, true] {
                clip(rect(0.0, if frozen { 0.0 } else { self.part(fr.min(rows - 1), 0).top }, self.room, all.bottom));
                for r in if frozen { 0..fr } else { fr..rows } { handle(Hit::Row(r)); }
                done();
                clip(if frozen { all } else { rect(LEFT + self.xs[fc] - 1.0, 0.0, self.room, all.bottom) });
                for c in if frozen { 0..fc } else { fc..columns } { handle(Hit::Column(c)); }
                done();
            }
        }
        // Frozen edges are drawn a little heavier.
        let (right, bottom) = (self.cell(0, columns - 1).right.min(self.room), self.cell(rows - 1, 0).bottom);
        if fc > 0 { let x = LEFT + self.xs[fc]; pen.line(&[(x, TOP), (x, bottom)], faint, 1.8); }
        if fr > 0 { let y = TOP + self.sticky.get() + self.ys[fr]; pen.line(&[(LEFT, y), (right, y)], faint, 1.8); }
        for (r, c) in s.active.into_iter().chain(s.more.iter().map(|m| (m.0, m.1))) {
            clip(self.part(r, c));
            pen.ring(self.cell(r, c), 1.0, (accent, 1.0), 1.5);
            done();
        }
        match s.drag {
            Some((Hit::Column(from), Some(to), _)) => { let r = self.cell(0, to); let x = if to > from { r.right } else { r.left }; pen.line(&[(x, 4.0), (x, bottom)], accent, 2.0); }
            Some((Hit::Row(from), Some(to), _)) => { let r = self.cell(to, 0); let y = if to > from { r.bottom } else { r.top }; pen.line(&[(0.0, y), (right, y)], accent, 2.0); }
            Some((Hit::ColumnEdge(c), _, Some(size))) => { let x = self.cell(0, c).left + size; pen.line(&[(x, 4.0), (x, bottom)], accent, 2.0); }
            Some((Hit::RowEdge(r), _, Some(size))) => { let y = self.cell(r, 0).top + size; pen.line(&[(0.0, y), (right, y)], accent, 2.0); }
            _ => {}
        }
        done();
        Ok(())
    }
    fn draw_cell(&self, gfx: &Gfx, pen: &Pen, row: usize, column: usize, s: &Shown) -> Result<()> {
        let (r, t) = (self.cell(row, column), &self.cells[row][column]);
        if r.right < 0.0 || r.left > self.room { return Ok(()); }
        let (ink, faint) = (self.look.ink(), self.look.faint());
        let chosen = s.whole || s.chosen.is_some_and(|s| row >= s.rows.0 && row <= s.rows.1 && column >= s.columns.0 && column <= s.columns.1);
        pen.fill(r, if chosen { self.look.selected() } else { self.look.paper });
        // (The one being edited has its own text over it.)
        if t.image && let Some(i) = &self.table.cells[row][column].image {
            let (w, h) = images::shown_size(i, crop::of(i));
            unsafe { pen.to.PushAxisAlignedClip(&r, D2D1_ANTIALIAS_MODE_ALIASED); }
            images::draw(gfx, pen, i, crop::of(i), rect(r.left, r.top, r.right, r.top + (r.right - r.left) * h / w), 1.0, s.window, faint);
            if chosen { pen.round(r, 0.0, (self.look.answer(), 0.3)); }
            unsafe { pen.to.PopAxisAlignedClip(); }
        } else if s.active != Some((row, column)) {
            unsafe { pen.to.PushAxisAlignedClip(&r, D2D1_ANTIALIAS_MODE_ALIASED); }
            let (x, y) = self.text_at(row, column);
            t.draw_behind(pen, (x, y));
            let here = || s.more.iter().filter(|m| (m.0, m.1) == (row, column)).map(|m| m.2);
            for ends in here() { let s = span(ends); if s.length > 0 { for b in self.boxes(row, column, s.location, s.length) { pen.fill(b, self.look.selected()); } } }
            t.draw_text(gfx, pen, (x, y), self.look)?;
            let base = t.baseline();
            if t.indent > 0.0 {
                let mid = x - MARKER / 2.0 - 1.0;
                if t.marker == "checklist" { circle(pen, mid, y + base - self.look.size * 0.27, t.done, self.look); } else { pen.fill(rect(mid - 0.5, y, mid + 2.5, y + t.size.1), faint); }
            }
            for (from, at) in here().filter(|e| e.0 == e.1) {
                let (mut cx, mut cy, mut m) = (0.0, 0.0, DWRITE_HIT_TEST_METRICS::default());
                unsafe { let _ = t.layout.HitTestTextPosition(from.max(at) as u32, false, &mut cx, &mut cy, &mut m); }
                pen.fill(rect(x + cx, y + cy, x + cx + 1.2, y + cy + m.height), ink);
            }
            unsafe { pen.to.PopAxisAlignedClip(); }
        }
        pen.ring(r, 0.0, (faint, 0.6), 1.0);
        Ok(())
    }
}
