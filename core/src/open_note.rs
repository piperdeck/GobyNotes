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
    /// A Done section's header: the paragraph is one U+FFFC, a smart checklist's Done mark.
    pub done: bool,
}

/// A folded paragraph and what it hides.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct FoldSection {
    pub paragraph: TextSpan,
    pub hidden: TextSpan,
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
    done: bool,
}

impl Style {
    /// A list item or quote: a line with a marker, which is never a fence or a heading.
    fn has_marker(&self) -> bool { matches!(self.style.as_str(), "bullet" | "checklist" | "quote" | "numbered") }
    /// Its heading level, 1–6, or 0.
    fn heading(&self) -> usize { if self.style == "heading" { (self.level as usize).clamp(1, 6) } else { 0 } }
}

/// A paragraph: where it starts, where its text ends (before its break), and where the next starts.
#[derive(Debug, Clone, Copy)]
struct Para { start: usize, end: usize, next: usize }

#[derive(Default, Clone)]
struct State {
    text: Vec<u16>,
    /// One per paragraph, in order.
    styles: Vec<Style>,
    /// Worked out since the last edit.
    blocks: Option<Vec<Span>>,
}

#[derive(Default)]
struct Mirror {
    /// The text and styles as of the editor's last edit.
    base: State,
    /// With a batch of edits the editor hasn't finished (`preview`), until its next edit.
    pending: Option<State>,
}

impl Mirror {
    /// What questions are answered from.
    fn current(&mut self) -> &mut State { self.pending.as_mut().unwrap_or(&mut self.base) }
}

#[derive(uniffi::Object, Default)]
pub struct OpenNote {
    state: Mutex<Mirror>,
}

impl State {
    fn edit(&mut self, location: u32, length: u32, replacement: &str) {
        let (at, end) = (location as usize, (location + length) as usize);
        if end > self.text.len() { return; }
        let new: Vec<u16> = replacement.encode_utf16().collect();
        let first = self.text[..at].iter().filter(|c| is_newline(**c)).count();
        let removed = self.text[at..end].iter().filter(|c| is_newline(**c)).count();
        let added = new.iter().filter(|c| is_newline(**c)).count();
        let kept = self.styles.get(first).cloned().unwrap_or_default();
        let from = (first + 1).min(self.styles.len());
        let to = (first + 1 + removed).min(self.styles.len());
        self.styles.splice(from..to, std::iter::repeat_n(kept, added));
        self.text.splice(at..end, new);
        self.blocks = None;
    }

    fn set_styles(&mut self, mut styles: Vec<ParagraphStyle>) {
        if styles.is_empty() { return; }
        styles.sort_by_key(|p| p.location);
        // One pass over the text, counting paragraphs up to each location.
        let (mut index, mut at) = (0, 0usize);
        for p in styles {
            let target = (p.location as usize).min(self.text.len());
            index += self.text[at..target].iter().filter(|c| is_newline(**c)).count();
            at = target;
            if let Some(slot) = self.styles.get_mut(index) { *slot = Style { style: p.style, level: p.level, done: p.done }; }
        }
        self.blocks = None;
    }

    fn blocks(&mut self) -> &[Span] {
        if self.blocks.is_none() { self.blocks = Some(fenced_blocks(&self.text, &self.styles)); }
        self.blocks.as_ref().unwrap()
    }
}

#[uniffi::export]
impl OpenNote {
    /// A note opened with `text`, its paragraphs' styles as `styles` gives them (body where it gives none).
    #[uniffi::constructor]
    pub fn new(text: String, styles: Vec<ParagraphStyle>) -> std::sync::Arc<Self> {
        let text: Vec<u16> = text.encode_utf16().collect();
        let count = paragraph_count(&text);
        let note = OpenNote { state: Mutex::new(Mirror { base: State { text, styles: vec![Style::default(); count], blocks: None }, pending: None }) };
        note.set_styles(styles);
        std::sync::Arc::new(note)
    }

    /// The characters from `location` (`length` of them) replaced by `replacement`. Paragraphs it makes take the style
    /// of the one it starts in, until `set_styles` says otherwise.
    pub fn edit(&self, location: u32, length: u32, replacement: String) {
        let mut m = self.state.lock().unwrap();
        m.pending = None;
        m.base.edit(location, length, &replacement);
    }

    /// Paragraphs' styles, each found by where it starts.
    pub fn set_styles(&self, styles: Vec<ParagraphStyle>) {
        let mut m = self.state.lock().unwrap();
        m.pending = None;
        m.base.set_styles(styles);
    }

    /// What the editor has changed in a batch of edits it hasn't finished: the characters from `location` (`length` of
    /// them, as of the last edit) now `replacement` (none when only attributes changed), and the styles of the
    /// paragraphs it touched. Answers are about that until the batch's edit comes.
    pub fn preview(&self, location: u32, length: u32, replacement: Option<String>, styles: Vec<ParagraphStyle>) {
        let mut m = self.state.lock().unwrap();
        let mut pending = m.base.clone();
        if let Some(r) = replacement { pending.edit(location, length, &r); }
        pending.set_styles(styles);
        m.pending = Some(pending);
    }

    /// Every complete fenced code block, from its opening ``` line through its closing one (`CodeParser.fencedBlocks`).
    pub fn fenced_blocks(&self) -> Vec<TextSpan> {
        self.state.lock().unwrap().current().blocks().iter().map(|b| (*b).into()).collect()
    }

    /// What folding the paragraph starting at `location` hides, or none when nothing's under it (`FoldParser.hiddenRange`):
    /// a heading, everything up to the next heading of the same or a higher level but the blank lines just before it;
    /// a Done header, its items; any other paragraph, the lines straight after it indented deeper. Never in code.
    pub fn hidden_range(&self, location: u32) -> Option<TextSpan> {
        let mut m = self.state.lock().unwrap();
        let s = m.current();
        let blocks = s.blocks().to_vec();
        let paras = paragraphs(&s.text);
        let k = paras.iter().position(|p| p.start == location as usize)?;
        hidden(&s.text, &s.styles, &paras, &blocks, k).map(Into::into)
    }

    /// Every folded paragraph with something to hide, and what it hides (`FoldParser.sections`). Which paragraphs are
    /// folded is the editor's to say (`folded`, where they start): it keeps that with the text, not as part of a line.
    pub fn fold_sections(&self, folded: Vec<u32>) -> Vec<FoldSection> {
        let mut m = self.state.lock().unwrap();
        let s = m.current();
        let blocks = s.blocks().to_vec();
        let paras = paragraphs(&s.text);
        (0..paras.len()).filter(|&k| folded.contains(&(paras[k].start as u32))).filter_map(|k| {
            let hidden = hidden(&s.text, &s.styles, &paras, &blocks, k)?;
            let p = paras[k];
            Some(FoldSection { paragraph: Span::new(p.start, p.next - p.start).into(), hidden: hidden.into() })
        }).collect()
    }

    /// Each paragraph's style as the core has it (`style level`, `done`), for checking the mirror.
    pub fn debug_styles(&self) -> Vec<String> {
        self.state.lock().unwrap().current().styles.iter()
            .map(|s| format!("{} {}{}", s.style, s.level, if s.done { " done" } else { "" })).collect()
    }

    /// The text as the core has it, for checking the mirror.
    pub fn text(&self) -> String { String::from_utf16_lossy(&self.state.lock().unwrap().current().text) }
}

fn paragraphs(text: &[u16]) -> Vec<Para> {
    let mut out = Vec::new();
    let mut start = 0;
    loop {
        let mut end = start;
        while end < text.len() && !is_newline(text[end]) { end += 1; }
        let next = if end < text.len() { end + 1 } else { end };
        out.push(Para { start, end, next });
        if next >= text.len() {
            if next > start && next == text.len() && end < text.len() { out.push(Para { start: next, end: next, next }); }
            break;
        }
        start = next;
    }
    out
}

fn indent(text: &[u16], p: &Para) -> usize { text[p.start..p.end].iter().take_while(|c| **c == 0x09).count() }

/// No marker, and nothing but spaces in its text.
fn is_blank(text: &[u16], p: &Para, style: &Style) -> bool {
    !style.has_marker() && char::decode_utf16(text[p.start..p.end].iter().copied()).all(|c| c.is_ok_and(|c| c.is_whitespace() && c != '\u{2028}'))
}

fn hidden(text: &[u16], styles: &[Style], paras: &[Para], blocks: &[Span], k: usize) -> Option<Span> {
    let default = Style::default();
    let style = |i: usize| styles.get(i).unwrap_or(&default);
    let in_code = |i: usize| blocks.iter().any(|b| b.contains(paras[i].start));
    let p = paras[k];
    // A paragraph with something after it, ending in a break, outside code.
    if p.next == p.start || p.next >= text.len() || p.end == p.next || in_code(k) { return None; }
    let base = indent(text, &p);
    if style(k).done && !style(k).has_marker() {
        let mut i = k + 1;
        while i < paras.len() && paras[i].next > paras[i].start && !in_code(i) {
            let (line, st) = (&paras[i], style(i));
            if st.style == "checklist" || (st.done && !st.has_marker()) {
                if indent(text, line) < base { break; }
            } else if indent(text, line) <= base || is_blank(text, line, st) { break; }
            i += 1;
        }
        let end = paras.get(i).map_or(text.len(), |q| q.start);
        return (end > p.next).then(|| Span::new(p.next, end - p.next));
    }
    let level = style(k).heading();
    let mut last = p.next;
    for i in k + 1..paras.len() {
        let line = &paras[i];
        if line.next == line.start { break; }
        if level > 0 {
            let next_level = if in_code(i) { 0 } else { style(i).heading() };
            if next_level > 0 && next_level <= level { break; }
            if !is_blank(text, line, style(i)) { last = line.next; }
        } else {
            if indent(text, line) <= base { break; }
            last = line.next;
        }
    }
    (last > p.next).then(|| Span::new(p.next, last - p.next))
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

    fn style(location: u32, style: &str) -> ParagraphStyle { ParagraphStyle { location, style: style.into(), level: 0, done: false } }

    #[test]
    fn a_batch_in_progress_is_previewed_and_its_edit_replaces_the_preview() {
        let n = OpenNote::new("a\nb".into(), vec![]);
        // Mid-batch: "b" became "```\nc\n```".
        n.preview(2, 1, Some("```\nc\n```".into()), vec![]);
        assert_eq!(n.fenced_blocks(), [TextSpan { location: 2, length: 9 }]);
        // The batch's edit arrives: applied once, to the text as of before the preview.
        n.edit(2, 1, "```\nc\n```".into());
        assert_eq!(n.text(), "a\n```\nc\n```");
        assert_eq!(n.fenced_blocks(), [TextSpan { location: 2, length: 9 }]);
    }

    #[test]
    fn folds() {
        let heading = |location, level| ParagraphStyle { location, style: "heading".into(), level, done: false };
        // A heading hides its section, up to the next heading as high, but not the blank line before that.
        let n = OpenNote::new("Top\na\n\tb\n\nNext\nc".into(), vec![heading(0, 1), heading(10, 1)]);
        assert_eq!(n.hidden_range(0), Some(TextSpan { location: 4, length: 5 }));
        // A line hides the deeper-indented ones after it; the last one, with no break, hides nothing.
        assert_eq!(n.hidden_range(4), Some(TextSpan { location: 6, length: 3 }));
        assert_eq!(n.hidden_range(15), None);
        assert_eq!(n.fold_sections(vec![0]), [FoldSection { paragraph: TextSpan { location: 0, length: 4 }, hidden: TextSpan { location: 4, length: 5 } }]);
    }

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
