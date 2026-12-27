import { DatabaseSync } from "node:sqlite"
import { existsSync, mkdirSync, renameSync } from "node:fs"
import { join } from "node:path"
import * as A from "@automerge/automerge"
import { core } from "./core.ts"

/**
 * The SQLite database: accounts, devices, sharing, settings, images and the Automerge documents' chunks.
 * Every query lives in this file or `store.ts`, so another database can replace it later.
 */
export type DB = DatabaseSync

/** Each is SQL, or a function for what SQL can't do; each runs once, in a transaction, after a backup. */
const migrations: (string | ((db: DB) => void))[] = [
  `
  CREATE TABLE users (
    id INTEGER PRIMARY KEY,
    username TEXT NOT NULL UNIQUE COLLATE NOCASE,
    display_name TEXT NOT NULL,
    color TEXT NOT NULL,
    photo BLOB,
    password TEXT NOT NULL,
    must_change_password INTEGER NOT NULL DEFAULT 0,
    admin INTEGER NOT NULL DEFAULT 0,
    locked_until TEXT,
    quota_bytes INTEGER,
    created_at TEXT NOT NULL,
    last_seen TEXT
  );
  CREATE TABLE devices (
    id TEXT PRIMARY KEY,
    user_id INTEGER NOT NULL REFERENCES users ON DELETE CASCADE,
    token_hash TEXT NOT NULL UNIQUE,
    name TEXT NOT NULL,
    platform TEXT NOT NULL,
    app_version TEXT,
    protocol INTEGER,
    created_at TEXT NOT NULL,
    last_seen TEXT
  );
  CREATE TABLE invites (
    code TEXT PRIMARY KEY,
    created_at TEXT NOT NULL,
    expires_at TEXT NOT NULL
  );
  -- A note with no 'owner' member is orphaned; former_owner is the deleted owner's username.
  CREATE TABLE notes (
    id TEXT PRIMARY KEY,
    doc_id TEXT NOT NULL UNIQUE,
    former_owner TEXT,
    trashed INTEGER NOT NULL DEFAULT 0,  -- the owner trashed it, as last seen in its document
    created_at TEXT NOT NULL
  );
  CREATE TABLE members (
    note_id TEXT NOT NULL REFERENCES notes ON DELETE CASCADE,
    user_id INTEGER NOT NULL REFERENCES users ON DELETE CASCADE,
    role TEXT NOT NULL CHECK (role IN ('owner', 'editor', 'viewer')),
    personal_doc_id TEXT NOT NULL UNIQUE,
    shared_at TEXT NOT NULL,
    PRIMARY KEY (note_id, user_id)
  );
  CREATE INDEX members_user ON members (user_id);
  CREATE TABLE settings (
    user_id INTEGER PRIMARY KEY REFERENCES users ON DELETE CASCADE,
    json TEXT NOT NULL
  );
  CREATE TABLE images (
    name TEXT PRIMARY KEY,
    uploader_id INTEGER REFERENCES users ON DELETE SET NULL,
    size INTEGER NOT NULL,
    created_at TEXT NOT NULL
  );
  CREATE INDEX images_uploader ON images (uploader_id);
  CREATE TABLE note_images (
    note_id TEXT NOT NULL REFERENCES notes ON DELETE CASCADE,
    image TEXT NOT NULL,
    PRIMARY KEY (note_id, image)
  );
  CREATE INDEX note_images_image ON note_images (image);
  -- automerge-repo's storage: key is the StorageKey joined with '/', doc its first part.
  CREATE TABLE chunks (
    key TEXT PRIMARY KEY,
    doc TEXT NOT NULL,
    data BLOB NOT NULL
  );
  CREATE INDEX chunks_doc ON chunks (doc);
  CREATE TABLE admin_sessions (
    token_hash TEXT PRIMARY KEY,
    user_id INTEGER NOT NULL REFERENCES users ON DELETE CASCADE,
    expires_at TEXT NOT NULL
  );
  `,
  // Protocol 3 (step 7.6 of specs/old/rust-core.md): the documents as the apps' library keeps them, in place
  // of automerge-repo's chunks, which are kept as they were.
  (db) => migrateChunks(db),
  // Who was taken off which note (or had it deleted), so a device can tell that from a server restored from a backup.
  // Triggers, so no way of leaving a note is missed.
  `
  CREATE TABLE removals (
    note_id TEXT NOT NULL,
    user_id INTEGER NOT NULL REFERENCES users ON DELETE CASCADE,
    PRIMARY KEY (note_id, user_id)
  );
  CREATE INDEX removals_user ON removals (user_id);
  CREATE TRIGGER member_removed AFTER DELETE ON members WHEN EXISTS (SELECT 1 FROM users WHERE id = OLD.user_id)
    BEGIN INSERT OR IGNORE INTO removals (note_id, user_id) VALUES (OLD.note_id, OLD.user_id); END;
  CREATE TRIGGER member_added AFTER INSERT ON members
    BEGIN DELETE FROM removals WHERE note_id = NEW.note_id AND user_id = NEW.user_id; END;
  `,
]

/** Opens (and migrates) the database in `dataDir`, copying it to `dataDir/backups/` before migrating. */
export function open(dataDir: string): DB {
  mkdirSync(join(dataDir, "images"), { recursive: true })
  const path = join(dataDir, "goby.db")
  // The database from before the rename to Goby, with its WAL files.
  const legacy = join(dataDir, "stickler.db")
  if (!existsSync(path) && existsSync(legacy)) for (const end of ["", "-wal", "-shm"]) if (existsSync(legacy + end)) renameSync(legacy + end, path + end)
  const existed = existsSync(path)
  const db = new DatabaseSync(path)
  db.exec("PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000;")
  const version = (db.prepare("PRAGMA user_version").get() as { user_version: number }).user_version
  if (version > migrations.length) throw new Error(`The database is from a newer Goby Server (version ${version}).`)
  if (version < migrations.length) {
    if (existed && version > 0) {
      mkdirSync(join(dataDir, "backups"), { recursive: true })
      const backup = join(dataDir, "backups", `goby-v${version}-${new Date().toISOString().replace(/[:.]/g, "-")}.db`)
      db.prepare("VACUUM INTO ?").run(backup)
      console.log(`Backed up the database to ${backup} before migrating it.`)
    }
    for (let v = version; v < migrations.length; v++) {
      transaction(db, () => {
        const m = migrations[v]
        if (typeof m === "string") db.exec(m)
        else m(db)
        db.exec(`PRAGMA user_version = ${v + 1}`)
      })
    }
  }
  return db
}

export function transaction<T>(db: DB, body: () => T): T {
  if (db.isTransaction) return body()
  db.exec("BEGIN IMMEDIATE")
  try {
    const out = body()
    db.exec("COMMIT")
    return out
  } catch (e) {
    db.exec("ROLLBACK")
    throw e
  }
}

export const now = () => new Date().toISOString().replace(/\.\d+Z$/, "Z")

/**
 * automerge-repo's `chunks` (its snapshots and incremental changes, by hash, and sync states) become `documents`,
 * each document written whole by the core as its first snapshot. `chunks` stays, as `chunks_automerge_repo`, until a
 * later release drops it; a document that won't load is left there, and said so.
 */
function migrateChunks(db: DB) {
  db.exec(`
    CREATE TABLE documents (
      doc TEXT NOT NULL,
      key TEXT NOT NULL,
      data BLOB NOT NULL,
      PRIMARY KEY (doc, key)
    );
    ALTER TABLE chunks RENAME TO chunks_automerge_repo;
  `)
  const docs = db.prepare("SELECT DISTINCT doc FROM chunks_automerge_repo").all() as { doc: string }[]
  // A new server's: nothing to keep.
  if (!docs.length) return void db.exec("DROP TABLE chunks_automerge_repo")
  const server = new core.SyncServer()
  const insert = db.prepare("INSERT INTO documents (doc, key, data) VALUES (?, ?, ?)")
  for (const { doc } of docs) {
    const rows = db.prepare("SELECT key, data FROM chunks_automerge_repo WHERE doc = ?").all(doc) as { key: string; data: Uint8Array }[]
    // Snapshots first, then incremental changes; Automerge skips any change it already has.
    const parts = rows.filter((r) => /^[^/]+\/(snapshot|incremental)\//.test(r.key))
      .sort((a, b) => Number(b.key.includes("/snapshot/")) - Number(a.key.includes("/snapshot/")))
    if (!parts.length) continue
    try {
      let d = A.init<any>()
      for (const r of parts) d = A.loadIncremental(d, r.data)
      for (const [, key, data] of server.put(doc, A.save(d)).writes) if (data) insert.run(doc, key, data)
      server.remove(doc)
    } catch (e) {
      console.log(`Couldn't move document ${doc} to the new layout (${(e as Error).message}); it's left in chunks_automerge_repo.`)
    }
  }
}
