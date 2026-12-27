//! The SQLite database: accounts, devices, sharing, settings, images and the Automerge documents' chunks. Opening it
//! brings an older server's up to date. The queries are in `store.rs` and `documents.rs`.

use crate::documents;
use automerge::Automerge;
use goby_core::sync_server::SyncServer;
use rusqlite::{Connection, OptionalExtension, params};
use std::error::Error;
use std::path::Path;

type Migration = fn(&Connection) -> Result<(), Box<dyn Error>>;

/// Each runs once, in a transaction, after a backup; `user_version` counts those that have.
const MIGRATIONS: [Migration; 3] = [
    |db| Ok(db.execute_batch(include_str!("schema.sql"))?),
    // Protocol 3 (step 7.6 of specs/old/rust-core.md).
    move_automerge_repos_chunks,
    // Who was taken off which note (or had it deleted), so a device can tell that from a server restored from a backup.
    // Triggers, so no way of leaving a note is missed. The same as the Node server's third, so either opens the other's.
    |db| Ok(db.execute_batch("
        CREATE TABLE removals (
          note_id TEXT NOT NULL,
          user_id INTEGER NOT NULL REFERENCES users ON DELETE CASCADE,
          PRIMARY KEY (note_id, user_id)
        );
        CREATE INDEX removals_user ON removals (user_id);
        CREATE TRIGGER member_removed AFTER DELETE ON members WHEN EXISTS (SELECT 1 FROM users WHERE id = OLD.user_id)
          BEGIN INSERT OR IGNORE INTO removals (note_id, user_id) VALUES (OLD.note_id, OLD.user_id); END;
        CREATE TRIGGER member_added AFTER INSERT ON members
          BEGIN DELETE FROM removals WHERE note_id = NEW.note_id AND user_id = NEW.user_id; END;")?),
];

/// Opens (and migrates) the database in the data folder, copying it to `backups/` before migrating.
pub fn open(data: &Path) -> Result<Connection, Box<dyn Error>> {
    std::fs::create_dir_all(data.join("images"))?;
    let path = data.join("goby.db");
    // The database from before the rename to Goby, with its WAL files.
    if !path.exists() && data.join("stickler.db").exists() {
        for end in ["-wal", "-shm", ""] {
            let old = data.join(format!("stickler.db{end}"));
            if old.exists() { std::fs::rename(old, data.join(format!("goby.db{end}")))?; }
        }
    }
    let mut db = Connection::open(&path)?;
    db.execute_batch("PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000;")?;
    let version = db.query_row("PRAGMA user_version", [], |r| r.get::<_, u32>(0))? as usize;
    if version > MIGRATIONS.len() { return Err(format!("The database is from a newer Goby Server (version {version}).").into()); }
    if (1..MIGRATIONS.len()).contains(&version) {
        std::fs::create_dir_all(data.join("backups"))?;
        let backup = data.join(format!("backups/goby-v{version}-{}.db", now().replace(':', "-")));
        copy(&db, &backup)?;
        println!("Backed up the database to {} before migrating it.", backup.display());
    }
    for (done, migrate) in MIGRATIONS.iter().enumerate().skip(version) {
        let transaction = db.transaction()?;
        migrate(&transaction)?;
        transaction.pragma_update(None, "user_version", done as u32 + 1)?;
        transaction.commit()?;
    }
    Ok(db)
}

/// Writes a consistent copy of the database to a new file, whoever else is using it.
pub fn copy(db: &Connection, to: &Path) -> Result<(), Box<dyn Error>> {
    db.execute("VACUUM INTO ?", [to.to_str().ok_or("the path isn't UTF-8")?])?;
    Ok(())
}

pub fn now() -> String { goby_core::note::iso_date_now() }

/// The time `seconds` from now.
pub fn from_now(seconds: i64) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    goby_core::note::iso_date(now + seconds)
}

/// automerge-repo's `chunks` (its snapshots and incremental changes, by hash, and sync states) become `documents`,
/// each document written whole by the core as its first snapshot. `chunks` stays, as `chunks_automerge_repo`, until a
/// later release drops it; a document that won't load is left there, and said so.
fn move_automerge_repos_chunks(db: &Connection) -> Result<(), Box<dyn Error>> {
    db.execute_batch("
        CREATE TABLE documents (
          doc TEXT NOT NULL,
          key TEXT NOT NULL,
          data BLOB NOT NULL,
          PRIMARY KEY (doc, key)
        );
        ALTER TABLE chunks RENAME TO chunks_automerge_repo;")?;
    if db.query_row("SELECT 1 FROM chunks_automerge_repo", [], |_| Ok(())).optional()?.is_none() {
        // A new server's: nothing to keep.
        return Ok(db.execute_batch("DROP TABLE chunks_automerge_repo")?);
    }
    let docs: Vec<String> = db.prepare("SELECT DISTINCT doc FROM chunks_automerge_repo")?.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
    // Snapshots first, then incremental changes; Automerge skips any change it already has.
    let mut parts = db.prepare("SELECT data FROM chunks_automerge_repo WHERE doc = ?1 AND (key LIKE '%/snapshot/%' OR key LIKE '%/incremental/%')
        ORDER BY key LIKE '%/snapshot/%' DESC")?;
    let mut core = SyncServer::default();
    for doc in docs {
        let parts: Vec<Vec<u8>> = parts.query_map(params![doc], |r| r.get(0))?.collect::<Result<_, _>>()?;
        if parts.is_empty() { continue; }
        let mut whole = Automerge::new();
        let moved = parts.iter().try_for_each(|part| whole.load_incremental(part).map(|_| ())).map_err(|e| e.to_string())
            .and_then(|()| core.put(&doc, &whole.save()).map_err(|e| e.to_string()));
        match moved {
            Ok(out) => documents::write(db, &out.writes)?,
            Err(e) => println!("Couldn't move document {doc} to the new layout ({e}); it's left in chunks_automerge_repo."),
        }
        core.remove(&doc);
    }
    Ok(())
}
