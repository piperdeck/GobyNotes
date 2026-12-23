import { createRequire } from "node:module"

/**
 * The Rust core built to WebAssembly (`core/scripts/build.sh wasm`, which `npm test` and `npm start` run first):
 * reading notes (`mapping.ts`) and protocol 3's documents (`sync.ts`, `storage.ts`).
 */
export type Outcome = {
  /** `[connection, bytes]` to send. */
  readonly sends: [number, Uint8Array][]
  readonly changed: string[]
  /** `[doc, key, bytes]` to store, or `[doc, key, null]` to remove. */
  readonly writes: [string, string, Uint8Array | null][]
}

export type Access = "none" | "read" | "write"

export interface SyncServer {
  open(connection: number): void
  close(connection: number): void
  needs(doc: string): boolean
  load(doc: string, keys: string[], chunks: Uint8Array[]): void
  put(doc: string, bytes: Uint8Array): Outcome
  save(doc: string): Uint8Array | undefined
  receive(connection: number, bytes: Uint8Array, access: Access): Outcome
  reset(connection: number, doc: string, access: Access): Outcome
  remove(doc: string): Outcome
}

export const core = createRequire(import.meta.url)("../../../core/build/wasm/goby_core.js") as {
  readNote(shared: Uint8Array, personal?: Uint8Array, device?: string): string
  writeNoteFile(note: string): string
  SyncServer: { new (): SyncServer; documentOf(bytes: Uint8Array): string }
  protocolMessage(doc: string, data?: Uint8Array): Uint8Array
  readProtocolMessage(bytes: Uint8Array): [string, string, Uint8Array | null]
}
