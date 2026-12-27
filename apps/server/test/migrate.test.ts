import * as A from "@automerge/automerge"
import { DatabaseSync } from "node:sqlite"
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync } from "node:fs"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { test } from "node:test"
import assert from "node:assert/strict"
import { open } from "../src/db.ts"
import { loadDocument } from "../src/storage.ts"

const fixtures = new URL("../../../format/fixtures/", import.meta.url).pathname

test("a protocol 2 server's documents move to the new layout, and automerge-repo's chunks are kept", () => {
  const dir = mkdtempSync(join(tmpdir(), "goby-migrate-"))
  try {
    // A database as a protocol 2 server left it: automerge-repo's chunks, by hash, with a sync state among them.
    open(dir).close()
    const raw = new DatabaseSync(join(dir, "goby.db"))
    raw.exec(`DROP TABLE documents;
      DROP TRIGGER member_removed; DROP TRIGGER member_added; DROP TABLE removals;
      CREATE TABLE chunks (key TEXT PRIMARY KEY, doc TEXT NOT NULL, data BLOB NOT NULL);
      CREATE INDEX chunks_doc ON chunks (doc);
      PRAGMA user_version = 1;`)
    const base = A.load<any>(readFileSync(`${fixtures}sync/text.shared.automerge`))
    const later = A.change(A.clone(base), (d: any) => { d.props.color = "mint" })
    const insert = raw.prepare("INSERT INTO chunks (key, doc, data) VALUES (?, ?, ?)")
    insert.run("docA/snapshot/aaaa", "docA", A.save(base))
    insert.run("docA/incremental/bbbb", "docA", A.saveSince(later, A.getHeads(base)))
    insert.run("docA/sync-state/peer", "docA", new Uint8Array([1, 2, 3]))
    insert.run("broken/snapshot/cccc", "broken", new Uint8Array([9, 9, 9]))
    raw.close()

    const db = open(dir)
    const doc = loadDocument(db, "docA")
    assert.deepEqual(A.getHeads(doc!), A.getHeads(later))
    assert.equal(doc!.props.color, "mint")
    // Only snapshots and later chunks, in the new layout.
    assert.deepEqual((db.prepare("SELECT key FROM documents WHERE doc = 'docA'").all() as any[]).map((r) => r.key), ["snapshot/0"])
    // The old chunks stay, the broken document's too, and the database was backed up first.
    assert.equal((db.prepare("SELECT COUNT(*) AS n FROM chunks_automerge_repo").get() as any).n, 4)
    assert.equal(loadDocument(db, "broken"), null)
    assert.ok(existsSync(join(dir, "backups")) && readdirSync(join(dir, "backups")).length === 1)
    db.close()
  } finally {
    rmSync(dir, { recursive: true, force: true })
  }
})

test("a new server keeps no table of automerge-repo's", () => {
  const dir = mkdtempSync(join(tmpdir(), "goby-migrate-"))
  try {
    const db = open(dir)
    assert.equal(db.prepare("SELECT name FROM sqlite_master WHERE name = 'chunks_automerge_repo'").get(), undefined)
    db.close()
  } finally {
    rmSync(dir, { recursive: true, force: true })
  }
})
