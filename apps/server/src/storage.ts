import * as A from "@automerge/automerge"
import { core, type Outcome } from "./core.ts"
import type { DB } from "./db.ts"

/**
 * The documents, in the `documents` table: each a `snapshot/<n>` and the `incremental/<n>` chunks after it, as the
 * apps' library keeps them, written and compacted by the core (`SyncServer`). automerge-repo's `chunks` from before
 * protocol 3 are kept as `chunks_automerge_repo` (`db.ts`, `migrateChunks`).
 */

/** A document's stored chunks, as `SyncServer.load` takes them. */
export function chunks(db: DB, docId: string): { keys: string[]; data: Uint8Array[] } {
  const rows = db.prepare("SELECT key, data FROM documents WHERE doc = ?").all(docId) as { key: string; data: Uint8Array }[]
  return { keys: rows.map((r) => r.key), data: rows.map((r) => r.data) }
}

/** Stores and removes what a `SyncServer` call gave. */
export function write(db: DB, out: Outcome) {
  if (!db.isOpen) return
  for (const [doc, key, data] of out.writes) {
    if (data) db.prepare("INSERT INTO documents (doc, key, data) VALUES (?, ?, ?) ON CONFLICT (doc, key) DO UPDATE SET data = excluded.data").run(doc, key, data)
    else db.prepare("DELETE FROM documents WHERE doc = ? AND key = ?").run(doc, key)
  }
}

/** A document's bytes straight from storage, without a `SyncServer` holding it; null if there's none. */
export function storedBytes(db: DB, docId: string): Uint8Array | null {
  const { keys, data } = chunks(db, docId)
  if (!keys.length) return null
  const s = new core.SyncServer()
  s.load(docId, keys, data)
  return s.save(docId) ?? null
}

/** A document straight from storage (for export and the admin panel); null if none. */
export function loadDocument(db: DB, docId: string): A.Doc<any> | null {
  const bytes = storedBytes(db, docId)
  return bytes ? A.load<any>(bytes) : null
}

/** Bytes a document takes in storage. */
export function documentSize(db: DB, docId: string): number {
  return (db.prepare("SELECT COALESCE(SUM(length(data)), 0) AS n FROM documents WHERE doc = ?").get(docId) as { n: number }).n
}

/** Every chunk of a document, including any that wouldn't load. */
export function removeDocument(db: DB, docId: string) {
  db.prepare("DELETE FROM documents WHERE doc = ?").run(docId)
}
