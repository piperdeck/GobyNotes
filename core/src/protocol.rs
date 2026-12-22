//! Protocol 3's documents (`/api/ws`, format/SyncFormat.md): Automerge's own sync messages, one exchange per
//! document, each WebSocket message a CBOR map. No sockets or threads here, so the server runs the same code through
//! WebAssembly as the apps do natively (specs/initiatives/rust-core.md, "Step 7.6: the plan").

use automerge::Automerge;
use automerge::sync::{self, SyncDoc};
use std::collections::HashMap;

#[derive(Debug, thiserror::Error)]
pub enum ProtocolError {
    #[error("not a protocol 3 message: {0}")]
    Message(String),
    #[error("not a sync message: {0}")]
    Sync(String),
    #[error("the changes don't apply: {0}")]
    Apply(#[from] automerge::AutomergeError),
}

/// One WebSocket message.
#[derive(Debug, Clone, PartialEq)]
pub enum Message {
    /// An Automerge sync message for the document `doc`, either way.
    Sync { doc: String, data: Vec<u8> },
    /// From the server: there's no such document, or this device may not have it.
    Unavailable { doc: String },
}

impl Message {
    pub fn encode(&self) -> Vec<u8> {
        let mut e = minicbor::Encoder::new(Vec::new());
        // Writing into a Vec can't fail.
        let _ = match self {
            Message::Sync { doc, data } => e.map(3).and_then(|e| e.str("type")?.str("sync")?.str("doc")?.str(doc)?.str("data")?.bytes(data)).map(|_| ()),
            Message::Unavailable { doc } => e.map(2).and_then(|e| e.str("type")?.str("unavailable")?.str("doc")?.str(doc)).map(|_| ()),
        };
        e.into_writer()
    }

    /// Keys this version doesn't know are skipped, so later versions can add some.
    pub fn decode(bytes: &[u8]) -> Result<Message, ProtocolError> {
        let bad = |e: minicbor::decode::Error| ProtocolError::Message(e.to_string());
        let mut d = minicbor::Decoder::new(bytes);
        let n = d.map().map_err(bad)?.ok_or_else(|| ProtocolError::Message("a map of unknown length".into()))?;
        let (mut kind, mut doc, mut data) = (None, None, None);
        for _ in 0..n {
            match d.str().map_err(bad)? {
                "type" => kind = Some(d.str().map_err(bad)?.to_string()),
                "doc" => doc = Some(d.str().map_err(bad)?.to_string()),
                "data" => data = Some(d.bytes().map_err(bad)?.to_vec()),
                _ => d.skip().map_err(bad)?,
            }
        }
        let doc = doc.ok_or_else(|| ProtocolError::Message("no doc".into()))?;
        match kind.as_deref() {
            Some("sync") => Ok(Message::Sync { doc, data: data.ok_or_else(|| ProtocolError::Message("no data".into()))? }),
            Some("unavailable") => Ok(Message::Unavailable { doc }),
            other => Err(ProtocolError::Message(format!("type {other:?}"))),
        }
    }
}

/// One connection's side of the exchange: a sync state for each document it's syncing. A new connection is a new
/// `Peer`: nothing is kept from one that dropped, whose messages may never have arrived.
#[derive(Default)]
pub struct Peer {
    states: HashMap<String, sync::State>,
}

impl Peer {
    /// Takes in a sync message for `doc`, into `document`. True when the document changed. `read_only` (the server's
    /// side of a viewer's shared document) takes none of the other side's changes, and tells it so, so it stops
    /// sending them; it's fixed when the document is first synced on this connection (`forget` to change it).
    pub fn receive(&mut self, doc: &str, document: &mut Automerge, data: &[u8], read_only: bool) -> Result<bool, ProtocolError> {
        let message = sync::Message::decode(data).map_err(|e| ProtocolError::Sync(e.to_string()))?;
        let before = document.get_heads();
        document.receive_sync_message(self.state(doc, read_only), message)?;
        Ok(document.get_heads() != before)
    }

    /// The next message for `doc`, if `document` has anything to say: what the other side needs, or (the first
    /// time) its heads, so a document is synced from the first call. `read_only` as for `receive`.
    pub fn outgoing(&mut self, doc: &str, document: &Automerge, read_only: bool) -> Option<Message> {
        document.generate_sync_message(self.state(doc, read_only)).map(|m| Message::Sync { doc: doc.to_string(), data: m.encode() })
    }

    fn state(&mut self, doc: &str, read_only: bool) -> &mut sync::State {
        self.states.entry(doc.to_string()).or_insert_with(|| if read_only { sync::State::new_read_only() } else { sync::State::new() })
    }

    /// Whether this connection is syncing `doc` (it's sent or been sent a message for it).
    pub fn has(&self, doc: &str) -> bool { self.states.contains_key(doc) }

    /// Stops syncing `doc` (it's gone, or this device may no longer have it).
    pub fn forget(&mut self, doc: &str) { self.states.remove(doc); }
}

#[cfg(test)]
mod tests {
    use super::*;
    use automerge::transaction::Transactable;
    use automerge::{ActorId, ReadDoc, ROOT};

    const DOC: &str = "2b9cJ1y5kEqJ2sKQe7gBWm3hHt4v";

    fn with(text: &str) -> Automerge {
        let mut d = Automerge::new();
        d.set_actor(ActorId::random());
        let mut tx = d.transaction();
        tx.put(ROOT, "text", text).unwrap();
        tx.commit();
        d
    }

    fn put(d: &mut Automerge, key: &str, value: &str) {
        let mut tx = d.transaction();
        tx.put(ROOT, key, value).unwrap();
        tx.commit();
    }

    fn value(d: &Automerge, key: &str) -> Option<String> {
        d.get(ROOT, key).unwrap().map(|(v, _)| v.into_string().unwrap())
    }

    /// Passes messages both ways, through encoding, until neither side has anything to say. With `b_reads_only`, `a`
    /// takes nothing from `b`, as the server does from a viewer.
    fn sync(a: &mut Automerge, pa: &mut Peer, b: &mut Automerge, pb: &mut Peer, b_reads_only: bool) {
        for _ in 0..20 {
            let mut quiet = true;
            if let Some(m) = pa.outgoing(DOC, a, b_reads_only) {
                quiet = false;
                let Message::Sync { doc, data } = Message::decode(&m.encode()).unwrap() else { panic!() };
                pb.receive(&doc, b, &data, false).unwrap();
            }
            if let Some(m) = pb.outgoing(DOC, b, false) {
                quiet = false;
                let Message::Sync { doc, data } = Message::decode(&m.encode()).unwrap() else { panic!() };
                pa.receive(&doc, a, &data, b_reads_only).unwrap();
            }
            if quiet { return; }
        }
        panic!("never settled");
    }

    #[test]
    fn messages_survive_encoding_and_skip_unknown_keys() {
        for m in [Message::Sync { doc: DOC.into(), data: vec![1, 2, 3] }, Message::Unavailable { doc: DOC.into() }] {
            assert_eq!(Message::decode(&m.encode()).unwrap(), m);
        }
        let mut e = minicbor::Encoder::new(Vec::new());
        e.map(4).unwrap().str("later").unwrap().u32(7).unwrap().str("type").unwrap().str("unavailable").unwrap()
            .str("doc").unwrap().str(DOC).unwrap().str("also").unwrap().array(0).unwrap();
        assert_eq!(Message::decode(&e.into_writer()).unwrap(), Message::Unavailable { doc: DOC.into() });
        assert!(Message::decode(b"nonsense").is_err());
    }

    #[test]
    fn two_peers_end_up_with_each_others_changes() {
        let (mut a, mut b) = (with("one"), Automerge::new());
        let (mut pa, mut pb) = (Peer::default(), Peer::default());
        sync(&mut a, &mut pa, &mut b, &mut pb, false);
        assert_eq!(value(&b, "text").as_deref(), Some("one"));
        put(&mut b, "color", "mint");
        put(&mut a, "size", "big");
        sync(&mut a, &mut pa, &mut b, &mut pb, false);
        assert_eq!(a.get_heads(), b.get_heads());
        assert_eq!((value(&a, "color"), value(&b, "size")), (Some("mint".into()), Some("big".into())));
        assert!(pa.has(DOC) && !pa.has("other"));
    }

    #[test]
    fn a_read_only_peers_changes_are_dropped_and_it_still_gets_others() {
        let (mut server, mut viewer) = (with("one"), Automerge::new());
        let (mut ps, mut pv) = (Peer::default(), Peer::default());
        sync(&mut server, &mut ps, &mut viewer, &mut pv, true);
        put(&mut viewer, "text", "mine");
        put(&mut server, "color", "mint");
        sync(&mut server, &mut ps, &mut viewer, &mut pv, true);
        assert_eq!(value(&server, "text").as_deref(), Some("one"), "the viewer's change is dropped");
        assert_eq!(value(&viewer, "color").as_deref(), Some("mint"), "and it still gets the server's");
    }

    #[test]
    fn a_fresh_connection_sends_again_what_a_dropped_one_lost() {
        let (mut a, mut b) = (with("one"), Automerge::new());
        let (mut pa, mut pb) = (Peer::default(), Peer::default());
        sync(&mut a, &mut pa, &mut b, &mut pb, false);
        // Sent into a connection that died: `a`'s state counts it as sent, `b` never got it.
        put(&mut a, "color", "mint");
        let _lost = pa.outgoing(DOC, &a, false);
        let (mut pa, mut pb) = (Peer::default(), Peer::default());
        sync(&mut a, &mut pa, &mut b, &mut pb, false);
        assert_eq!(value(&b, "color").as_deref(), Some("mint"));
    }
}
