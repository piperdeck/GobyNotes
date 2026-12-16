//! Brackets, quotes and backticks that close themselves and wrap a selection (specs/features/auto-pairing.md): the
//! Mac's `insertPair`, `pairsAtCaret` and `wrapSelection`. Smart quotes are the core's here, where the Mac leaves the
//! straight quotes it doesn't pair to macOS's substitution.

use super::content::LineData;
use super::{Editor, Run};
use crate::parse::{Span, is_newline};

const PAIRS: [(char, char); 9] =
    [('(', ')'), ('[', ']'), ('{', '}'), ('<', '>'), ('"', '"'), ('\'', '\''), ('`', '`'), ('“', '”'), ('‘', '’')];

fn closer(c: u16) -> Option<u16> { PAIRS.iter().find(|(o, _)| *o as u16 == c).map(|(_, e)| *e as u16) }
fn is_closer(c: u16) -> bool { PAIRS.iter().any(|(_, e)| *e as u16 == c) }
/// A quote or backtick, which closes with itself.
fn is_self_paired(c: u16) -> bool { closer(c) == Some(c) }

/// The character a pair's setting goes by: the straight quote for a curly one, and the opener for a closer.
fn straight_opener(c: u16) -> u16 {
    match c {
        0x201C | 0x201D => '"' as u16,
        0x2018 | 0x2019 => '\'' as u16,
        _ => PAIRS.iter().find(|(o, e)| *e as u16 == c && o != e).map_or(c, |(o, _)| *o as u16),
    }
}

fn is_word_character(c: u16) -> bool {
    match char::from_u32(c as u32) { Some(ch) => ch.is_alphanumeric(), None => true } // half of a surrogate pair
}

impl Editor {
    /// A typed bracket, quote or backtick: steps over a closer put in automatically, wraps the selection, or puts in
    /// the pair. None: type it as it is.
    pub(super) fn pair(&mut self, c: u16, sel: Span, dash_bullet: Option<usize>, kinds: Option<Vec<String>>) -> Option<(Span, Run)> {
        if !self.settings.auto_pairs.contains(&straight_opener(c)) { return None; }
        let at = sel.location;
        let smart = if self.is_in_code_at(at) { None } else { self.smart_quotes(c) };
        let next = self.content.text.get(at).copied();
        if sel.length == 0 && next.is_some_and(|n| n == c || Some(n) == smart.map(|s| s.1)) && self.closers.contains(&at) {
            self.closers.remove(&at);
            return Some((Span::new(at + 1, 0), Run::Typing));
        }
        let close = smart.map(|s| s.1).or_else(|| closer(c))?;
        let open = smart.map_or(c, |s| s.0);
        if sel.length > 0 { return Some(self.wrap(sel, open, close)); }
        if !self.pairs_at_caret(c, at, dash_bullet) { return None; }
        self.insert(sel, &[open, close], kinds, LineData::default());
        self.closers.insert(at + 1);
        Some((Span::new(at + 1, 0), Run::Typing))
    }

    /// Whether `c` typed at `at` gets its closer too: not where it may be starting a checklist, nor right before
    /// text, nor as an apostrophe, an inch mark or a fence's third backtick.
    fn pairs_at_caret(&self, c: u16, at: usize, dash_bullet: Option<usize>) -> bool {
        let content = &self.content;
        let text = &content.text;
        let line = content.line_of(at);
        let start = content.content_start(line);
        if c == '[' as u16 && at >= start {
            let lead = &text[start..at];
            let dash: Vec<u16> = "-".encode_utf16().collect();
            let dash_space: Vec<u16> = "- ".encode_utf16().collect();
            if lead == dash.as_slice() || lead == dash_space.as_slice()
                || (lead.is_empty() && content.lines[line].name() == "bullet" && dash_bullet == Some(at)) {
                return false;
            }
        }
        if let Some(&n) = text.get(at)
            && !(is_newline(n) || n == ' ' as u16 || n == '\t' as u16 || is_closer(n)) { return false; }
        if is_self_paired(c) && at > 0 {
            let previous = text[at - 1];
            if is_word_character(previous) || previous == c { return false; }
        }
        true
    }

    /// The curly quotes a straight quote pairs as, when smart quotes are on.
    fn smart_quotes(&self, c: u16) -> Option<(u16, u16)> {
        let q = self.settings.smart_quotes?;
        if c == '"' as u16 { Some(q.double) } else if c == '\'' as u16 { Some(q.single) } else { None }
    }

    /// Whether `open` and `close` make a pair, curly quotes included.
    pub(super) fn is_empty_pair(&self, open: u16, close: u16) -> bool {
        closer(open) == Some(close)
            || self.settings.smart_quotes.is_some_and(|q| q.double == (open, close) || q.single == (open, close))
    }

    /// A straight quote typed alone, curled when smart quotes are on and it isn't in code: opening at the start of a
    /// line, after a space or an opening bracket, closing (an apostrophe) anywhere else.
    pub(super) fn curl(&self, typed: Vec<u16>, at: usize) -> Vec<u16> {
        let [c] = typed[..] else { return typed };
        let Some((open, close)) = self.smart_quotes(c) else { return typed };
        if self.is_in_code_at(at) { return typed; }
        let opens = at == 0 || char::from_u32(self.content.text[at - 1] as u32)
            .is_none_or(|p| p.is_whitespace() || "([{<“‘".contains(p));
        vec![if opens { open } else { close }]
    }

    /// Surrounds the selection with the pair, keeping the text selected. A backtick around lines makes them a fenced
    /// code block instead, their styles gone.
    fn wrap(&mut self, sel: Span, open: u16, close: u16) -> (Span, Run) {
        let crosses_lines = self.content.text[sel.location..sel.end()].iter().any(|c| is_newline(*c));
        if open == '`' as u16 && crosses_lines {
            let (first, _) = self.selected_lines(sel);
            let last = self.content.line_of(sel.end().saturating_sub(1).max(sel.location));
            for k in first..=last { self.set_style(k, None); }
            let (start, end) = (self.content.start(first), self.content.end(last));
            let fence: Vec<u16> = "```".encode_utf16().collect();
            let mut closing = vec![super::content::NEWLINE];
            closing.extend(&fence);
            self.insert(Span::new(end, 0), &closing, Some(Vec::new()), LineData::default());
            let mut opening = fence;
            opening.push(super::content::NEWLINE);
            self.insert(Span::new(start, 0), &opening, Some(Vec::new()), LineData::default());
            return (Span::new(start + 4, end - start), Run::Alone);
        }
        let kinds = Some(self.content.kinds_at(sel.location));
        self.insert(Span::new(sel.end(), 0), &[close], kinds.clone(), LineData::default());
        self.insert(Span::new(sel.location, 0), &[open], kinds, LineData::default());
        (Span::new(sel.location + 1, sel.length), Run::Alone)
    }
}
