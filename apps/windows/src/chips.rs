//! The chips in a note: what clicking one does, tables of contents, numbered items' numbers, and the numbers a sum adds up.
//! What's asked in a form about one is in `options.rs`.
use crate::draw::*;
use crate::pointer::span;
use crate::prefs;
use crate::view::View;
use crate::window::Ask;
use goby_core::editor::Input;
use goby_core::editor::content::Placed;
use goby_core::editor::headings::{Heading, headings, resolve};
use goby_core::link_targets::new_anchor;
use goby_core::widgets::widget_turned;
use serde_json::Value as Json;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::UI::Controls::RichEdit::{EM_GETSCROLLPOS, EM_SETSCROLLPOS};
use windows::Win32::Foundation::POINT;
use windows::core::Result;

/// What can be clicked in the text: an object, or the number of the item on a line.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Clicked { Chip(usize), Number(usize) }

fn kind(o: &Placed) -> &str { o.json.get("kind").and_then(Json::as_str).unwrap_or("") }
/// Whether clicking it does something.
fn does(o: &Placed) -> bool { matches!(o.list.as_str(), "links" | "stamps" | "tags") || o.list == "widgets" && matches!(kind(o), "sum" | "count" | "wc" | "math" | "paste" | "toc") }
fn has(r: &D2D_RECT_F, x: f32, y: f32) -> bool { x >= r.left && x < r.right && y >= r.top && y < r.bottom }

impl View {
    // MARK: The pointer

    pub fn clickable(&self, x: f32, y: f32) -> Option<Clicked> {
        if !self.rows.is_empty() { return None; }
        let at = self.character(x, y);
        let c = &self.ed.content;
        for at in [Some(at), at.checked_sub(1)].into_iter().flatten() {
            if c.objects.get(&at).is_some_and(does) && self.chip_place(at).is_some_and(|r| has(&r, x, y)) { return Some(Clicked::Chip(at)); }
        }
        let k = self.line_at(x, y);
        let r = self.number_place(k)?;
        has(&rect(r.left - 3.0, r.top - 3.0, r.right + 3.0, r.bottom + 3.0), x, y).then_some(Clicked::Number(k))
    }
    /// Where a chip shows.
    pub fn chip_place(&self, at: usize) -> Option<D2D_RECT_F> { self.boxes(at, at + 1).first().copied() }
    /// Whether the pointer's on a link.
    pub fn is_link(&self, x: f32, y: f32) -> bool {
        let v = self.inner().unwrap_or(self);
        matches!(v.clickable(x, y), Some(Clicked::Chip(at)) if v.ed.content.objects[&at].list == "links")
    }

    pub(crate) fn clicked(&mut self, on: Clicked, (x, y): (f32, f32)) -> Result<()> {
        let at = match on { Clicked::Chip(at) => at, Clicked::Number(k) => { self.asked = Some(self.ed.content.start(k)); self.ask = Some(Ask::Numbers); return Ok(()); } };
        let (Some(o), Some(r)) = (self.ed.content.objects.get(&at), self.chip_place(at)) else { return Ok(()) };
        if self.is_contents(at) {
            let row = ((y - r.top - 4.0) / ((r.bottom - r.top - 8.0) / self.headings.len().max(1) as f32)).max(0.0) as usize;
            return match self.headings.get(row).map(|h| h.location as usize) { Some(to) => self.go_to(to), None => Ok(()) };
        }
        // Its arrow, at its end, turns it round.
        let points = o.list == "widgets" && self.widgets.get(&at).and_then(|w| w.direction.as_deref()).is_some_and(|d| d != "both");
        if points && x >= r.right - 7.0 - self.look.size { return self.turn(at); }
        let ask = if o.list == "links" { Ask::Follow } else { Ask::Chip };
        self.asked = Some(at);
        self.ask = Some(ask);
        Ok(())
    }
    fn turn(&mut self, at: usize) -> Result<()> {
        let now = Json::Object(self.ed.content.objects[&at].json.clone()).to_string();
        match serde_json::from_str(&widget_turned(now, self.is_cell && !self.is_list)) { Ok(Json::Object(json)) => self.act(Input::SetObject { at, json }), _ => Ok(()) }
    }

    /// The chip a menu or a key is about: the one selected, or else the one beside the caret.
    pub fn chip_here(&self) -> Option<(usize, &Placed)> {
        let v = self.inner().unwrap_or(self);
        let s = v.selected();
        let all: &[usize] = match s.length { 0 => &[s.location, s.location.wrapping_sub(1)], 1 => &[s.location], _ => &[] };
        all.iter().find_map(|at| v.ed.content.objects.get_key_value(at).filter(|(_, o)| does(o)).map(|(at, o)| (*at, o)))
    }
    /// What a form was opened about, wherever that is now.
    pub fn asked_object(&self) -> Option<(usize, &Placed)> { let v = self.inner().unwrap_or(self); v.ed.content.objects.get_key_value(&v.asked?).map(|(at, o)| (*at, o)) }
    /// Something is asked about a chip or a line in the text being edited.
    pub fn ask_about(&mut self, at: Option<usize>) { match self.inner_mut() { Some(v) => v.asked = at, None => self.asked = at } }
    /// Where on the window what's asked about is.
    pub fn asked_place(&self) -> Option<D2D_RECT_F> {
        let v = self.inner().unwrap_or(self);
        let at = v.asked?;
        if v.ed.content.objects.contains_key(&at) { v.chip_place(at) } else { v.number_place(v.ed.content.line_of(at)) }
    }

    /// Goes to a heading, by where its line starts: shown near the top with its section open, and the caret at its end.
    pub fn go_to(&mut self, at: usize) -> Result<()> {
        self.leave_table()?;
        self.leave_checklist()?;
        let line = self.ed.content.line_of(at.min(self.ed.content.text.len()));
        let (start, end) = (self.ed.content.start(line), self.ed.content.end(line));
        self.act_at(Input::Reveal, vec![span((start, start))])?;
        if self.ed.content.lines[line].folded { self.act_at(Input::ToggleFold { recursive: false }, vec![span((end, end))])?; }
        self.select(end, end)?;
        self.set_cursors(&[(end, end)])?;
        let Some(top) = self.top(start) else { return Ok(()) };
        let mut to = POINT::default();
        self.send(EM_GETSCROLLPOS, 0, &mut to as *mut _ as isize);
        to.y = (to.y + ((top - self.bounds().top - 12.0) * self.scale).round() as i32).max(0);
        self.send(EM_SETSCROLLPOS, 0, &to as *const _ as isize);
        self.say = Some(String::from_utf16_lossy(&self.ed.content.text[self.ed.content.content_start(line)..end]));
        Ok(())
    }
    pub fn own_headings(&self) -> Vec<Heading> { headings(&self.ed.content, &|o| matches!(o.list.as_str(), "links" | "stamps").then(|| label(o, None))) }
    /// Goes to the heading a link's `#…` names. False: there's none.
    pub fn follow(&mut self, fragment: &str) -> Result<bool> {
        let Some(at) = resolve(&self.own_headings(), fragment).map(|h| h.location) else { return Ok(false) };
        self.go_to(at).map(|_| true)
    }
    /// The anchor of the heading whose line `at` is in, given one if it has none yet. None: it isn't a heading.
    pub fn anchor(&mut self, at: usize) -> Result<Option<String>> {
        let line = self.ed.content.line_of(at.min(self.ed.content.text.len()));
        let edit = self.ed.input(Input::SetAnchor { at, id: new_anchor() }, &self.spans());
        self.apply_and(edit, false)?;
        Ok(self.ed.content.lines[line].anchor.as_ref().and_then(|a| a.get("id")?.as_str().map(String::from)))
    }
    /// The heading the caret's in, when the note itself is what's edited.
    pub fn heading_here(&self) -> Option<usize> {
        if self.inner().is_some() { return None; }
        let start = self.ed.content.start(self.ed.content.line_of(self.ends().1));
        self.own_headings().iter().find(|h| h.location == start).map(|h| h.location)
    }

    // MARK: Sums

    /// The numbers a sum adds up show while the pointer's on it.
    pub(crate) fn hover_chip(&mut self, x: f32, y: f32) {
        self.over_sum = match self.clickable(x, y) { Some(Clicked::Chip(at)) if kind(&self.ed.content.objects[&at]) == "sum" => Some(at), _ => None };
    }
    pub(crate) fn draw_summed(&self, pen: &Pen) {
        let Some(sum) = self.over_sum.map(|at| at as u32) else { return };
        let shade = (0x3D7DD8, if self.look.dark { 0.42 } else { 0.30 });
        pen.points(true);
        for h in self.summed.iter().filter(|h| h.sums.contains(&sum)) {
            for r in self.boxes(h.range.location as usize, (h.range.location + h.range.length) as usize) { pen.round(r, 3.0, shade); }
        }
        pen.points(false);
        // shortcut: numbers added up in tables and checklists aren't shown (`summed_inside`); draw them there when someone misses them.
    }

    // MARK: Numbers

    /// How a numbered item's label is written, and its box.
    fn number(&self, k: usize) -> Option<(IDWriteTextLayout, D2D_RECT_F)> {
        let c = &self.ed.content;
        let n = self.numbers.get(&k)?;
        let (x, y) = self.point(c.content_start(k))?;
        let boxed = n.format.background || matches!(n.format.punctuation.as_str(), "circle" | "square");
        let size = if boxed { (self.look.size * 0.82).round() } else { self.look.size };
        let t = self.gfx.text(&n.label.encode_utf16().collect::<Vec<_>>(), self.look.face, size, false, 1e6).ok()?;
        let (w, h, _) = measure(&t);
        let high = if boxed { (self.look.size * 1.15).round() } else { h };
        let wide = if boxed { high.max(w + 2.0 * (self.look.size * 0.22).round().max(2.0)) } else { w };
        let (right, middle) = (x - 6.0, y - self.look.size * 0.32);
        Some((t, rect(right - wide, middle - high / 2.0, right, middle + high / 2.0)))
    }
    pub fn number_place(&self, k: usize) -> Option<D2D_RECT_F> { Some(self.number(k)?.1) }
    /// shortcut: a label wider than the usual room reaches into the margin instead of moving its list's text along; give the
    /// list's lines more indent in `style` when long roman numerals matter.
    pub(crate) fn draw_number(&self, pen: &Pen, k: usize) -> Result<()> {
        let Some((t, r)) = self.number(k) else { return Ok(()) };
        let f = &self.numbers[&k].format;
        let radius = if f.punctuation == "circle" { (r.bottom - r.top) / 2.0 } else { (self.look.size * 0.28).round() };
        if f.background {
            let shade = match f.background_color { Some(c) => (WIDGET_COLORS[c.rem_euclid(6) as usize], if self.look.dark { 0.38 } else { 0.24 }), None => (self.look.ink(), 0.09) };
            pen.round(r, radius, shade);
        }
        if matches!(f.punctuation.as_str(), "circle" | "square") { pen.ring(rect(r.left + 0.6, r.top + 0.6, r.right - 0.6, r.bottom - 0.6), radius - 0.6, (self.look.faint(), 1.0), 1.2); }
        let (w, h, _) = measure(&t);
        pen.text(&t, (r.left + r.right - w) / 2.0, (r.top + r.bottom - h) / 2.0, self.look.ink());
        Ok(())
    }

    // MARK: Tables of contents

    pub(crate) fn is_contents(&self, at: usize) -> bool { self.ed.content.objects.get(&at).is_some_and(|o| o.list == "widgets" && kind(o) == "toc") }
    /// Its text, a heading a line, and its size.
    pub(crate) fn contents(&self, _at: usize, most: f32) -> Result<(IDWriteTextLayout, f32, f32, f32)> {
        let mut text = vec![];
        let mut bold = vec![];
        for (n, h) in self.headings.iter().enumerate() {
            if n > 0 { text.push(10); }
            text.extend(std::iter::repeat_n(0x2003u16, 2 * (h.level.max(1) as usize - 1)));
            let from = text.len();
            text.extend(h.text.encode_utf16());
            if h.level == 1 { bold.push(DWRITE_TEXT_RANGE { startPosition: from as u32, length: (text.len() - from) as u32 }); }
        }
        if text.is_empty() { text = "No headings".encode_utf16().collect(); }
        let t = self.gfx.text(&text, self.look.face, self.look.size, false, 1e6)?;
        unsafe {
            for range in bold { t.SetFontWeight(DWRITE_FONT_WEIGHT_BOLD, range)?; }
            let w = measure(&t).0.min(most - 20.0).ceil();
            t.SetMaxWidth(w + 1.0)?;
            t.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            t.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() }, &self.gfx.write.CreateEllipsisTrimmingSign(&t)?)?;
            let (_, h, ascent) = measure(&t);
            Ok((t, w + 20.0, h + 8.0, ascent + 4.0))
        }
    }
    pub(crate) fn draw_contents(&self, pen: &Pen, at: usize, (x, y, w, h): (f32, f32, f32, f32), t: &IDWriteTextLayout) {
        pen.round(rect(x + 1.0, y, x + w - 1.0, y + h), 6.0, self.look.chip(""));
        if let Some(n) = self.widgets.get(&at).and_then(|w| w.current) {
            let line = (h - 8.0) / self.headings.len().max(1) as f32;
            pen.round(rect(x + 4.0, y + 4.0 + line * n as f32, x + w - 4.0, y + 4.0 + line * (n + 1) as f32), 4.0, (self.look.ink(), 0.08));
        }
        pen.text(t, x + 10.0, y + 4.0, if self.headings.is_empty() { self.look.faint() } else { self.look.ink() });
    }
}

/// A tag's colors, for its menu: what each is called, the setting's name for it, and whether it's the one it has.
pub fn tag_colors(name: &str) -> Vec<(String, Option<&'static str>, bool)> {
    let now = prefs::tag_color(name);
    std::iter::once(("None".to_string(), None, now.is_none())).chain(prefs::TAG_COLORS.iter().map(|c| (crate::settings::titled(c.0), Some(c.0), now.as_deref() == Some(c.0)))).collect()
}
