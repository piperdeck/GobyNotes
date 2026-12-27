//! The note ↔ Automerge document mapping, version 2 (`format/SyncFormat.md`): a note is a shared document
//! (its text with a block starting each line, formatting, objects and shared keys) and, for each person, a
//! personal document (their color, text size, folds and so on). Keys each device keeps for itself are in neither.
//!
//! `apply` writes a note into its documents as the difference from what they hold, and `read` reads one back.
//! Both work on the note's JSON, so keys this version doesn't know go through unchanged. Every offset counts
//! UTF-16 code units: the `automerge` crate is built with `utf16-indexing`.

use automerge::marks::{ExpandMark, Mark};
use automerge::transaction::Transactable;
use automerge::{ActorId, AutoCommit, AutomergeError, Cursor, ObjId, ObjType, ROOT, ReadDoc, ScalarValue, Value};
use automerge::iter::Span;
use serde_json::{Map, Number, Value as Json};
use similar::{Algorithm, DiffOp, capture_diff_slices};
use std::collections::{BTreeMap, HashMap, HashSet};
use unicode_segmentation::UnicodeSegmentation;

/// A note, as its JSON object.
pub type Note = Map<String, Json>;

pub const MAPPING_VERSION: i64 = 2;

/// TextRange lists, and the mark each one is in the text.
const RANGE_MARKS: [(&str, &str); 4] = [("bold", "bold"), ("italic", "italic"), ("strikethrough", "strikethrough"), ("highlights", "highlight")];
/// Lists of objects on a U+FFFC, each placed by a mark named for its key.
const PLACED: [&str; 7] = ["links", "images", "widgets", "tables", "stamps", "tags", "checklist"];
/// Each person's own, in the personal document. `trashedAt` is also shared, when the owner trashes the note.
const PERSONAL: [&str; 7] = ["color", "fontSize", "archivedAt", "trashedAt", "closed", "starred", "collapsed"];
/// Each device's own, in no document.
const DEVICE: [&str; 3] = ["frame", "pinned", "collapsedToBar"];
/// Kept in each line's block, or implied by the documents.
const IN_BLOCKS: [&str; 3] = ["styles", "anchors", "formatVersion"];
/// The keys of a block this mapping writes. Any others are left as they are.
const BLOCK_KEYS: [&str; 4] = ["type", "parents", "attrs", "anchor"];

#[derive(Debug, thiserror::Error)]
pub enum SyncError {
    #[error("not a note document: {0}")]
    NotANoteDocument(String),
    #[error("unexpected value: {0}")]
    UnexpectedValue(String),
    #[error(transparent)]
    Automerge(#[from] AutomergeError),
}

type Result<T> = std::result::Result<T, SyncError>;

// Documents

/// A new note's shared document: its ID on the server is the note's UUID. Its text is one empty line.
pub fn new_shared_document() -> AutoCommit {
    let mut doc = AutoCommit::new();
    make_shared(&mut doc).expect("a new document takes its root keys");
    doc
}

fn make_shared<D: Transactable>(doc: &mut D) -> Result<()> {
    doc.put(ROOT, "version", MAPPING_VERSION)?;
    let text = doc.put_object(ROOT, "text", ObjType::Text)?;
    new_block(doc, &text, 0)?;
    doc.put_object(ROOT, "objects", ObjType::Map)?;
    doc.put_object(ROOT, "props", ObjType::Map)?;
    Ok(())
}

/// A new personal document, for one person and one note. (The server makes these; the core makes them for tests.)
pub fn new_personal_document() -> AutoCommit {
    let mut doc = AutoCommit::new();
    doc.put_object(ROOT, "props", ObjType::Map).unwrap();
    doc.put_object(ROOT, "collapsed", ObjType::List).unwrap();
    doc
}

fn root<D: ReadDoc>(doc: &D, key: &str, ty: ObjType) -> Result<ObjId> {
    match doc.get(ROOT, key)? {
        Some((Value::Object(t), id)) if t == ty => Ok(id),
        _ => Err(SyncError::NotANoteDocument(key.into())),
    }
}

pub(crate) fn is_mapping_2<D: ReadDoc>(doc: &D) -> Result<bool> {
    Ok(matches!(doc.get(ROOT, "version")?, Some((Value::Scalar(v), _)) if v.as_i64() == Some(MAPPING_VERSION)))
}

/// Saves `note` into a pair of documents as one change each, whose message says who made it
/// (`format/SyncFormat.md`, "Who made a change"). `time` is seconds since 1970.
pub fn save(note: &Note, shared: &mut AutoCommit, personal: &mut AutoCommit, owner: bool, message: &str, time: i64) -> Result<()> {
    apply(note, shared, personal, owner)?;
    for doc in [shared, personal] {
        doc.commit_with(automerge::transaction::CommitOptions::default().with_message(message.to_string()).with_time(time));
    }
    Ok(())
}

/// Saves `note` into documents that may have changed elsewhere since the app's copy of the note was read from them or
/// written into them, at `base` (each document's heads then; none for documents the note has never been in). The note
/// is written as a change from there, then merged, so changes from elsewhere that haven't reached the app yet are kept
/// rather than undone. One change per document, each with `message`, and none when nothing changed. Returns where the
/// app's copy now is in each document (`base` and the save), to read from next.
pub fn save_at(note: &Note, shared: &mut automerge::Automerge, personal: &mut automerge::Automerge,
               base: Option<&Heads>, owner: bool, message: &str, time: i64) -> Result<Heads> {
    use automerge::transaction::CommitOptions;
    fn commit(tx: automerge::transaction::Transaction<'_>, message: &str, time: i64) -> bool {
        if tx.pending_ops() == 0 { tx.rollback(); return false; }
        tx.commit_with(CommitOptions::default().with_message(message.to_string()).with_time(time));
        true
    }
    let current = (shared.get_heads(), personal.get_heads());
    let Some(base) = base.filter(|b| **b != current) else {
        let (mut ts, mut tp) = (shared.transaction(), personal.transaction());
        apply(note, &mut ts, &mut tp, owner)?;
        commit(ts, message, time);
        commit(tp, message, time);
        return Ok((shared.get_heads(), personal.get_heads()));
    };
    // A fork there, merged back. (An editor's edits are made in place instead, `save_edit_at`: a fork copies the
    // documents' history, half a second on a Mac for a long note's. This is the rare full save from an older copy,
    // and in place it could settle a mark's edge differently from merging two forks, as `merges/` has it.)
    let (s, p) = (&base.0, &base.1);
    let (mut s, mut p) = (fork(shared, s)?, fork(personal, p)?);
    let (mut ts, mut tp) = (s.transaction(), p.transaction());
    apply(note, &mut ts, &mut tp, owner)?;
    if commit(ts, message, time) { shared.merge(&mut s)?; }
    if commit(tp, message, time) { personal.merge(&mut p)?; }
    Ok((s.get_heads(), p.get_heads()))
}

/// A transaction in `doc` as it was at `heads`, made in place: its change depends on `heads`, so it merges with what
/// came after them (`Automerge::transaction_at`).
fn at<'a>(doc: &'a mut automerge::Automerge, heads: &[automerge::ChangeHash]) -> automerge::transaction::Transaction<'a> {
    doc.transaction_at(automerge::PatchLog::inactive(), heads).expect("an inactive patch log suits any document")
}

/// Commits `tx`, if it did anything, giving its change's hash.
fn commit_hash(tx: automerge::transaction::Transaction<'_>, message: &str, time: i64) -> Option<automerge::ChangeHash> {
    use automerge::transaction::CommitOptions;
    if tx.pending_ops() == 0 { tx.rollback(); return None; }
    tx.commit_with(CommitOptions::default().with_message(message.to_string()).with_time(time)).0
}

/// Where `base` is after the changes `shared` and `personal` made there: not the documents' heads, which have what came
/// since too.
fn since(base: &Heads, shared: Option<automerge::ChangeHash>, personal: Option<automerge::ChangeHash>) -> Heads {
    (shared.map(|h| vec![h]).unwrap_or_else(|| base.0.clone()), personal.map(|h| vec![h]).unwrap_or_else(|| base.1.clone()))
}

/// A document as it was at `base`, to save into and merge back. A fork keeps its document's own actor, so a save adds no
/// actors to its history, unless that actor has made changes since `base` (its change numbers would clash).
fn fork(doc: &automerge::Automerge, base: &[automerge::ChangeHash]) -> Result<automerge::Automerge> {
    let mut f = doc.fork_at(base)?;
    let mine = doc.get_actor();
    if !doc.get_changes(base).iter().any(|c| c.actor_id() == mine) { f.set_actor(mine.clone()); }
    Ok(f)
}

/// One change an editor made to a note's text (`editor::content::Change`): `removed` UTF-16 units at `at` replaced by
/// `text`.
#[derive(Debug, Clone, Copy)]
pub struct Splice<'a> {
    pub at: usize,
    pub removed: usize,
    pub text: &'a [u16],
}

/// Writes `splice` into a shared document's text as itself, not as a difference: what was deleted is deleted there, and
/// what was typed is inserted there, so a change merges as the person made it. Each line's block stands for the `\n`
/// before it, the first block for none, so a position in the note is one more in the document. `before` is the note's
/// text, which this keeps up with.
///
/// Text replaced by itself is left as it is: that's how an editor changes an object or formatting (`Editor::replace_table`),
/// and writing it would put the characters in twice when two people do it at once.
pub fn splice<D: Transactable>(doc: &mut D, before: &mut Vec<u16>, s: Splice) -> Result<()> {
    const NL: u16 = b'\n' as u16;
    let text = root(doc, "text", ObjType::Text)?;
    let end = s.at + s.removed;
    if end > before.len() { return Err(SyncError::UnexpectedValue(format!("a change past the text's end: {end}"))); }
    if before[s.at..end] == *s.text { return Ok(()); }
    // Deleted back to front, so what's before stays where it is.
    let mut i = end;
    while i > s.at {
        if before[i - 1] == NL {
            doc.join_block(&text, i)?;
            i -= 1;
        } else {
            let to = i;
            while i > s.at && before[i - 1] != NL { i -= 1; }
            doc.splice_text(&text, i + 1, (to - i) as isize, "")?;
        }
    }
    let mut at = s.at + 1;
    for (k, run) in s.text.split(|&c| c == NL).enumerate() {
        if k > 0 { new_block(doc, &text, at)?; at += 1; }
        if !run.is_empty() {
            doc.splice_text(&text, at, 0, &String::from_utf16_lossy(run))?;
            at += run.len();
        }
    }
    before.splice(s.at..end, s.text.iter().copied());
    Ok(())
}

/// Saves an editor's edit into the note's documents as one change each: its text as `splices` (in order, from the
/// text `before`), then the rest of what the note `after` is, by `apply`, which finds the text already right.
/// `folds`: which lines are folded may have changed (other than by lines coming or going, which this sees).
pub fn save_edit(after: &Note, before: &[u16], splices: &[Splice], folds: bool, shared: &mut automerge::Automerge,
                 personal: &mut automerge::Automerge, owner: bool, message: &str, time: i64) -> Result<()> {
    save_edit_in(after, before, splices, folds, shared, personal, owner, message, time, None).map(|_| ())
}

/// `save_edit`, made where `base` is (in place: `at`), or where the documents are now with none. Gives the changes'
/// hashes.
fn save_edit_in(after: &Note, before: &[u16], splices: &[Splice], folds: bool, shared: &mut automerge::Automerge,
                personal: &mut automerge::Automerge, owner: bool, message: &str, time: i64, base: Option<&Heads>)
    -> Result<(Option<automerge::ChangeHash>, Option<automerge::ChangeHash>)> {
    // The document's text has to be the one the changes were made from, or they'd land in the wrong places.
    let text_id = root(shared, "text", ObjType::Text)?;
    let length = match base { Some(b) => shared.length_at(&text_id, &b.0), None => shared.length(&text_id) };
    if length != before.len() + 1 {
        return Err(SyncError::UnexpectedValue("the document's text isn't the editor's".into()));
    }
    let (mut ts, mut tp) = match base {
        Some(b) => (at(shared, &b.0), at(personal, &b.1)),
        None => (shared.transaction(), personal.transaction()),
    };
    let mut text = before.to_vec();
    // Where each change's text is now, moved by the changes after it, for the lines it touched.
    let mut touched: Vec<(usize, usize)> = Vec::new();
    let (mut objects, mut lines_moved) = (false, false);
    const OBJ: u16 = 0xFFFC;
    for s in splices {
        let gone = text.get(s.at..s.at + s.removed).unwrap_or(&[]);
        objects |= gone.contains(&OBJ) || s.text.contains(&OBJ);
        lines_moved |= gone.contains(&(b'\n' as u16)) || s.text.contains(&(b'\n' as u16));
        splice(&mut ts, &mut text, *s)?;
        let map = |p: usize| if p < s.at { p } else if p >= s.at + s.removed { p - s.removed + s.text.len() } else { s.at + s.text.len() };
        for r in touched.iter_mut() { *r = (map(r.0), map(r.1)); }
        touched.push((s.at, s.at + s.text.len()));
    }
    debug_assert_eq!(document_text(&ts)?, after.get("text").and_then(Json::as_str).unwrap_or(""), "the splices make the note's text");
    let line_of = |p: usize| text[..p.min(text.len())].iter().filter(|&&c| c == b'\n' as u16).count();
    let mut lines = std::collections::BTreeSet::new();
    for (a, b) in touched { lines.extend(line_of(a)..=line_of(b)); }
    apply_lines(after, &mut ts, &mut tp, owner, Some(&Edited { lines, objects, folds: folds || lines_moved }))?;
    Ok((commit_hash(ts, message, time), commit_hash(tp, message, time)))
}

/// Writes a note whose Done sections became checklist widgets (`editor::converted`) into its documents: the changes to
/// the text as themselves, and each Done header's object, at `headers` in the text before, made a widget under the same
/// key.
///
/// Every device with the note converts it by itself, so from the same documents each makes the very same change, down
/// to its hash: no random keys, no person or time of its own, and an actor worked out from what the change holds. From
/// documents that differ, the changes merge without a line there twice, though only one of the lists stays.
pub fn convert(after: &Note, splices: &[Splice], headers: &[usize], shared: &mut automerge::Automerge, personal: &mut automerge::Automerge,
               owner: bool) -> Result<()> {
    use automerge::transaction::CommitOptions;
    let time = |doc: &automerge::Automerge| doc.get_heads().iter().filter_map(|h| doc.get_change_by_hash(h)).map(|c| c.timestamp()).max().unwrap_or(0);
    let made = |actors: (ActorId, ActorId)| -> Result<(automerge::Automerge, automerge::Automerge)> {
        let (mut s, mut p) = (shared.fork().with_actor(actors.0), personal.fork().with_actor(actors.1));
        let times = (time(&s), time(&p));
        let (mut ts, mut tp) = (s.transaction(), p.transaction());
        let (text, objects) = (root(&ts, "text", ObjType::Text)?, root(&ts, "objects", ObjType::Map)?);
        for o in placed(&ts, &text, &objects)? {
            let Some(at) = o.mark.filter(|m| o.list == "checklist" && headers.contains(&(m - 1))) else { continue };
            let key = o.key.replacen("checklist/", "widgets/", 1);
            ts.put_object(&objects, key.as_str(), ObjType::Map)?;
            ts.mark(&text, Mark::new(key, true, at, at + 1), ExpandMark::None)?;
            ts.unmark(&text, &o.key, at, at + 1, ExpandMark::None)?;
            ts.delete(&objects, o.key.as_str())?;
        }
        let mut before: Vec<u16> = document_text(&ts)?.encode_utf16().collect();
        for sp in splices { splice(&mut ts, &mut before, *sp)?; }
        COUNTED_KEYS.set(Some(0));
        let applied = apply(after, &mut ts, &mut tp, owner);
        COUNTED_KEYS.set(None);
        applied?;
        for (tx, time) in [(ts, times.0), (tp, times.1)] {
            if tx.pending_ops() == 0 { tx.rollback(); } else { tx.commit_with(CommitOptions::default().with_time(time)); }
        }
        Ok((s, p))
    };
    // Made once to see what it holds, then as the actor that gives.
    let first = made((ActorId::from([0u8; 16]), ActorId::from([0u8; 16])))?;
    let actor = |doc: &automerge::Automerge, was: &automerge::Automerge| {
        doc.get_changes(&was.get_heads()).first().map_or_else(ActorId::random, |c| ActorId::from(&c.hash().0[..16]))
    };
    let (mut s, mut p) = made((actor(&first.0, shared), actor(&first.1, personal)))?;
    shared.merge(&mut s)?;
    personal.merge(&mut p)?;
    Ok(())
}

/// A shared document's text, as a note's (`\n` for each block after the first).
pub fn document_text<D: ReadDoc>(doc: &D) -> Result<String> { Ok(lines(doc, &root(doc, "text", ObjType::Text)?)?.text) }

/// `save_edit` for an editor whose text is the documents' as they were at `base`: when they've changed since (a change
/// from elsewhere the editor hasn't taken in yet), the edit is made there and merged, so neither is undone. Returns
/// where the editor's text now is in each document.
pub fn save_edit_at(after: &Note, before: &[u16], splices: &[Splice], folds: bool, shared: &mut automerge::Automerge,
                    personal: &mut automerge::Automerge, base: &Heads, owner: bool, message: &str, time: i64) -> Result<Heads> {
    if (shared.get_heads(), personal.get_heads()) == *base {
        save_edit(after, before, splices, folds, shared, personal, owner, message, time)?;
        return Ok((shared.get_heads(), personal.get_heads()));
    }
    // Made where `base` is, in place, so the edit's change merges with what came since, as a fork there merged back
    // would, without copying the documents' history (a fork of a long note's took half a second on a Mac, seconds on
    // a phone, and the screen waited for it whenever a change from elsewhere came in while typing).
    let (s, p) = save_edit_in(after, before, splices, folds, shared, personal, owner, message, time, Some(base))?;
    Ok(since(base, s, p))
}

/// What happened to the note's text between two versions of its shared document, as its patches have it: each
/// `(at, removed, added)` in UTF-16, in text order, `at` where it ends up in the later text (as `Editor::receive_with`
/// takes them). None when the patches hold something these can't say (the first block changing, a block replaced).
pub fn text_edits(doc: &automerge::Automerge, from: &[automerge::ChangeHash], to: &[automerge::ChangeHash]) -> Option<Vec<(usize, usize, usize)>> {
    use automerge::PatchAction;
    let text = root(doc, "text", ObjType::Text).ok()?;
    let mut out = Vec::new();
    for patch in doc.diff(from, to) {
        if patch.obj != text { continue; }
        // A position in the document is one more than in the note: the first block stands for no character.
        let edit = match patch.action {
            PatchAction::SpliceText { index, value, .. } if index > 0 => (index - 1, 0, value.make_string().encode_utf16().count()),
            PatchAction::Insert { index, values, .. } if index > 0 => (index - 1, 0, values.len()),
            PatchAction::DeleteSeq { index, length } if index > 0 => (index - 1, length, 0),
            PatchAction::Mark { .. } => continue,
            _ => return None,
        };
        out.push(edit);
    }
    Some(out)
}

/// Each of a note's two documents' heads: the shared one's, then the personal one's.
pub type Heads = (Vec<automerge::ChangeHash>, Vec<automerge::ChangeHash>);

// The text: lines and their blocks

/// The note's text as a document holds it: the text, and where each line's block is.
struct Lines {
    text: String,
    /// Each line's block, in the document's count.
    blocks: Vec<usize>,
    /// What each block holds, as `spans` gives it.
    maps: Vec<automerge::hydrate::Map>,
}

fn lines<D: ReadDoc>(doc: &D, text: &ObjId) -> Result<Lines> {
    let mut out = Lines { text: String::new(), blocks: vec![], maps: vec![] };
    let mut at = 0;
    for span in doc.spans(text)? {
        match span {
            Span::Block(map) => {
                if !out.blocks.is_empty() { out.text.push('\n'); }
                out.blocks.push(at);
                out.maps.push(map);
                at += 1;
            }
            Span::Text { text: t, .. } => {
                if out.blocks.is_empty() { return Err(SyncError::NotANoteDocument("text before the first block".into())); }
                at += t.encode_utf16().count();
                out.text.push_str(&t);
            }
        }
    }
    if out.blocks.is_empty() { return Err(SyncError::NotANoteDocument("no blocks".into())); }
    Ok(out)
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Token<'a> {
    Block,
    Grapheme(&'a str),
}

impl Token<'_> {
    fn width(&self) -> usize {
        match self { Token::Block => 1, Token::Grapheme(g) => g.encode_utf16().count() }
    }
}

/// A note's text as the document's sequence: a block starting each line, then its graphemes.
fn tokens(text: &str) -> Vec<Token<'_>> {
    let mut out = vec![];
    for line in text.split('\n') {
        out.push(Token::Block);
        out.extend(line.graphemes(true).map(Token::Grapheme));
    }
    out
}

fn new_block<D: Transactable>(doc: &mut D, text: &ObjId, at: usize) -> Result<ObjId> {
    let block = doc.split_block(text, at)?;
    doc.put(&block, "type", "paragraph")?;
    doc.put_object(&block, "parents", ObjType::List)?;
    doc.put_object(&block, "attrs", ObjType::Map)?;
    Ok(block)
}

/// Makes the document's text the note's, as the difference: new lines are new blocks, and a joined line's block goes.
fn update_text<D: Transactable>(doc: &mut D, text: &ObjId, old: &str, new: &str) -> Result<()> {
    if old == new { return Ok(()); }
    let (a, b) = (tokens(old), tokens(new));
    let mut at = 0;
    for op in capture_diff_slices(Algorithm::Myers, &a, &b) {
        let (delete, insert) = match op {
            DiffOp::Equal { new_index, len, .. } => {
                at += b[new_index..new_index + len].iter().map(Token::width).sum::<usize>();
                continue;
            }
            DiffOp::Delete { old_index, old_len, .. } => (&a[old_index..old_index + old_len], &b[0..0]),
            DiffOp::Insert { new_index, new_len, .. } => (&a[0..0], &b[new_index..new_index + new_len]),
            DiffOp::Replace { old_index, old_len, new_index, new_len } => (&a[old_index..old_index + old_len], &b[new_index..new_index + new_len]),
        };
        for t in delete {
            match t {
                Token::Block => doc.join_block(text, at)?,
                Token::Grapheme(g) => doc.splice_text(text, at, g.encode_utf16().count() as isize, "")?,
            }
        }
        let mut run = String::new();
        for t in insert {
            match t {
                Token::Grapheme(g) => run.push_str(g),
                Token::Block => {
                    if !run.is_empty() {
                        doc.splice_text(text, at, 0, &run)?;
                        at += run.encode_utf16().count();
                        run.clear();
                    }
                    new_block(doc, text, at)?;
                    at += 1;
                }
            }
        }
        if !run.is_empty() {
            doc.splice_text(text, at, 0, &run)?;
            at += run.encode_utf16().count();
        }
    }
    Ok(())
}

/// What each line's block should hold, from the note's `styles` and `anchors`.
fn blocks_wanted(note: &Note, count: usize) -> Vec<Note> {
    let mut out: Vec<Note> = (0..count).map(|_| {
        let mut m = Note::new();
        m.insert("type".into(), "paragraph".into());
        m.insert("parents".into(), Json::Array(vec![]));
        m.insert("attrs".into(), Json::Object(Note::new()));
        m
    }).collect();
    for style in list(note, "styles") {
        let Some(line) = line_of(style, count) else { continue };
        let mut attrs = style.clone();
        attrs.remove("line");
        let ty = attrs.remove("style").unwrap_or_else(|| "paragraph".into());
        out[line].insert("type".into(), ty);
        out[line].insert("attrs".into(), Json::Object(attrs));
    }
    for anchor in list(note, "anchors") {
        let Some(line) = line_of(anchor, count) else { continue };
        let mut a = anchor.clone();
        a.remove("line");
        out[line].insert("anchor".into(), Json::Object(a));
    }
    out
}

fn line_of(entry: &Note, count: usize) -> Option<usize> {
    entry.get("line")?.as_u64().map(|l| l as usize).filter(|&l| l < count)
}

fn list<'a>(note: &'a Note, key: &str) -> impl Iterator<Item = &'a Note> {
    note.get(key).and_then(Json::as_array).into_iter().flatten().filter_map(Json::as_object)
}

// Note → documents

/// Writes `note` into its documents, changing only what differs. Nothing is committed: commit each document once
/// afterwards (or use `save`), so a save is one change. `owner` says whether this person owns the note, which
/// decides where `trashedAt` goes. A shared document from mapping version 1 is rewritten in mapping 2.
pub fn apply<S: Transactable, P: Transactable>(note: &Note, shared: &mut S, personal: &mut P, owner: bool) -> Result<()> {
    apply_lines(note, shared, personal, owner, None)
}

/// `apply`, or with `edited`, for documents whose text is already the note's (`save_edit` spliced it): the text isn't
/// compared, the blocks are where the note's lines start, and only the lines in `edited` have theirs written. Reading
/// a long note's text back from its document costs tens of milliseconds, too much for each keystroke.
/// What an edit can have changed besides its text (`save_edit`), so `apply_lines` leaves the rest alone: objects are
/// placed by marks and folds are cursors to blocks, which move with the text by themselves.
struct Edited {
    /// The lines whose blocks it wrote.
    lines: std::collections::BTreeSet<usize>,
    /// It put in or took out an object's character.
    objects: bool,
    /// Which lines are folded changed, or lines came or went.
    folds: bool,
}

fn apply_lines<S: Transactable, P: Transactable>(note: &Note, shared: &mut S, personal: &mut P, owner: bool,
                                                edited: Option<&Edited>) -> Result<()> {
    if !is_mapping_2(shared)? { make_shared(shared)?; }
    let text_id = root(shared, "text", ObjType::Text)?;
    let new_text = note.get("text").and_then(Json::as_str).unwrap_or("");
    let mut differing = None;
    let blocks = match edited {
        None => {
            let old = lines(shared, &text_id)?;
            update_text(shared, &text_id, &old.text, new_text)?;
            let now = lines(shared, &text_id)?;
            differing = Some(blocks_differing(note, &now)?);
            now.blocks
        }
        Some(_) => std::iter::once(0).chain(new_text.encode_utf16().enumerate().filter(|(_, c)| *c == b'\n' as u16).map(|(i, _)| i + 1)).collect(),
    };

    write_blocks(shared, note, &text_id, &blocks, edited.map(|e| &e.lines).or(differing.as_ref()))?;
    ranges(shared, note, &text_id)?;
    if edited.is_none_or(|e| e.objects) { objects(shared, note, &text_id, &root(shared, "objects", ObjType::Map)?)?; }

    let props = root(shared, "props", ObjType::Map)?;
    let shared_trash = shared.get(&props, "trashedAt")?.is_some();
    let mut shared_keys: Note = note.iter()
        .filter(|(k, _)| {
            let k = k.as_str();
            k != "text" && !RANGE_MARKS.iter().any(|r| r.0 == k) && !PLACED.contains(&k) && !PERSONAL.contains(&k)
                && !DEVICE.contains(&k) && !IN_BLOCKS.contains(&k)
        })
        .map(|(k, v)| (k.clone(), v.clone())).collect();
    let mut mine: Note = note.iter().filter(|(k, _)| PERSONAL.contains(&k.as_str()) && *k != "collapsed" && *k != "trashedAt")
        .map(|(k, v)| (k.clone(), v.clone())).collect();
    let trashed = note.get("trashedAt").cloned();
    if owner {
        if let Some(t) = trashed { shared_keys.insert("trashedAt".into(), t); }
        write_map(shared, &shared_keys, &props, &HashSet::new(), false)?;
    } else {
        // Only the owner's trash is everyone's. Someone else's is their own, unless the owner's is showing.
        if !shared_trash { if let Some(t) = trashed { mine.insert("trashedAt".into(), t); } }
        write_map(shared, &shared_keys, &props, &HashSet::from(["trashedAt".to_string()]), false)?;
    }
    let personal_props = root(personal, "props", ObjType::Map)?;
    let keep = if !owner && shared_trash { HashSet::from(["trashedAt".to_string()]) } else { HashSet::new() };
    write_map(personal, &mine, &personal_props, &keep, false)?;

    // Folds, as cursors to their lines' blocks: rewritten whenever they change.
    let want: Vec<usize> = note.get("collapsed").and_then(Json::as_array).into_iter().flatten()
        .filter_map(Json::as_u64).map(|l| l as usize).filter(|&l| l < blocks.len()).collect();
    if edited.is_none_or(|e| e.folds) && folds(personal, shared, &text_id, &blocks)? != want {
        let list = root(personal, "collapsed", ObjType::List)?;
        for i in (0..personal.length(&list)).rev() { personal.delete(&list, i)?; }
        for (i, line) in want.iter().enumerate() {
            let cursor = shared.get_cursor(&text_id, blocks[*line], None)?;
            personal.insert(&list, i, ScalarValue::Bytes(cursor.to_bytes()))?;
        }
    }
    Ok(())
}

/// The lines whose blocks aren't as the note has them, from the blocks `lines` read: fetching each by its index, as
/// writing it does, reads the text up to it.
fn blocks_differing(note: &Note, now: &Lines) -> Result<std::collections::BTreeSet<usize>> {
    let mut out = std::collections::BTreeSet::new();
    for (line, (want, map)) in blocks_wanted(note, now.maps.len()).iter().zip(&now.maps).enumerate() {
        let have = hydrated(&automerge::hydrate::Value::Map(map.clone()))?;
        if BLOCK_KEYS.iter().any(|k| have.get(k) != want.get(*k)) { out.insert(line); }
    }
    Ok(out)
}

/// Writes each line's block (`blocks`: where they are), or only those of the lines in `only`, key by key, so a style
/// change changes only the style.
fn write_blocks<D: Transactable>(doc: &mut D, note: &Note, text: &ObjId, blocks: &[usize],
                                 only: Option<&std::collections::BTreeSet<usize>>) -> Result<()> {
    for (line, (want, &at)) in blocks_wanted(note, blocks.len()).iter().zip(blocks).enumerate() {
        if only.is_some_and(|o| !o.contains(&line)) { continue; }
        let Some((Value::Object(ObjType::Map), block)) = doc.get(text, at)? else {
            return Err(SyncError::UnexpectedValue("block".into()));
        };
        let keep: HashSet<String> = doc.keys(&block).filter(|k| !BLOCK_KEYS.contains(&k.as_str())).collect();
        write_map(doc, want, &block, &keep, false)?;
    }
    Ok(())
}

/// Marks the text so its range marks match the note's range lists. The first block stands for no character.
fn ranges<D: Transactable>(doc: &mut D, note: &Note, text: &ObjId) -> Result<()> {
    let n = doc.length(text);
    let marks = doc.marks(text)?;
    for (key, name) in RANGE_MARKS {
        let mut want: Vec<Option<ScalarValue>> = vec![None; n];
        let mut have = want.clone();
        for r in note.get(key).and_then(Json::as_array).into_iter().flatten().filter_map(Json::as_array) {
            let (Some(at), Some(len)) = (r.first().and_then(Json::as_u64), r.get(1).and_then(Json::as_u64)) else { continue };
            let value = if key == "highlights" {
                ScalarValue::Str(r.get(2).and_then(Json::as_str).unwrap_or("yellow").into())
            } else {
                ScalarValue::Boolean(true)
            };
            for i in (at as usize + 1)..(at as usize + 1 + len as usize).min(n) { want[i] = Some(value.clone()); }
        }
        for m in marks.iter().filter(|m| m.name() == name) {
            for i in m.start..m.end.min(n) { have[i] = Some(m.value().clone()); }
        }
        let mut i = 1;
        while i < n {
            if want[i] == have[i] { i += 1; continue; }
            let mut j = i + 1;
            while j < n && want[j] == want[i] && want[j] != have[j] { j += 1; }
            match &want[i] {
                // Typing at the end of a run continues it, as on the Mac. Removing never spreads.
                Some(v) => doc.mark(text, Mark::new(name.into(), v.clone(), i, j), ExpandMark::After)?,
                None => doc.unmark(text, name, i, j, ExpandMark::None)?,
            }
            i = j;
        }
    }
    Ok(())
}

/// An object in one of the placed lists, as the document holds it.
struct Placed {
    key: String,
    list: String,
    obj: ObjId,
    fields: Note,
    /// Where its mark is, in the document's count; None when its character was deleted.
    mark: Option<usize>,
}

impl Placed {
    /// Its location in the note.
    fn location(&self) -> Option<usize> { self.mark.map(|m| m.saturating_sub(1)) }
}

/// The entries in `objects`, each with its place in `text`. A checklist widget's `content` is read as text (`read_text`).
fn placed<D: ReadDoc>(doc: &D, text: &ObjId, objects: &ObjId) -> Result<Vec<Placed>> {
    let marks: HashMap<String, usize> = doc.marks(text)?.into_iter()
        .filter(|m| m.name().contains('/') && matches!(m.value(), ScalarValue::Boolean(true)))
        .map(|m| (m.name().to_string(), m.start)).collect();
    let mut out = vec![];
    for key in doc.keys(objects).collect::<Vec<_>>() {
        let list = key.split('/').next().unwrap_or("").to_string();
        if !PLACED.contains(&list.as_str()) { continue; }
        let Some((Value::Object(ObjType::Map), obj)) = doc.get(objects, key.as_str())? else { continue };
        let content = if list == "widgets" { content(doc, &obj)? } else { None };
        let mut fields = Note::new();
        for k in doc.keys(&obj).filter(|k| k != "location") {
            if k == "content" && let Some(c) = &content { fields.insert(k, Json::Object(read_content(doc, c)?)); continue; }
            if let Some((v, id)) = doc.get(&obj, k.as_str())? { let v = read_value(doc, v, &id)?; fields.insert(k, v); }
        }
        out.push(Placed { mark: marks.get(&key).copied(), key, list, obj, fields });
    }
    Ok(out)
}

/// Matches the note's objects to the document's by list and location, then adds, updates and removes them.
/// An object that stayed put (or moved with its text) keeps its key.
fn objects<D: Transactable>(doc: &mut D, note: &Note, text: &ObjId, objects: &ObjId) -> Result<()> {
    let mut pool: HashMap<(String, usize), Vec<Placed>> = HashMap::new();
    let mut gone = vec![];
    for o in placed(doc, text, objects)? {
        match o.location() {
            Some(at) => pool.entry((o.list.clone(), at)).or_default().push(o),
            None => gone.push(o),
        }
    }
    for list in PLACED {
        for entry in self::list(note, list) {
            let Some(at) = entry.get("location").and_then(Json::as_u64).map(|a| a as usize) else { continue };
            let mut fields = entry.clone();
            fields.remove("location");
            let mark_at = at + 1;
            // One that's as the note has it stays: writing a long checklist or table again takes many milliseconds.
            if let Some(same) = pool.get_mut(&(list.to_string(), at)) && let Some(i) = same.iter().position(|o| o.fields == fields) {
                same.remove(i);
                continue;
            }
            let (key, obj, old_mark) = match pool.get_mut(&(list.to_string(), at)).and_then(Vec::pop) {
                Some(m) => (m.key, m.obj, m.mark),
                None => {
                    let key = format!("{list}/{}", new_key());
                    let obj = doc.put_object(objects, key.as_str(), ObjType::Map)?;
                    (key, obj, None)
                }
            };
            let content = if is_checklist(list, &fields) { fields.remove("content") } else { None };
            let keep = if content.is_some() { HashSet::from(["content".to_string()]) } else { HashSet::new() };
            write_map(doc, &fields, &obj, &keep, list == "tables")?;
            if let Some(Json::Object(c)) = content { write_content(doc, &c, &obj)?; }
            if old_mark != Some(mark_at) {
                if let Some(m) = old_mark { doc.unmark(text, &key, m, m + 1, ExpandMark::None)?; }
                doc.mark(text, Mark::new(key.clone(), true, mark_at, mark_at + 1), ExpandMark::None)?;
            }
        }
    }
    gone.extend(pool.into_values().flatten());
    gone.sort_by(|a, b| a.key.cmp(&b.key));
    for o in gone {
        doc.delete(objects, o.key.as_str())?;
        if let Some(m) = o.mark { doc.unmark(text, &o.key, m, m + 1, ExpandMark::None)?; }
    }
    Ok(())
}

// A checklist widget's content (format/SyncFormat.md, "Checklist widgets"): a note's text in an object, kept as the
// note's own is, so people typing in one checklist at once merge as they do in the note.

/// Whether an object's `content` is kept as text.
fn is_checklist(list: &str, fields: &Note) -> bool {
    list == "widgets" && fields.get("kind").and_then(Json::as_str) == Some("checklist") && fields.get("content").is_some_and(Json::is_object)
}

/// A content's objects in the document.
struct Content { text: ObjId, objects: ObjId, props: ObjId }

/// The content of the widget at `obj`, if it has one that's text.
fn content<D: ReadDoc>(doc: &D, obj: &ObjId) -> Result<Option<Content>> {
    let Some((Value::Object(ObjType::Map), c)) = doc.get(obj, "content")? else { return Ok(None) };
    let get = |key: &str, ty: ObjType| -> Result<Option<ObjId>> {
        Ok(match doc.get(&c, key)? { Some((Value::Object(t), id)) if t == ty => Some(id), _ => None })
    };
    Ok(match (get("text", ObjType::Text)?, get("objects", ObjType::Map)?, get("props", ObjType::Map)?) {
        (Some(text), Some(objects), Some(props)) => Some(Content { text, objects, props }),
        _ => None,
    })
}

fn write_content<D: Transactable>(doc: &mut D, note: &Note, obj: &ObjId) -> Result<()> {
    let c = match content(doc, obj)? {
        Some(c) => c,
        None => {
            let c = doc.put_object(obj, "content", ObjType::Map)?;
            let text = doc.put_object(&c, "text", ObjType::Text)?;
            new_block(doc, &text, 0)?;
            Content { text, objects: doc.put_object(&c, "objects", ObjType::Map)?, props: doc.put_object(&c, "props", ObjType::Map)? }
        }
    };
    let old = lines(doc, &c.text)?;
    update_text(doc, &c.text, &old.text, note.get("text").and_then(Json::as_str).unwrap_or(""))?;
    let now = lines(doc, &c.text)?;
    write_blocks(doc, note, &c.text, &now.blocks, Some(&blocks_differing(note, &now)?))?;
    ranges(doc, note, &c.text)?;
    objects(doc, note, &c.text, &c.objects)?;
    let rest: Note = note.iter().filter(|(k, _)| {
        let k = k.as_str();
        k != "text" && !RANGE_MARKS.iter().any(|r| r.0 == k) && !PLACED.contains(&k) && k != "styles" && k != "anchors"
    }).map(|(k, v)| (k.clone(), v.clone())).collect();
    write_map(doc, &rest, &c.props, &HashSet::new(), false)
}

fn read_content<D: ReadDoc>(doc: &D, c: &Content) -> Result<Note> {
    let Json::Object(mut note) = read_value(doc, Value::Object(ObjType::Map), &c.props)? else { unreachable!() };
    read_text(doc, &c.text, &c.objects, lines(doc, &c.text)?, &mut note)?;
    Ok(note)
}

thread_local! {
    /// While converting a note, how many keys have been given out: they're counted, not random (`convert`).
    static COUNTED_KEYS: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
}

/// 16 random lowercase hex digits.
pub(crate) fn new_key() -> String {
    if let Some(n) = COUNTED_KEYS.get() { COUNTED_KEYS.set(Some(n + 1)); return format!("{n:016x}"); }
    ActorId::random().to_string()[..16].to_string()
}

/// Makes the map at `obj` hold `values`, key by key, so concurrent changes to other keys merge. Keys in `keep` are
/// left alone when `values` doesn't have them. With `cells`, a `cells` grid is kept as lists of texts.
fn write_map<D: Transactable>(doc: &mut D, values: &Note, obj: &ObjId, keep: &HashSet<String>, cells: bool) -> Result<()> {
    for k in doc.keys(obj).collect::<Vec<_>>() {
        if !values.contains_key(&k) && !keep.contains(&k) { doc.delete(obj, k.as_str())?; }
    }
    for (k, v) in values {
        let current = doc.get(obj, k.as_str())?;
        match (v, current) {
            (Json::Array(rows), current) if cells && k == "cells" => {
                let list = match current {
                    Some((Value::Object(ObjType::List), id)) => id,
                    _ => doc.put_object(obj, k.as_str(), ObjType::List)?,
                };
                let rows: Vec<Vec<String>> = rows.iter().map(|r| r.as_array().map(|r| {
                    r.iter().map(|c| c.as_str().unwrap_or("").to_string()).collect()
                }).unwrap_or_default()).collect();
                write_cells(doc, &rows, &list)?;
            }
            (Json::Object(m), Some((Value::Object(ObjType::Map), id))) => write_map(doc, m, &id, &HashSet::new(), false)?,
            (v, current) => {
                let same = match current { Some((value, id)) => read_value(doc, value, &id)? == *v, None => false };
                if !same { put(doc, obj, Key::Map(k), v)?; }
            }
        }
    }
    Ok(())
}

/// A table's cells, each its own text: rows and columns are added and removed as list changes, and each cell's
/// text as a text change, so typing in different cells merges.
fn write_cells<D: Transactable>(doc: &mut D, rows: &[Vec<String>], list: &ObjId) -> Result<()> {
    fn row<D: ReadDoc>(doc: &D, list: &ObjId, i: usize) -> Result<ObjId> {
        match doc.get(list, i)? {
            Some((Value::Object(ObjType::List), r)) => Ok(r),
            _ => Err(SyncError::UnexpectedValue("row".into())),
        }
    }
    fn strings<D: ReadDoc>(doc: &D, row: &ObjId) -> Result<Vec<String>> {
        doc.values(row).map(|(v, id)| match v {
            Value::Object(ObjType::Text) => Ok(doc.text(&id)?),
            _ => Err(SyncError::UnexpectedValue("cell".into())),
        }).collect()
    }
    fn new_cell<D: Transactable>(doc: &mut D, row: &ObjId, j: usize, s: &str) -> Result<()> {
        let t = doc.insert_object(row, j, ObjType::Text)?;
        doc.splice_text(&t, 0, 0, s)?;
        Ok(())
    }
    let n = doc.length(list);
    if n != rows.len() {
        let old: Vec<Vec<String>> = (0..n).map(|i| strings(doc, &row(doc, list, i)?)).collect::<Result<_>>()?;
        diff_list(doc, list, &old, rows, |doc, i, cells| {
            let r = doc.insert_object(list, i, ObjType::List)?;
            for (j, s) in cells.iter().enumerate() { new_cell(doc, &r, j, s)?; }
            Ok(())
        })?;
    }
    for (i, cells) in rows.iter().enumerate() {
        let r = row(doc, list, i)?;
        let old = strings(doc, &r)?;
        if old.len() != cells.len() {
            diff_list(doc, &r, &old, cells, |doc, j, s| new_cell(doc, &r, j, s))?;
        }
        for (j, s) in cells.iter().enumerate() {
            let Some((Value::Object(ObjType::Text), t)) = doc.get(&r, j)? else { return Err(SyncError::UnexpectedValue("cell".into())) };
            if doc.text(&t)? != *s { doc.update_text(&t, s)?; }
        }
    }
    Ok(())
}

/// Makes a list's elements `new` from `old` with deletions and insertions only.
fn diff_list<D: Transactable, T: Ord + std::hash::Hash>(
    doc: &mut D, list: &ObjId, old: &[T], new: &[T], mut insert: impl FnMut(&mut D, usize, &T) -> Result<()>,
) -> Result<()> {
    let mut at = 0;
    for op in capture_diff_slices(Algorithm::Myers, old, new) {
        let (old_len, new_range) = match op {
            DiffOp::Equal { len, .. } => { at += len; continue; }
            DiffOp::Delete { old_len, .. } => (old_len, 0..0),
            DiffOp::Insert { new_index, new_len, .. } => (0, new_index..new_index + new_len),
            DiffOp::Replace { old_len, new_index, new_len, .. } => (old_len, new_index..new_index + new_len),
        };
        for _ in 0..old_len { doc.delete(list, at)?; }
        for i in new_range { insert(doc, at, &new[i])?; at += 1; }
    }
    Ok(())
}

enum Key<'a> {
    Map(&'a str),
    List(usize),
}

fn put<D: Transactable>(doc: &mut D, obj: &ObjId, key: Key, v: &Json) -> Result<()> {
    let ty = match v {
        Json::Array(_) => ObjType::List,
        Json::Object(_) => ObjType::Map,
        _ => {
            let s = scalar(v);
            match key { Key::Map(k) => doc.put(obj, k, s)?, Key::List(i) => doc.insert(obj, i, s)? }
            return Ok(());
        }
    };
    let child = match key { Key::Map(k) => doc.put_object(obj, k, ty)?, Key::List(i) => doc.insert_object(obj, i, ty)? };
    match v {
        Json::Array(a) => for (i, e) in a.iter().enumerate() { put(doc, &child, Key::List(i), e)?; },
        Json::Object(m) => for (k, e) in m { put(doc, &child, Key::Map(k), e)?; },
        _ => {}
    }
    Ok(())
}

fn scalar(v: &Json) -> ScalarValue {
    match v {
        Json::Null => ScalarValue::Null,
        Json::Bool(b) => ScalarValue::Boolean(*b),
        Json::Number(n) => n.as_i64().map(ScalarValue::Int).unwrap_or_else(|| ScalarValue::F64(n.as_f64().unwrap_or(0.0))),
        Json::String(s) => ScalarValue::Str(s.as_str().into()),
        _ => unreachable!("objects and arrays aren't scalars"),
    }
}

// Documents → note

fn scalar_json(s: &ScalarValue) -> Result<Json> {
    Ok(match s {
        ScalarValue::Str(x) => Json::String(x.to_string()),
        ScalarValue::Int(x) => Json::from(*x),
        ScalarValue::Uint(x) => Json::from(*x),
        ScalarValue::F64(x) => Number::from_f64(*x).map(Json::Number).unwrap_or(Json::Null),
        ScalarValue::Boolean(x) => Json::Bool(*x),
        ScalarValue::Null => Json::Null,
        other => return Err(SyncError::UnexpectedValue(format!("{other:?}"))),
    })
}

/// A value `spans` gave, as `read_value` reads it from the document.
fn hydrated(v: &automerge::hydrate::Value) -> Result<Json> {
    use automerge::hydrate::Value as H;
    Ok(match v {
        H::Scalar(s) => scalar_json(s)?,
        H::Map(m) => Json::Object(m.iter().map(|(k, v)| Ok((k.clone(), hydrated(&v.value)?))).collect::<Result<_>>()?),
        H::List(l) => Json::Array(l.iter().map(|v| hydrated(&v.value)).collect::<Result<_>>()?),
        H::Text(t) => Json::String(t.to_string()),
    })
}

fn read_value<D: ReadDoc>(doc: &D, value: Value, id: &ObjId) -> Result<Json> {
    Ok(match value {
        Value::Scalar(s) => scalar_json(s.as_ref())?,
        Value::Object(ObjType::Map | ObjType::Table) => {
            let mut m = Note::new();
            for k in doc.keys(id).collect::<Vec<_>>() {
                if let Some((v, child)) = doc.get(id, k.as_str())? { m.insert(k, read_value(doc, v, &child)?); }
            }
            Json::Object(m)
        }
        Value::Object(ObjType::List) => Json::Array(doc.values(id).map(|(v, child)| read_value(doc, v, &child)).collect::<Result<_>>()?),
        Value::Object(ObjType::Text) => Json::String(doc.text(id)?),
    })
}

/// The lines of the folds: each cursor's line, sorted, without repeats. A cursor that doesn't resolve is dropped.
fn folds<P: ReadDoc, S: ReadDoc>(personal: &P, shared: &S, text: &ObjId, blocks: &[usize]) -> Result<Vec<usize>> {
    let list = root(personal, "collapsed", ObjType::List)?;
    let mut out = std::collections::BTreeSet::new();
    for (v, _) in personal.values(&list) {
        let Value::Scalar(s) = v else { continue };
        let ScalarValue::Bytes(bytes) = s.as_ref() else { continue };
        let Ok(cursor) = Cursor::try_from(bytes.as_slice()) else { continue };
        // Automerge 0.12 panics, rather than returning an error, on a cursor to an op in another object, as an upgraded
        // note's folds can be (they pointed into its mapping 1 text). shortcut: caught here (the core unwinds for it,
        // Cargo.toml); drop the catch once Automerge returns an error.
        let found = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| shared.get_cursor_position(text, &cursor, None)));
        let Ok(Ok(at)) = found else { continue };
        out.insert(blocks.partition_point(|&b| b <= at).saturating_sub(1));
    }
    Ok(out.into_iter().collect())
}

/// The note the documents hold, in the format's canonical form. `personal` is None before this person has one (a
/// note just shared with them), and `device` is this device's copy of the note, for the keys each device keeps.
pub fn read<S: ReadDoc, P: ReadDoc>(shared: &S, personal: Option<&P>, device: Option<&Note>) -> Result<Note> {
    if !is_mapping_2(shared)? { return Err(SyncError::NotANoteDocument("not mapping version 2".into())); }
    let text_id = root(shared, "text", ObjType::Text)?;
    let lines = lines(shared, &text_id)?;
    let mut note = Note::new();

    if let Some(personal) = personal {
        let props = root(personal, "props", ObjType::Map)?;
        if let Json::Object(m) = read_value(personal, Value::Object(ObjType::Map), &props)? { note.extend(m); }
        let folds = folds(personal, shared, &text_id, &lines.blocks)?;
        if !folds.is_empty() { note.insert("collapsed".into(), folds.into()); }
    }
    let props = root(shared, "props", ObjType::Map)?;
    if let Json::Object(m) = read_value(shared, Value::Object(ObjType::Map), &props)? { note.extend(m); }
    // Two devices that saved at once both set modifiedAt: the later time wins, whichever value Automerge picked.
    // (A string may be an Automerge text: JavaScript writes them so.)
    let latest = shared.get_all(&props, "modifiedAt")?.into_iter()
        .filter_map(|(v, id)| read_value(shared, v, &id).ok()?.as_str().map(String::from)).max();
    if let Some(t) = latest { note.insert("modifiedAt".into(), t.into()); }
    if let Some(device) = device {
        for k in DEVICE { if let Some(v) = device.get(k) { note.insert(k.into(), v.clone()); } }
    }

    read_text(shared, &text_id, &root(shared, "objects", ObjType::Map)?, lines, &mut note)?;
    note.insert("formatVersion".into(), 2.into());
    // The keys every note file has, with the format's defaults.
    for (k, v) in [("bold", Json::Array(vec![])), ("italic", Json::Array(vec![])), ("tags", Json::Array(vec![])),
                   ("color", "yellow".into()), ("fontSize", 14.into()), ("pinned", false.into())] {
        note.entry(k).or_insert(v);
    }
    Ok(note)
}

/// Reads a text into `note`: its lines, their styles and anchors, its formatting, and its objects.
fn read_text<D: ReadDoc>(doc: &D, text: &ObjId, objects: &ObjId, lines: Lines, note: &mut Note) -> Result<()> {
    // Lines: styles and anchors from their blocks.
    let (mut styles, mut anchors) = (vec![], vec![]);
    // From the blocks `spans` gave: fetching each again by its index costs as much as reading the whole text.
    for (line, map) in lines.maps.iter().enumerate() {
        let Json::Object(b) = hydrated(&automerge::hydrate::Value::Map(map.clone()))? else { continue };
        let ty = b.get("type").and_then(Json::as_str).unwrap_or("paragraph");
        if ty != "paragraph" {
            let mut entry = b.get("attrs").and_then(Json::as_object).cloned().unwrap_or_default();
            entry.insert("line".into(), line.into());
            entry.insert("style".into(), ty.into());
            styles.push(Json::Object(entry));
        }
        if let Some(Json::Object(a)) = b.get("anchor") {
            let mut entry = a.clone();
            entry.insert("line".into(), line.into());
            anchors.push(Json::Object(entry));
        }
    }
    if !styles.is_empty() { note.insert("styles".into(), styles.into()); }
    if !anchors.is_empty() { note.insert("anchors".into(), anchors.into()); }

    // Formatting: each name's marks in text order, touching runs of the same value joined.
    let mut ranges: BTreeMap<&str, Vec<Vec<Json>>> = BTreeMap::new();
    for m in doc.marks(text)? {
        let Some((key, _)) = RANGE_MARKS.iter().find(|r| r.1 == m.name()) else { continue };
        let (start, end) = (m.start.max(1) - 1, m.end.max(1) - 1);
        if end <= start { continue; }
        let mut range: Vec<Json> = vec![start.into(), (end - start).into()];
        match (m.value(), *key) {
            (ScalarValue::Str(color), "highlights") => range.push(color.to_string().into()),
            (ScalarValue::Boolean(true), k) if k != "highlights" => {}
            _ => continue,
        }
        let list = ranges.entry(key).or_default();
        if let Some(last) = list.last_mut() {
            let (at, len) = (last[0].as_u64().unwrap() as usize, last[1].as_u64().unwrap() as usize);
            if at + len == start && last[2..] == range[2..] {
                last[1] = (len + end - start).into();
                continue;
            }
        }
        list.push(range);
    }
    for (key, list) in ranges { note.insert(key.into(), list.into_iter().map(Json::from).collect::<Vec<_>>().into()); }

    // Objects, each list sorted by location, then key.
    let mut lists: BTreeMap<String, Vec<(usize, String, Note)>> = BTreeMap::new();
    for o in placed(doc, text, objects)? {
        let Some(at) = o.location() else { continue };
        let mut fields = o.fields;
        fields.insert("location".into(), at.into());
        lists.entry(o.list).or_default().push((at, o.key, fields));
    }
    for (list, mut items) in lists {
        items.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
        note.insert(list, items.into_iter().map(|i| Json::Object(i.2)).collect::<Vec<_>>().into());
    }

    note.insert("text".into(), lines.text.into());
    Ok(())
}

/// Moves `offsets` (UTF-16) in the shared document's text as at `version` to where they are in it as at `at`: a caret
/// stays after the character it followed. None when the document doesn't have every change in `version`.
pub fn place(doc: &automerge::Automerge, version: &[automerge::ChangeHash], at: &[automerge::ChangeHash], offsets: &[u32]) -> Option<Vec<u32>> {
    if version.iter().any(|h| doc.get_change_by_hash(h).is_none()) { return None; }
    let (_, text) = doc.get(ROOT, "text").ok()??;
    let length = doc.text_at(&text, at).ok()?.encode_utf16().count() as u32;
    offsets.iter().map(|&o| {
        if o == 0 { return Some(0); }
        let c = doc.get_cursor_moving(&text, o as usize - 1, Some(version), automerge::MoveCursor::Before).ok()?;
        Some((doc.get_cursor_position(&text, &c, Some(at)).ok()? as u32 + 1).min(length))
    }).collect()
}
