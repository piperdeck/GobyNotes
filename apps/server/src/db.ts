import { DatabaseSync } from "node:sqlite"
import { existsSync, mkdirSync, renameSync } from "node:fs"
import { join } from "node:path"

/**
 * The SQLite database: accounts, devices, sharing, settings, images and the Automerge documents' chunks.
 * Every query lives in this file or `store.ts`, so another database can replace it later.
 */
export type DB = DatabaseSync

const migrations: string[] = [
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
        db.exec(migrations[v])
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
