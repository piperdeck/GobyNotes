//! Return (specs/features/lists.md, headings.md, quotes.md, code.md): carrying a list or quote on, ending it, moving a
//! heading down, starting a nested line at its level, and closing a code fence. The Mac's `insertNewline`.

use super::content::{LineData, NEWLINE};
use super::editing::tabs;
use super::{Editor, Run};
use crate::parse::Span;
use serde_json::Value as Json;

impl Editor {
    pub(super) fn newline(&mut self, sel: Span) -> Option<(Span, Run)> {
        if let Some(done) = self.return_at_done(sel) { return Some(done); }
        let c = &self.content;
        let line = c.line_of(sel.location);
        let data = c.lines[line].clone();
        let (start, end, indent) = (c.start(line), c.end(line), c.indent(line));
        let content_start = start + indent;
        let in_code = c.is_in_code(line);
        let caret_at_end = sel.length == 0 && sel.location == end;
        let content_empty = c.is_content_empty(line);

        if (data.heading() > 0 || self.is_done_header(line)) && !in_code {
            // At the start of a heading's text (or of a Done header), the heading moves down a line, leaving body text above it.
            if sel.length == 0 && sel.location == content_start && !content_empty {
                self.change(super::content::Change {
                    at: start, removed: 0, text: vec![NEWLINE], marks: Vec::new(), objects: Vec::new(),
                    lines: vec![LineData::default(), data],
                });
                return Some((Span::new(sel.location + 1, 0), Run::Alone));
            }
            // Anywhere else, the new line is body text.
            let caret = self.insert(sel, &[NEWLINE], Some(Vec::new()), LineData::default());
            return Some((Span::new(caret, 0), Run::Alone));
        }

        // At the end of an opening ``` line, the closing fence goes in below.
        if caret_at_end && !self.is_checklist && c.is_fence(line) && !c.fenced_blocks().iter().any(|(a, b)| (*a..=*b).contains(&line)) {
            let mut text = vec![NEWLINE];
            text.extend(tabs(indent));
            let caret = sel.location + text.len();
            text.push(NEWLINE);
            text.extend(tabs(indent));
            text.extend("```".encode_utf16());
            self.insert(sel, &text, Some(Vec::new()), LineData::default());
            return Some((Span::new(caret, 0), Run::Alone));
        }

        if let Some(done) = self.markdown_rule(sel) { return Some(done); }
        let c = &self.content;

        // At the end of a line with lines nested under it, the new line is the first of them, at their indent and
        // with their marker.
        if caret_at_end && !content_empty && !in_code && line + 1 < c.line_count() && c.indent(line + 1) > indent {
            let child = c.indent(line + 1);
            let style = continued(&c.lines[line + 1]);
            return Some(self.open_line(sel, child, style));
        }

        if (indent == 0 && !data.has_marker()) || sel.location < content_start {
            let caret = self.insert(sel, &[NEWLINE], Some(Vec::new()), data.style_only());
            return Some((Span::new(caret, 0), Run::Alone));
        }

        if sel.length == 0 && content_empty && data.name() == "quote" {
            // An empty quote line under text carries the quote on (a blank line in it); a second one ends it, both
            // lines going back to body text (or, nested, out a level).
            let above_has_text = line > 0 && !c.is_content_empty(line - 1);
            if above_has_text { return Some(self.open_line(sel, indent, data.style_only())); }
            let mut lines = vec![line];
            if line > 0 && c.lines[line - 1].name() == "quote" && c.indent(line - 1) == indent { lines.insert(0, line - 1); }
            for &k in lines.iter().rev() {
                if self.content.indent(k) > 0 { self.indent_line(k, -1); } else { self.set_style(k, None); }
            }
            return Some((Span::new(self.content.content_start(line), 0), Run::Alone));
        }

        if sel.length == 0 && content_empty {
            // Return on an empty item ends the list: out a level first, then the marker goes.
            if indent > 0 {
                self.indent_line(line, -1);
                return Some((Span::new(self.content.content_start(line), 0), Run::Alone));
            }
            self.set_style(line, None);
            return Some((sel, Run::Alone));
        }

        Some(self.open_line(sel, indent, continued(&data)))
    }

    /// Replaces `sel` with a line break and a line at `indent` with `style`, its text plain.
    fn open_line(&mut self, sel: Span, indent: usize, style: LineData) -> (Span, Run) {
        let mut text = vec![NEWLINE];
        text.extend(tabs(indent));
        let caret = self.insert(sel, &text, Some(Vec::new()), style);
        (Span::new(caret, 0), Run::Alone)
    }
}

/// The style a line carrying on from `data` gets: the same marker, unchecked, without a smart checklist's id or a
/// numbered item's own options.
pub(super) fn continued(data: &LineData) -> LineData {
    let Some(style) = &data.style else { return LineData::default() };
    let name = data.name();
    let mut out = serde_json::Map::new();
    out.insert("style".into(), name.into());
    match name {
        "checklist" => { out.insert("checked".into(), Json::Bool(false)); }
        "bullet" | "quote" | "numbered" => {}
        "heading" => { out.insert("level".into(), style.get("level").cloned().unwrap_or(1.into())); }
        _ => return data.style_only(),
    }
    LineData { style: Some(out), ..Default::default() }
}
