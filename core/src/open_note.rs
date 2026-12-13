//! The note open in an editor, as the core keeps it: its text and each paragraph's line style, kept up to date by the
//! editor's edits (at most one call per keystroke, specs/initiatives/rust-core.md "API rules"), and what the editor asks
//! about its structure, worked out once per edit. Step 5 of the core.
//!
//! Paragraphs are as `NSString` has them: any line or paragraph separator (`\n`, `\r`, U+2028, U+2029) ends one, so a
//! line broken with U+2028 is two paragraphs with its style. The editor's text is the truth until the editing rules move
//! into the core (step 8); this is its mirror.
//! shortcut: `\r\n` counts as two paragraph breaks where `NSString` counts one; Stickler doesn't write `\r`.

use crate::parse::{Span, is_newline};
use std::sync::Mutex;

/// A paragraph's line style, as the editor has it: `style` (`body`, `heading`, `bullet`, `checklist`, `quote`,
/// `numbered`, or one this version doesn't know, shown as body) and, for a heading, its `level`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ParagraphStyle {
    /// Where the paragraph starts, in UTF-16.
    pub location: u32,
    pub style: String,
    pub level: u32,
}

/// A UTF-16 range.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct TextSpan {
    pub location: u32,
    pub length: u32,
}

impl From<Span> for TextSpan {
    fn from(s: Span) -> Self { TextSpan { location: s.location as u32, length: s.length as u32 } }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct Style {
    style: String,
    level: u32,
}

impl Style {
    /// A list item or quote: a line with a marker, which is never a fence or a heading.
    fn has_marker(&self) -> bool { matches!(self.style.as_str(), "bullet" | "checklist" | "quote" | "numbered") }
}

#[derive(Default)]
struct State {
    text: Vec<u16>,
    /// One per paragraph, in order.
    styles: Vec<Style>,
    /// Worked out since the last edit.
    blocks: Option<Vec<Span>>,
}

#[derive(uniffi::Object, Default)]
pub struct OpenNote {
    state: Mutex<State>,
}

#[uniffi::export]
impl OpenNote {
    /// A note opened with `text`, its paragraphs' styles as `styles` gives them (body where it gives none).
    #[uniffi::constructor]
    pub fn new(text: String, styles: Vec<ParagraphStyle>) -> std::sync::Arc<Self> {
        let text: Vec<u16> = text.encode_utf16().collect();
        let count = paragraph_count(&text);
        let note = OpenNote { state: Mutex::new(State { text, styles: vec![Style::default(); count], blocks: None }) };
        note.set_styles(styles);
        std::sync::Arc::new(note)
    }

    /// The characters from `location` (`length` of them) replaced by `replacement`. Paragraphs it makes take the style
    /// of the one it starts in, until `set_styles` says otherwise.
    pub fn edit(&self, location: u32, length: u32, replacement: String) {
        let mut s = self.state.lock().unwrap();
        let (at, end) = (location as usize, (location + length) as usize);
        if end > s.text.len() { return; }
        let new: Vec<u16> = replacement.encode_utf16().collect();
        let first = s.text[..at].iter().filter(|c| is_newline(**c)).count();
        let removed = s.text[at..end].iter().filter(|c| is_newline(**c)).count();
        let added = new.iter().filter(|c| is_newline(**c)).count();
        let kept = s.styles.get(first).cloned().unwrap_or_default();
        let from = (first + 1).min(s.styles.len());
        let to = (first + 1 + removed).min(s.styles.len());
        s.styles.splice(from..to, std::iter::repeat_n(kept, added));
        s.text.splice(at..end, new);
        s.blocks = None;
    }

    /// Paragraphs' styles, each found by where it starts.
    pub fn set_styles(&self, styles: Vec<ParagraphStyle>) {
        if styles.is_empty() { return; }
        let mut s = self.state.lock().unwrap();
        let mut sorted = styles;
        sorted.sort_by_key(|p| p.location);
        // One pass over the text, counting paragraphs up to each location.
        let (mut index, mut at) = (0, 0usize);
        for p in sorted {
            let target = (p.location as usize).min(s.text.len());
            index += s.text[at..target].iter().filter(|c| is_newline(**c)).count();
            at = target;
            if let Some(slot) = s.styles.get_mut(index) { *slot = Style { style: p.style, level: p.level }; }
        }
        s.blocks = None;
    }

    /// Every complete fenced code block, from its opening ``` line through its closing one (`CodeParser.fencedBlocks`).
    pub fn fenced_blocks(&self) -> Vec<TextSpan> {
        let mut s = self.state.lock().unwrap();
        if s.blocks.is_none() { s.blocks = Some(fenced_blocks(&s.text, &s.styles)); }
        s.blocks.as_ref().unwrap().iter().map(|b| (*b).into()).collect()
    }

    /// The text as the core has it, for checking the mirror.
    pub fn text(&self) -> String { String::from_utf16_lossy(&self.state.lock().unwrap().text) }
}

/// Paragraphs: a text with n breaks has n + 1 (the last one empty after a final break).
fn paragraph_count(text: &[u16]) -> usize { text.iter().filter(|c| is_newline(**c)).count() + 1 }

/// A fence line: no list or quote style, then (after any tabs) ``` and an optional language name.
fn is_fence(text: &[u16], start: usize, end: usize, style: &Style) -> bool {
    if style.has_marker() { return false; }
    let mut i = start;
    while i < end && text[i] == 0x09 { i += 1; }
    let content = &text[i..end];
    let tick = '`' as u16;
    content.len() >= 3 && content[..3] == [tick; 3]
        && char::decode_utf16(content[3..].iter().copied()).all(|c| c.is_ok_and(|c| c.is_alphabetic() || c.is_numeric() || "+-#_.".contains(c)))
}

fn fenced_blocks(text: &[u16], styles: &[Style]) -> Vec<Span> {
    let mut blocks = Vec::new();
    let mut open: Option<usize> = None;
    let (mut start, mut index) = (0, 0);
    while start < text.len() {
        let mut end = start;
        while end < text.len() && !is_newline(text[end]) { end += 1; }
        let next = if end < text.len() { end + 1 } else { end };
        let default = Style::default();
        if is_fence(text, start, end, styles.get(index).unwrap_or(&default)) {
            match open.take() {
                Some(o) => blocks.push(Span::new(o, next - o)),
                None => open = Some(start),
            }
        }
        start = next;
        index += 1;
    }
    blocks
}

#[cfg(test)]
mod tests {
    use super::*;

    fn style(location: u32, style: &str) -> ParagraphStyle { ParagraphStyle { location, style: style.into(), level: 0 } }

    #[test]
    fn fences_follow_edits_and_styles() {
        let n = OpenNote::new("a\n```\ncode\n```\nb".into(), vec![]);
        assert_eq!(n.fenced_blocks(), [TextSpan { location: 2, length: 13 }]);
        // A list item is never a fence.
        n.set_styles(vec![style(2, "bullet")]);
        assert_eq!(n.fenced_blocks(), []);
        n.set_styles(vec![style(2, "body")]);
        // Typing a line break inside the block, then a language on the opening fence.
        n.edit(7, 0, "x\n".into());
        assert_eq!(n.text(), "a\n```\ncx\node\n```\nb");
        n.edit(5, 0, "swift".into());
        assert_eq!(n.fenced_blocks(), [TextSpan { location: 2, length: 20 }]);
        // Deleting one of the closing fence's backticks, and it's no fence.
        n.edit(18, 1, "".into());
        assert_eq!(n.fenced_blocks(), []);
        // A new paragraph takes its first one's style until told.
        n.set_styles(vec![style(0, "quote")]);
        n.edit(1, 0, "\n```\n".into());
        assert_eq!(n.fenced_blocks(), []);
    }
}
