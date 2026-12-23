//! The WebAssembly bindings, for the server (Node) and the web app. UniFFI doesn't generate JavaScript.

use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    /// Milliseconds since 1970: JavaScript's `Date.now()`.
    #[wasm_bindgen(js_namespace = Date)]
    pub(crate) fn now() -> f64;
}

/// A note (formatVersion 2's JSON) as its file, as every Goby app writes it (`note::save`).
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

/// The server's side of protocol 3 (`sync_server`): its documents in memory and each connection's sync states.
/// `access` is `none`, `read` or `write`.
#[wasm_bindgen]
pub struct SyncServer(crate::sync_server::SyncServer);

/// What a `SyncServer` call gave: `sends` as `[connection, bytes]`, `changed` documents, and `writes` as
/// `[doc, key, bytes or null to remove]`.
#[wasm_bindgen]
pub struct SyncOutcome(crate::sync_server::Outcome);

fn access(a: &str) -> crate::sync_server::Access {
    match a { "write" => crate::sync_server::Access::Write, "read" => crate::sync_server::Access::Read, _ => crate::sync_server::Access::None }
}

#[wasm_bindgen]
impl SyncServer {
    #[wasm_bindgen(constructor)]
    #[allow(clippy::new_without_default)]
    pub fn new() -> SyncServer { SyncServer(Default::default()) }
    pub fn open(&mut self, connection: u32) { self.0.open(connection) }
    pub fn close(&mut self, connection: u32) { self.0.close(connection) }
    /// The document a message is about.
    #[wasm_bindgen(js_name = documentOf)]
    pub fn document_of(bytes: &[u8]) -> Result<String, JsError> {
        crate::sync_server::SyncServer::document_of(bytes).map_err(|e| JsError::new(&e.to_string()))
    }
    pub fn needs(&self, doc: &str) -> bool { self.0.needs(doc) }
    /// A document's stored chunks: their keys, and their bytes in the same order.
    pub fn load(&mut self, doc: &str, keys: Vec<String>, chunks: js_sys::Array) {
        let chunks = chunks.iter().map(|c| js_sys::Uint8Array::new(&c).to_vec());
        self.0.load(doc, keys.into_iter().zip(chunks).collect())
    }
    pub fn put(&mut self, doc: &str, bytes: &[u8]) -> Result<SyncOutcome, JsError> {
        self.0.put(doc, bytes).map(SyncOutcome).map_err(|e| JsError::new(&e.to_string()))
    }
    pub fn save(&self, doc: &str) -> Option<Vec<u8>> { self.0.save(doc) }
    pub fn receive(&mut self, connection: u32, bytes: &[u8], access_: &str) -> Result<SyncOutcome, JsError> {
        self.0.receive(connection, bytes, access(access_)).map(SyncOutcome).map_err(|e| JsError::new(&e.to_string()))
    }
    pub fn reset(&mut self, connection: u32, doc: &str, access_: &str) -> SyncOutcome { SyncOutcome(self.0.reset(connection, doc, access(access_))) }
    pub fn remove(&mut self, doc: &str) -> SyncOutcome { SyncOutcome(self.0.remove(doc)) }
}

#[wasm_bindgen]
impl SyncOutcome {
    #[wasm_bindgen(getter)]
    pub fn sends(&self) -> js_sys::Array {
        self.0.sends.iter().map(|(c, b)| js_sys::Array::of2(&JsValue::from(*c), &js_sys::Uint8Array::from(&b[..]))).collect()
    }
    #[wasm_bindgen(getter)]
    pub fn changed(&self) -> Vec<String> { self.0.changed.clone() }
    #[wasm_bindgen(getter)]
    pub fn writes(&self) -> js_sys::Array {
        self.0.writes.iter().map(|w| js_sys::Array::of3(&JsValue::from(&w.doc), &JsValue::from(&w.key),
            &w.data.as_ref().map_or(JsValue::NULL, |d| js_sys::Uint8Array::from(&d[..]).into()))).collect()
    }
}


/// A protocol 3 message: a sync message for `doc` (with `data`), or `unavailable` (without).
#[wasm_bindgen(js_name = protocolMessage)]
pub fn protocol_message(doc: String, data: Option<Vec<u8>>) -> Vec<u8> {
    match data {
        Some(data) => crate::protocol::Message::Sync { doc, data },
        None => crate::protocol::Message::Unavailable { doc },
    }.encode()
}

/// A protocol 3 message read: `[type, doc, data or null]`.
#[wasm_bindgen(js_name = readProtocolMessage)]
pub fn read_protocol_message(bytes: &[u8]) -> Result<js_sys::Array, JsError> {
    Ok(match crate::protocol::Message::decode(bytes).map_err(|e| JsError::new(&e.to_string()))? {
        crate::protocol::Message::Sync { doc, data } => js_sys::Array::of3(&"sync".into(), &doc.into(), &js_sys::Uint8Array::from(&data[..]).into()),
        crate::protocol::Message::Unavailable { doc } => js_sys::Array::of3(&"unavailable".into(), &doc.into(), &JsValue::NULL),
    })
}
