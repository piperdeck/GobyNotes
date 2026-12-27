//! The links table (specs/features/linked-from.md, "How the core keeps it"): for each note, the notes and headings it
//! links to, from its `links` and its tables' and checklist widgets' `links`, and the other way round, which notes link to each. Worked out on
//! the device from the notes it has, and never stored: rebuilding it from the notes in memory takes a few milliseconds
//! for thousands of notes (`tests/library.rs`, `the_links_table_is_quick_to_build`).

use crate::display::{self, Context, LinkTarget};
use crate::note::Note;
use serde_json::Value as Json;
use std::collections::{BTreeMap, BTreeSet};

/// A note a link goes to, or a heading in it (its anchor's ID).
pub type Target = (String, Option<String>);

#[derive(Default)]
pub struct Links {
    /// Each note's targets.
    out: BTreeMap<String, BTreeSet<Target>>,
    /// Each note linked to, and the notes that link to it.
    into: BTreeMap<String, BTreeSet<String>>,
    /// The notes with a link to themselves, or to a heading of their own.
    own: BTreeSet<String>,
}

impl Links {
    /// The note `id` now links to what `note` does (none: it's gone).
    pub fn set(&mut self, id: &str, note: Option<&Note>) {
        let (own, targets): (BTreeSet<Target>, _) = note.map(|n| targets(n)).unwrap_or_default().into_iter().partition(|t| t.0.eq_ignore_ascii_case(id));
        if own.is_empty() { self.own.remove(id); } else { self.own.insert(id.to_string()); }
        let old = self.out.remove(id).unwrap_or_default();
        for (to, _) in &old {
            if let Some(from) = self.into.get_mut(to) { from.remove(id); if from.is_empty() { self.into.remove(to); } }
        }
        for (to, _) in &targets { self.into.entry(to.clone()).or_default().insert(id.to_string()); }
        if !targets.is_empty() { self.out.insert(id.to_string(), targets); }
    }

    /// The notes with a link to `id`, or to a heading in it.
    pub fn sources(&self, id: &str) -> BTreeSet<String> { self.into.get(id).cloned().unwrap_or_default() }

    /// The notes whose chips show something of `id`: those, and itself if it links to itself.
    pub fn showing(&self, id: &str) -> BTreeSet<String> { let mut all = self.sources(id); all.extend(self.own.get(id).cloned()); all }

    /// What `from` links to in `id`: the note itself, and each heading.
    pub fn to(&self, from: &str, id: &str) -> (bool, Vec<String>) {
        let targets = self.out.get(from).into_iter().flatten().filter(|(to, _)| to == id);
        let mut whole = false;
        let mut anchors = Vec::new();
        for (_, anchor) in targets { match anchor { Some(a) => anchors.push(a.clone()), None => whole = true } }
        (whole, anchors)
    }
}

/// What a note links to: notes and headings, not web links.
pub fn targets(note: &Note) -> BTreeSet<Target> {
    let urls = |links: Option<&Json>| links.and_then(Json::as_array).into_iter().flatten()
        .filter_map(|l| l.get("url")?.as_str().and_then(LinkTarget::parse)).collect::<Vec<_>>();
    let mut all = urls(note.get("links"));
    for t in note.get("tables").and_then(Json::as_array).into_iter().flatten() { all.extend(urls(t.get("links"))); }
    for w in note.get("widgets").and_then(Json::as_array).into_iter().flatten() { all.extend(urls(w.get("content").and_then(|c| c.get("links")))); }
    all.into_iter().map(|t| (t.note, t.anchor)).collect()
}

/// What a link to a note shows of it: whether it's trashed, its title, and its anchored headings' text. When this
/// changes, the notes linking to it redraw their chips.
pub fn shown(note: &Note) -> (bool, String, Vec<(String, String)>) {
    let opened = crate::editor::opened_note(note);
    let note = opened.as_ref().unwrap_or(note);
    let plain = Context { stamp: Box::new(|d, _| d.to_string()), link_target: Box::new(|_| None) };
    let text = display::display_text(note, &plain);
    let lines: Vec<&str> = text.split('\n').collect();
    let headings = note.get("anchors").and_then(Json::as_array).into_iter().flatten().filter_map(|a| {
        let line = lines.get(a.get("line")?.as_u64()? as usize)?;
        Some((a.get("id")?.as_str()?.to_string(), line.trim_matches([' ', '\t']).to_string()))
    }).collect();
    (note.contains_key("trashedAt"), display::summary(note, &plain).title, headings)
}
