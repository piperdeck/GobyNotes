//! Typing triggers (specs/features/editing.md, formatting.md "Markdown characters"): Markdown typed at the start of a
//! line's text makes it a bullet, a checklist item, a quote, a heading or a numbered item, the characters thrown away
//! as an undo step of their own, so undo gives back what was typed. The Mac's `applyListShortcut` and
//! `applyNumlistShortcut`.

use super::{Editor, Run, style};
use crate::parse::Span;
use serde_json::{Value as Json, json};

impl Editor {
    /// After `typed` (a space or a bracket) left the caret at `caret`: the trigger it completes, if any.
    pub(super) fn typed_trigger(&mut self, typed: &str, caret: usize, dash_bullet: Option<usize>, run: Run) -> Option<(Span, Run)> {
        let c = &self.content;
        let line = c.line_of(caret);
        let start = c.content_start(line);
        if caret < start || c.is_in_code(line) { return None; }
        let lead = String::from_utf16_lossy(&c.text[start..caret]);
        let data = c.lines[line].clone();
        let rest_empty = caret == c.end(line);

        if typed == " " && !data.has_marker() && !self.is_checklist {
            if !self.is_cell && let Some(numbered) = self.typed_numbered(&lead[..lead.len() - 1], line) {
                return Some(self.convert(line, start, caret, Some(numbered), run));
            }
            let hashes = lead.len() - 1;
            if (1..=6).contains(&hashes) && lead[..hashes].bytes().all(|b| b == b'#') {
                return Some(self.convert(line, start, caret, Some(json!({"style": "heading", "level": hashes})), run));
            }
        }

        // A quote holds text, not lists: `- ` in one stays as typed.
        let marker = match lead.as_str() {
            _ if data.name() == "quote" => None,
            "* " | "- " if !self.is_cell => Some(style("bullet")),
            "-[" | "- [" => Some(json!({"style": "checklist", "checked": false})),
            "> " if !self.is_checklist => Some(style("quote")),
            "[" if data.name() == "bullet" && dash_bullet == Some(start) => Some(json!({"style": "checklist", "checked": false})),
            _ => None,
        };
        if let Some(marker) = marker {
            let done = self.convert(line, start, caret, Some(marker), run);
            if lead == "- " { self.dash_bullets = vec![start]; }
            return Some(done);
        }

        // Markdown habits forgiven after a conversion: `-[ ] `, `-[] `. (`x]` is just text:
        // an item's checked by checking it.)
        if !data.has_marker() || !rest_empty { return None; }
        let checkbox = data.is_checkbox();
        match lead.as_str() {
            " " => Some(self.convert(line, start, caret, None, run)),
            "]" | " ]" if checkbox => Some(self.convert(line, start, caret, None, run)),
            _ => None,
        }
    }

    /// Ends the typing's undo step, then throws away what was typed from `start` to `caret` and gives the line
    /// `style` (none: it keeps its own), as a step of its own.
    fn convert(&mut self, line: usize, start: usize, caret: usize, style: Option<Json>, run: Run) -> (Span, Run) {
        if !self.several { self.commit(run, vec![Span::new(caret, 0)]); }
        else if let Some(carets) = self.held.take() { self.commit(run, carets); }
        let from = self.pending.len();
        // What's typed next keeps the formatting the trigger's characters had.
        let kinds = if caret > start { self.content.kinds_at(start) } else { Vec::new() };
        self.delete(Span::new(start, caret - start));
        if !kinds.is_empty() { self.typing = Some((start, kinds)); }
        if let Some(style) = style { self.set_style(line, Some(style)); }
        self.trigger_changes = self.pending.len() - from;
        (Span::new(start, 0), Run::Alone)
    }

    /// A numbered item's style for a first label typed at the start of line `line` (`1.`, `a)`, `(i)`, `A-`…), its
    /// format kept only when it isn't its indent's default, and starting over when it would carry on from a list.
    fn typed_numbered(&self, lead: &str, line: usize) -> Option<Json> {
        let (style, punctuation) = typed_start(lead)?;
        let c = &self.content;
        let indent = c.indent(line);
        let formats = &self.settings.numbered_formats;
        let default = formats.get(indent % formats.len().max(1)).cloned().unwrap_or_default();
        let mut out = json!({"style": "numbered"});
        if default.get("style").and_then(Json::as_str) != Some(style) || default.get("punctuation").and_then(Json::as_str) != Some(punctuation) {
            let mut format = default;
            format.insert("style".into(), style.into());
            format.insert("punctuation".into(), punctuation.into());
            format.entry("background").or_insert(true.into());
            out["start"] = "auto".into();
            out["format"] = Json::Object(format);
        }
        // Carrying on: an item at the same indent above, with only deeper lines between.
        let mut k = line;
        while k > 0 {
            k -= 1;
            if c.indent(k) > indent { continue; }
            if c.indent(k) == indent && c.lines[k].name() == "numbered" { out["start"] = "restart".into(); }
            break;
        }
        Some(out)
    }
}

/// The style and punctuation of a typed first label (`NumlistFormat.typedStart`).
fn typed_start(lead: &str) -> Option<(&'static str, &'static str)> {
    let chars: Vec<char> = lead.chars().collect();
    let (counter, punctuation) = match chars[..] {
        ['(', c, ')'] => (c, "parentheses"),
        [c, '.'] => (c, "period"),
        [c, ')'] => (c, "parenthesis"),
        [c, '-' | '–'] => (c, "dash"),
        _ => return None,
    };
    let style = match counter { '1' => "numbers", 'a' => "lowerLetters", 'A' => "upperLetters", 'i' => "lowerRoman", 'I' => "upperRoman", _ => return None };
    Some((style, punctuation))
}
