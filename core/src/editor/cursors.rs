//! Several cursors (specs/features/multi-cursor.md): the Mac's `NoteTextView+MultiCursor.swift`. Inputs that act where
//! the cursor is run their rule at each cursor in turn, the others moving through its changes; those about lines or
//! formatting take every selection together. Either way it's one undo step.

use super::content::{Change, Content, NEWLINE};
use super::{Editor, Input, Made, Run};
use crate::note::Note;
use crate::parse::Span;

/// Cursors that overlap or meet made one, the main one first, then the rest in the text's order.
pub fn merged(selection: &[Span]) -> Vec<Span> {
    let mut all: Vec<(Span, bool)> = selection.iter().enumerate().map(|(k, s)| (*s, k == 0)).collect();
    all.sort_by_key(|(s, _)| *s);
    let mut out: Vec<(Span, bool)> = Vec::new();
    for (s, main) in all {
        if let Some((last, last_main)) = out.last_mut()
            && (s.location < last.end() || s.location == last.location || (s.length == 0 && s.location == last.end())) {
            last.length = last.end().max(s.end()) - last.location;
            *last_main |= main;
            continue;
        }
        out.push((s, main));
    }
    out.sort_by_key(|(_, main)| !main);
    out.into_iter().map(|(s, _)| s).collect()
}

/// Where a position goes when another cursor's change is made. Text put back with other formatting moves nothing;
/// `stays`: the position is before that cursor, so what's put in right at it goes after it.
pub(super) fn carried(c: &Change, p: usize, stays: bool) -> usize {
    if c.removed > 0 && c.removed == c.text.len() { return p; }
    if stays && p <= c.at { return p; }
    if stays && p < c.at + c.removed { return c.at; }
    c.map(p)
}

/// `s` after the changes `pending[from..]`.
pub(super) fn carry(s: Span, changes: &[Made], stays: bool) -> Span {
    changes.iter().fold(s, |s, made| {
        let (a, b) = (carried(&made.change, s.location, stays), carried(&made.change, s.end(), stays));
        Span::new(a, b.saturating_sub(a))
    })
}

/// The parts as lines of one content.
pub(super) fn joined(parts: Vec<Content>) -> Content {
    let mut out: Option<Content> = None;
    for p in parts {
        let Some(all) = out.as_mut() else { out = Some(p); continue };
        let end = all.text.len();
        let mut lines = vec![all.lines.last().cloned().unwrap_or_default()];
        lines.extend(p.lines.iter().cloned());
        let mut text = super::content::Fragment { text: vec![NEWLINE], ..Default::default() };
        text.append(p.fragment(Span::new(0, p.text.len())));
        all.apply(&Change { at: end, removed: 0, text: text.text, marks: text.marks, objects: text.objects, lines });
    }
    out.unwrap_or_else(|| Content::plain(""))
}

impl Editor {
    /// Does `input` at every cursor of `selection` (the main one first; more than one). None: nothing done.
    pub(super) fn at_each(&mut self, input: Input, selection: Vec<Span>, typing: Option<Vec<String>>, dashes: &[usize]) -> Option<(Vec<Span>, Run)> {
        let typed = match &input { Input::Type { text, .. } => Some(text.clone()), _ => None };
        // Every caret types with the main one's formatting.
        let typing = Some(typing.unwrap_or_else(|| self.kinds_before(selection[0].location)));
        let mut order: Vec<usize> = (0..selection.len()).collect();
        order.sort_by_key(|&i| selection[i]);
        let mut inputs = self.shares(input, &selection, &order);
        let dashed: Vec<bool> = selection.iter().map(|s| dashes.contains(&s.location)).collect();
        let mut at = selection;
        // Carets another cursor's deletion has taken in, which have nothing left to do.
        let mut gone = vec![false; at.len()];
        let mut run: Option<Run> = None;
        self.several = true;
        for n in 0..order.len() {
            let i = order[n];
            if gone[i] { continue; }
            let Some(input) = inputs[i].take() else { continue };
            let from = self.pending.len();
            let here = at[i];
            let done = self.act(input, here, typing.clone(), dashed[i].then_some(here.location));
            self.carry_others(&mut at, &mut gone, &order, n, from);
            if let Some((after, r)) = done {
                at[i] = after;
                run = Some(if run.is_none_or(|was| was == r) { r } else { Run::Alone });
            }
        }
        // What's typed can start a list, at each caret; that's a step of its own after the typing, as at one.
        let mut main_typing = None;
        if let (Some(text), Some(typed_run)) = (typed, run) && matches!(text.as_str(), " " | "[" | "]") {
            self.held = Some(at.clone());
            let mut bullets = Vec::new();
            for n in 0..order.len() {
                let i = order[n];
                if at[i].length > 0 { continue; }
                let from = self.pending.len();
                let dash = dashed[i].then(|| at[i].location.saturating_sub(1));
                let Some((after, r)) = self.typed_trigger(&text, at[i].location, dash, typed_run) else { continue };
                // (The first of them ended the typing's step, so there may be fewer changes than there were.)
                let from = from.min(self.pending.len().saturating_sub(self.trigger_changes));
                self.carry_others(&mut at, &mut gone, &order, n, from);
                at[i] = after;
                run = Some(r);
                if !std::mem::take(&mut self.dash_bullets).is_empty() { bullets.push(i); }
                if i == 0 { main_typing = self.typing.take(); }
            }
            self.held = None;
            self.dash_bullets = bullets.into_iter().map(|i| at[i].location).collect();
            self.typing = main_typing.map(|(_, kinds)| (at[0].location, kinds));
        }
        self.several = false;
        Some((at, run?))
    }

    /// Moves every cursor but the `n`th of `order` through the changes since `from`.
    fn carry_others(&self, at: &mut [Span], gone: &mut [bool], order: &[usize], n: usize, from: usize) {
        for (m, &j) in order.iter().enumerate() {
            if m == n { continue; }
            for c in &self.pending[from..] {
                let (p, change) = (at[j].location, &c.change);
                if at[j].length == 0 && change.removed != change.text.len() && p > change.at && p < change.at + change.removed { gone[j] = true; }
                at[j] = carry(at[j], std::slice::from_ref(c), m < n);
            }
        }
    }

    /// What each cursor does for `input` (none: nothing). Pasted lines are shared out, one to a cursor from the top,
    /// the last taking what's left; one line goes in at every cursor. Objects go in at the main cursor only.
    fn shares(&self, input: Input, selection: &[Span], order: &[usize]) -> Vec<Option<Input>> {
        let count = selection.len();
        let main_only = |input: Input| { let mut v = vec![None; count]; v[0] = Some(input); v };
        let share = |pieces: Vec<Input>| {
            let mut v = vec![None; count];
            for (n, &i) in order.iter().enumerate() { v[i] = if pieces.len() == 1 { pieces.first().cloned() } else { pieces.get(n).cloned() }; }
            v
        };
        match input {
            Input::Paste { text, plain } => {
                let text = text.replace("\r\n", "\n").replace('\r', "\n");
                if !plain && self.imported(&text).has_line_objects() { return main_only(Input::Paste { text, plain }); }
                let lines: Vec<&str> = text.strip_suffix('\n').unwrap_or(&text).splitn(count, '\n').collect();
                share(lines.into_iter().map(|l| Input::Paste { text: l.into(), plain }).collect())
            }
            Input::PasteNote { ref note } | Input::PasteRich { ref note, .. } => {
                let rich = matches!(input, Input::PasteRich { .. });
                let c = Content::from_note(note.clone());
                let whole = |note| if rich { Input::PasteRich { note, plain: None } } else { Input::PasteNote { note } };
                if c.has_line_objects() || (rich && self.imported_rich(note.clone(), super::markdown::FirstLine::Convert).has_line_objects()) { return main_only(input); }
                let last = if c.line_count() > 1 && c.start(c.line_count() - 1) == c.text.len() { c.line_count() - 1 } else { c.line_count() };
                let piece = |first: usize, end: usize| -> Note { c.part(Span::new(c.start(first), c.end(end) - c.start(first))).to_note() };
                share((0..last.min(count)).map(|k| whole(piece(k, if k + 1 == count { last - 1 } else { k }))).collect())
            }
            // All in inline code: it all turns back into text. Otherwise what isn't in code becomes it.
            Input::ToggleCode => {
                let inside: Vec<Option<Span>> = selection.iter().map(|s| self.code_around(*s)).collect();
                let all = inside.iter().all(Option::is_some);
                let mut seen = Vec::new();
                inside.into_iter().zip(selection).map(|(span, s)| {
                    let wanted = if all { !seen.contains(&span) } else { span.is_none() && !self.content.is_in_code(self.content.line_of(s.location)) };
                    seen.push(span);
                    wanted.then_some(Input::ToggleCode)
                }).collect()
            }
            Input::DeleteSelection => selection.iter().map(|s| (s.length > 0).then_some(Input::DeleteSelection)).collect(),
            Input::BreakOut { link } if selection.iter().any(|s| s.length > 0) => selection.iter().enumerate()
                .map(|(n, s)| if n == 0 { Some(Input::InsertObject { list: "links".into(), json: link.clone() }) } else { (s.length > 0).then_some(Input::DeleteSelection) }).collect(),
            input @ (Input::Type { .. } | Input::Return | Input::LineBreak | Input::Tab | Input::Backspace | Input::Delete
                | Input::DeleteWordBackward | Input::DeleteWordForward) => vec![Some(input); count],
            input => main_only(input),
        }
    }
}
