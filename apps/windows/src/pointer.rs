//! The mouse in a note's text, and its several cursors.
use crate::chips::Clicked;
use crate::draw::*;
use crate::view::{MARGIN, Mods, View};
use crate::table::{Hit, Spot};
use goby_core::editor::content::Content;
use goby_core::editor::merged;
use goby_core::editor::Input;
use goby_core::parse::Span;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::Result;

/// A cursor: where its selection was started, and where its caret is.
pub type Ends = (usize, usize);
pub fn span((a, b): Ends) -> Span { Span::new(a.min(b), a.abs_diff(b)) }
/// Those that meet made one, going the way the cursor it was goes.
pub fn merge(all: &[Ends]) -> Vec<Ends> {
    merged(&all.iter().map(|c| span(*c)).collect::<Vec<_>>()).into_iter().map(|s| {
        let backwards = all.iter().find(|c| { let o = span(**c); o.location >= s.location && o.location + o.length <= s.location + s.length }).is_some_and(|c| c.1 < c.0);
        if backwards { (s.location + s.length, s.location) } else { (s.location, s.location + s.length) }
    }).collect()
}
/// The word a place is in or beside, with no space after it (an empty one: there's none).
pub fn word(c: &Content, at: usize) -> Ends {
    let k = c.line_of(at);
    let is_word = |at: &usize| c.text.get(*at).is_some_and(|c| (0xD800..0xE000).contains(c) || *c == '_' as u16 || char::from_u32(*c as u32).is_some_and(char::is_alphanumeric));
    ((c.start(k)..at).rev().take_while(is_word).last().unwrap_or(at), (at..c.end(k)).take_while(is_word).last().map_or(at, |a| a + 1))
}

/// What the button that's down is doing.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Press {
    #[default]
    None,
    /// Selecting, as RichEdit does it: what was selected before, and the number or name of math's that was clicked.
    Text { before: Ends, term: Option<Span> },
    /// On a chip, or a numbered item's number: clicked, if it's let go there; from here, selecting, if it's dragged.
    Chip { on: Clicked, from: (f32, f32) },
    /// On an image's edge, making it another width: from where, and how big it was.
    Image { at: usize, edge: goby_core::crop::Edge, from: (f32, f32), size: (f32, f32) },
    /// Alt: another cursor from here, with those there were. None: only waiting for the button.
    Adding { from: Option<usize>, before: Vec<Ends>, dragged: bool },
    /// On what's selected: dragged from here, or if it's let go, clicked.
    Held { from: (f32, f32) },
    /// In a table: on a cell, or dragging cells, a handle or its edge. Where a row or column would go, or how big it would be.
    Table { at: usize, hit: Hit, from: (f32, f32), dragged: bool, drop: Option<usize>, size: Option<f32> },
    /// Alt in a table's cell: as `Adding`.
    Spots { at: usize, cell: (usize, usize), from: usize, start: (f32, f32), before: Vec<Spot>, dragged: bool },
}

impl View {
    /// Every cursor, the main one first.
    pub fn cursors(&self) -> Vec<Ends> { std::iter::once(self.ends()).chain(self.extra.iter().copied()).collect() }
    pub fn spans(&self) -> Vec<Span> { self.cursors().into_iter().map(span).collect() }

    /// Makes these the cursors (the main one first), those that meet made one.
    pub fn set_cursors(&mut self, all: &[Ends]) -> Result<()> {
        let next = merge(all);
        let Some(main) = next.first() else { return Ok(()) };
        if self.ends() != *main { self.select(main.0, main.1)?; }
        self.extra = next[1..].to_vec();
        self.goals.clear();
        self.lit = true;
        Ok(())
    }

    /// Moves every cursor as a key moves one.
    pub(crate) fn move_all(&mut self, key: VIRTUAL_KEY, m: &Mods) -> Result<()> {
        let all = self.cursors();
        let vertical = matches!(key, VK_UP | VK_DOWN);
        // Each keeps to the column it started from.
        let goals = if self.goals.len() == all.len() { std::mem::take(&mut self.goals) } else { all.iter().map(|c| self.point(c.1).map_or(0.0, |p| p.0)).collect() };
        let mut next = vec![];
        for (k, (from, to)) in all.into_iter().enumerate() {
            self.select(from, to)?;
            self.move_one(key, m)?;
            let mut now = self.ends();
            if vertical && now.1 != to && let Some((_, y)) = self.point(now.1) {
                now.1 = self.settled(self.character(goals[k], y - 2.0), now.1, false);
                if !m.shift { now.0 = now.1; }
            }
            next.push(now);
        }
        let n = next.len();
        self.set_cursors(&next)?;
        if vertical && self.extra.len() + 1 == n { self.goals = goals; }
        self.show_caret();
        Ok(())
    }

    /// Whether a caret there is drawn.
    pub(crate) fn has_caret(&self) -> bool { self.answer_chosen.is_none() }

    /// The ⋯ after a folded line.
    pub fn dots(&self, line: usize) -> Option<D2D_RECT_F> {
        let c = &self.ed.content;
        let (x, y) = self.point(c.end(line))?;
        let m = y - self.look.at(c.lines[line].heading()) * 0.27;
        Some(rect(x + 5.0, m - 6.0, x + 27.0, m + 6.0))
    }
    /// Where a checked item's ✕ is, in a checklist widget's Done.
    pub fn cross(&self, line: usize) -> Option<D2D_RECT_F> {
        let c = &self.ed.content;
        let (_, context) = self.rows.get(line)?;
        if *context || !c.lines[line].is_checkbox() { return None; }
        let y = self.point(c.content_start(line))?.1 - self.look.size * 0.27;
        let x = self.bounds().right;
        Some(rect(x - 8.0, y - 8.0, x + 8.0, y + 8.0))
    }
    pub(crate) fn circle(&self, line: usize) -> Option<D2D_RECT_F> {
        let c = &self.ed.content;
        if !c.lines[line].is_checkbox() { return None; }
        let (x, y) = self.point(c.content_start(line))?;
        let y = self.marker_y(line, y);
        let (x, y) = (x - MARKER / 2.0 - 1.0, y - self.look.size * 0.27);
        Some(rect(x - 11.0, y - 10.0, x + 11.0, y + 10.0))
    }

    /// The button going down at a point. `clicks`: 2 for a double-click, 3 for a triple.
    pub fn down(&mut self, x: f32, y: f32, clicks: u32, m: &Mods) -> Result<()> {
        if self.crop_down(x, y, clicks, m)? { return Ok(()); }
        let frame = self.bounds();
        if let Some(row) = self.list_hit(frame, x, y) { return self.choose(row); }
        if let Some(c) = &mut self.cell && let Some(row) = c.view.list_hit(frame, x, y) { c.view.choose(row)?; return self.put_cell(); }
        if self.inside.is_some() && let Some(row) = self.inner().and_then(|v| v.list_hit(frame, x, y)) { self.inner_mut().unwrap().choose(row)?; return self.take_wanted(); }
        self.close_list();
        self.answer_chosen = None;
        self.press = Press::None;
        if let Some(n) = self.contents_row(x, y) { return self.go_to(self.headings[n].location as usize); }
        if self.stuck_down(x, y, m.shift)? { return Ok(()); }
        // (From in a checklist, the note has no cursor of its own for Alt to add to.)
        let plain = Mods { alt: m.alt && self.inside.is_none(), ..m.clone() };
        if !self.is_cell && (self.table_down(x, y, clicks, m)? || self.checklist_down(x, y, clicks, m)?) { return Ok(()); }
        let m = &plain;
        if !m.alt && self.image_down(x, y, clicks, m)? { return Ok(()); }
        let at = self.character(x, y);
        // Below a checklist that ends the note: into it, as there's no place for a cursor beside it.
        if !m.shift && let Some((list, before)) = self.beside_checklist(at) { return self.enter_checklist(list, before, None); }
        if m.alt { return self.add_cursor(at, clicks); }
        let k = self.line_at(x, y);
        let start = self.ed.content.start(k);
        let on = |r: Option<D2D_RECT_F>, much: f32| r.is_some_and(|r| x >= r.left - much && x < r.right + much && y >= r.top - much && y < r.bottom + much);
        let folded = self.folds.iter().any(|f| self.ed.content.line_of(f.0) == k);
        let beside = x < self.bounds().left && x >= self.bounds().left - MARGIN && self.dots(k).is_some_and(|r| y >= r.top - 6.0 && y < r.bottom + 6.0);
        if self.foldable.contains(&k) && (beside || (folded && on(self.dots(k), 3.0))) { return self.toggle_fold(k, m.shift); }
        if on(self.circle(k), 0.0) { return self.act(Input::ToggleChecked { nested: m.shift, at: Some(start) }); }
        if clicks == 1 && !m.shift && !m.ctrl && self.hold_selected(x, y) { return Ok(()); }
        if clicks == 1 && !m.shift && let Some(on) = self.clickable(x, y) { self.press = Press::Chip { on, from: (x, y) }; return Ok(()); }
        self.extra.clear();
        self.goals.clear();
        // An answer is selected as one piece, the caret waiting at the end of its line.
        if let Some(at) = self.answers.keys().copied().find(|at| on(self.answer_box(*at), 0.0)) {
            self.select(at + 1, at + 1)?;
            self.answer_chosen = Some(at);
            self.say = Some(self.answers[&at].text.clone());
            return Ok(());
        }
        let term = (clicks == 1 && !m.shift && !m.ctrl).then(|| self.terms.iter().copied().find(|t| self.boxes(t.location, t.location + t.length).into_iter().any(|r| on(Some(r), 0.0)))).flatten();
        self.press = Press::Text { before: self.ends(), term };
        self.mouse(if clicks == 2 { WM_LBUTTONDBLCLK } else { WM_LBUTTONDOWN }, x, y, true, m);
        // (RichEdit takes the space after a word with it, and beside a word's end, what's after that.)
        let (from, to) = word(&self.ed.content, at);
        if clicks == 2 && from < to { self.select(from, to)?; }
        Ok(())
    }
    /// The right button: the caret goes where it's clicked, unless that's in what's selected.
    pub fn right_down(&mut self, x: f32, y: f32) -> Result<()> {
        self.close_list();
        self.end_crop(true)?;
        if !self.is_cell && (self.table_right_down(x, y)? || self.checklist_right_down(x, y)?) { return Ok(()); }
        // A chip's or an image is selected, so the menu's about it.
        if self.image_right_down(x, y)? { return Ok(()); }
        if let Some(Clicked::Chip(at)) = self.clickable(x, y) && !self.spans().iter().any(|s| at >= s.location && at < s.location + s.length) { return self.set_cursors(&[(at, at + 1)]); }
        let at = self.character(x, y);
        if self.spans().iter().any(|s| at >= s.location && at <= s.location + s.length) || self.answer_chosen.is_some() { return Ok(()); }
        let at = self.settled(at, at, false);
        self.set_cursors(&[(at, at)])
    }
    pub fn moved(&mut self, x: f32, y: f32, m: &Mods) -> Result<()> {
        if self.crop_moved(x, y, m)? { return Ok(()); }
        match self.press { Press::Image { .. } => return self.image_moved(x, y), Press::Table { .. } => return self.table_moved(x, y), Press::Spots { .. } => return self.spots_moved(x, y), _ => {} }
        if self.cell.as_ref().is_some_and(|c| c.view.press != Press::None) { return self.in_cell(|v| v.moved(x, y, m)); }
        if self.list_pressed() {
            let v = self.inner_mut().unwrap();
            v.moved(x, y, m)?;
            // (The note makes room for one of its images that's another size.)
            return if v.sizing.is_some() { self.lay_out() } else { Ok(()) };
        }
        match self.press.clone() {
            Press::Adding { from: Some(from), before, dragged } => {
                let to = self.settled(self.character(x, y), from, false);
                self.press = Press::Adding { from: Some(from), dragged: dragged || to != from, before: before.clone() };
                return self.set_cursors(&[&[(from, to)][..], &before].concat());
            }
            Press::Chip { from, .. } => {
                if (x - from.0).abs() + (y - from.1).abs() < 5.0 { return Ok(()); }
                (self.extra, self.goals) = (vec![], vec![]);
                // (RichEdit would take hold of the chip itself.)
                let at = self.character(from.0, from.1);
                self.press = Press::Adding { from: Some(at), before: vec![], dragged: true };
                return self.moved(x, y, m);
            }
            Press::Held { from } => self.held_moved(x, y, from),
            Press::Text { .. } => { self.mouse(WM_MOUSEMOVE, x, y, true, m); self.lit = true; }
            _ => {}
        }
        let k = self.line_at(x, y);
        self.hovered = self.cross(k).filter(|r| y >= r.top && y < r.bottom).map(|_| k);
        self.hover_chip(x, y);
        self.hover_done(x, y)
    }
    pub fn up(&mut self, x: f32, y: f32, m: &Mods) -> Result<()> {
        if self.crop_up()? { return Ok(()); }
        match self.press { Press::Image { .. } => return self.image_up(), Press::Table { .. } => return self.table_up(m), Press::Spots { .. } => return self.spots_up(), _ => {} }
        if self.cell.as_ref().is_some_and(|c| c.view.press != Press::None) { return self.in_cell(|v| v.up(x, y, m)); }
        if self.list_pressed() { return self.list_up(x, y, m); }
        match std::mem::take(&mut self.press) {
            Press::Adding { from: Some(from), mut before, dragged: false } if before.len() > 1 => {
                // A click on a caret that was already there, when there are others, takes it away.
                if let Some(k) = before.iter().position(|c| *c == (from, from)) {
                    before.remove(k);
                    // (The last one added is the main one then.)
                    if k == 0 && let Some(last) = before.pop() { before.insert(0, last); }
                    self.set_cursors(&before)?;
                }
                Ok(())
            }
            Press::Chip { on, from } => self.clicked(on, from),
            Press::Held { .. } => self.held_up(x, y, m),
            Press::Text { before, term } => {
                self.mouse(WM_LBUTTONUP, x, y, false, m);
                self.settle()?;
                let now = self.selected();
                if let Some(term) = term && now.length == 0 {
                    // A second click puts the caret in it.
                    if span(before) != term { self.select(term.location, term.location + term.length)?; }
                } else if now.length > 0 {
                    // A variable's name selected where it's set: a cursor everywhere it is, to rename it.
                    let uses: Vec<Ends> = self.ed.variable_uses(now).into_iter().map(|s| (s.location, s.location + s.length)).collect();
                    if !uses.is_empty() { self.set_cursors(&uses)?; }
                }
                self.settle_beside()
            }
            _ => Ok(()),
        }
    }
    /// Passes the mouse on to RichEdit.
    fn mouse(&self, message: u32, x: f32, y: f32, down: bool, m: &Mods) {
        // (From out in a wide note's margins, the line beside it.)
        let b = self.bounds();
        let (x, y) = ((x.clamp(b.left - MARGIN, b.right + MARGIN) * self.scale).round() as i32, (y * self.scale).round() as i32);
        // MK_LBUTTON, MK_SHIFT, MK_CONTROL
        let keys = down as usize | (m.shift as usize) << 2 | (m.ctrl as usize) << 3;
        self.send(message, keys, ((y as u32) << 16 | (x as u32 & 0xFFFF)) as isize);
    }

    /// The line at a point: the folded one, beside what it hides.
    pub(crate) fn line_at(&self, x: f32, y: f32) -> usize {
        let at = self.character(x, y);
        self.ed.content.line_of(self.folds.iter().find(|f| at > f.0 && at <= f.1).map_or(at, |f| f.0))
    }

    fn add_cursor(&mut self, at: usize, clicks: u32) -> Result<()> {
        self.ed.break_run();
        self.press = Press::Adding { from: None, before: vec![], dragged: false };
        if self.folds.iter().any(|f| at > f.0 && at < f.1) { return Ok(()); }
        let was = self.cursors();
        if clicks > 1 {
            // The word, or for a triple-click the paragraph, in place of the caret the first click added.
            let c = &self.ed.content;
            let added = if clicks == 2 { word(&self.ed.content, at) } else { let k = c.line_of(at); (c.start(k), c.next(k)) };
            return self.set_cursors(&[&[added][..], &was].concat());
        }
        let at = self.settled(at, at, false);
        // A click in a selection puts a caret there in its place.
        let before: Vec<Ends> = was.into_iter().filter(|c| { let s = span(*c); s.length == 0 || at < s.location || at > s.location + s.length }).collect();
        self.set_cursors(&[&[(at, at)][..], &before].concat())?;
        self.press = Press::Adding { from: Some(at), before, dragged: false };
        Ok(())
    }

    /// Whether the pointer's over text there, rather than something to click.
    pub fn is_text(&self, x: f32, y: f32) -> bool {
        if let Some(is) = self.is_list_text(x, y) { return is; }
        let k = self.line_at(x, y);
        let on = |r: Option<D2D_RECT_F>| r.is_some_and(|r| x >= r.left && x < r.right && y >= r.top && y < r.bottom);
        if self.clickable(x, y).is_some() || self.contents_row(x, y).is_some() || self.stuck_at(y).is_some() { return false; }
        x >= self.bounds().left && self.list_hit(self.bounds(), x, y).is_none() && !on(self.circle(k)) && !on(self.cross(k))
            && !(self.folds.iter().any(|f| self.ed.content.line_of(f.0) == k) && on(self.dots(k)))
    }
}
