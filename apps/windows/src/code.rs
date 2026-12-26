//! Code in a note (specs/features/code.md): which lines are code blocks, their colors, numbers and panels, and what's
//! behind inline code. What each part of some code is comes from `syntax.rs`.
use crate::draw::*;
use crate::syntax::{self, Part};
use crate::view::{View, is_emoji};
use goby_core::editor::content::Change;
use goby_core::parse::{Span, code_parser::inline_spans};
use std::collections::{BTreeSet, HashSet};
use windows::core::*;

#[derive(Default)]
pub(crate) struct Code {
    /// Each block's first and last lines, its fences; and the same as places in the text, through changes to it.
    blocks: Vec<(usize, usize)>,
    spans: Vec<(usize, usize)>,
    /// What's what in the blocks, in order; and whether some of that is still being read.
    parts: Vec<Part>,
    waits: bool,
    /// Some of the note has been in code's font.
    had: bool,
}
impl Code {
    pub fn follow(&mut self, c: &Change) {
        for s in &mut self.spans { *s = (c.map(s.0), c.map(s.1)); }
        self.parts.retain_mut(|p| { (p.0, p.1) = (c.map(p.0), c.map(p.1)); p.1 > p.0 });
    }
    /// The block line `k` is in, by its first and last lines.
    pub fn block(&self, k: usize) -> Option<(usize, usize)> { self.blocks.get(self.blocks.partition_point(|b| b.1 < k)).filter(|b| b.0 <= k).copied() }
    /// The parts that are in some of the text.
    pub fn parts(&self, from: usize, to: usize) -> &[Part] {
        let first = self.parts.partition_point(|p| p.1 <= from);
        &self.parts[first..first + self.parts[first..].partition_point(|p| p.0 < to)]
    }
}

impl View {
    /// Works out the code blocks after a change, and gives the lines that look different for it.
    pub(crate) fn find_code(&mut self) -> BTreeSet<usize> {
        let c = &self.ed.content;
        let mut dirty = BTreeSet::new();
        let blocks = c.fenced_blocks();
        if blocks.is_empty() && self.code.blocks.is_empty() { return dirty; }
        let spans: Vec<(usize, usize)> = blocks.iter().map(|b| (c.start(b.0), c.end(b.1))).collect();
        if spans != self.code.spans {
            let inside = |of: &[(usize, usize)], at: usize| of.get(of.partition_point(|s| s.1 < at)).is_some_and(|s| s.0 <= at);
            dirty.extend((0..c.line_count()).filter(|k| inside(&spans, c.start(*k)) != inside(&self.code.spans, c.start(*k))));
            // (A fence is fainter than what's in the block.)
            for (a, b) in blocks.iter().chain(&self.code.blocks) { dirty.extend([*a, *b].into_iter().filter(|k| *k < c.line_count())); }
        }
        let (mut parts, mut waits) = (vec![], false);
        for (a, b) in &blocks {
            let (from, to) = (c.start(a + 1), c.start(*b));
            let language = String::from_utf16_lossy(&c.text[c.content_start(*a) + 3..c.end(*a)]);
            if language.is_empty() || to <= from { continue; }
            match syntax::parts(&language, &c.text[from..to]) {
                Some(all) => parts.extend(all.iter().map(|p| (p.0 + from, p.1 + from, p.2))),
                // Until it's been read, as it was.
                None => { waits = true; parts.extend(self.code.parts(from, to).iter().map(|p| (p.0.max(from), p.1.min(to), p.2))); }
            }
        }
        if parts != self.code.parts {
            let (was, now): (HashSet<&Part>, HashSet<&Part>) = (self.code.parts.iter().collect(), parts.iter().collect());
            for p in was.symmetric_difference(&now) { dirty.extend(c.line_of(p.0.min(c.text.len()))..=c.line_of(p.1.min(c.text.len()))); }
        }
        self.code = Code { blocks, spans, parts, waits, had: self.code.had };
        dirty
    }
    /// Some code has been read: it takes its colors.
    pub fn recolor(&mut self) -> Result<()> { if self.code.waits && !self.is_composing() { self.lay_out() } else { Ok(()) } }

    /// Code's font, on its runs; and the note's own back where there was code.
    pub(crate) fn style_code(&mut self, runs: &[(usize, usize, crate::view::Face)]) -> Result<()> {
        if !self.code.had && !runs.iter().any(|r| r.2.code) { return Ok(()); }
        self.code.had = true;
        let text = &self.ed.content.text;
        for (a, b, face) in runs {
            // (Emoji keep theirs.)
            let mut at = *a;
            while at < *b {
                let plain = |at: usize| at >= text.len() || !is_emoji(text, at);
                let mut to = at + 1;
                while to < *b && plain(to) == plain(at) { to += 1; }
                if plain(at) { unsafe {
                    let f = self.range(at, to)?.GetFont()?;
                    if face.code { f.SetName(&BSTR::from(self.look.code))?; }
                    // (One RichEdit picked for a script is left. A run of several has been code in part.)
                    else if f.GetName().is_ok_and(|n| n == self.look.code || n.is_empty()) { f.SetName(&BSTR::from(self.look.face))?; }
                } }
                at = to;
            }
        }
        Ok(())
    }

    /// How a line's indented.
    pub(crate) fn place_of(&self, k: usize) -> (usize, bool, bool, bool) {
        let c = &self.ed.content;
        (c.indent(k), c.lines[k].has_marker(), c.lines[k].heading() > 0 && k > 0 && !self.is_cell, self.code.block(k).is_some())
    }
    pub(crate) fn left(&self, (tabs, marker, _, code): (usize, bool, bool, bool)) -> f32 {
        if code { return self.gutter() + tabs as f32 * self.tab(); }
        tabs as f32 * INDENT + if marker { MARKER } else { 0.0 }
    }
    /// The room at a code block's left, for its lines' numbers if they have them.
    fn gutter(&self) -> f32 { if self.look.numbered { (self.look.size * 2.1).round() } else { 6.0 } }
    /// Four of code's spaces.
    pub(crate) fn tab(&self) -> f32 { self.gfx.text(&[b'0' as u16; 4], self.look.code, self.look.size, false, 1e4).map_or(INDENT, |t| measure(&t).0) }

    /// Panels behind code blocks, with their numbers, and what's behind inline code.
    pub(crate) fn draw_code(&self, pen: &Pen, lines: &[(usize, f32, f32)]) {
        let (c, b, l) = (&self.ed.content, self.bounds(), self.look);
        let (mut last, font) = (None, HSTRING::from(l.code));
        for (k, _, y) in lines {
            let Some(block) = self.code.block(*k) else {
                let start = c.content_start(*k);
                for s in inline_spans(&c.text, Span::new(start, c.end(*k) - start)) { for r in self.boxes(s.location, s.location + s.length) { pen.round(r, 3.0, (l.behind_code(), 1.0)); } }
                continue;
            };
            if last.replace(block) != Some(block) && let (Some(top), Some(bottom)) = (self.top(c.content_start(block.0)), self.bottom(c.end(block.1))) {
                pen.round(rect(b.left - 4.0, top - 1.0, b.right, bottom + 1.0), 6.0, (l.behind_code(), 1.0));
            }
            if !l.numbered || *k == block.0 || *k == block.1 { continue; }
            if let Ok(t) = self.gfx.line(&(k - block.0).to_string(), PCWSTR(font.as_ptr()), l.size * 0.8, 400, 60.0) {
                let (w, _, ascent) = measure(&t);
                pen.text(&t, b.left + self.gutter() - 8.0 - w, y - ascent, l.faint());
            }
        }
    }
}
