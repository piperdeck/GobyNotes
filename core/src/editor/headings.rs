//! A note's headings, as links go to them, and their anchors (specs/features/heading-links.md).
use super::content::{Content, Placed};
use super::markdown::{char_text, slug};
use super::Editor;
use crate::note::Note;
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq)]
pub struct Heading {
    /// Where its line starts.
    pub location: usize,
    pub level: usize,
    pub text: String,
    pub anchor: Option<String>,
    /// Its name in Markdown: `shopping-list`.
    pub slug: String,
}

/// The note's headings that say something. `shown`: what an object in one reads as.
pub fn headings(c: &Content, shown: &dyn Fn(&Placed) -> Option<String>) -> Vec<Heading> {
    let mut code = vec![false; c.line_count()];
    for (a, b) in c.fenced_blocks() { code[a..=b].fill(true); }
    let mut out: Vec<Heading> = Vec::new();
    let mut seen: HashMap<String, usize> = HashMap::new();
    for k in (0..c.line_count()).filter(|&k| !code[k] && c.lines[k].heading() > 0) {
        let text: String = (c.content_start(k)..c.end(k)).map(|at| match c.objects.get(&at) {
            Some(x) => shown(x).unwrap_or_default(),
            None => char_text(&c.text, at),
        }).collect();
        let text = text.trim_matches([' ', '\t']).to_string();
        if text.is_empty() { continue; }
        let base = slug(&text);
        let n = seen.entry(base.clone()).or_insert(0);
        let slug = if *n == 0 { base } else { format!("{base}-{n}") };
        *n += 1;
        let anchor = c.lines[k].anchor.as_ref().and_then(|a| a.get("id")?.as_str().map(String::from));
        out.push(Heading { location: c.start(k), level: c.lines[k].heading(), text, anchor, slug });
    }
    out
}

/// The heading a link's `#…` goes to: by its anchor, or, typed by hand, its Markdown name or its text.
pub fn resolve<'a>(all: &'a [Heading], fragment: &str) -> Option<&'a Heading> {
    let lower = fragment.to_lowercase();
    all.iter().find(|h| h.anchor.as_deref() == Some(fragment)).or_else(|| all.iter().find(|h| h.slug == lower))
        .or_else(|| { let folded = crate::display::fold(fragment); all.iter().find(|h| crate::display::fold(&h.text) == folded) })
}

impl Editor {
    /// The heading at `at` can be linked to by `id` from now on, unless it has an anchor already. Not a step to undo: the
    /// link to it is somewhere else.
    pub(super) fn set_anchor(&mut self, at: usize, id: String) {
        let line = self.content.line_of(at.min(self.content.text.len()));
        if self.content.lines[line].anchor.is_some() || self.content.lines[line].heading() == 0 { return; }
        self.anchored.push(id.clone());
        self.put_anchor(line, Note::from_iter([("id".to_string(), id.into())]));
    }
    fn put_anchor(&mut self, line: usize, anchor: Note) {
        let mut data = self.content.lines[line].clone();
        data.anchor = Some(anchor);
        self.apply(&super::Change { at: self.content.start(line), removed: 0, text: Vec::new(), marks: Vec::new(), objects: Vec::new(), lines: vec![data] });
    }

    /// Undoes or redoes with `act`, which knows lines as they were: the anchors made here since are put back.
    pub(super) fn keeping_anchors(&mut self, act: impl FnOnce(&mut Self)) {
        let made = |c: &Content, ids: &[String]| -> Vec<(usize, Note)> {
            if ids.is_empty() { return vec![]; }
            (0..c.line_count()).filter_map(|k| Some((c.start(k), c.lines[k].anchor.clone()?))).filter(|(_, a)| a.get("id").and_then(|i| i.as_str()).is_some_and(|i| ids.iter().any(|o| o == i))).collect()
        };
        let (before, from) = (made(&self.content, &self.anchored), self.output.len());
        act(self);
        let now = made(&self.content, &self.anchored);
        for (at, anchor) in before {
            if now.iter().any(|n| n.1.get("id") == anchor.get("id")) { continue; }
            let line = self.content.line_of(self.output[from..].iter().fold(at, |at, c| c.map(at)));
            if self.content.lines[line].anchor.is_none() && self.content.lines[line].heading() > 0 { self.put_anchor(line, anchor); }
        }
    }

    /// Every link here to `url`, in tables and checklists too, takes the page's title and icon (base64 PNG), where it
    /// has none. Not a step to undo: nobody did it.
    pub(super) fn set_link_page(&mut self, url: &str, title: Option<&str>, icon: Option<&str>) {
        let fill = |link: &mut Note| {
            if link.get("url").and_then(|u| u.as_str()) != Some(url) { return; }
            for (key, value) in [("title", title), ("icon", icon)] {
                let empty = link.get(key).and_then(|v| v.as_str()).is_none_or(|v| v.trim().is_empty());
                if let Some(value) = value.filter(|_| empty) { link.insert(key.into(), value.into()); }
            }
        };
        for (at, was) in self.content.objects.clone() {
            let mut now = was.clone();
            if now.list == "links" { fill(&mut now.json); }
            let inside = |note: &mut Note| { for l in note.get_mut("links").and_then(|l| l.as_array_mut()).into_iter().flatten() { if let Some(l) = l.as_object_mut() { fill(l); } } };
            inside(&mut now.json);
            if let Some(content) = now.json.get_mut("content").and_then(|c| c.as_object_mut()) { inside(content); }
            if now != was {
                let marks = self.content.marks.iter().filter(|(_, s)| s.iter().any(|s| s.location <= at && at < s.end())).map(|(k, _)| (k.clone(), crate::parse::Span::new(0, 1))).collect();
                self.apply(&super::Change { at, removed: 1, text: vec![0xFFFC], marks, objects: vec![(0, now)], lines: vec![self.content.lines[self.content.line_of(at)].clone()] });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::Input;
    use super::*;
    use crate::parse::Span;
    use serde_json::json;

    fn editor(note: serde_json::Value) -> Editor { Editor::new(Content::from_note(note.as_object().cloned().unwrap()), Default::default()) }

    #[test]
    fn links_find_headings_by_anchor_name_and_text() {
        let e = editor(json!({"text": "One\nbody\nÉté\nOne", "styles": [{"line": 0, "style": "heading", "level": 1}, {"line": 2, "style": "heading", "level": 2}, {"line": 3, "style": "heading", "level": 1}],
            "anchors": [{"line": 3, "id": "habc"}]}));
        let all = headings(&e.content, &|_| None);
        assert_eq!(all.iter().map(|h| (h.location, h.slug.as_str())).collect::<Vec<_>>(), [(0, "one"), (9, "été"), (13, "one-1")]);
        let at = |f: &str| resolve(&all, f).map(|h| h.location);
        assert_eq!([at("habc"), at("one-1"), at("ONE"), at("ete"), at("none")], [Some(13), Some(13), Some(0), Some(9), None]);
    }

    #[test]
    fn an_anchor_and_a_pages_title_are_no_steps_to_undo() {
        let link = json!({"location": 6, "url": "https://a.example", "title": ""});
        let mut e = editor(json!({"text": "Head\n\u{FFFC}\u{FFFC}", "styles": [{"line": 0, "style": "heading", "level": 1}], "bold": [[5, 2]], "links": [link],
            "tables": [{"location": 5, "cells": [["\u{FFFC}"]], "links": [{"row": 0, "column": 0, "location": 0, "url": "https://a.example", "title": "Mine"}]}]}));
        e.input(Input::Type { text: "x".into(), kinds: None }, &[Span::new(4, 0)]);
        let edit = e.input(Input::SetAnchor { at: 0, id: "h1".into() }, &[Span::new(5, 0)]);
        assert_eq!((edit.changes.len(), &edit.selection[..]), (1, &[Span::new(5, 0)][..]));
        e.input(Input::SetAnchor { at: 0, id: "h2".into() }, &[Span::new(5, 0)]);
        e.input(Input::SetLinkPage { url: "https://a.example".into(), title: Some("Page".into()), icon: Some("aWNvbg==".into()) }, &[Span::new(5, 0)]);
        let note = |e: &Editor| serde_json::Value::from(e.content.to_note());
        let now = note(&e);
        assert_eq!((&now["anchors"][0]["id"], &now["links"][0]["title"], &now["links"][0]["icon"]), (&json!("h1"), &json!("Page"), &json!("aWNvbg==")));
        assert_eq!((&now["tables"][0]["links"][0]["title"], &now["tables"][0]["links"][0]["icon"]), (&json!("Mine"), &json!("aWNvbg==")));
        assert_eq!(now["bold"], json!([[6, 2]]));
        assert_eq!(e.undo_count(), 1);
        e.undo();
        let now = note(&e);
        assert_eq!((&now["text"], &now["anchors"][0]["id"], &now["links"][0]["title"]), (&json!("Head\n\u{FFFC}\u{FFFC}"), &json!("h1"), &json!("Page")));
    }
}
