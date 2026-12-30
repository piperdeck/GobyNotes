//! The server's side of protocol 3 (`/api/ws`), run by Goby Server through WebAssembly (`wasm::SyncServer`): its
//! documents in memory and each connection's sync states. It never reaches out: the server hands in a document's
//! stored chunks before it's used (`needs`, `load`) and the permission each message is checked against, and each call
//! gives back what to send, which documents changed and what to store (specs/old/rust-core.md, step 7.6).
//!
//! A document is stored as the apps' library stores one: `snapshot/<n>` and the `incremental/<n>` chunks written
//! after it, folded into a new snapshot every `COMPACT_AT` chunks, `n` only ever rising.

use crate::protocol::{Message, Peer, ProtocolError};
use automerge::{Automerge, ChangeHash};
use std::collections::{BTreeMap, HashMap};

const COMPACT_AT: u32 = 64;

/// What a device may do with a document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    None,
    Read,
    Write,
}

/// A chunk to store (`data`) or remove (none), by document and key (`snapshot/<n>`, `incremental/<n>`).
#[derive(Debug, Clone, PartialEq)]
pub struct Write {
    pub doc: String,
    pub key: String,
    pub data: Option<Vec<u8>>,
}

/// What a call gave: messages to send, by connection; the documents that changed; the chunks to store.
#[derive(Debug, Default)]
pub struct Outcome {
    pub sends: Vec<(u32, Vec<u8>)>,
    pub changed: Vec<String>,
    pub writes: Vec<Write>,
}

struct Held {
    doc: Automerge,
    saved: Vec<ChangeHash>,
    /// The chunks stored for it, which a new snapshot replaces.
    chunks: Vec<String>,
    next: u32,
    since: u32,
}

#[derive(Default)]
struct Connection {
    peer: Peer,
    /// The documents it's syncing, and whether only to read them.
    docs: BTreeMap<String, bool>,
}

#[derive(Default)]
pub struct SyncServer {
    docs: HashMap<String, Held>,
    connections: HashMap<u32, Connection>,
}

impl SyncServer {
    pub fn open(&mut self, connection: u32) { self.connections.insert(connection, Connection::default()); }
    pub fn close(&mut self, connection: u32) { self.connections.remove(&connection); }

    /// The document a message is about, so the server can check its permission and load it first.
    pub fn document_of(bytes: &[u8]) -> Result<String, ProtocolError> {
        Ok(match Message::decode(bytes)? { Message::Sync { doc, .. } | Message::Unavailable { doc } => doc })
    }

    /// Whether `doc` has to be loaded (`load`) before it's used.
    pub fn needs(&self, doc: &str) -> bool { !self.docs.contains_key(doc) }

    /// A document's stored chunks, by key. A chunk that won't load is left out, and left in storage.
    pub fn load(&mut self, doc: &str, chunks: Vec<(String, Vec<u8>)>) {
        let number = |k: &str| k.rsplit('/').next().and_then(|n| n.parse::<u32>().ok());
        let mut chunks: Vec<_> = chunks.into_iter().filter(|(k, _)| number(k).is_some()).collect();
        // The snapshot, then what came after it, in order.
        chunks.sort_by_key(|(k, _)| (!k.starts_with("snapshot/"), number(k)));
        let mut d = Automerge::new();
        let (mut kept, mut since) = (vec![], 0);
        for (k, bytes) in &chunks {
            match d.load_incremental(bytes) {
                Ok(_) => { kept.push(k.clone()); if k.starts_with("incremental/") { since += 1; } }
                Err(e) => eprintln!("Goby Server: {doc}'s {k} won't load: {e}"),
            }
        }
        let next = chunks.iter().filter_map(|(k, _)| number(k)).max().map_or(0, |n| n + 1);
        let saved = d.get_heads();
        self.docs.insert(doc.to_string(), Held { doc: d, saved, chunks: kept, next, since });
    }

    /// A whole document the server made (a new personal document) or migrated, stored as one snapshot.
    pub fn put(&mut self, doc: &str, bytes: &[u8]) -> Result<Outcome, ProtocolError> {
        let d = Automerge::load(bytes)?;
        self.docs.insert(doc.to_string(), Held { doc: d, saved: vec![], chunks: vec![], next: 0, since: 0 });
        let mut out = Outcome::default();
        self.store(doc, &mut out);
        Ok(out)
    }

    /// The document as one save (for export and the admin panel), if it's loaded.
    pub fn save(&self, doc: &str) -> Option<Vec<u8>> { self.docs.get(doc).map(|h| h.doc.save()) }

    /// The document itself, if it's loaded: to read, without a copy.
    pub fn document(&self, doc: &str) -> Option<&Automerge> { self.docs.get(doc).map(|h| &h.doc) }

    /// A message from a connection, checked against `access`, the device's permission for its document.
    pub fn receive(&mut self, connection: u32, bytes: &[u8], access: Access) -> Result<Outcome, ProtocolError> {
        let mut out = Outcome::default();
        let Message::Sync { doc, data } = Message::decode(bytes)? else { return Ok(out) };
        if access == Access::None || !self.docs.contains_key(&doc) {
            if let Some(c) = self.connections.get_mut(&connection) { c.peer.forget(&doc); c.docs.remove(&doc); }
            out.sends.push((connection, Message::Unavailable { doc }.encode()));
            return Ok(out);
        }
        let Some(c) = self.connections.get_mut(&connection) else { return Ok(out) };
        let read_only = *c.docs.entry(doc.clone()).or_insert(access == Access::Read);
        let held = self.docs.get_mut(&doc).expect("checked above");
        let changed = c.peer.receive(&doc, &mut held.doc, &data, read_only)?;
        if changed {
            self.store(&doc, &mut out);
            out.changed.push(doc.clone());
            self.send_all(&doc, &mut out);
        } else {
            self.send(connection, &doc, &mut out);
        }
        Ok(out)
    }

    /// The device's permission for `doc` changed (or it was taken off it): its connections start the document again,
    /// or are told it's unavailable.
    pub fn reset(&mut self, connection: u32, doc: &str, access: Access) -> Outcome {
        let mut out = Outcome::default();
        let Some(c) = self.connections.get_mut(&connection) else { return out };
        if !c.docs.contains_key(doc) { return out; }
        c.peer.forget(doc);
        c.docs.remove(doc);
        if access == Access::None || !self.docs.contains_key(doc) {
            out.sends.push((connection, Message::Unavailable { doc: doc.into() }.encode()));
        } else {
            c.docs.insert(doc.into(), access == Access::Read);
            self.send(connection, doc, &mut out);
        }
        out
    }

    /// The document is gone (its note deleted, or a person taken off it): every connection syncing it is told, and its
    /// stored chunks are listed to remove.
    pub fn remove(&mut self, doc: &str) -> Outcome {
        let mut out = Outcome::default();
        for (id, c) in self.connections.iter_mut() {
            if c.docs.remove(doc).is_some() {
                c.peer.forget(doc);
                out.sends.push((*id, Message::Unavailable { doc: doc.into() }.encode()));
            }
        }
        if let Some(h) = self.docs.remove(doc) {
            out.writes.extend(h.chunks.into_iter().map(|key| Write { doc: doc.into(), key, data: None }));
        }
        out
    }

    /// Whatever each connection syncing `doc` now needs.
    fn send_all(&mut self, doc: &str, out: &mut Outcome) {
        let ids: Vec<u32> = self.connections.iter().filter(|(_, c)| c.docs.contains_key(doc)).map(|(id, _)| *id).collect();
        for id in ids { self.send(id, doc, out); }
    }

    fn send(&mut self, connection: u32, doc: &str, out: &mut Outcome) {
        let (Some(c), Some(held)) = (self.connections.get_mut(&connection), self.docs.get(doc)) else { return };
        let read_only = c.docs.get(doc).copied().unwrap_or(false);
        if let Some(m) = c.peer.outgoing(doc, &held.doc, read_only) { out.sends.push((connection, m.encode())); }
    }

    fn store(&mut self, doc: &str, out: &mut Outcome) {
        let Some(h) = self.docs.get_mut(doc) else { return };
        let heads = h.doc.get_heads();
        if heads == h.saved { return; }
        if h.saved.is_empty() || h.since >= COMPACT_AT {
            let key = format!("snapshot/{}", h.next);
            out.writes.push(Write { doc: doc.into(), key: key.clone(), data: Some(h.doc.save()) });
            // Written before what it replaces is removed, so nothing's ever missing.
            out.writes.extend(h.chunks.drain(..).map(|key| Write { doc: doc.into(), key, data: None }));
            h.chunks.push(key);
            h.since = 0;
        } else {
            let key = format!("incremental/{}", h.next);
            out.writes.push(Write { doc: doc.into(), key: key.clone(), data: Some(h.doc.save_after(&h.saved)) });
            h.chunks.push(key);
            h.since += 1;
        }
        h.next += 1;
        h.saved = heads;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use automerge::transaction::Transactable;
    use automerge::{ActorId, ReadDoc, ROOT};

    const NOTE: &str = "2b9cJ1y5kEqJ2sKQe7gBWm3hHt4v";

    fn doc(text: &str) -> Automerge {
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

    fn value(d: &Automerge, key: &str) -> Option<String> { d.get(ROOT, key).unwrap().map(|(v, _)| v.into_string().unwrap()) }

    /// A device: its document and its side of one connection.
    struct Device { id: u32, doc: Automerge, peer: Peer }

    impl Device {
        fn new(id: u32, server: &mut SyncServer, doc: Automerge) -> Device { server.open(id); Device { id, doc, peer: Peer::default() } }
    }

    /// Storage as the server keeps it.
    #[derive(Default)]
    struct Disk(BTreeMap<(String, String), Vec<u8>>);
    impl Disk {
        fn write(&mut self, out: &Outcome) {
            for w in &out.writes {
                match &w.data { Some(d) => { self.0.insert((w.doc.clone(), w.key.clone()), d.clone()); } None => { self.0.remove(&(w.doc.clone(), w.key.clone())); } }
            }
        }
        fn chunks(&self, doc: &str) -> Vec<(String, Vec<u8>)> {
            self.0.iter().filter(|((d, _), _)| d == doc).map(|((_, k), v)| (k.clone(), v.clone())).collect()
        }
    }

    /// Runs messages between the devices and the server until there are none, as the server's socket code does.
    fn settle(server: &mut SyncServer, disk: &mut Disk, devices: &mut [&mut Device], access: impl Fn(u32) -> Access) -> Vec<String> {
        let mut changed = vec![];
        for _ in 0..50 {
            let mut inbox: Vec<(u32, Vec<u8>)> = vec![];
            for d in devices.iter_mut() {
                if let Some(m) = d.peer.outgoing(NOTE, &d.doc, false) { inbox.push((d.id, m.encode())); }
            }
            let mut replies = vec![];
            for (id, bytes) in inbox {
                if server.needs(NOTE) { server.load(NOTE, disk.chunks(NOTE)); }
                let out = server.receive(id, &bytes, access(id)).unwrap();
                disk.write(&out);
                changed.extend(out.changed);
                replies.extend(out.sends);
            }
            if replies.is_empty() { return changed; }
            for (id, bytes) in replies {
                let d = devices.iter_mut().find(|d| d.id == id).unwrap();
                match Message::decode(&bytes).unwrap() {
                    Message::Sync { doc, data } => { d.peer.receive(&doc, &mut d.doc, &data, false).unwrap(); }
                    Message::Unavailable { doc } => { d.peer.forget(&doc); }
                }
            }
        }
        panic!("never settled");
    }

    #[test]
    fn devices_sync_through_the_server_and_it_keeps_what_they_sent() {
        let (mut server, mut disk) = (SyncServer::default(), Disk::default());
        disk.write(&server.put(NOTE, &doc("one").save()).unwrap());
        let mut a = Device::new(1, &mut server, Automerge::new());
        let mut b = Device::new(2, &mut server, Automerge::new());
        settle(&mut server, &mut disk, &mut [&mut a, &mut b], |_| Access::Write);
        assert_eq!(value(&a.doc, "text").as_deref(), Some("one"));
        put(&mut a.doc, "color", "mint");
        let changed = settle(&mut server, &mut disk, &mut [&mut a, &mut b], |_| Access::Write);
        assert_eq!(value(&b.doc, "color").as_deref(), Some("mint"), "pushed to the other connection");
        assert_eq!(changed, vec![NOTE.to_string()]);
        // A server started again reads the document back from what it stored.
        let mut again = SyncServer::default();
        again.load(NOTE, disk.chunks(NOTE));
        assert_eq!(value(&Automerge::load(&again.save(NOTE).unwrap()).unwrap(), "color").as_deref(), Some("mint"));
    }

    #[test]
    fn a_viewer_gets_changes_and_its_own_are_not_taken() {
        let (mut server, mut disk) = (SyncServer::default(), Disk::default());
        disk.write(&server.put(NOTE, &doc("one").save()).unwrap());
        let mut owner = Device::new(1, &mut server, Automerge::new());
        let mut viewer = Device::new(2, &mut server, Automerge::new());
        let access = |id: u32| if id == 2 { Access::Read } else { Access::Write };
        settle(&mut server, &mut disk, &mut [&mut owner, &mut viewer], access);
        put(&mut viewer.doc, "text", "mine");
        put(&mut owner.doc, "color", "mint");
        settle(&mut server, &mut disk, &mut [&mut owner, &mut viewer], access);
        assert_eq!(value(&owner.doc, "text").as_deref(), Some("one"));
        assert_eq!(value(&viewer.doc, "color").as_deref(), Some("mint"));
    }

    #[test]
    fn a_document_nobody_may_have_is_unavailable() {
        let (mut server, mut disk) = (SyncServer::default(), Disk::default());
        disk.write(&server.put(NOTE, &doc("one").save()).unwrap());
        let mut a = Device::new(1, &mut server, Automerge::new());
        let m = a.peer.outgoing(NOTE, &a.doc, false).unwrap().encode();
        let out = server.receive(1, &m, Access::None).unwrap();
        assert_eq!(out.sends, vec![(1, Message::Unavailable { doc: NOTE.into() }.encode())]);
        assert!(out.changed.is_empty() && out.writes.is_empty());
        a.peer.forget(NOTE);
        // And once it's deleted, a device syncing it is told.
        settle(&mut server, &mut disk, &mut [&mut a], |_| Access::Write);
        let out = server.remove(NOTE);
        assert_eq!(out.sends, vec![(1, Message::Unavailable { doc: NOTE.into() }.encode())]);
        disk.write(&out);
        assert!(disk.chunks(NOTE).is_empty());
    }

    #[test]
    fn many_changes_are_folded_into_a_snapshot() {
        let (mut server, mut disk) = (SyncServer::default(), Disk::default());
        disk.write(&server.put(NOTE, &doc("one").save()).unwrap());
        let mut a = Device::new(1, &mut server, Automerge::new());
        for i in 0..(COMPACT_AT + 3) {
            put(&mut a.doc, "n", &i.to_string());
            settle(&mut server, &mut disk, &mut [&mut a], |_| Access::Write);
        }
        let keys: Vec<String> = disk.chunks(NOTE).into_iter().map(|(k, _)| k).collect();
        assert_eq!(keys.iter().filter(|k| k.starts_with("snapshot/")).count(), 1, "{keys:?}");
        assert!(keys.len() < 10, "{keys:?}");
        let mut again = SyncServer::default();
        again.load(NOTE, disk.chunks(NOTE));
        assert_eq!(value(&Automerge::load(&again.save(NOTE).unwrap()).unwrap(), "n"), Some((COMPACT_AT + 2).to_string()));
    }
}
