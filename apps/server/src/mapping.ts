import * as A from "@automerge/automerge"
import { createRequire } from "node:module"

/**
 * Reading notes from their documents (format/SyncFormat.md), through the Rust core's mapping built to WebAssembly
 * (`core/scripts/build.sh wasm`, which `npm test` and `npm start` run first). The server only reads notes (for the
 * admin panel and export); it never writes them.
 */
const core = createRequire(import.meta.url)("../../../core/build/wasm/stickler_core.js") as {
  readNote(shared: Uint8Array, personal?: Uint8Array, device?: string): string
  writeNoteFile(note: string): string
}

export type Json = null | boolean | number | string | Json[] | { [key: string]: Json }

export const MAPPING_VERSION = 2

type Doc = A.Doc<any>
type JsonObject = { [key: string]: Json }

/** A note as its file, byte for byte as the apps write it (format/NoteFormat.md, "JSON"): the core's writer. */
export function noteFile(note: JsonObject): string {
  return core.writeNoteFile(JSON.stringify(note))
}

/** A new, empty personal document: the only document the server ever writes, so its one change says so. */
export function newPersonalDocument(): Uint8Array {
  return A.save(A.change(A.init<any>(), { message: JSON.stringify({ server: true }) }, (d) => {
    d.props = {}
    d.collapsed = []
  }))
}

/** A plain JSON value from a document value (Automerge's strings, texts, lists and maps). */
export function plain(v: any): Json {
  if (v === null || v === undefined) return null
  if (A.isImmutableString(v)) return v.val // not instanceof: that fails if the module is loaded twice
  if (typeof v === "string" || typeof v === "number" || typeof v === "boolean") return v
  if (Array.isArray(v)) return v.map(plain)
  if (v instanceof Uint8Array) return null
  const out: JsonObject = {}
  for (const k of Object.keys(v)) out[k] = plain(v[k])
  return out
}

/**
 * The note the documents hold, as its file's JSON. [personal] is null before this person has one;
 * [device] is a device's copy of the note, for the keys each device keeps itself (none on the server).
 * Throws for a document that isn't a note in mapping version 2.
 */
export function note(shared: Doc, personal: Doc | null, device: JsonObject | null = null): JsonObject {
  return JSON.parse(core.readNote(A.save(shared), personal ? A.save(personal) : undefined, device ? JSON.stringify(device) : undefined))
}
