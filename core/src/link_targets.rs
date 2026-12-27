//! Notes and headings as what links go to: what a link shows of one, and choosing one while an address is typed
//! (specs/features/heading-links.md).
use crate::display::{LinkTarget, fold};
use crate::editor::content::{Content, Placed};
use crate::editor::headings::{Heading, headings, resolve};
use crate::library::NoteLibrary;
use crate::note::Note;
use serde_json::Value as Json;

/// What a link with no title of its own shows: the note's title, and the heading in it.
#[derive(Debug, Clone, PartialEq)]
pub struct Shown { pub note: String, pub heading: Option<String> }

impl Shown {
    /// The note's title goes before the heading, unless they're the same.
    pub fn note_part(&self) -> Option<&str> {
        let heading = self.heading.as_ref()?;
        (!self.note.is_empty() && fold(&self.note) != fold(heading)).then_some(&self.note)
    }
    pub fn text(&self) -> String {
        match (self.note_part(), &self.heading) { (Some(note), Some(h)) => format!("{note} # {h}"), (None, Some(h)) => h.clone(), _ => self.note.clone() }
    }
}

/// Something a link can go to.
#[derive(Debug, Clone, PartialEq)]
pub struct Choice { pub note: String, pub title: String, pub archived: bool, pub heading: Option<Heading> }

impl Choice {
    pub fn shown(&self) -> Shown { Shown { note: self.title.clone(), heading: self.heading.as_ref().map(|h| h.text.clone()) } }
}

/// `goby://note/<id>`, or a heading in it.
pub fn address(note: &str, anchor: Option<&str>) -> String { format!("goby://note/{}{}", note.to_uppercase(), anchor.map(|a| format!("#{a}")).unwrap_or_default()) }

/// An ID for a heading's anchor: `h` and seven letters or digits.
pub fn new_anchor() -> String {
    // (Every `RandomState` hashes its own way.)
    let mut n = std::hash::BuildHasher::hash_one(&std::hash::RandomState::new(), 0);
    let letters = b"abcdefghijklmnopqrstuvwxyz0123456789";
    std::iter::once('h').chain((0..7).map(|_| { let c = letters[(n % 36) as usize]; n /= 36; c as char })).collect()
}

/// An address as typed: with `https://` where it names no scheme.
pub fn typed_address(typed: &str) -> String {
    let t = typed.trim();
    let scheme = t.split_once(':').is_some_and(|(s, _)| s.starts_with(|c: char| c.is_ascii_alphabetic()) && s.chars().all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c)));
    if t.is_empty() || scheme { t.into() } else { format!("https://{t}") }
}

/// Whether what's typed is on its way to being a web address, not the name of a note.
pub fn looks_like_address(typed: &str) -> bool {
    let lower = typed.to_lowercase();
    if typed.contains("://") || lower.starts_with("www.") || lower.starts_with("mailto:") { return true; }
    let site = typed.split('/').next().unwrap_or("");
    !typed.contains(char::is_whitespace) && site.rsplit_once('.').is_some_and(|(name, end)| !name.is_empty() && end.len() >= 2 && end.chars().all(|c| c.is_ascii_alphabetic()))
}

/// The choices for what's typed: notes whose titles hold every word, and headings that hold some of them (with their
/// note's title holding the rest), each after its note. Those starting with it come first.
pub fn matching(all: &[Choice], typed: &str, most: usize) -> Vec<Choice> {
    let typed = typed.trim();
    if typed.is_empty() || looks_like_address(typed) { return vec![]; }
    let typed = fold(typed);
    let words: Vec<&str> = typed.split_whitespace().collect();
    let (mut first, mut rest) = (vec![], vec![]);
    for group in all.chunk_by(|_, b| b.heading.is_some()) {
        let note = fold(&group[0].title);
        let found: Vec<(&Choice, String)> = group[1..].iter().filter_map(|c| {
            let text = fold(&c.heading.as_ref()?.text);
            (words.iter().any(|w| text.contains(w)) && words.iter().all(|w| text.contains(w) || note.contains(w))).then_some((c, text))
        }).collect();
        if found.is_empty() && !words.iter().all(|w| note.contains(w)) { continue; }
        let to = if note.starts_with(&typed) || found.iter().any(|f| f.1.starts_with(&typed)) { &mut first } else { &mut rest };
        to.push(group[0].clone());
        to.extend(found.into_iter().map(|f| f.0.clone()));
    }
    first.append(&mut rest);
    first.truncate(most);
    first
}

fn is_blank(n: &Note) -> bool { n.get("text").and_then(Json::as_str).is_none_or(|t| t.trim().is_empty()) }

impl NoteLibrary {
    fn headings_of(&self, id: &str, note: Note) -> Vec<Heading> {
        // (A link to a note, in a heading, reads as its title here if it has one: looking further could go round in circles.)
        headings(&Content::from_note(note), &|x: &Placed| {
            let get = |key: &str| x.json.get(key).and_then(Json::as_str).unwrap_or("").to_string();
            match x.list.as_str() {
                "links" => Some(if get("title").trim().is_empty() && LinkTarget::parse(&get("url")).is_some_and(|t| t.note != id) { self.title_of(&LinkTarget::parse(&get("url")).unwrap().note)? }
                    else { crate::editor::markdown::display_title(&x.json, &|_| None) }),
                "stamps" => Some(self.host.stamp_text(get("date"), get("kind"))),
                _ => None,
            }
        })
    }
    fn open_note(&self, id: &str) -> Option<Note> { crate::note::load(&self.note(id.into())?).ok().filter(|n| !n.contains_key("trashedAt")) }
    fn title_of(&self, id: &str) -> Option<String> { self.open_note(id)?; self.summary(id.into()).map(|s| if s.title.trim().is_empty() { "New Note".into() } else { s.title }) }

    /// What a link to `url` shows: none if it goes to a note, or a heading, that isn't there (or is in the trash).
    pub fn link_shown(&self, url: &str) -> Option<Shown> {
        let target = LinkTarget::parse(url)?;
        let note = self.title_of(&target.note)?;
        let heading = match &target.anchor { None => None, Some(f) => Some(resolve(&self.headings_of(&target.note, self.open_note(&target.note)?), f)?.text.clone()) };
        Some(Shown { note, heading })
    }

    /// Everything a link can go to: `here` first, then the active notes by title, then the latest archived ones; each
    /// followed by its headings.
    pub fn link_choices(&self, here: &str) -> Vec<Choice> {
        let here = here.to_uppercase();
        let mut notes: Vec<(u8, String, String, String, Note)> = self.ids().into_iter().filter_map(|id| {
            let n = self.open_note(&id)?;
            let archived = n.contains_key("archivedAt");
            if is_blank(&n) && id != here { return None; }
            let title = self.title_of(&id)?;
            let order = if id == here { 0 } else if archived { 2 } else { 1 };
            let by = if archived { n.get("modifiedAt").and_then(Json::as_str).unwrap_or("").to_string() } else { fold(&title) };
            Some((order, by, id, title, n))
        }).collect();
        notes.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| if a.0 == 2 { b.1.cmp(&a.1) } else { a.1.cmp(&b.1) }));
        // shortcut: the 50 latest archived notes, as on the Mac; all of them once someone can't find one.
        let active = notes.iter().filter(|n| n.0 < 2).count();
        notes.truncate(active + 50);
        notes.into_iter().flat_map(|(_, _, id, title, n)| {
            let archived = n.contains_key("archivedAt");
            let of = |heading| Choice { note: id.clone(), title: title.clone(), archived, heading };
            std::iter::once(of(None)).chain(self.headings_of(&id, n).into_iter().map(|h| of(Some(h)))).collect::<Vec<_>>()
        }).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn choice(title: &str, heading: Option<&str>) -> Choice {
        Choice { note: title.into(), title: title.into(), archived: false, heading: heading.map(|t| Heading { location: 0, level: 1, text: t.into(), anchor: None, slug: String::new() }) }
    }

    #[test]
    fn choices_hold_every_word_and_start_with_whats_typed() {
        let all = [choice("Weekend plans", None), choice("Weekend plans", Some("Shopping")), choice("Weekend plans", Some("Walk")), choice("Shopping list", None), choice("Shopping list", Some("Été")), choice("Recipes", None)];
        let found = |t: &str| matching(&all, t, 60).iter().map(|c| c.shown().text()).collect::<Vec<_>>();
        assert_eq!(found("shop"), ["Weekend plans", "Weekend plans # Shopping", "Shopping list"]);
        assert_eq!(found("list"), ["Shopping list"]);
        assert_eq!(found("plans walk"), ["Weekend plans", "Weekend plans # Walk"]);
        assert_eq!(found("ETE"), ["Shopping list", "Shopping list # Été"]);
        assert_eq!(found("shop cake"), Vec::<String>::new());
        assert_eq!((found("shopping.example"), found("https://shop"), found(" ")), (vec![], vec![], vec![]));
        assert_eq!(matching(&all, "e", 2).len(), 2);
    }

    #[test]
    fn addresses_as_typed() {
        assert_eq!(["a.example/b", " https://a.example ", "mailto:a@b.example", "localhost:80", ""].map(typed_address), ["https://a.example/b", "https://a.example", "mailto:a@b.example", "localhost:80", ""]);
        assert_eq!(["a.example", "e.g. this", "v1.2", "www.x", "Notes"].map(looks_like_address), [true, false, false, true, false]);
        let a = new_anchor();
        assert!(a.len() == 8 && a.starts_with('h') && a != new_anchor(), "{a}");
    }

    #[test]
    fn a_heading_named_as_its_note_says_it_once() {
        let shown = |note: &str, h: Option<&str>| Shown { note: note.into(), heading: h.map(Into::into) }.text();
        assert_eq!([shown("Plans", None), shown("Plans", Some("Walk")), shown("Plans", Some("plans")), shown("", Some("Walk"))], ["Plans", "Plans # Walk", "plans", "Walk"]);
    }
}
