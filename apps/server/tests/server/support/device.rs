use super::{Account, Server, until};
use automerge::transaction::{Transactable, Transaction};
use automerge::{Automerge, ObjId, ReadDoc, ROOT, Value};
use futures::{SinkExt, StreamExt};
use goby_core::protocol::{Message, Peer};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message as Frame;

/// A device on `/api/ws`, with the documents it syncs: what a connection does in an app, without the app.
pub struct Device {
    state: Arc<Mutex<State>>,
    url: String,
}

#[derive(Default)]
struct State {
    documents: HashMap<String, Automerge>,
    peer: Peer,
    /// Documents the server said this device may not have.
    refused: HashSet<String>,
    out: Option<mpsc::UnboundedSender<Frame>>,
    closed: Option<u16>,
}

impl State {
    fn say(&mut self, id: &str) {
        let (Some(out), Some(document)) = (&self.out, self.documents.get(id)) else { return };
        if let Some(m) = self.peer.outgoing(id, document, false) { let _ = out.send(Frame::binary(m.encode())); }
    }

    fn hear(&mut self, bytes: &[u8]) {
        match Message::decode(bytes).expect("the server speaks the protocol") {
            Message::Sync { doc, data } => {
                let Some(document) = self.documents.get_mut(&doc) else { return };
                self.peer.receive(&doc, document, &data, false).expect("the server's changes apply");
                self.say(&doc);
            }
            Message::Unavailable { doc } => {
                self.peer.forget(&doc);
                self.documents.remove(&doc);
                self.refused.insert(doc);
            }
        }
    }
}

impl Device {
    pub async fn open(server: &Server, account: &Account) -> Device {
        let device = Device { state: Arc::default(), url: server.socket_url(&format!("/api/ws?token={}", account.token)) };
        device.connect().await;
        device
    }

    /// Connects, starting every document again, as the apps do.
    pub async fn connect(&self) {
        let (socket, _) = tokio_tungstenite::connect_async(&self.url).await.expect("the socket opens");
        let (mut sink, mut stream) = socket.split();
        let (out, mut outgoing) = mpsc::unbounded_channel::<Frame>();
        {
            let mut state = self.state();
            (state.out, state.peer, state.closed) = (Some(out), Peer::default(), None);
            for id in state.documents.keys().cloned().collect::<Vec<_>>() { state.say(&id); }
        }
        let state = self.state.clone();
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    frame = outgoing.recv() => match frame {
                        Some(frame) => if sink.send(frame).await.is_err() { return },
                        // Cut: gone without a goodbye.
                        None => return,
                    },
                    frame = stream.next() => match frame {
                        Some(Ok(Frame::Binary(bytes))) => state.lock().unwrap().hear(&bytes),
                        Some(Ok(Frame::Close(frame))) => state.lock().unwrap().closed = Some(frame.map_or(1005, |f| f.code.into())),
                        Some(Ok(_)) => {}
                        _ => return,
                    },
                }
            }
        });
    }

    /// The connection dies.
    pub fn cut(&self) { self.state().out = None; }

    fn state(&self) -> MutexGuard<'_, State> { self.state.lock().unwrap() }

    pub fn send(&self, frame: Frame) { self.state().out.as_ref().unwrap().send(frame).unwrap(); }

    pub async fn closed(&self) -> u16 {
        until("the socket to close", async || self.state().closed.is_some()).await;
        self.state().closed.unwrap()
    }

    /// Syncs a document this device has.
    pub fn put(&self, id: &str, document: Automerge) {
        let mut state = self.state();
        state.documents.insert(id.into(), document);
        state.say(id);
    }

    /// Asks for a document: whether it came, or was refused.
    pub async fn fetch(&self, id: &str) -> bool {
        if !self.state().documents.contains_key(id) { self.put(id, Automerge::new()); }
        until("the document, or a refusal", async || self.state().refused.contains(id) || self.has(id)).await;
        self.state().refused.remove(id);
        self.has(id)
    }

    /// Whether it has anything of a document.
    pub fn has(&self, id: &str) -> bool { self.state().documents.get(id).is_some_and(|d| !d.get_heads().is_empty()) }

    pub fn read<R>(&self, id: &str, read: impl FnOnce(&Automerge) -> R) -> R { read(&self.state().documents[id]) }

    /// Makes a change, which goes up.
    pub fn change(&self, id: &str, change: impl FnOnce(&mut Transaction)) {
        let mut state = self.state();
        let mut tx = state.documents.get_mut(id).unwrap().transaction();
        change(&mut tx);
        tx.commit();
        state.say(id);
    }

    /// Types at the start of a note, or at its end. (A note's text starts with its first line's block.)
    pub fn type_at_start(&self, id: &str, text: &str) {
        self.change(id, |tx| { let t = object(tx, &ROOT, "text"); tx.splice_text(&t, 1, 0, text).unwrap() });
    }
    pub fn type_at_end(&self, id: &str, text: &str) {
        self.change(id, |tx| { let t = object(tx, &ROOT, "text"); let end = tx.length(&t); tx.splice_text(&t, end, 0, text).unwrap() });
    }

    pub fn text(&self, id: &str) -> String {
        self.state().documents.get(id).and_then(|d| goby_core::sync::document_text(d).ok()).unwrap_or_default()
    }
}

/// An object in a document's map.
pub fn object<D: ReadDoc>(document: &D, map: &ObjId, key: &str) -> ObjId {
    match document.get(map, key).unwrap() { Some((Value::Object(_), id)) => id, other => panic!("{key} is {other:?}") }
}

/// What the server has of a document, as a new connection of someone who can see it is given it; none if it's refused.
pub async fn on_server(server: &Server, account: &Account, id: &str) -> Option<Automerge> {
    let device = Device::open(server, account).await;
    device.fetch(id).await.then(|| device.read(id, |d| d.clone()))
}
