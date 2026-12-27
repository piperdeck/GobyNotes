//! Images in a note (specs/features/images.md, image-cropping.md): the room each takes, clicking and sizing them, cropping,
//! and their menu. An image is in the note's text, in a checklist's, or in a table's cell in place of its text.
use crate::draw::*;
use crate::images::{self, text};
use crate::pointer::Press;
use crate::view::{Mods, View};
use goby_core::crop::{self, Edge, Rect, WHOLE};
use goby_core::editor::{Input, TableOp};
use goby_core::note::Note;
use serde_json::{Value as Json, json};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

/// Room beside an image, above it and below it.
const PAD: (f32, f32, f32) = (4.0, 4.0, 8.0);
/// The least an image can be made.
const LEAST: f32 = 24.0;
/// How far from an edge still takes hold of it, on either side.
const GRIP: f32 = 5.0;

/// What an image's menu does.
#[derive(Clone, PartialEq, Debug)]
pub enum ImageAct { Width, Fill, Crop, Uncrop, Align(&'static str), Behind(Option<&'static str>), Copy, Save }

/// Where an image is: in the text at `at`, or in a cell of the table that's there.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Spot { pub at: usize, pub cell: Option<(usize, usize)> }

/// An image being cropped. The note has the crop only once it's done.
pub struct Cropping {
    pub spot: Spot,
    pub crop: Rect,
    /// Just while the button's down (Ctrl and an edge): there's no Done to press.
    quick: bool,
    /// How wide the whole image shows, which stays as it is; and where it is, for one in a table, which stays put.
    wide: f64,
    full: Option<Rect>,
    /// What's being dragged (none: the image under the crop), from where, and the crop and the whole image as they were.
    drag: Option<(Option<Edge>, (f32, f32), Rect, Rect)>,
}

fn to_rect(r: Rect) -> D2D_RECT_F { rect(r.x as f32, r.y as f32, r.right() as f32, r.bottom() as f32) }
fn of_rect(r: D2D_RECT_F) -> Rect { Rect::new(r.left as f64, r.top as f64, (r.right - r.left) as f64, (r.bottom - r.top) as f64) }
fn has(r: &D2D_RECT_F, x: f32, y: f32, much: f32) -> bool { x >= r.left - much && x < r.right + much && y >= r.top - much && y < r.bottom + much }
/// The edge or corner of `r` that's there.
fn edge_at(r: &D2D_RECT_F, x: f32, y: f32) -> Option<Edge> {
    if !has(r, x, y, GRIP) { return None; }
    // (Of something small, its middle is still the image.)
    let side = |v: f32, low: f32, high: f32| { let grip = GRIP.min((high - low) / 4.0); if v < low + grip { -1 } else if v >= high - grip { 1 } else { 0 } };
    let e = Edge { x: side(x, r.left, r.right), y: side(y, r.top, r.bottom) };
    (e != Edge { x: 0, y: 0 }).then_some(e)
}
fn cursor(e: Edge) -> PCWSTR { match (e.x, e.y) { (_, 0) => IDC_SIZEWE, (0, _) => IDC_SIZENS, (a, b) if a == b => IDC_SIZENWSE, _ => IDC_SIZENESW } }
fn width_of(image: &Note) -> Option<f32> { image.get("maxWidth").and_then(Json::as_f64).filter(|w| *w > 0.0).map(|w| w as f32) }

/// An image as a note has it, for a file that was just added: at its own size.
pub(crate) fn new_image(file: &str) -> Note { json!({"file": file, "alignment": "left", "maxWidth": images::points(file).0.round().max(LEAST)}).as_object().unwrap().clone() }
/// A table of these images, one to a row, to put in another's cells.
fn table_of(images: &[Note]) -> Note {
    let rows: Vec<Json> = images.iter().map(|_| json!([""])).collect();
    // (In a cell, an image has no size or side of its own.)
    let held: Vec<Json> = images.iter().enumerate().map(|(row, i)| { let mut i = i.clone(); for key in ["maxWidth", "alignment", "location"] { i.remove(key); } i.insert("row".into(), row.into()); i.insert("column".into(), 0.into()); i.into() }).collect();
    json!({"cells": rows, "images": held}).as_object().unwrap().clone()
}
/// A note's images, if it's nothing but them (and the lines between them).
pub fn only_images(note: &Note) -> Vec<Note> {
    let of = |v: &Json| v.get("images").and_then(Json::as_array).into_iter().flatten().filter_map(|i| i.as_object().cloned()).collect::<Vec<_>>();
    let all = Json::Object(note.clone());
    let mut found = of(&all);
    let tables: Vec<&Json> = all["tables"].as_array().into_iter().flatten().collect();
    for t in &tables {
        if t["cells"].as_array().into_iter().flatten().flat_map(|r| r.as_array().into_iter().flatten()).any(|c| c.as_str().is_some_and(|c| !c.trim().is_empty())) { return vec![]; }
        found.extend(of(t));
    }
    let text = text(note, "text");
    if text.chars().any(|c| !c.is_whitespace() && c != '\u{FFFC}') || text.matches('\u{FFFC}').count() != of(&all).len() + tables.len() { return vec![]; }
    found
}

/// Images as a note has them, each on a line of its own.
pub fn note_of(all: &[Note]) -> Note {
    let placed: Vec<Json> = all.iter().enumerate().map(|(n, i)| { let mut i = i.clone(); i.insert("location".into(), (2 * n).into()); i.into() }).collect();
    json!({"text": vec!["\u{FFFC}"; all.len()].join("\n"), "images": placed}).as_object().unwrap().clone()
}

impl View {
    // MARK: Its room

    pub(crate) fn is_image_at(&self, at: usize) -> bool { self.ed.content.objects.get(&at).is_some_and(|o| o.list == "images") }
    /// How wide the line an image is on is.
    fn image_line(&self, at: usize) -> f32 {
        let c = &self.ed.content;
        let line = c.line_of(at);
        let b = self.bounds();
        (b.right - b.left - 8.0 - self.left(self.place_of(line))).max(LEAST + 2.0 * PAD.0)
    }
    /// The most an image can be made: as wide as the note, whatever its text's column.
    fn image_most(&self, at: usize) -> f32 { let p = self.page(); (p.right - p.left - 8.0).max(self.image_line(at)) - 2.0 * PAD.0 }
    /// An image's own size on the note, as wide as it's being made or cropped.
    fn image_size(&self, at: usize) -> (f32, f32) {
        let i = &self.ed.content.objects[&at].json;
        let room = self.image_line(at) - 2.0 * PAD.0;
        let cropping = self.cropping.as_ref().filter(|c| c.spot == Spot { at, cell: None });
        let crop = cropping.map(|c| c.crop).or_else(|| crop::of(i));
        let most = match (cropping, self.sizing) { (_, Some((s, w))) if s == at => Some(w), (Some(c), _) if width_of(i).is_some() => Some((c.wide * c.crop.width) as f32), _ => width_of(i) };
        let wide = most.map_or(room, |w| w.min(self.image_most(at))).max(LEAST).round();
        let (w, h) = images::shown_size(i, crop);
        (wide, (wide * h / w).round().max(1.0))
    }
    /// The room its line keeps for it: all of the line's, so it can be on either side.
    pub(crate) fn fit_image(&self, at: usize) -> (f32, f32) { (self.image_line(at), self.image_size(at).1 + PAD.1 + PAD.2) }
    /// Where it shows.
    pub fn image_place(&self, at: usize) -> Option<D2D_RECT_F> {
        if !self.is_image_at(at) || self.folds.iter().any(|f| at > f.0 && at < f.1) { return None; }
        let (x, y) = self.point(at)?;
        let (line, (w, h)) = (self.image_line(at), self.image_size(at));
        let page = self.page();
        // One wider than the text's column is in the middle of the note.
        let x = if w > line - 2.0 * PAD.0 { (page.left + page.right - w) / 2.0 } else { x + match text(&self.ed.content.objects[&at].json, "alignment") { "center" => (line - w) / 2.0, "right" => line - PAD.0 - w, _ => PAD.0 } };
        let top = y - self.sizes.get(&at)?.1 as f32 + PAD.1;
        Some(rect(x.round(), top, x.round() + w, top + h))
    }
    /// Where a line's marker is drawn from: its text's baseline, or for an image, the first line of text's beside its top.
    pub(crate) fn marker_y(&self, line: usize, y: f32) -> f32 {
        let at = self.ed.content.content_start(line);
        if !self.is_image_at(at) { return y; }
        self.sizes.get(&at).map_or(y, |s| y - s.1 as f32 + PAD.1 + self.look.size)
    }
    pub(crate) fn draw_image(&self, pen: &Pen, at: usize) {
        let (Some(r), Some(o)) = (self.image_place(at), self.ed.content.objects.get(&at)) else { return };
        let b = self.showing();
        if r.bottom < b.top || r.top > b.bottom { return; }
        let cropping = self.cropping.as_ref().filter(|c| c.spot == Spot { at, cell: None });
        images::draw(&self.gfx, pen, &o.json, cropping.map(|c| c.crop).or_else(|| crop::of(&o.json)), r, 1.0, self.shared.window.get(), self.look.faint());
        self.plays(text(&o.json, "file"));
        let s = self.selected();
        if (self.focused || s.length > 0) && at >= s.location && at < s.location + s.length || self.extra.iter().any(|c| at >= c.0.min(c.1) && at < c.0.max(c.1)) {
            pen.ring(rect(r.left - 1.5, r.top - 1.5, r.right + 1.5, r.bottom + 1.5), 2.0, (self.look.answer(), 1.0), 2.5);
        }
    }
    /// An image on screen that plays: the window draws again when it shows its next picture.
    pub(crate) fn plays(&self, file: &str) {
        if let Some(soon) = images::plays(file) { let p = &self.shared.playing; p.set(Some(p.get().map_or(soon, |p| p.min(soon)))); }
    }

    // MARK: The pointer

    /// The image in the text that's there, and the edge of it.
    fn image_at(&self, x: f32, y: f32) -> Option<(usize, Option<Edge>)> {
        if !self.rows.is_empty() { return None; }
        // (Beside an image, the nearest character may be the line's end; above one, the line before's.)
        let at = self.character(x, y);
        (at.saturating_sub(1)..=at + 1).find_map(|at| { let r = self.image_place(at)?; has(&r, x, y, GRIP).then(|| (at, edge_at(&r, x, y))).filter(|h| h.1.is_some() || has(&r, x, y, 0.0)) })
    }
    /// The button going down on an image. False: there's none there.
    pub(crate) fn image_down(&mut self, x: f32, y: f32, clicks: u32, m: &Mods) -> Result<bool> {
        let Some((at, edge)) = self.image_at(x, y) else { return Ok(false) };
        let whole = [(at, at + 1)];
        match (edge, m.ctrl) {
            _ if m.shift => { let from = self.ends().0; self.set_cursors(&[if at >= from { (from, at + 1) } else { (from, at) }])?; }
            (_, true) if clicks == 2 => { self.set_cursors(&whole)?; self.uncrop(Spot { at, cell: None })?; }
            (Some(edge), true) if images::is_there(text(&self.ed.content.objects[&at].json, "file")) => {
                self.start_crop(Spot { at, cell: None }, true)?;
                self.hold_crop(Some(edge), (x, y));
            }
            _ if clicks == 2 => { self.set_cursors(&whole)?; self.change_image(Spot { at, cell: None }, |i| { i.remove("maxWidth"); })?; }
            _ => {
                self.set_cursors(&whole)?;
                self.press = match edge { Some(edge) => Press::Image { at, edge, from: (x, y), size: self.image_size(at) }, None => Press::Held { from: (x, y) } };
            }
        }
        Ok(true)
    }
    /// The right button on an image: it's selected, unless what's selected has it.
    pub(crate) fn image_right_down(&mut self, x: f32, y: f32) -> Result<bool> {
        let Some((at, _)) = self.image_at(x, y) else { return Ok(false) };
        if !self.spans().iter().any(|s| at >= s.location && at < s.location + s.length) { self.set_cursors(&[(at, at + 1)])?; }
        Ok(true)
    }
    pub(crate) fn image_moved(&mut self, x: f32, y: f32) -> Result<()> {
        let Press::Image { at, edge, from, size: (w, h) } = self.press else { return Ok(()) };
        let (dx, dy) = (x - from.0, y - from.1);
        if self.sizing.is_none() && dx.abs() <= 1.0 && dy.abs() <= 1.0 { return Ok(()); }
        // One in the middle grows both ways.
        let twice = if text(&self.ed.content.objects[&at].json, "alignment") == "center" { 2.0 } else { 1.0 };
        let (across, down) = (w + edge.x as f32 * dx * twice, (h + edge.y as f32 * dy) * w / h);
        let wide = if edge.y == 0 { across } else if edge.x == 0 { down } else if (across - w).abs() > (down - w).abs() { across } else { down };
        self.sizing = Some((at, wide.clamp(LEAST, self.image_most(at)).round()));
        self.lay_out()
    }
    pub(crate) fn image_up(&mut self) -> Result<()> {
        self.press = Press::None;
        let Some((at, wide)) = self.sizing.take() else { return Ok(()) };
        self.lay_out()?;
        self.change_image(Spot { at, cell: None }, |i| { i.insert("maxWidth".into(), wide.into()); })
    }
    /// The mouse's shape over an image, or while one's cropped.
    pub fn image_cursor(&self, x: f32, y: f32) -> Option<PCWSTR> {
        let v = self.cropper();
        if let Some(v) = v {
            let r = to_rect(v.crop_places()?.1);
            return Some(if has(&v.done_button(self.bounds())?, x, y, 0.0) { IDC_ARROW } else if let Some(e) = edge_at(&r, x, y) { cursor(e) } else if has(&r, x, y, 0.0) { IDC_SIZEALL } else { IDC_ARROW });
        }
        let v = if self.cell.is_some() { self } else { self.inner().unwrap_or(self) };
        if let Press::Image { edge, .. } = v.press { return Some(cursor(edge)); }
        v.image_at(x, y).map(|(_, e)| e.map_or(IDC_ARROW, cursor))
    }

    // MARK: Changing one

    /// The image a menu or a key is about: the one that's selected, or whose cell it is.
    pub fn image_here(&self) -> Option<(Spot, Note)> {
        if let Some(l) = self.inside.and_then(|at| self.checklists.get(&at)) { return l.list.image_here(); }
        let in_cell = |at: usize, r: usize, c: usize| Some((Spot { at, cell: Some((r, c)) }, self.tables.get(&at)?.table.cells.get(r)?.get(c)?.image.clone()?));
        if let Some((at, crate::table::Hit::Cell(r, c))) = self.menu_for { return in_cell(at, r, c); }
        if let Some(c) = &self.cell { return in_cell(c.at, c.row, c.column); }
        if let Some(c) = &self.chosen { return if c.anchor == c.head { in_cell(c.at, c.head.0, c.head.1) } else { None }; }
        let s = self.selected();
        if s.length != 1 || !self.is_image_at(s.location) { return None; }
        Some((Spot { at: s.location, cell: None }, self.ed.content.objects[&s.location].json.clone()))
    }
    pub(crate) fn change_image(&mut self, spot: Spot, how: impl FnOnce(&mut Note)) -> Result<()> {
        match spot.cell {
            None => {
                let v = self.inner().unwrap_or(self);
                let Some(o) = v.ed.content.objects.get(&spot.at).filter(|o| o.list == "images") else { return Ok(()) };
                let mut json = o.json.clone();
                how(&mut json);
                self.act(Input::SetObject { at: spot.at, json })
            }
            Some((row, column)) => {
                let Some(mut i) = self.tables.get(&spot.at).and_then(|d| d.table.cells.get(row)?.get(column)?.image.clone()) else { return Ok(()) };
                let was = i.clone();
                how(&mut i);
                if i == was { return Ok(()); }
                self.table_op(spot.at, TableOp::Paste { row, column, table: table_of(&[i]) })
            }
        }
    }
    /// What an image's menu asks, but for what the window does.
    pub fn image_act(&mut self, act: &ImageAct) -> Result<()> {
        let Some((spot, _)) = self.image_here() else { return Ok(()) };
        match act {
            ImageAct::Fill => self.change_image(spot, |i| { i.remove("maxWidth"); }),
            ImageAct::Align(side) => self.change_image(spot, |i| { i.insert("alignment".into(), (*side).into()); }),
            ImageAct::Behind(shade) => self.change_image(spot, |i| match shade { Some(s) => { i.insert("background".into(), (*s).into()); } None => { i.remove("background"); } }),
            ImageAct::Crop => match self.inside.filter(|_| self.cell.is_none()).and_then(|at| self.checklists.get_mut(&at)) { Some(l) => l.list.start_crop(spot, false), None => self.start_crop(spot, false) },
            ImageAct::Uncrop => self.uncrop(spot),
            _ => Ok(()),
        }
    }
    pub fn set_image_width(&mut self, wide: f32) -> Result<()> { let Some((spot, _)) = self.image_here() else { return Ok(()) }; self.change_image(spot, |i| { i.insert("maxWidth".into(), wide.max(LEAST).round().into()); }) }
    /// How wide it is now, for the box that asks.
    pub fn image_width(&self) -> Option<f32> { let (spot, _) = self.image_here()?; if spot.cell.is_some() { return None; } Some(self.inner().unwrap_or(self).image_size(spot.at).0) }

    /// Puts images in at the cursor, each on a line of its own, or down a table's column.
    pub fn insert_images(&mut self, files: &[String]) -> Result<()> { let all: Vec<Note> = files.iter().map(|f| new_image(f)).collect(); self.put_images(&all) }
    pub(crate) fn put_images(&mut self, all: &[Note]) -> Result<()> {
        if all.is_empty() { return Ok(()); }
        if self.chosen.is_some() || (self.cell.is_some() && !self.several()) { return self.put_cells(table_of(all)); }
        if self.cell.is_some() { return Ok(()); }
        if let [one] = all { return self.act(Input::InsertObject { list: "images".into(), json: one.clone() }); }
        self.act(Input::PasteNote { note: note_of(all) })
    }

    // MARK: Cropping

    /// The view whose image is being cropped: this one, or the checklist's the keyboard's in.
    pub fn cropper(&self) -> Option<&View> { if self.cropping.is_some() { return Some(self); } self.checklists.get(&self.inside?).map(|l| &*l.list).filter(|v| v.cropping.is_some()) }
    fn cropper_mut(&mut self) -> Option<&mut View> { if self.cropping.is_some() { return Some(self); } self.checklists.get_mut(&self.inside?).map(|l| &mut *l.list).filter(|v| v.cropping.is_some()) }

    pub(crate) fn start_crop(&mut self, spot: Spot, quick: bool) -> Result<()> {
        let (image, shown) = match spot.cell {
            None => (self.ed.content.objects.get(&spot.at).map(|o| o.json.clone()), self.image_place(spot.at)),
            Some((r, c)) => (self.tables.get(&spot.at).and_then(|d| d.table.cells.get(r)?.get(c)?.image.clone()), self.cell_rect(spot.at, r, c)),
        };
        let (Some(image), Some(shown)) = (image, shown) else { return Ok(()) };
        if !images::is_there(text(&image, "file")) { return Ok(()); }
        let crop = crop::of(&image).unwrap_or(WHOLE);
        let mut shown = of_rect(shown);
        // (A cell's row may be lower than its image.)
        if spot.cell.is_some() { let (w, h) = images::shown_size(&image, crop::of(&image)); shown.height = shown.width * h as f64 / w as f64; }
        self.cropping = Some(Cropping { spot, crop, quick, wide: shown.width / crop.width, full: spot.cell.map(|_| crop::full(shown, crop)), drag: None });
        if spot.cell.is_none() { self.set_cursors(&[(spot.at, spot.at + 1)])?; }
        self.say = Some("Cropping. Enter keeps the crop, Escape cancels.".into());
        Ok(())
    }
    /// The whole image's place, and the crop's.
    fn crop_places(&self) -> Option<(Rect, Rect)> {
        let c = self.cropping.as_ref()?;
        if let Some(full) = c.full { return Some((full, crop::within(c.crop, full))); }
        let shown = of_rect(self.image_place(c.spot.at)?);
        Some((crop::full(shown, c.crop), shown))
    }
    fn hold_crop(&mut self, edge: Option<Edge>, from: (f32, f32)) {
        let Some((full, _)) = self.crop_places() else { return };
        if let Some(c) = &mut self.cropping { c.drag = Some((edge, from, c.crop, full)); }
    }
    /// Lays it out again, an image being another size, with the same selected.
    pub(crate) fn lay_out(&mut self) -> Result<()> {
        let (from, to) = self.ends();
        self.changing(&[])?;
        self.select(from, to)
    }
    /// Lays the note out with an image as it's being cropped.
    fn preview(&mut self) -> Result<()> {
        if let Some(l) = self.inside.and_then(|at| self.checklists.get_mut(&at)) { l.list.lay_out()?; }
        self.lay_out()
    }
    /// The button going down while an image is cropped. False: none is.
    pub(crate) fn crop_down(&mut self, x: f32, y: f32, clicks: u32, m: &Mods) -> Result<bool> {
        let b = self.bounds();
        let Some(v) = self.cropper_mut() else { return Ok(false) };
        let Some((_, r)) = v.crop_places() else { return self.end_crop(true).map(|_| true) };
        let r = to_rect(r);
        if v.done_button(b).is_some_and(|d| has(&d, x, y, 0.0)) { return self.end_crop(true).map(|_| true); }
        let edge = edge_at(&r, x, y);
        if edge.is_none() && (!has(&r, x, y, 0.0) || clicks == 2 && !m.ctrl) { return self.end_crop(true).map(|_| true); }
        if edge.is_none() && clicks == 2 { v.cropping.as_mut().unwrap().crop = WHOLE; return self.preview().map(|_| true); }
        v.hold_crop(edge, (x, y));
        Ok(true)
    }
    pub(crate) fn crop_moved(&mut self, x: f32, y: f32, m: &Mods) -> Result<bool> {
        let Some(c) = self.cropper_mut().and_then(|v| v.cropping.as_mut()) else { return Ok(false) };
        let Some((edge, from, start, full)) = c.drag else { return Ok(true) };
        let by = ((x - from.0) as f64, (y - from.1) as f64);
        c.crop = match edge {
            Some(edge) => crop::dragged(start, edge, by, full, m.shift, m.alt),
            // The crop stays where the note has it, so the image moves under it; in a table it's the other way round.
            None if c.full.is_some() => crop::moved(start, by, full),
            None => crop::moved(start, (-by.0, -by.1), full),
        };
        self.preview().map(|_| true)
    }
    pub(crate) fn crop_up(&mut self) -> Result<bool> {
        let Some(c) = self.cropper_mut().and_then(|v| v.cropping.as_mut()) else { return Ok(false) };
        c.drag = None;
        if c.quick { self.end_crop(true)?; }
        Ok(true)
    }
    /// A key while an image is cropped: nothing else has any until that's done.
    pub(crate) fn crop_key(&mut self, key: VIRTUAL_KEY, m: &Mods) -> Result<bool> {
        if self.cropper().is_none() { return Ok(false); }
        match key { VK_RETURN => self.end_crop(true)?, VK_ESCAPE => self.end_crop(false)?, VK_Z if m.ctrl => self.end_crop(false)?, _ => {} }
        Ok(true)
    }
    /// Leaves cropping, keeping the crop or putting it back as it was. The image stays at the scale it's shown at.
    pub fn end_crop(&mut self, keep: bool) -> Result<()> {
        let Some(v) = self.cropper_mut() else { return Ok(()) };
        let shown = v.crop_places().map(|p| p.1.width);
        let Some(c) = v.cropping.take() else { return Ok(()) };
        self.preview()?;
        if !keep { return Ok(()); }
        self.change_image(c.spot, |i| {
            if crop::of(i) == crop::normalized(c.crop) { return; }
            crop::set(i, Some(c.crop));
            if width_of(i).is_some() && let Some(w) = shown { i.insert("maxWidth".into(), (w.round() as f32).max(LEAST).into()); }
        })
    }
    /// Shows all of an image again, at the same scale.
    fn uncrop(&mut self, spot: Spot) -> Result<()> {
        self.end_crop(false)?;
        self.change_image(spot, |i| {
            let Some(c) = crop::of(i) else { return };
            if let Some(w) = width_of(i) { i.insert("maxWidth".into(), ((w as f64 / c.width).round()).into()); }
            i.remove("crop");
        })
    }
    /// Just below the crop's right corner, inside the note.
    fn done_button(&self, b: D2D_RECT_F) -> Option<D2D_RECT_F> {
        if self.cropping.as_ref()?.quick { return Some(rect(0.0, 0.0, 0.0, 0.0)); }
        let (_, r) = self.crop_places()?;
        let (w, h) = (58.0, 26.0);
        let (x, y) = ((r.right() as f32 - w).min(b.right - w - 8.0).max(b.left + 8.0), (r.bottom() as f32 + 10.0).min(b.bottom - h - 4.0).max(b.top + 4.0));
        Some(rect(x, y, x + w, y + h))
    }
    /// Over the whole note: it fades, and all of the image shows, faint around the part that's kept.
    pub(crate) fn draw_crop(&self, pen: &Pen, b: D2D_RECT_F) -> Result<()> {
        let (Some(c), Some((full, crop))) = (&self.cropping, self.crop_places()) else { return Ok(()) };
        let image = match c.spot.cell { None => self.ed.content.objects.get(&c.spot.at).map(|o| &o.json), Some((r, k)) => self.tables.get(&c.spot.at).and_then(|d| d.table.cells.get(r)?.get(k)?.image.as_ref()) };
        let Some(image) = image else { return Ok(()) };
        let (window, faint) = (self.shared.window.get(), self.look.faint());
        unsafe { pen.to.FillRectangle(&rect(b.left - crate::view::MARGIN, b.top, b.right + 14.0, b.bottom), pen.ink(self.look.paper, 0.72)); }
        images::draw(&self.gfx, pen, image, None, to_rect(full), 0.38, window, faint);
        let r = to_rect(crop);
        images::draw(&self.gfx, pen, image, Some(c.crop), r, 1.0, window, faint);
        // White, with something dark around it, so it shows on any image.
        let bar = |x: f32, y: f32, w: f32, h: f32| { pen.round(rect(x - 1.0, y - 1.0, x + w + 1.0, y + h + 1.0), 1.0, (0, 0.45)); pen.fill(rect(x, y, x + w, y + h), 0xFFFFFF); };
        pen.ring(r, 0.0, (0, 0.45), 2.5);
        if c.drag.is_some() {
            for n in [1.0, 2.0] {
                let (x, y) = (r.left + (r.right - r.left) * n / 3.0, r.top + (r.bottom - r.top) * n / 3.0);
                for (a, b) in [((x, r.top), (x, r.bottom)), ((r.left, y), (r.right, y))] { pen.line(&[a, b], 0x808080, 1.5); pen.line(&[a, b], 0xFFFFFF, 0.8); }
            }
        }
        pen.ring(r, 0.0, (0xFFFFFF, 1.0), 1.0);
        let (thick, w, h) = (3.0, r.right - r.left, r.bottom - r.top);
        let arm = (w / 2.0).min(h / 2.0).min(16.0);
        for (x, left) in [(r.left - thick, true), (r.right, false)] {
            for (y, top) in [(r.top - thick, true), (r.bottom, false)] {
                bar(if left { x } else { x - arm }, y, arm + thick, thick);
                bar(x, if top { y } else { y - arm }, thick, arm + thick);
            }
        }
        if w > 2.0 * arm + 26.0 { for y in [r.top - thick, r.bottom] { bar((r.left + r.right) / 2.0 - 9.0, y, 18.0, thick); } }
        if h > 2.0 * arm + 26.0 { for x in [r.left - thick, r.right] { bar(x, (r.top + r.bottom) / 2.0 - 9.0, thick, 18.0); } }
        if let Some(d) = self.done_button(b).filter(|_| !c.quick) {
            pen.round(d, 4.0, (self.look.answer(), 1.0));
            let t = self.gfx.line("Done", w!("Segoe UI"), 13.0, 600, d.right - d.left)?;
            let (w, h, _) = measure(&t);
            pen.text(&t, (d.left + d.right - w) / 2.0, (d.top + d.bottom - h) / 2.0, self.look.paper);
        }
        Ok(())
    }
}
