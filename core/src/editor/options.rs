//! Changing what an object or a numbered list is like, rather than the text (specs/features/widgets.md, numbered-lists.md).
use super::Editor;
use super::content::Placed;
use crate::note::Note;

impl Editor {
    /// False: there's no object there, or it's like that already.
    pub(super) fn set_object(&mut self, at: usize, json: Note) -> bool {
        let Some(old) = self.content.objects.get(&at) else { return false };
        if old.json == json { return false; }
        let list = old.list.clone();
        self.put_object(at, Placed { list, json });
        true
    }

    pub(super) fn set_styles(&mut self, styles: Vec<(usize, Note)>) -> bool {
        let before = self.pending.len();
        for (at, style) in styles {
            if at <= self.content.text.len() { self.set_style(self.content.line_of(at), Some(style.into())); }
        }
        self.pending.len() > before
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Input, content::Content, ffi::{continued, structure}};
    use super::*;
    use crate::parse::Span;
    use serde_json::json;

    fn editor(mut note: serde_json::Value) -> Editor {
        for key in ["createdAt", "modifiedAt"] { note[key] = json!("2026-12-25T12:00:00Z"); }
        Editor::new(Content::from_note(note.as_object().cloned().unwrap()), Default::default())
    }

    #[test]
    fn an_objects_options_change_and_undo() {
        let was = json!({"text": "a\n\u{FFFC}\nb", "widgets": [{"location": 2, "kind": "sum", "direction": "both", "new": 1}]});
        let mut e = editor(was.clone());
        let before = e.content.to_note();
        let mut sum = e.content.objects[&2].json.clone();
        sum.insert("direction".into(), "up".into());
        let edit = e.input(Input::SetObject { at: 2, json: sum.clone() }, &[Span::new(4, 1)]);
        assert_eq!((edit.selection, e.content.objects[&2].json.get("direction"), e.content.objects[&2].json.get("new")), (vec![Span::new(4, 1)], Some(&json!("up")), Some(&json!(1))));
        // What it is already, and where there's nothing: nothing to undo.
        assert!(e.input(Input::SetObject { at: 2, json: sum.clone() }, &[Span::new(0, 0)]).changes.is_empty());
        assert!(e.input(Input::SetObject { at: 0, json: sum }, &[Span::new(0, 0)]).changes.is_empty());
        e.undo();
        assert_eq!((e.content.to_note(), e.can_undo()), (before, false));
    }

    #[test]
    fn a_numbered_list_starts_over_and_carries_on() {
        let numbered = |line: usize| json!({"line": line, "style": "numbered", "start": "auto"});
        let mut e = editor(json!({"text": "a\nb\nbody\nc", "styles": [numbered(0), numbered(1), numbered(3)]}));
        let labels = |e: &Editor| structure(e, &|_| String::new()).numbers.into_iter().map(|n| n.label).collect::<Vec<_>>();
        assert_eq!(labels(&e), ["1.", "2.", "1."]);
        let style = continued(&e, 9, true).expect("it can");
        assert_eq!(style.get("start"), Some(&json!("resume")));
        e.input(Input::SetStyles(vec![(9, style)]), &[Span::new(0, 0)]);
        assert_eq!(labels(&e), ["1.", "2.", "3."]);
        // Back to what it does by itself, rather than told to.
        assert_eq!(continued(&e, 9, false).unwrap().get("start"), Some(&json!("auto")));
        let over = continued(&e, 2, false).unwrap();
        e.input(Input::SetStyles(vec![(2, over)]), &[Span::new(0, 0)]);
        assert_eq!(labels(&e), ["1.", "1.", "2."]);
        assert_eq!(continued(&e, 0, true), None, "there's nothing above it");
        e.undo();
        assert_eq!(labels(&e), ["1.", "2.", "3."]);
    }

    #[test]
    fn a_stamp_in_a_checklist_or_a_cell_changes_there() {
        let stamp = |date: &str| json!({"location": 0, "kind": "today", "date": date});
        let mut e = editor(json!({"text": "\u{FFFC}\n\u{FFFC}\n",
            "widgets": [{"location": 0, "kind": "checklist", "direction": "both", "content": {"text": "\u{FFFC}", "styles": [{"line": 0, "style": "checklist"}], "stamps": [stamp("2026-01-01T12:00:00Z")]}}],
            "tables": [{"location": 2, "cells": [["\u{FFFC}"]], "stamps": [{"row": 0, "column": 0, "location": 0, "kind": "today", "date": "2026-01-01T12:00:00Z"}]}]}));
        let new = json!({"kind": "today", "date": "2027-02-02T12:00:00Z"}).as_object().unwrap().clone();
        let mut list = e.checklist_editor(0).unwrap();
        e.input_at_checklist(&mut list, Input::SetObject { at: 0, json: new.clone() }, &[Span::new(1, 0)]);
        assert_eq!(e.content.to_note()["widgets"][0]["content"]["stamps"][0]["date"], json!("2027-02-02T12:00:00Z"));
        let mut cell = Editor::new(e.table(2).unwrap().cells[0][0].content(), Default::default());
        cell.is_cell = true;
        let edit = cell.input(Input::SetObject { at: 0, json: new }, &[Span::new(0, 0)]);
        assert_eq!(edit.changes.len(), 1);
    }
}
