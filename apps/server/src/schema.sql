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
-- automerge-repo's storage: key is the StorageKey joined with '/', doc its first part. (The second migration, in
-- db.rs, replaces it with `documents`.)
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
