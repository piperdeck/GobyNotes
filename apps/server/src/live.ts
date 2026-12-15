import type { WebSocket } from "ws"
import type { Device } from "./store.ts"

/**
 * `/api/live`: presence (who's in a note, on which device, with their cursors and selections) and
 * notices, as small JSON messages (format/SyncFormat.md, "Protocol"). Presence for a note goes only
 * to the other devices in that note that can see it.
 */
type Socket = WebSocket & { device?: Device }
type Presence = { note: string; ranges: [number, number][]; version: string[]; payload: string }

export class Live {
  private sockets = new Map<string, Set<Socket>>()
  /** device ID → note → its last presence there. */
  private presence = new Map<string, Map<string, Presence>>()

  private canSee: (userId: number, noteId: string) => boolean
  private who: (device: Device) => { user: object; device: object }
  constructor(canSee: (userId: number, noteId: string) => boolean, who: (device: Device) => { user: object; device: object }) {
    this.canSee = canSee
    this.who = who
  }

  attach(socket: Socket) {
    const device = socket.device!
    if (!this.sockets.has(device.id)) this.sockets.set(device.id, new Set())
    this.sockets.get(device.id)!.add(socket)
    socket.on("message", (data) => {
      let m: any
      try {
        m = JSON.parse(String(data))
      } catch {
        return
      }
      if (m?.type === "presence") this.update(device, m)
      else if (m?.type === "leave" && typeof m.note === "string") this.leave(device.id, m.note.toUpperCase())
    })
    socket.on("close", () => {
      const set = this.sockets.get(device.id)
      set?.delete(socket)
      if (set?.size === 0) {
        this.sockets.delete(device.id)
        for (const note of [...(this.presence.get(device.id)?.keys() ?? [])]) this.leave(device.id, note)
      }
    })
    this.send(device.id, { type: "hello", ...this.who(device) })
  }

  private update(device: Device, m: any) {
    const note = typeof m.note === "string" ? m.note.toUpperCase() : null
    if (!note || !this.canSee(device.user_id, note)) return
    const ranges = (Array.isArray(m.ranges) ? m.ranges : [])
      .filter((r: any) => Array.isArray(r) && Number.isInteger(r[0]) && Number.isInteger(r[1]) && r[0] >= 0 && r[1] >= 0)
      .slice(0, 100)
      .map((r: number[]) => [r[0], r[1]] as [number, number])
    // The note's version the ranges are measured in: its shared document's heads, in hex.
    const version = (Array.isArray(m.version) ? m.version : [])
      .filter((h: any) => typeof h === "string" && /^[0-9a-f]{64}$/.test(h))
      .slice(0, 64) as string[]
    const mine = this.presence.get(device.id) ?? new Map<string, Presence>()
    this.presence.set(device.id, mine)
    const joining = !mine.has(note)
    const payload = JSON.stringify({ type: "presence", note, ranges, version, ...this.who(device) })
    mine.set(note, { note, ranges, version, payload })
    for (const [other, notes] of this.presence) {
      if (other === device.id) continue
      const theirs = notes.get(note)
      if (!theirs) continue
      this.sendRaw(other, payload)
      // Someone arriving sees who's already there.
      if (joining) this.sendRaw(device.id, theirs.payload)
    }
  }

  /** A device left a note (or can't see it any more): the others see it go. */
  leave(deviceId: string, note: string) {
    if (!this.presence.get(deviceId)?.delete(note)) return
    for (const [other, notes] of this.presence) {
      if (notes.has(note)) this.send(other, { type: "left", note, device: deviceId })
    }
  }

  /** Drops a user's presence in a note they can no longer see. */
  forget(deviceIds: string[], note: string) {
    for (const d of deviceIds) this.leave(d, note)
  }

  notice(deviceIds: Iterable<string>, notice: { kind: string; [key: string]: unknown }) {
    const payload = JSON.stringify({ type: "notice", ...notice })
    for (const d of deviceIds) this.sendRaw(d, payload)
  }

  send(deviceId: string, message: object) {
    this.sendRaw(deviceId, JSON.stringify(message))
  }

  private sendRaw(deviceId: string, payload: string) {
    for (const s of this.sockets.get(deviceId) ?? []) if (s.readyState === s.OPEN) s.send(payload)
  }

  disconnect(deviceId: string, code = 4001, reason = "signed out") {
    for (const s of this.sockets.get(deviceId) ?? []) s.close(code, reason)
  }
}
