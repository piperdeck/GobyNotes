//! Goby's core: a note's logic, written once for every app (specs/old/rust-core.md).
//! The apps call it through UniFFI (sync: `ffi`); the server through WebAssembly (`wasm`).

use automerge::transaction::{CommitOptions, Transactable};
use automerge::{AutoCommit, ObjType, ReadDoc, ROOT};

uniffi::setup_scaffolding!();

pub mod crop;
pub mod display;
pub mod editor;
#[cfg(not(target_arch = "wasm32"))]
pub mod library;
#[cfg(not(target_arch = "wasm32"))]
pub mod link_targets;
pub mod links;
pub mod note;
#[cfg(not(target_arch = "wasm32"))]
pub mod open_note;
pub mod parse;
pub mod protocol;
pub mod sync_server;
pub mod sync;
pub mod table_paste;
pub mod widgets;
#[cfg(not(target_arch = "wasm32"))]
pub mod api;
#[cfg(not(target_arch = "wasm32"))]
pub mod connection;
#[cfg(not(target_arch = "wasm32"))]
pub mod engine;
#[cfg(not(target_arch = "wasm32"))]
pub mod live;
#[cfg(not(target_arch = "wasm32"))]
pub mod page;
#[cfg(not(target_arch = "wasm32"))]
pub mod session;
#[cfg(not(target_arch = "wasm32"))]
pub mod ffi;
#[cfg(target_os = "android")]
mod android;

#[cfg(target_arch = "wasm32")]
mod wasm;

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum CoreError {
    #[error("not a note document: {0}")]
    NotANoteDocument(String),
    #[error("not a note: {0}")]
    NotANote(String),
}

/// A note's file, of any format version, read as formatVersion 2's note (its JSON, keys this version doesn't know
/// included), or none when it isn't a note (`note::load`).
#[uniffi::export]
pub fn read_note_file(file: String) -> Option<String> {
    note::load(&file).ok().map(|n| serde_json::Value::Object(n).to_string())
}

/// A note (formatVersion 2's JSON) as its file, as every Goby app writes it (`note::save`).
#[uniffi::export]
pub fn write_note_file(note: String) -> Result<String, CoreError> {
    Ok(note::save(&note_json(&note)?))
}

/// A note's JSON, in either format version, with its keys as the Mac's decoder leaves them (`note::normalize`).
#[uniffi::export]
pub fn normalize_note(note: String) -> Result<String, CoreError> {
    Ok(serde_json::Value::Object(note::normalize(note_json(&note)?)).to_string())
}

fn note_json(note: &str) -> Result<note::Note, CoreError> {
    match serde_json::from_str(note) {
        Ok(serde_json::Value::Object(o)) => Ok(o),
        _ => Err(CoreError::NotANote("not a JSON object".into())),
    }
}

/// What a note document holds, as the front ends see it. Lengths are UTF-16 code units, as everywhere in Goby.
#[derive(Debug, PartialEq, uniffi::Record)]
pub struct NoteDocumentSummary {
    pub text: String,
    pub utf16_length: u64,
    pub last_message: Option<String>,
}

#[uniffi::export]
pub fn core_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

/// A new Automerge document whose `text` is `text`, made in one change whose message names `author`.
#[uniffi::export]
pub fn note_document(text: String, author: String) -> Vec<u8> {
    let mut doc = AutoCommit::new();
    let id = doc.put_object(ROOT, "text", ObjType::Text).expect("root is a map");
    doc.splice_text(&id, 0, 0, &text).expect("new text object");
    doc.commit_with(CommitOptions::default().with_message(author));
    doc.save()
}

#[uniffi::export]
pub fn note_document_summary(bytes: Vec<u8>) -> Result<NoteDocumentSummary, CoreError> {
    let bad = |e: &dyn std::fmt::Display| CoreError::NotANoteDocument(e.to_string());
    let mut doc = AutoCommit::load(&bytes).map_err(|e| bad(&e))?;
    let Some((_, id)) = doc.get(ROOT, "text").map_err(|e| bad(&e))? else {
        return Err(bad(&"no text"));
    };
    let last_message = doc.get_changes(&[]).last().and_then(|c| c.message().map(str::to_string));
    Ok(NoteDocumentSummary {
        text: doc.text(&id).map_err(|e| bad(&e))?,
        utf16_length: doc.length(&id) as u64,
        last_message,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_with_utf16_lengths_and_the_author() {
        let s = note_document_summary(note_document("a😀b".into(), "piper".into())).unwrap();
        assert_eq!(s, NoteDocumentSummary { text: "a😀b".into(), utf16_length: 4, last_message: Some("piper".into()) });
        assert!(note_document_summary(vec![1, 2, 3]).is_err());
    }
}
