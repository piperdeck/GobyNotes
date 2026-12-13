//! The WebAssembly bindings, for the server (Node) and the web app. UniFFI doesn't generate JavaScript.

use wasm_bindgen::prelude::*;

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
