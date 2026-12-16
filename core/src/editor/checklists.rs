//! Lists, quotes and checklist items set from commands, the text style picker, and checking items
//! (specs/features/lists.md, checklists.md, editing.md "Text style"): the Mac's `toggleList`, `applyTextStyle` and
//! `toggleCheckboxes`. Smart checklists are `smart_checklists.rs`'s.

use super::{Editor, Run, style};
use crate::parse::Span;
use serde_json::json;

impl Editor {
    pub(super) fn toggle_list(&mut self, kind: &str, sels: &[Span]) -> Option<(Vec<Span>, Run)> {
        let lines = self.styleable_lines(sels);
        if lines.is_empty() { self.beep(); return Some((sels.to_vec(), Run::Alone)); }
        let removing = lines.iter().all(|&k| self.content.lines[k].name() == kind);
        for k in lines {
            if removing {
                self.set_style(k, None);
            } else if self.content.lines[k].name() != kind {
                self.set_style(k, Some(if kind == "checklist" { json!({"style": "checklist", "checked": false}) } else { style(kind) }));
            }
        }
        Some((sels.to_vec(), Run::Alone))
    }

    /// The text style of the caret's line, as the picker names it.
    pub fn text_style(&self, at: usize) -> String {
        let c = &self.content;
        let line = c.line_of(at.min(c.text.len()));
        if c.is_in_code(line) { return "codeBlock".into(); }
        let data = &c.lines[line];
        match data.name() {
            "heading" => format!("heading{}", data.heading()),
            name @ ("bullet" | "numbered" | "checklist" | "quote") => name.into(),
            _ => "body".into(),
        }
    }

    /// Gives the selected lines `name`'s style, by way of body text, so a heading never becomes a bullet with its
    /// level kept, nor a code block keeps its lines' markers.
    pub(super) fn set_text_style(&mut self, name: &str, sels: &[Span]) -> Option<(Vec<Span>, Run)> {
        let current = self.text_style(sels[0].location);
        if name == current && self.styleable_lines(sels).iter().all(|&k| self.text_style(self.content.start(k)) == name) { return Some((sels.to_vec(), Run::Alone)); }
        let mut sels = sels.to_vec();
        if current == "codeBlock" {
            sels = vec![self.toggle_code_block(sels[0])?.0];
        } else if !name.starts_with("heading") {
            for k in self.styleable_lines(&sels) {
                if self.content.lines[k].has_marker() || self.content.lines[k].heading() > 0 { self.set_style(k, None); }
            }
        }
        match name {
            "body" => {}
            "bullet" | "numbered" | "checklist" | "quote" => { self.toggle_list(name, &sels); }
            "codeBlock" => return self.toggle_code_block(sels[0]).map(|(s, run)| (vec![s], run)),
            _ => {
                let level: usize = name.strip_prefix("heading").and_then(|l| l.parse().ok()).unwrap_or(0);
                for k in self.styleable_lines(&sels) {
                    if self.content.lines[k].heading() != level {
                        self.set_style(k, (level > 0).then(|| json!({"style": "heading", "level": level.min(6)})));
                    }
                }
            }
        }
        Some((sels, Run::Alone))
    }

    /// Checks the selected items, or unchecks them if none is unchecked; `nested` takes the items nested under them
    /// along, set the same way.
    pub(super) fn toggle_checked(&mut self, sels: &[Span], nested: bool, at: Option<usize>) -> Option<(Vec<Span>, Run)> {
        let lines = match at { Some(at) => self.all_selected_lines(&[Span::new(at, 0)]), None => self.all_selected_lines(sels) };
        let c = &self.content;
        let mut boxes: Vec<usize> = lines.into_iter().filter(|&k| c.lines[k].is_checkbox()).collect();
        if boxes.is_empty() { self.beep(); return Some((sels.to_vec(), Run::Alone)); }
        if self.smart_checklists() { return self.toggle_smart(sels, boxes, nested); }
        let checked = |k: usize| c.lines[k].style.as_ref().and_then(|s| s.get("checked")).and_then(|v| v.as_bool()).unwrap_or(false);
        let check = boxes.iter().any(|&k| !checked(k));
        if nested {
            for b in boxes.clone() {
                let end = self.children_end(b, b);
                boxes.extend((b + 1..=end).filter(|&k| c.lines[k].is_checkbox()));
            }
            boxes.sort();
            boxes.dedup();
        }
        let changes: Vec<usize> = boxes.into_iter().filter(|&k| checked(k) != check).collect();
        for k in changes { self.set_checked(k, check); }
        Some((sels.to_vec(), Run::Alone))
    }

    /// Checks or unchecks the checklist item on line `line`.
    pub(super) fn set_checked(&mut self, line: usize, checked: bool) {
        if !self.content.lines[line].is_checkbox() { return; }
        let mut data = self.content.lines[line].clone();
        if let Some(s) = data.style.as_mut() { s.insert("checked".into(), checked.into()); }
        self.set_line(line, data);
    }
}
