//! `/api/ws`: the core's side of the protocol (`goby_core::sync_server`, format/SyncFormat.md) joined to storage and
//! to the connections. Each connection starts fresh: the core keeps sync states only while it's open.
//!
//! A document's changes are stored before anyone's told of them. If they can't be, or a document makes Automerge
//! panic, what's in memory may not be what's stored: the document is dropped from memory, to be read again from
//! storage, and whoever was syncing it is disconnected, to start it again when they come back.
//!
//! shortcut: memory grows with the documents used since the server started; fine for a household's notes, look again
//! if a server holds many thousands.

use crate::documents;
use crate::sockets::Outbox;
use crate::store::{Device, Role, Store};
use automerge::Automerge;
use goby_core::protocol::ProtocolError;
use goby_core::sync_server::{Access, Outcome, SyncServer};
use rusqlite::Result;
use std::collections::{BTreeSet, HashMap};
use std::panic::{AssertUnwindSafe, catch_unwind};

#[derive(Default)]
pub struct Sync {
    core: SyncServer,
    connections: HashMap<u32, Connection>,
    count: u32,
}

struct Connection {
    user: i64,
    device: String,
    outbox: Outbox,
}

/// Why something didn't happen to a document.
enum Failure {
    /// The message made no sense. The document is as it was.
    Message(ProtocolError),
    /// Storage failed, or Automerge panicked. The document may be in any state.
    Broken(String),
}

impl From<rusqlite::Error> for Failure {
    fn from(e: rusqlite::Error) -> Failure { Failure::Broken(e.to_string()) }
}

impl Sync {
    pub fn open(&mut self, device: &Device, outbox: Outbox) -> u32 {
        self.count += 1;
        self.core.open(self.count);
        self.connections.insert(self.count, Connection { user: device.user_id, device: device.id.clone(), outbox });
        self.count
    }

    pub fn close(&mut self, connection: u32) {
        self.connections.remove(&connection);
        self.core.close(connection);
    }

    /// Closes every connection of a device's that's been signed out.
    pub fn disconnect(&mut self, device: &str) {
        let theirs: Vec<u32> = self.connections.iter().filter(|(_, c)| c.device == device).map(|(id, _)| *id).collect();
        for id in theirs { self.hang_up(id, 4001, "signed out"); }
    }

    pub fn disconnect_all(&mut self) {
        for id in self.connections.keys().copied().collect::<Vec<_>>() { self.close(id); }
    }

    fn hang_up(&mut self, connection: u32, code: u16, reason: &'static str) {
        if let Some(c) = self.connections.get(&connection) { c.outbox.close(code, reason); }
        self.close(connection);
    }

    /// A message from a connection. Gives the document it changed, if it did.
    pub fn receive(&mut self, store: &Store, connection: u32, bytes: &[u8]) -> Option<String> {
        let user = self.connections.get(&connection)?.user;
        let Ok(doc) = SyncServer::document_of(bytes) else {
            self.hang_up(connection, 4400, "not a sync message");
            return None;
        };
        let changed = self.attempt(&doc, Some(connection), |sync| {
            let access = access(store, user, &doc)?;
            // With nothing in it yet, if it's a new note's first upload.
            if access != Access::None { sync.load(store, &doc)?; }
            let out = sync.core.receive(connection, bytes, access).map_err(Failure::Message)?;
            let changed = !out.changed.is_empty();
            sync.apply(store, out)?;
            Ok(changed)
        });
        (changed == Some(true)).then_some(doc)
    }

    /// Does something with a document, and puts things right if it breaks (see the top of this file).
    fn attempt<T>(&mut self, doc: &str, connection: Option<u32>, work: impl FnOnce(&mut Sync) -> Result<T, Failure>) -> Option<T> {
        // Unwind safe: whatever a panic leaves half done is dropped below.
        let done = catch_unwind(AssertUnwindSafe(|| work(self))).unwrap_or_else(|_| Err(Failure::Broken("Automerge panicked".into())));
        match done {
            Ok(done) => Some(done),
            Err(Failure::Message(e)) => { eprintln!("A sync message for {doc} didn't apply: {e}"); None }
            Err(Failure::Broken(e)) => {
                eprintln!("Reading {doc} again from storage: {e}");
                // Its writes aren't made: the document isn't going. Its messages say who was syncing it.
                let syncing: BTreeSet<u32> = self.core.remove(doc).sends.into_iter().map(|(id, _)| id).chain(connection).collect();
                for id in syncing { self.hang_up(id, 1011, "try again"); }
                None
            }
        }
    }

    /// Makes sure the core holds a document.
    fn load(&mut self, store: &Store, doc: &str) -> Result<()> {
        if self.core.needs(doc) { self.core.load(doc, documents::chunks(&store.db, doc)?); }
        Ok(())
    }

    /// Stores what a call to the core gave, and only then sends what it gave.
    fn apply(&self, store: &Store, out: Outcome) -> Result<()> {
        if !out.writes.is_empty() { store.all_or_nothing(|| documents::write(&store.db, &out.writes))?; }
        for (id, bytes) in out.sends {
            if let Some(c) = self.connections.get(&id) { c.outbox.send(bytes); }
        }
        Ok(())
    }

    /// Stores a whole document the server made.
    pub fn put(&mut self, store: &Store, doc: &str, bytes: &[u8]) -> Result<()> {
        let out = self.core.put(doc, bytes).expect("the server's own documents load");
        self.apply(store, out).inspect_err(|_| { self.core.remove(doc); })
    }

    /// A document goes, for good: devices syncing it are told.
    pub fn delete(&mut self, store: &Store, doc: &str) -> Result<()> {
        documents::remove(&store.db, doc)?;
        let mut out = self.core.remove(doc);
        out.writes.clear();
        self.apply(store, out)
    }

    /// Who may have a document changed: each connection syncing it starts it again, with what its user may now do.
    pub fn recheck(&mut self, store: &Store, doc: &str) {
        for (id, user) in self.connections.iter().map(|(id, c)| (*id, c.user)).collect::<Vec<_>>() {
            self.attempt(doc, Some(id), |sync| {
                let out = sync.core.reset(id, doc, access(store, user, doc)?);
                Ok(sync.apply(store, out)?)
            });
        }
    }

    /// Reads a document, from memory or storage: none if there isn't one, or it can't be read.
    pub fn read<T>(&mut self, store: &Store, doc: &str, read: impl FnOnce(&Automerge) -> Option<T>) -> Result<Option<T>> {
        if self.core.needs(doc) {
            let chunks = documents::chunks(&store.db, doc)?;
            if chunks.is_empty() { return Ok(None); }
            self.core.load(doc, chunks);
        }
        let document = self.core.document(doc);
        Ok(catch_unwind(AssertUnwindSafe(|| document.and_then(read))).ok().flatten())
    }
}

/// What someone may do with a document: a note's shared one, or one of their personal ones.
fn access(store: &Store, user: i64, doc: &str) -> Result<Access> {
    if let Some(note) = store.note_of_document(doc)? {
        return Ok(match store.member(&note.id, user)?.map(|m| m.role) {
            None => Access::None,
            Some(Role::Viewer) => Access::Read,
            Some(Role::Owner | Role::Editor) => Access::Write,
        });
    }
    let own = store.member_with_personal(doc)?.is_some_and(|m| m.user_id == user);
    Ok(if own { Access::Write } else { Access::None })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sockets::Frame;
    use crate::store::{NewDevice, NewUser};
    use automerge::transaction::Transactable;
    use automerge::{ROOT, ReadDoc};
    use goby_core::protocol::{Message, Peer};
    use tokio::sync::mpsc::UnboundedReceiver;

    const NOTE: &str = "11111111-1111-4111-8111-111111111111";

    /// A store with one user, on one device, with one note: its document's ID.
    fn store(dir: &std::path::Path) -> (Store, Device, String) {
        let store = Store { db: crate::db::open(dir).unwrap() };
        let user = store.create_user(&NewUser { username: "ann", display_name: "Ann", password_hash: "", admin: false, must_change_password: false }).unwrap();
        let (_, device) = store.create_device(user, &NewDevice { name: "Mac".into(), platform: "macOS".into(), app_version: None, protocol: None }).unwrap();
        store.create_note(NOTE, user, "personal").unwrap();
        let doc = store.note(NOTE).unwrap().unwrap().document;
        (store, device, doc)
    }

    fn write(document: &mut Automerge, key: &str) {
        let mut tx = document.transaction();
        tx.put(ROOT, key, true).unwrap();
        tx.commit();
    }

    /// Syncs a device's copy until neither side has more to say, or it's cut off (false).
    fn settle(sync: &mut Sync, store: &Store, id: u32, heard: &mut UnboundedReceiver<Frame>, peer: &mut Peer, doc: &str, document: &mut Automerge) -> bool {
        loop {
            if let Some(m) = peer.outgoing(doc, document, false) { sync.receive(store, id, &m.encode()); }
            match heard.try_recv() {
                Ok(Frame::Binary(bytes)) => if let Message::Sync { data, .. } = Message::decode(&bytes).unwrap() { peer.receive(doc, document, &data, false).unwrap(); },
                Ok(_) => return false,
                Err(_) => return true,
            }
        }
    }

    #[test]
    fn a_change_that_cant_be_stored_isnt_lost() {
        let dir = std::env::temp_dir().join(format!("goby-sync-{}", std::process::id()));
        let (store, device, doc) = store(&dir);
        let (mut sync, mut document) = (Sync::default(), Automerge::new());
        let connect = |sync: &mut Sync| { let (outbox, heard) = Outbox::new(); (sync.open(&device, outbox), heard, Peer::default()) };
        write(&mut document, "first");
        let (id, mut heard, mut peer) = connect(&mut sync);
        assert!(settle(&mut sync, &store, id, &mut heard, &mut peer, &doc, &mut document));

        // The disk is full, as far as this table's concerned.
        store.db.execute_batch("CREATE TEMP TRIGGER full BEFORE INSERT ON documents BEGIN SELECT RAISE(ABORT, 'full'); END").unwrap();
        write(&mut document, "second");
        assert!(!settle(&mut sync, &store, id, &mut heard, &mut peer, &doc, &mut document), "the device is cut off, not told all's well");
        store.db.execute_batch("DROP TRIGGER full").unwrap();

        // Coming back, it sends the change again.
        let (id, mut heard, mut peer) = connect(&mut sync);
        assert!(settle(&mut sync, &store, id, &mut heard, &mut peer, &doc, &mut document));
        let stored = documents::read(&store.db, &doc).unwrap().unwrap();
        assert_eq!(stored.get_heads(), document.get_heads());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_document_that_panics_is_read_again_and_the_others_go_on() {
        let dir = std::env::temp_dir().join(format!("goby-panic-{}", std::process::id()));
        let (store, device, doc) = store(&dir);
        let (mut sync, mut document) = (Sync::default(), Automerge::new());
        write(&mut document, "first");
        let ((outbox, mut heard), (other, mut others)) = (Outbox::new(), Outbox::new());
        let (id, mut peer) = (sync.open(&device, outbox), Peer::default());
        sync.open(&device, other);
        assert!(settle(&mut sync, &store, id, &mut heard, &mut peer, &doc, &mut document));

        assert!(sync.attempt::<()>(&doc, None, |_| panic!("as Automerge might")).is_none());
        assert!(matches!(heard.try_recv(), Ok(Frame::Close(_))), "who was syncing it starts again");
        assert!(others.try_recv().is_err(), "who wasn't goes on");
        let first = |d: &Automerge| Some(d.get(ROOT, "first").unwrap().is_some());
        assert_eq!(sync.read(&store, &doc, first).unwrap(), Some(true));
        assert_eq!(sync.read(&store, &doc, |_| -> Option<()> { panic!("reading can, too") }).unwrap(), None);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
