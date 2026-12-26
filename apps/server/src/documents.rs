//! The Automerge documents in the `documents` table: each a `snapshot/<n>` and the `incremental/<n>` chunks after it,
//! as the apps' library keeps them, written and folded together by the core (`goby_core::sync_server`). And the notes
//! they hold, which the server only ever reads: for titles in the admin panel, image access, and export.

use automerge::transaction::CommitOptions;
use automerge::{Automerge, ReadDoc};
use goby_core::note::Note;
use goby_core::sync_server::{SyncServer, Write};
use rusqlite::{Connection, Result, params};
use serde_json::Value as Json;

/// A document's stored chunks, as `SyncServer::load` takes them.
pub fn chunks(db: &Connection, doc: &str) -> Result<Vec<(String, Vec<u8>)>> {
    db.prepare_cached("SELECT key, data FROM documents WHERE doc = ?")?.query_map([doc], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
}

/// Stores and removes what a `SyncServer` call gave. (In a transaction, the caller's, when there's more than one.)
pub fn write(db: &Connection, writes: &[Write]) -> Result<()> {
    for Write { doc, key, data } in writes {
        match data {
            Some(data) => db.prepare_cached("INSERT INTO documents (doc, key, data) VALUES (?, ?, ?) ON CONFLICT (doc, key) DO UPDATE SET data = excluded.data")?
                .execute(params![doc, key, data])?,
            None => db.prepare_cached("DELETE FROM documents WHERE doc = ? AND key = ?")?.execute([doc, key])?,
        };
    }
    Ok(())
}

/// Every chunk of a document goes, any that wouldn't load too.
pub fn remove(db: &Connection, doc: &str) -> Result<()> { db.execute("DELETE FROM documents WHERE doc = ?", [doc]).map(|_| ()) }

/// Bytes a document takes in storage.
pub fn size(db: &Connection, doc: &str) -> Result<i64> {
    db.query_row("SELECT COALESCE(SUM(length(data)), 0) FROM documents WHERE doc = ?", [doc], |r| r.get(0))
}

/// A document straight from storage, for `goby-server export`; none if there isn't one.
pub fn read(db: &Connection, doc: &str) -> Result<Option<Automerge>> {
    let chunks = chunks(db, doc)?;
    if chunks.is_empty() { return Ok(None); }
    let mut core = SyncServer::default();
    core.load(doc, chunks);
    Ok(core.document(doc).cloned())
}

/// A new, empty personal document: the only document the server ever writes, so its one change says so.
pub fn new_personal() -> Vec<u8> {
    let mut document = goby_core::sync::new_personal_document();
    document.commit_with(CommitOptions::default().with_message(r#"{"server":true}"#));
    document.save()
}

/// The note a shared document holds, with someone's personal document if they have one; none if it isn't a note.
pub fn note(shared: &impl ReadDoc, personal: Option<&Automerge>) -> Option<Note> { goby_core::sync::read(shared, personal, None).ok() }

/// A note's title, as All Notes shows it: its custom title, or its first line.
pub fn title(note: &Note) -> String {
    let custom = note.get("customTitle").and_then(Json::as_str).filter(|t| !t.is_empty());
    let first_line = || note.get("text").and_then(Json::as_str)?.split('\n').find(|l| !l.trim().is_empty());
    let line = custom.or_else(first_line).unwrap_or("");
    let line = ["# ", "## ", "### "].iter().find_map(|mark| line.strip_prefix(mark)).unwrap_or(line);
    let title: String = line.replace('\u{FFFC}', "").trim().chars().take(80).collect();
    if title.is_empty() { "(untitled)".into() } else { title }
}

/// The images a note uses: its own, its tables' cells' and its checklist widgets'.
pub fn images(note: &Note) -> Vec<String> {
    fn list<'a>(of: Option<&'a Json>) -> impl Iterator<Item = &'a Json> { of.and_then(Json::as_array).into_iter().flatten() }
    list(note.get("images"))
        .chain(list(note.get("tables")).flat_map(|t| list(t.get("images"))))
        .chain(list(note.get("widgets")).flat_map(|w| list(w.get("content").and_then(|c| c.get("images")))))
        .filter_map(|image| image.get("file")?.as_str().map(String::from)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn titled(note: Json) -> String { title(note.as_object().unwrap()) }

    #[test]
    fn titles_are_as_all_notes_shows_them() {
        assert_eq!(titled(json!({ "customTitle": "Mine", "text": "First" })), "Mine");
        assert_eq!(titled(json!({ "customTitle": "", "text": "\n  \n## A \u{FFFC}heading\nmore" })), "A heading");
        assert_eq!(titled(json!({ "text": "\u{FFFC}" })), "(untitled)");
        assert_eq!(titled(json!({ "text": "é".repeat(100) })).chars().count(), 80);
    }

    #[test]
    fn images_are_found_wherever_a_note_keeps_them() {
        let note = json!({ "images": [{ "file": "a.png" }, { "file": 7 }], "tables": [{}, { "images": [{ "file": "b.png" }] }],
            "widgets": [{ "command": "sum" }, { "content": { "images": [{ "file": "c.png" }] } }] });
        assert_eq!(images(note.as_object().unwrap()), ["a.png", "b.png", "c.png"]);
    }
}
