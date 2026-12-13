import * as A from "@automerge/automerge"
import { cbor, Repo, type DocumentId, type PeerId } from "@automerge/automerge-repo"
import { WebSocketServerAdapter } from "@automerge/automerge-repo-network-websocket"
import type { WebSocket, WebSocketServer } from "ws"
import { randomUUID } from "node:crypto"
import type { Device } from "./store.ts"

/**
 * `/api/ws`: automerge-repo's sync protocol. The socket arrives already signed in (its device is on it).
 *
 * Each connection is a new peer, both ways: the repo here knows the client as `<its peer ID>~<n>`, and
 * the client knows the server as `<server's peer ID>~<n>`, and neither side's storage ID is passed on. So
 * both sides start every connection with a fresh sync state. automerge-repo (on both sides) keeps sync
 * state per peer, and after a connection drops, a sync state that counts messages sent into the dead
 * socket as delivered never sends them again: a device that reconnected then stops receiving, or sending
 * (spikes/automerge/simulate.sh, "drop").
 */
export type SyncSocket = WebSocket & { device?: Device }

export type Permission = "none" | "read" | "write"

type Connection = {
  socket: SyncSocket
  device: Device
  /** The client's own peer ID. */
  peer: string
  /** The client, as the repo here knows it. */
  id: string
  /** The server, as the client knows it. */
  alias: string
}

export class SyncAdapter extends WebSocketServerAdapter {
  /** Each open connection, by the peer ID the repo knows it by. */
  readonly connections = new Map<string, Connection>()
  private bySocket = new WeakMap<object, Connection>()
  private count = 0

  private permission: (device: Device, docId: string) => Permission
  constructor(server: WebSocketServer, permission: (device: Device, docId: string) => Permission) {
    super(server as any)
    this.permission = permission
  }

  override receiveMessage(bytes: Uint8Array, socket: SyncSocket) {
    const device = socket.device
    let message: any
    try {
      message = cbor.decode(bytes)
    } catch {
      return socket.close()
    }
    if (!device || typeof message?.senderId !== "string") return socket.close()
    if (message.type === "join") {
      if (this.bySocket.has(socket)) return socket.close(4003, "already joined")
      // A peer ID belongs to one device at a time; nobody else can take it over.
      for (const c of this.connections.values()) {
        if (c.peer === message.senderId && c.device.id !== device.id) return socket.close(4003, "peer ID in use")
      }
      const n = ++this.count
      const conn: Connection = { socket, device, peer: message.senderId, id: `${message.senderId}~${n}`, alias: `${this.peerId}~${n}` }
      this.connections.set(conn.id, conn)
      this.bySocket.set(socket, conn)
      socket.once("close", () => this.connections.delete(conn.id))
      return super.receiveMessage(cbor.encode({ ...message, senderId: conn.id, peerMetadata: ephemeral(message.peerMetadata) }), socket as any)
    }
    const conn = this.bySocket.get(socket)
    if (!conn || message.senderId !== conn.peer) return socket.close(4003, "unknown peer")
    // Presence goes over /api/live; the repo's other gossip isn't used.
    if (!["request", "sync", "doc-unavailable"].includes(message.type)) return
    if (message.type !== "doc-unavailable" && message.data && this.permission(device, message.documentId) === "read") {
      // A viewer's changes are never applied: the rest of the message (heads, needs) still syncs.
      const sync = A.decodeSyncMessage(message.data)
      if (sync.changes.length) message.data = A.encodeSyncMessage({ ...sync, changes: [] })
    }
    super.receiveMessage(cbor.encode({ ...message, senderId: conn.id, targetId: this.peerId }), socket as any)
  }

  override send(message: any) {
    const conn = this.connections.get(message.targetId)
    if (!conn || conn.socket.readyState !== conn.socket.OPEN) return
    const out = { ...message, senderId: conn.alias, targetId: conn.peer }
    if (out.type === "peer") out.peerMetadata = ephemeral(out.peerMetadata)
    conn.socket.send(cbor.encode(out))
  }

  /** Closes every sync socket of a device (signed out, locked or deleted). */
  disconnectDevice(deviceId: string) {
    for (const c of this.connections.values()) if (c.device.id === deviceId) c.socket.close(4001, "signed out")
  }
}

/** Peer metadata without a storage ID, so neither side keeps or reloads a sync state for the other. */
function ephemeral(metadata: any) {
  const { storageId: _, ...rest } = metadata ?? {}
  return { ...rest, isEphemeral: true }
}

export type SyncHooks = {
  permission: (device: Device, docId: string) => Permission
}

/**
 * The repo behind `/api/ws`. Documents stay in memory once used: automerge-repo's `removeFromCache` unloads a handle,
 * which empties its document and saves that, and a small document is compacted as it's saved, so the empty one
 * replaced what was stored. Never drop documents from the repo that way.
 * shortcut: memory grows with the documents used since the server started; fine for a household's notes, look again if
 * a server holds many thousands.
 */
export function createRepo(wss: WebSocketServer, storage: any, hooks: SyncHooks) {
  const adapter = new SyncAdapter(wss, hooks.permission)
  const repo = new Repo({
    network: [adapter],
    storage,
    peerId: `stickler-server-${randomUUID()}` as PeerId,
    shareConfig: {
      announce: async () => false,
      access: async (peer, docId) => {
        // shortcut: the repo remembers each connection that asked for a document for as long as it runs
        // (CollectionSynchronizer's hasRequested); a few IDs per reconnection. A restart clears them.
        const device = adapter.connections.get(peer)?.device
        return !!device && !!docId && hooks.permission(device, docId) !== "none"
      },
    },
  })
  return { repo, adapter }
}
