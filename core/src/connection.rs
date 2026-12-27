//! The engine's side of `/api/ws`, protocol 3 (format/SyncFormat.md): the documents it syncs, held as replicas in
//! memory, and one connection at a time, reconnecting when it drops. Each connection starts every document again
//! (`protocol::Peer`), since messages sent into a connection that died may never have arrived.
//!
//! The engine reaches a replica through a `DocHandle`: `with_document` reads or changes it (what changed goes up),
//! and `changes` says when changes from elsewhere arrive.
//!
//! Locks: each replica has its own (with its sync state), so the engine can read one while it has another (adopting a
//! personal document reads the shared one). The connection's lock is never held while a replica's is taken.

use crate::protocol::{Message, Peer};
use automerge::Automerge;
use futures::channel::{mpsc, oneshot};
use futures::{SinkExt, StreamExt};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio_tungstenite::tungstenite::Message as WsMessage;

#[derive(Default)]
struct Replica {
    doc: Automerge,
    /// Its sync state on the current connection.
    peer: Peer,
}

type Shared = Arc<Mutex<Replica>>;

#[derive(Default)]
struct State {
    replicas: HashMap<String, Shared>,
    /// Where the current connection's messages go; none while disconnected.
    out: Option<mpsc::UnboundedSender<Vec<u8>>>,
    /// Who's waiting for a document to arrive from the server (`fetch`): told it came, or that it didn't.
    waiting: HashMap<String, Vec<oneshot::Sender<bool>>>,
    /// Who's told of changes from elsewhere, by document.
    watchers: HashMap<String, Vec<mpsc::UnboundedSender<()>>>,
    stopped: bool,
}

#[derive(Clone, Default)]
pub struct Connection(Arc<Mutex<State>>);

/// One document's replica.
#[derive(Clone)]
pub struct DocHandle {
    connection: Connection,
    doc: String,
}

impl DocHandle {
    /// `f` on the replica; whatever it changed goes up.
    pub fn with_document<R>(&self, f: impl FnOnce(&mut Automerge) -> R) -> R {
        let (replica, out) = self.connection.replica(&self.doc);
        let mut r = replica.lock().unwrap();
        let before = r.doc.get_heads();
        let result = f(&mut r.doc);
        if r.doc.get_heads() != before { send(&self.doc, &mut r, out.as_ref()); }
        result
    }

    /// A tick each time changes from elsewhere arrive.
    pub fn changes(&self) -> mpsc::UnboundedReceiver<()> {
        let (tx, rx) = mpsc::unbounded();
        self.connection.0.lock().unwrap().watchers.entry(self.doc.clone()).or_default().push(tx);
        rx
    }
}

/// The replica's next message for the server, if it has one to say and there's a connection.
fn send(doc: &str, r: &mut Replica, out: Option<&mpsc::UnboundedSender<Vec<u8>>>) {
    let Some(out) = out else { return };
    if let Some(m) = r.peer.outgoing(doc, &r.doc, false) { let _ = out.unbounded_send(m.encode()); }
}

impl Connection {
    /// The replica of `doc` (made empty if there's none), and the current connection.
    fn replica(&self, doc: &str) -> (Shared, Option<mpsc::UnboundedSender<Vec<u8>>>) {
        let mut s = self.0.lock().unwrap();
        (s.replicas.entry(doc.to_string()).or_default().clone(), s.out.clone())
    }

    /// The replica of `doc`, starting as `document` (the library's) if there's none yet, synced from now on.
    pub fn hold(&self, doc: &str, document: Automerge) -> DocHandle {
        let (replica, out) = {
            let mut s = self.0.lock().unwrap();
            let fresh = !s.replicas.contains_key(doc);
            if fresh { s.replicas.insert(doc.to_string(), Arc::new(Mutex::new(Replica { doc: document, peer: Peer::default() }))); }
            (fresh.then(|| s.replicas[doc].clone()), s.out.clone())
        };
        if let Some(r) = replica { send(doc, &mut r.lock().unwrap(), out.as_ref()); }
        DocHandle { connection: self.clone(), doc: doc.to_string() }
    }

    /// The replica of `doc`, if there is one.
    pub fn get(&self, doc: &str) -> Option<DocHandle> {
        self.0.lock().unwrap().replicas.contains_key(doc).then(|| DocHandle { connection: self.clone(), doc: doc.to_string() })
    }

    /// `doc` from the server: none if it's unavailable or empty there, there's no connection, or it doesn't come in time.
    pub async fn fetch(&self, doc: &str) -> Option<DocHandle> {
        let handle = DocHandle { connection: self.clone(), doc: doc.to_string() };
        let (replica, out, rx) = {
            let mut s = self.0.lock().unwrap();
            let out = s.out.clone()?;
            let replica = s.replicas.entry(doc.to_string()).or_default().clone();
            let (tx, rx) = oneshot::channel();
            s.waiting.entry(doc.to_string()).or_default().push(tx);
            (replica, out, rx)
        };
        let has = {
            let mut r = replica.lock().unwrap();
            let has = !r.doc.get_heads().is_empty();
            if !has { send(doc, &mut r, Some(&out)); }
            has
        };
        if has {
            self.0.lock().unwrap().waiting.remove(doc);
            return Some(handle);
        }
        if let Ok(Ok(true)) = tokio::time::timeout(Duration::from_secs(60), rx).await { return Some(handle); }
        // Nothing arrived: no empty replica left behind to be taken for the document.
        let replica = self.0.lock().unwrap().replicas.get(doc).cloned();
        if replica.is_some_and(|r| r.lock().unwrap().doc.get_heads().is_empty()) { self.0.lock().unwrap().replicas.remove(doc); }
        None
    }

    /// Stops syncing `doc` and forgets it.
    pub fn remove(&self, doc: &str) {
        let mut s = self.0.lock().unwrap();
        s.replicas.remove(doc);
        s.watchers.remove(doc);
    }

    /// Every replica forgotten (signing out).
    pub fn clear(&self) {
        let mut s = self.0.lock().unwrap();
        s.replicas.clear();
        s.watchers.clear();
    }

    /// The connection closes and stays closed.
    pub fn stop(&self) {
        let mut s = self.0.lock().unwrap();
        s.stopped = true;
        s.out = None;
    }

    /// Connects to `url`, reconnecting with backoff while not stopped. `up` is told each time it connects (true) and
    /// drops (false).
    pub fn run(&self, url: String, up: mpsc::UnboundedSender<bool>) {
        let this = self.clone();
        tokio::spawn(async move {
            let mut wait = Duration::from_millis(500);
            loop {
                if this.0.lock().unwrap().stopped { return; }
                match crate::live::connect(&url).await {
                    Ok((ws, _)) => {
                        wait = Duration::from_millis(500);
                        let (mut sink, mut stream) = ws.split();
                        let (tx, mut rx) = mpsc::unbounded::<Vec<u8>>();
                        let replicas: Vec<(String, Shared)> = {
                            let mut s = this.0.lock().unwrap();
                            if s.stopped { return; }
                            s.out = Some(tx.clone());
                            s.replicas.iter().map(|(d, r)| (d.clone(), r.clone())).collect()
                        };
                        // Every document starts again on the new connection.
                        for (doc, r) in replicas {
                            let mut r = r.lock().unwrap();
                            r.peer = Peer::default();
                            send(&doc, &mut r, Some(&tx));
                        }
                        drop(tx);
                        if up.unbounded_send(true).is_err() { return; }
                        let writer = async { while let Some(b) = rx.next().await { if sink.send(WsMessage::Binary(b.into())).await.is_err() { break; } } };
                        let reader = async {
                            while let Some(Ok(m)) = stream.next().await {
                                if let WsMessage::Binary(b) = m { this.receive(&b); }
                            }
                        };
                        tokio::select! { _ = writer => {}, _ = reader => {} }
                        this.0.lock().unwrap().out = None;
                        if up.unbounded_send(false).is_err() { return; }
                    }
                    Err(e) => {
                        eprintln!("Goby: /api/ws didn't connect: {e}");
                        // Signed out: what's told goes to sync, which asks the API, hears so, and stops.
                        if matches!(&e, tokio_tungstenite::tungstenite::Error::Http(r) if r.status() == 401) && up.unbounded_send(true).is_err() { return; }
                    }
                }
                tokio::time::sleep(wait).await;
                wait = (wait * 2).min(Duration::from_secs(30));
            }
        });
    }

    fn receive(&self, bytes: &[u8]) {
        match Message::decode(bytes) {
            Ok(Message::Sync { doc, data }) => {
                let (replica, out) = { let s = self.0.lock().unwrap(); (s.replicas.get(&doc).cloned(), s.out.clone()) };
                let Some(replica) = replica else { return };
                let (changed, arrived, settled) = {
                    let mut guard = replica.lock().unwrap();
                    let r = &mut *guard;
                    let changed = match r.peer.receive(&doc, &mut r.doc, &data, false) {
                        Ok(c) => c,
                        Err(e) => return eprintln!("Goby: a sync message for {doc} didn't apply: {e}"),
                    };
                    let reply = r.peer.outgoing(&doc, &r.doc, false);
                    let settled = reply.is_none();
                    if let (Some(out), Some(m)) = (out.as_ref(), reply) { let _ = out.unbounded_send(m.encode()); }
                    (changed, !r.doc.get_heads().is_empty(), settled)
                };
                let mut s = self.0.lock().unwrap();
                if changed { s.watchers.entry(doc.clone()).or_default().retain(|w| w.unbounded_send(()).is_ok()); }
                // Arrived, or the two sides agree and there's nothing: the server has nothing for it yet (a note another
                // device has registered and not yet sent).
                if arrived || settled { for w in s.waiting.remove(&doc).unwrap_or_default() { let _ = w.send(arrived); } }
            }
            Ok(Message::Unavailable { doc }) => {
                let (replica, waiting) = { let mut s = self.0.lock().unwrap(); (s.replicas.get(&doc).cloned(), s.waiting.remove(&doc)) };
                if let Some(r) = replica { r.lock().unwrap().peer.forget(&doc); }
                for w in waiting.unwrap_or_default() { let _ = w.send(false); }
            }
            Err(e) => eprintln!("Goby: not a protocol 3 message: {e}"),
        }
    }
}
