import type { WebSocket, WebSocketServer } from "ws"
import { core, type Access, type Outcome, type SyncServer } from "./core.ts"
import type { DB } from "./db.ts"
import { chunks, write } from "./storage.ts"
import type { Device } from "./store.ts"

/**
 * `/api/ws`: protocol 3 (format/SyncFormat.md), the core's (`SyncServer`, through WebAssembly). The socket arrives
 * already signed in (its device is on it). Each connection starts fresh: the core keeps sync states only while it's
 * open. Documents stay in memory once used.
 * shortcut: memory grows with the documents used since the server started; fine for a household's notes, look again if
 * a server holds many thousands.
 */
export type SyncSocket = WebSocket & { device?: Device }

export type Permission = Access

export type SyncHooks = {
  permission: (device: Device, docId: string) => Permission
  /** A document changed: called once the change is stored. */
  changed: (docId: string) => void
}

export class Sync {
  private core: SyncServer = new core.SyncServer()
  private sockets = new Map<number, SyncSocket>()
  private count = 0
  private db: DB
  private hooks: SyncHooks

  constructor(wss: WebSocketServer, db: DB, hooks: SyncHooks) {
    this.db = db
    this.hooks = hooks
    wss.on("connection", (socket: SyncSocket) => this.attach(socket))
  }

  private attach(socket: SyncSocket) {
    const id = ++this.count
    this.sockets.set(id, socket)
    this.core.open(id)
    socket.on("message", (data, isBinary) => {
      if (!isBinary) return socket.close(4400, "not a protocol 3 message")
      this.receive(id, socket, new Uint8Array(data as Buffer))
    })
    socket.once("close", () => {
      this.sockets.delete(id)
      this.core.close(id)
    })
  }

  private receive(id: number, socket: SyncSocket, bytes: Uint8Array) {
    let doc: string
    try {
      doc = core.SyncServer.documentOf(bytes)
    } catch {
      return socket.close(4400, "not a protocol 3 message")
    }
    const access = socket.device ? this.hooks.permission(socket.device, doc) : "none"
    if (access !== "none") this.loaded(doc)
    try {
      this.apply(this.core.receive(id, bytes, access))
    } catch (e) {
      // A message that won't apply is dropped; the connection and the other documents go on.
      console.error(`A sync message for ${doc} didn't apply: ${(e as Error).message}`)
    }
  }

  /** Makes sure the core holds `doc` (with nothing yet, if it's a new note's first upload). */
  private loaded(doc: string) {
    if (!this.core.needs(doc)) return
    const { keys, data } = chunks(this.db, doc)
    this.core.load(doc, keys, data)
  }

  private apply(out: Outcome) {
    write(this.db, out)
    for (const [id, bytes] of out.sends) {
      const s = this.sockets.get(id)
      if (s && s.readyState === s.OPEN) s.send(bytes)
    }
    for (const doc of out.changed) setImmediate(() => this.hooks.changed(doc))
  }

  /** A whole document the server made (a new personal document). */
  put(doc: string, bytes: Uint8Array) {
    this.apply(this.core.put(doc, bytes))
  }

  /** The document's bytes, from memory or storage; null if there's none. */
  bytes(doc: string): Uint8Array | null {
    if (this.core.needs(doc) && !chunks(this.db, doc).keys.length) return null
    this.loaded(doc)
    return this.core.save(doc) ?? null
  }

  /** The document is gone: devices syncing it are told, and what's stored goes. */
  remove(doc: string) {
    this.apply(this.core.remove(doc))
  }

  /** Who may have these documents changed: each connection syncing one starts it again with its device's permission. */
  recheck(docs: Iterable<string>) {
    for (const doc of docs) {
      for (const [id, s] of this.sockets) {
        if (s.device) this.apply(this.core.reset(id, doc, this.hooks.permission(s.device, doc)))
      }
    }
  }

  /** Closes every sync socket of a device (signed out, locked or deleted). */
  disconnectDevice(deviceId: string) {
    for (const s of this.sockets.values()) if (s.device?.id === deviceId) s.close(4001, "signed out")
  }
}
