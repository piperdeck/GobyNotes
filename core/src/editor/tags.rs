//! A note's tags changed as a whole, from All Notes (specs/features/tags.md, "Across notes"): one added, or one renamed
//! or deleted wherever it is in the note, its checklist widgets included. It's an edit like any other, undone in one step.

use super::content::{Change, Content, LineData, NEWLINE, OBJECT, Placed};
use super::{Editor, Run};
use crate::parse::{Span, tag_parser};
use serde_json::{Value as Json, json};

#[derive(Debug, Clone, PartialEq)]
pub enum TagOp {
    /// After the tags on the first line, or on a new first line of its own. Nothing, if the note has it already.
    Add(String),
    /// Where the note has the new one already, the old one just goes.
    Rename { old: String, new: String },
    /// With a space beside it, so no gap is left, and with its line, if there was nothing else on it.
    Delete(String),
}

/// `text` as a tag's name, with or without a `#`, if it can be one.
pub fn tag_name(text: &str) -> Option<String> {
    let name = text.trim().trim_start_matches('#');
    let s: Vec<u16> = format!("#{name}").encode_utf16().collect();
    let all = Span::new(0, s.len());
    (tag_parser::spans(&s, all, &[]) == [all]).then(|| name.to_string())
}

/// Tags ignore case.
fn same(a: &str, b: &str) -> bool { a.to_lowercase() == b.to_lowercase() }

fn tags<'a>(c: &'a Content, name: &'a str) -> impl DoubleEndedIterator<Item = usize> + 'a {
    c.objects.iter().filter(move |(_, o)| o.list == "tags" && o.json.get("name").and_then(Json::as_str).is_some_and(|n| same(n, name))).map(|(at, _)| *at)
}

impl Editor {
    fn has_tag(&self, name: &str) -> bool {
        tags(&self.content, name).next().is_some() || self.checklists().into_iter().any(|at| self.checklist(at).is_some_and(|c| tags(&c, name).next().is_some()))
    }

    pub(super) fn change_tags(&mut self, op: TagOp, sels: &[Span]) -> Option<(Vec<Span>, Run)> {
        // (A Done section's items have tags too.)
        self.guarded.clear();
        let from = self.pending.len();
        match op {
            TagOp::Add(name) => { if self.has_tag(&name) { return None; } self.add_tag(name); }
            TagOp::Rename { old, new } if !same(&old, &new) && self.has_tag(&new) => self.replace_tag(&old, None, false),
            TagOp::Rename { old, new } => self.replace_tag(&old, Some(&new), false),
            TagOp::Delete(name) => self.replace_tag(&name, None, false),
        }
        if self.pending.len() == from { return None; }
        let moved = |p: usize| self.pending[from..].iter().fold(p, |p, m| if m.change.text.len() == m.change.removed { p } else { m.change.map(p) });
        Some((sels.iter().map(|s| { let a = moved(s.location); Span::new(a, moved(s.end()).saturating_sub(a)) }).collect(), Run::Alone))
    }

    fn add_tag(&mut self, name: String) {
        let c = &self.content;
        let first = c.lines[0].clone();
        let tag = Placed { list: "tags".into(), json: json!({"name": name}).as_object().cloned().unwrap() };
        let last = c.objects.range(..c.end(0)).rev().find(|(_, o)| o.list == "tags").map(|(at, _)| at + 1);
        let (at, text, lines) = match last {
            Some(at) => (at, vec![OBJECT], vec![first]),
            None if c.text.is_empty() => (0, vec![OBJECT], vec![LineData::default()]),
            None => (0, vec![OBJECT, NEWLINE], vec![LineData::default(), first]),
        };
        self.change(Change { at, removed: 0, text, marks: Vec::new(), objects: vec![(0, tag)], lines });
    }

    /// `new`: what it's called now, or none to delete it. `keep`: its line stays, as in a checklist widget, where other
    /// items may be nested under it.
    fn replace_tag(&mut self, old: &str, new: Option<&str>, keep: bool) {
        // (From the end, so the places before stay as they are.)
        for at in self.checklists().into_iter().rev() {
            let Some(list) = self.checklist(at).filter(|c| tags(c, old).next().is_some()) else { continue };
            let mut ed = Editor::new(list, self.settings.clone());
            ed.receiving = true;
            ed.replace_tag(old, new, true);
            let mut placed = self.content.objects[&at].clone();
            placed.json.insert("content".into(), Json::Object(ed.content.to_widget_content()));
            self.put_object(at, placed);
        }
        for at in tags(&self.content, old).rev().collect::<Vec<_>>() {
            match new {
                Some(new) => {
                    let mut placed = self.content.objects[&at].clone();
                    placed.json.insert("name".into(), new.into());
                    self.put_object(at, placed);
                }
                None => self.delete_tag(at, keep),
            }
        }
    }

    fn put_object(&mut self, at: usize, placed: Placed) {
        let c = &self.content;
        let marks = c.kinds_at(at).into_iter().map(|k| (k, Span::new(0, 1))).collect();
        let lines = vec![c.lines[c.line_of(at)].clone()];
        self.change(Change { at, removed: 1, text: vec![OBJECT], marks, objects: vec![(0, placed)], lines });
    }

    fn delete_tag(&mut self, at: usize, keep: bool) {
        const SPACE: Option<u16> = Some(' ' as u16);
        let c = &self.content;
        let k = c.line_of(at);
        let before = (at > c.content_start(k)).then(|| c.text[at - 1]);
        let after = (at + 1 < c.end(k)).then(|| c.text[at + 1]);
        self.delete(if after == SPACE && (before.is_none() || before == SPACE) { Span::new(at, 2) }
            else if before == SPACE && after.is_none() { Span::new(at - 1, 2) } else { Span::new(at, 1) });
        let c = &self.content;
        let blank = c.text[c.content_start(k)..c.end(k)].iter().all(|u| char::from_u32(*u as u32).is_some_and(char::is_whitespace));
        if keep || !blank || c.line_count() == 1 { return; }
        let (start, end, next) = (c.start(k), c.end(k), c.next(k));
        // The last line takes the line break before it instead.
        if k + 1 == c.line_count() { return self.delete(Span::new(start - 1, end + 1 - start)); }
        let lines = vec![c.lines[k + 1].clone()];
        self.change(Change { at: start, removed: next - start, text: Vec::new(), marks: Vec::new(), objects: Vec::new(), lines });
    }
}
