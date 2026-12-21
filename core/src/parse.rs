//! The text parsers a note's file needs: lines, list markers, headings, code and tags (format/NoteFormat.md, "Text").
//! Ports of the Mac's `LineParser`, `CodeParser`, `HeadingParser` and `TagParser` (apps/macos/Sources/SticklerCore),
//! with the same names, so they can be read side by side. Text is UTF-16, as offsets are everywhere in Stickler.
//! Step 5 of the core (specs/initiatives/rust-core.md) moves the rest of the parsers here.

/// A UTF-16 range: `location` and `length`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Span {
    pub location: usize,
    pub length: usize,
}

impl Span {
    pub fn new(location: usize, length: usize) -> Self { Span { location, length } }
    pub fn end(&self) -> usize { self.location + self.length }
    pub fn contains(&self, at: usize) -> bool { at >= self.location && at < self.end() }
    pub fn intersects(&self, other: &Span) -> bool { self.location < other.end() && other.location < self.end() }
}

const TAB: u16 = 0x09;
const NEWLINE: u16 = 0x0A;
const OBJECT: u16 = 0xFFFC;

/// A list marker or quote mark at the start of a line (after any indentation tabs), as formatVersion 1 kept them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Marker { Bullet, Unchecked, Checked, Quote, Numbered }

impl Marker {
    pub fn text(self) -> &'static str {
        match self {
            Marker::Bullet => "• ",
            Marker::Unchecked => "[ ] ",
            Marker::Checked => "[x] ",
            Marker::Quote => "> ",
            Marker::Numbered => "\u{FFFC}\u{2002}",
        }
    }
    pub fn len(self) -> usize { self.text().encode_utf16().count() }
}

/// The structural prefix of one paragraph: `\t* (marker)?`.
#[derive(Debug, Clone, Copy)]
pub struct LinePrefix {
    /// The paragraph, with its line break if it has one.
    pub paragraph: Span,
    /// Where its text ends, before the line break.
    pub content_end: usize,
    pub indent: usize,
    pub marker: Option<Marker>,
}

impl LinePrefix {
    pub fn start(&self) -> usize { self.paragraph.location }
    pub fn marker_location(&self) -> usize { self.start() + self.indent }
    pub fn content_start(&self) -> usize { self.start() + self.indent + self.marker.map_or(0, Marker::len) }
    pub fn content(&self) -> Span {
        Span::new(self.content_start(), self.content_end.saturating_sub(self.content_start()))
    }
    pub fn marker_range(&self) -> Option<Span> { self.marker.map(|m| Span::new(self.marker_location(), m.len())) }
}

pub fn is_newline(c: u16) -> bool { matches!(c, 0x0A | 0x0D | 0x2028 | 0x2029) }

/// Where each line starts: lines are separated by `\n` alone (format/NoteFormat.md, "Lines").
pub fn line_starts(s: &[u16]) -> Vec<usize> {
    std::iter::once(0).chain(s.iter().enumerate().filter(|(_, c)| **c == NEWLINE).map(|(i, _)| i + 1)).collect()
}

/// The line holding `location`.
pub fn line_of(location: usize, starts: &[usize]) -> usize { starts.partition_point(|s| *s <= location).saturating_sub(1) }

/// The paragraph (with its line break) holding `location`, as `NSString.paragraphRange` finds it: any line or paragraph
/// separator ends one.
pub fn paragraph_range(s: &[u16], location: usize) -> Span {
    let at = location.min(s.len());
    let mut start = at;
    while start > 0 && !is_newline(s[start - 1]) { start -= 1; }
    let mut end = at;
    while end < s.len() && !is_newline(s[end]) { end += 1; }
    if end < s.len() { end += 1; }
    Span::new(start, end - start)
}

/// Every paragraph of `s` in order, each with its line break.
pub fn paragraphs(s: &[u16]) -> Vec<Span> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < s.len() {
        let p = paragraph_range(s, at);
        at = p.end();
        out.push(p);
    }
    out
}

pub mod line_parser {
    use super::*;

    pub fn parse(s: &[u16], paragraph: Span) -> LinePrefix {
        let mut content_end = paragraph.end();
        while content_end > paragraph.location && is_newline(s[content_end - 1]) { content_end -= 1; }
        let mut i = paragraph.location;
        while i < content_end && s[i] == TAB { i += 1; }
        LinePrefix { paragraph, content_end, indent: i - paragraph.location, marker: marker_at(s, i, content_end) }
    }

    pub fn marker_at(s: &[u16], i: usize, end: usize) -> Option<Marker> {
        let at = |k: usize| s[i + k];
        if i + 2 <= end && at(0) == '>' as u16 && at(1) == ' ' as u16 { return Some(Marker::Quote); }
        if i + 2 <= end && at(0) == 0x2022 && at(1) == ' ' as u16 { return Some(Marker::Bullet); }
        if i + 2 <= end && at(0) == OBJECT && at(1) == 0x2002 { return Some(Marker::Numbered); }
        if i + 4 <= end && at(0) == '[' as u16 && at(2) == ']' as u16 && at(3) == ' ' as u16 {
            return match at(1) {
                0x20 => Some(Marker::Unchecked),
                0x78 | 0x58 => Some(Marker::Checked),
                _ => None,
            };
        }
        None
    }
}

pub mod heading_parser {
    use super::*;
    pub const MAX_LEVEL: usize = 6;

    /// The heading level (1…6) of a paragraph, or 0. List items are never headings.
    pub fn level(s: &[u16], prefix: &LinePrefix) -> usize {
        if prefix.marker.is_some() { return 0; }
        let (start, end) = (prefix.content_start(), prefix.content_end);
        let mut i = start;
        while i < end && s[i] == '#' as u16 { i += 1; }
        let hashes = i - start;
        if (1..=MAX_LEVEL).contains(&hashes) && i < end && s[i] == ' ' as u16 { hashes } else { 0 }
    }
}

pub mod code_parser {
    use super::*;

    fn is_fence(s: &[u16], prefix: &LinePrefix) -> bool {
        if prefix.marker.is_some() { return false; }
        let content = &s[prefix.content().location..prefix.content().end()];
        let ticks = '`' as u16;
        if content.len() < 3 || content[..3] != [ticks; 3] { return false; }
        char::decode_utf16(content[3..].iter().copied())
            .all(|c| c.is_ok_and(|c| c.is_alphanumeric() || "+-#_.".contains(c)))
    }

    /// Every complete fenced block, from its opening fence through its closing one.
    pub fn fenced_blocks(s: &[u16]) -> Vec<Span> {
        let mut blocks = Vec::new();
        let mut open: Option<usize> = None;
        for p in paragraphs(s) {
            if is_fence(s, &line_parser::parse(s, p)) {
                match open.take() {
                    Some(start) => blocks.push(Span::new(start, p.end() - start)),
                    None => open = Some(p.location),
                }
            }
        }
        blocks
    }

    /// Inline code spans in `range` (one paragraph's text), backticks included.
    pub fn inline_spans(s: &[u16], range: Span) -> Vec<Span> {
        let ticks = '`' as u16;
        let mut runs = Vec::new();
        let mut i = range.location;
        while i < range.end() {
            if s[i] != ticks { i += 1; continue; }
            let mut j = i;
            while j < range.end() && s[j] == ticks { j += 1; }
            runs.push(Span::new(i, j - i));
            i = j;
        }
        let mut spans = Vec::new();
        let mut k = 0;
        while k < runs.len() {
            match (k + 1..runs.len()).find(|&c| runs[c].length == runs[k].length) {
                Some(close) => { spans.push(Span::new(runs[k].location, runs[close].end() - runs[k].location)); k = close + 1; }
                None => k += 1,
            }
        }
        spans
    }
}

pub mod tag_parser {
    use super::*;

    /// Whether `c` can be part of a tag's name: `CharacterSet.alphanumerics` (letters, marks and numbers), `_` and `-`.
    /// shortcut: marks are the combining-mark blocks rather than Unicode's mark categories, which Rust's standard
    /// library doesn't have; marks elsewhere that aren't alphabetic end a tag. Use a category table if a name needs one.
    pub fn is_name_character(c: u16) -> bool {
        if c == '_' as u16 || c == '-' as u16 { return true; }
        let Some(ch) = char::from_u32(c as u32) else { return false };
        ch.is_alphanumeric() || matches!(c, 0x0300..=0x036F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF | 0xFE20..=0xFE2F)
    }

    pub fn can_precede(c: u16) -> bool {
        char::from_u32(c as u32).is_some_and(|c| c.is_whitespace() || "([{\"'“‘«".contains(c))
    }

    fn tag(s: &[u16], at: usize, line_start: usize, end: usize, after_tag: bool) -> Option<Span> {
        if at >= s.len() || s[at] != '#' as u16 { return None; }
        if !after_tag && !(at == line_start || can_precede(s[at - 1])) { return None; }
        let mut i = at + 1;
        while i < end && is_name_character(s[i]) { i += 1; }
        let name = &s[at + 1..i];
        if name.is_empty() || !char::decode_utf16(name.iter().copied()).any(|c| c.is_ok_and(char::is_alphabetic)) { return None; }
        Some(Span::new(at, i - at))
    }

    /// The tags in `range` (one paragraph's text), `#` included, skipping `code`.
    pub fn spans(s: &[u16], range: Span, code: &[Span]) -> Vec<Span> {
        let mut spans = Vec::new();
        let mut last_end = None;
        let mut i = range.location;
        while i < range.end() {
            if let Some(c) = code.iter().find(|c| c.contains(i)) { i = c.end(); continue; }
            match tag(s, i, range.location, range.end(), last_end == Some(i)) {
                Some(t) if !code.iter().any(|c| c.intersects(&t)) => {
                    spans.push(t);
                    i = t.end();
                    last_end = Some(i);
                }
                _ => i += 1,
            }
        }
        spans
    }

    /// Every tag in `s`, `#` included, outside code.
    pub fn all_spans(s: &[u16]) -> Vec<Span> {
        let blocks = code_parser::fenced_blocks(s);
        paragraphs(s).into_iter().filter(|p| !blocks.iter().any(|b| b.contains(p.location))).flat_map(|p| {
            let content = line_parser::parse(s, p).content();
            spans(s, content, &code_parser::inline_spans(s, content))
        }).collect()
    }
}
