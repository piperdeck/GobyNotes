//! The WebAssembly bindings, for the server (Node) and the web app. UniFFI doesn't generate JavaScript.

use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    /// Milliseconds since 1970: JavaScript's `Date.now()`.
    #[wasm_bindgen(js_namespace = Date)]
    pub(crate) fn now() -> f64;
}

/// A note (formatVersion 2's JSON) as its file, as every Stickler app writes it (`note::save`).
#[wasm_bindgen(js_name = writeNoteFile)]
pub fn write_note_file(note: String) -> Result<String, JsError> {
    super::write_note_file(note).map_err(|e| JsError::new(&e.to_string()))
}

#[wasm_bindgen(js_name = coreVersion)]
pub fn core_version() -> String {
    super::core_version()
}

#[wasm_bindgen(js_name = noteDocument)]
pub fn note_document(text: String, author: String) -> Vec<u8> {
    super::note_document(text, author)
}

#[wasm_bindgen(js_name = noteDocumentText)]
pub fn note_document_text(bytes: Vec<u8>) -> Result<String, JsError> {
    super::note_document_summary(bytes).map(|s| s.text).map_err(|e| JsError::new(&e.to_string()))
}

/// The note a shared document and (optionally) a personal one hold, as its JSON (format/SyncFormat.md).
/// `device` is a device's copy of the note, as JSON, for the keys each device keeps; the server has none.
#[wasm_bindgen(js_name = readNote)]
pub fn read_note(shared: Vec<u8>, personal: Option<Vec<u8>>, device: Option<String>) -> Result<String, JsError> {
    let err = |e: &dyn std::fmt::Display| JsError::new(&e.to_string());
    let shared = automerge::Automerge::load(&shared).map_err(|e| err(&e))?;
    let personal = personal.map(|p| automerge::Automerge::load(&p)).transpose().map_err(|e| err(&e))?;
    let device: Option<crate::sync::Note> = device.map(|d| serde_json::from_str(&d)).transpose().map_err(|e| err(&e))?;
    let note = crate::sync::read(&shared, personal.as_ref(), device.as_ref()).map_err(|e| err(&e))?;
    Ok(serde_json::Value::Object(note).to_string())
}
