import * as A from "@automerge/automerge"
import type { DocumentId, Repo } from "@automerge/automerge-repo"
import { createServer, type IncomingMessage, type Server as HttpServer, type ServerResponse } from "node:http"
import type { Duplex } from "node:stream"
import { createHash } from "node:crypto"
import { WebSocketServer } from "ws"
import { Bonjour } from "bonjour-service"
import { type Config, VERSION } from "./config.ts"
import { type DB, open, transaction } from "./db.ts"
import { RateLimit, newToken } from "./auth.ts"
import { HttpError, json, type Ctx } from "./http.ts"
import { Live } from "./live.ts"
import { newPersonalDocument, note as readNote, plain } from "./mapping.ts"
import { SqliteStorage, loadDocument, removeDocument } from "./storage.ts"
import { type Device, type Role, type User, Store, newDocId } from "./store.ts"
import { createRepo, type Permission, type SyncAdapter, type SyncSocket } from "./sync.ts"
import { apiRoutes } from "./api.ts"
import { adminRoutes, isRedirect } from "./admin.ts"

export type Signed = { device: Device; user: User }

/** The whole server: its database, the sync repo, `/api/live`, and the HTTP API and admin panel. */
export class Server {
  readonly db: DB
  readonly store: Store
  readonly storage: SqliteStorage
  readonly repo!: Repo
  readonly adapter!: SyncAdapter
  readonly live: Live
  readonly http: HttpServer
  /** Failed sign-ins: 5 per username and 30 per address in 15 minutes. */
  readonly userLimit = new RateLimit(5, 15 * 60_000)
  readonly ipLimit = new RateLimit(30, 15 * 60_000)
  /** The one-time link that makes the first account, while there are none. */
  setupToken: string | null = null
  private wssSync = new WebSocketServer({ noServer: true, maxPayload: 64 * 1024 * 1024 })
  private wssLive = new WebSocketServer({ noServer: true, maxPayload: 64 * 1024 })
  private bonjour: Bonjour | null = null
  private api = apiRoutes(this)
  private admin = adminRoutes(this)

  readonly config: Config
  constructor(config: Config) {
    this.config = config
    this.db = open(config.dataDir)
    this.store = new Store(this.db)
    this.storage = new SqliteStorage(this.db)
    const { repo, adapter } = createRepo(this.wssSync, this.storage, {
      permission: (device, docId) => this.permission(device.user_id, docId),
    })
    this.storage.onSave = (docId) => setImmediate(() => this.noteChanged(docId))
    Object.assign(this, { repo, adapter })
    this.live = new Live((userId, noteId) => !!this.store.member(noteId, userId), (d) => this.who(d))
    this.http = createServer((req, res) => void this.handle(req, res))
    this.http.on("upgrade", (req, socket, head) => this.upgrade(req, socket, head))
  }

  async listen(): Promise<number> {
    await new Promise<void>((resolve) => this.http.listen(this.config.port, resolve))
    const port = (this.http.address() as { port: number }).port
    if (this.store.userCount() === 0) {
      this.setupToken = newToken()
      // Without plain HTTP, the link only works through the HTTPS proxy, whose address we may not know.
      const base = this.config.publicUrl ?? (this.config.allowHttp ? `http://localhost:${port}` : "https://<your server's address>")
      console.log(`\nNo accounts yet. Open this link to make the first one, an admin:\n\n  ${base}/admin/setup/${this.setupToken}\n`)
    }
    if (this.config.advertise) {
      try {
        this.bonjour = new Bonjour()
        this.bonjour.publish({ name: this.config.name, type: "stickler", port, txt: { version: VERSION } })
      } catch (e) {
        console.log(`Couldn't advertise on the local network: ${(e as Error).message}`)
      }
    }
    console.log(`Stickler Server ${VERSION} (“${this.config.name}”) listening on port ${port}`)
    return port
  }

  async close() {
    this.bonjour?.unpublishAll()
    this.bonjour?.destroy()
    for (const ws of [...this.wssSync.clients, ...this.wssLive.clients]) ws.terminate()
    this.wssSync.close()
    this.wssLive.close()
    await this.repo.flush().catch(() => {})
    this.repo.shutdown()
    await new Promise((resolve) => this.http.close(resolve))
    this.http.closeAllConnections()
    this.db.close()
  }

  // Requests

  /** The client's address and whether the request came over HTTPS (through a trusted proxy). */
  private origin(req: IncomingMessage): { ip: string; https: boolean } {
    const remote = (req.socket.remoteAddress ?? "").replace(/^::ffff:/, "")
    const type = remote.includes(":") ? "ipv6" : "ipv4"
    if (remote && this.config.trustedProxies.check(remote, type)) {
      const forwarded = String(req.headers["x-forwarded-for"] ?? "").split(",").map((s) => s.trim()).filter(Boolean)
      return { ip: forwarded.at(-1) ?? remote, https: String(req.headers["x-forwarded-proto"] ?? "").split(",")[0].trim() === "https" }
    }
    return { ip: remote, https: (req.socket as any).encrypted === true }
  }

  private async handle(req: IncomingMessage, res: ServerResponse) {
    const url = new URL(req.url ?? "/", "http://server")
    const c: Ctx = { req, res, url, params: {}, ...this.origin(req) }
    const isAdmin = url.pathname === "/admin" || url.pathname.startsWith("/admin/")
    try {
      if (!c.https && !this.config.allowHttp && url.pathname !== "/api/info") {
        throw new HttpError(403, "https_required", "This server doesn't accept unencrypted connections.")
      }
      const handler = (isAdmin ? this.admin : this.api).match(c as any)
      if (!handler) throw new HttpError(404, "not_found", "There's nothing here.")
      await handler(c as any)
    } catch (e) {
      if (res.headersSent) return void res.destroy()
      if (isRedirect(e)) return void res.writeHead(303, { location: e.location }).end()
      if (e instanceof HttpError) {
        if (isAdmin) return void res.writeHead(e.status, { "content-type": "text/plain; charset=utf-8" }).end(e.message)
        if (e.extra && "retryAfter" in e.extra) res.setHeader("retry-after", String(e.extra.retryAfter))
        return json(res, e.status, { error: e.code, message: e.message, ...e.extra })
      }
      console.error(e)
      json(res, 500, { error: "internal", message: "Something went wrong on the server." })
    }
  }

  private upgrade(req: IncomingMessage, socket: Duplex, head: Buffer) {
    const url = new URL(req.url ?? "/", "http://server")
    const refuse = (status: number, text: string) => {
      socket.end(`HTTP/1.1 ${status} ${text}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n`)
    }
    const wss = url.pathname === "/api/ws" ? this.wssSync : url.pathname === "/api/live" ? this.wssLive : null
    if (!wss) return refuse(404, "Not Found")
    if (!this.origin(req).https && !this.config.allowHttp) return refuse(403, "Forbidden")
    // Some WebSocket clients can't set headers, so the token can also come as `?token=`.
    const signed = this.signedIn(bearer(req) ?? url.searchParams.get("token"))
    if (!signed) return refuse(401, "Unauthorized")
    if (signed.user.must_change_password) return refuse(403, "Forbidden")
    wss.handleUpgrade(req, socket, head, (ws) => {
      ;(ws as SyncSocket).device = signed.device
      if (wss === this.wssLive) this.live.attach(ws as any)
      else wss.emit("connection", ws, req)
    })
  }

  /** The device and user a token belongs to, if it's valid and the user isn't locked. */
  signedIn(token: string | null | undefined): Signed | null {
    if (!token) return null
    const device = this.store.deviceForToken(token)
    const user = device && this.store.user(device.user_id)
    if (!device || !user || this.store.isLocked(user)) return null
    this.store.seen(device)
    return { device, user }
  }

  // Who sees what

  /** What a user may do with a document: a note's shared one, or one of their personal ones. */
  permission(userId: number, docId: string): Permission {
    const note = this.store.noteByDoc(docId)
    if (note) {
      const m = this.store.member(note.id, userId)
      return !m ? "none" : m.role === "viewer" ? "read" : "write"
    }
    return this.store.memberByPersonalDoc(docId)?.user_id === userId ? "write" : "none"
  }

  profile(user: User) {
    const photo = user.photo ? `/api/users/${encodeURIComponent(user.username)}/photo?v=${createHash("sha256").update(user.photo).digest("hex").slice(0, 8)}` : null
    return { username: user.username, displayName: user.display_name, color: user.color, photo }
  }

  private who(device: Device) {
    return { user: this.profile(this.store.user(device.user_id)!), device: { id: device.id, name: device.name, platform: device.platform } }
  }

  deviceIds(userIds: Iterable<number>): string[] {
    return [...userIds].flatMap((u) => this.store.devices(u).map((d) => d.id))
  }

  notify(userIds: Iterable<number>, notice: { kind: string; [key: string]: unknown }) {
    this.live.notice(this.deviceIds(userIds), notice)
  }

  // Documents

  /**
   * Makes an empty personal document with an ID of the server's choosing. It's written to storage as a
   * snapshot chunk, as the repo stores documents, so the repo loads it like any other when asked.
   */
  async newPersonalDocument(): Promise<string> {
    const docId = newDocId()
    const bytes = newPersonalDocument()
    await this.storage.save([docId, "snapshot", createHash("sha256").update(bytes).digest("hex")], bytes)
    return docId
  }

  deleteDocument(docId: string) {
    try {
      this.repo.delete(docId as DocumentId)
    } catch {}
    removeDocument(this.db, docId)
  }

  /** A shared document, from memory if a device is syncing it, otherwise from storage. */
  document(docId: string): A.Doc<any> | null {
    const handle = (this.repo.handles as Record<string, any>)[docId]
    if (handle?.isReady?.()) return handle.doc()
    return loadDocument(this.db, docId)
  }

  /** A note's title, as All Notes shows it: its custom title, or its first line. */
  noteTitle(noteId: string): string {
    const note = this.store.note(noteId)
    const doc = note && this.document(note.doc_id)
    if (!doc) return "(empty)"
    try {
      const n = readNote(doc, null)
      const title = typeof n.customTitle === "string" && n.customTitle ? n.customTitle : String(n.text ?? "").split("\n").find((l) => l.trim()) ?? ""
      return title.replace(/^#{1,3} /, "").replace(/￼/g, "").trim().slice(0, 80) || "(untitled)"
    } catch {
      return "(not a note)"
    }
  }

  /** A note's shared document changed: index the images it uses, and tell everyone when the owner trashes it. */
  /** Notes just registered, by the device that registered them: their owner's other devices are told once the note's
   * shared document has arrived, so they fetch it whole rather than wait for their next catch-up. */
  readonly announcing = new Map<string, string>()

  private noteChanged(docId: string) {
    if (!this.db.isOpen) return
    const note = this.store.noteByDoc(docId)
    const doc = note && this.document(docId)
    if (!note || !doc) return
    const registeredBy = this.announcing.get(note.id)
    const maker = registeredBy !== undefined && this.store.owner(note.id)
    if (maker) {
      this.announcing.delete(note.id)
      this.live.notice(this.deviceIds([maker.user_id]).filter((d) => d !== registeredBy), { kind: "created", note: note.id })
    }
    const images = new Set<string>()
    for (const [key, value] of Object.entries((doc?.objects ?? {}) as Record<string, any>)) {
      const o = plain(value) as any
      if (key.startsWith("images/") && typeof o?.file === "string") images.add(o.file)
      if (key.startsWith("tables/")) for (const i of Array.isArray(o?.images) ? o.images : []) if (typeof i?.file === "string") images.add(i.file)
    }
    const known = new Set(this.db.prepare("SELECT image FROM note_images WHERE note_id = ?").all(note.id).map((r: any) => r.image as string))
    if (known.size !== images.size || [...images].some((i) => !known.has(i))) this.store.setNoteImages(note.id, images)

    const trashed = plain(doc.props?.trashedAt) != null
    if (trashed === !!note.trashed) return
    this.store.run("UPDATE notes SET trashed = ? WHERE id = ?", trashed ? 1 : 0, note.id)
    const owner = this.store.owner(note.id)
    const by = owner ? this.profile(this.store.user(owner.user_id)!) : null
    this.notify(this.store.userIdsOf(note.id), { kind: trashed ? "trashed" : "restored", note: note.id, by })
  }

  // Changing who sees what

  /** Adds (or changes) someone's access to a note, making their personal document when they're new to it. */
  async share(noteId: string, user: User, role: Role) {
    const existing = this.store.member(noteId, user.id)
    if (existing) {
      this.store.run("UPDATE members SET role = ? WHERE note_id = ? AND user_id = ?", role, noteId, user.id)
    } else {
      const personal = await this.newPersonalDocument()
      this.store.addMember(noteId, user.id, role, personal)
    }
    this.repo.shareConfigChanged()
    return !existing
  }

  /** Takes someone off a note: their membership and personal document go, and they stop syncing it. */
  removeMember(noteId: string, userId: number) {
    const m = this.store.member(noteId, userId)
    if (!m) return
    this.store.run("DELETE FROM members WHERE note_id = ? AND user_id = ?", noteId, userId)
    this.deleteDocument(m.personal_doc_id)
    this.live.forget(this.deviceIds([userId]), noteId)
    this.repo.shareConfigChanged()
  }

  /** Deletes a note for everyone: its documents, its members, its record. */
  deleteNote(noteId: string) {
    const note = this.store.note(noteId)
    if (!note) return
    const members = this.store.members(noteId)
    transaction(this.db, () => this.store.run("DELETE FROM notes WHERE id = ?", noteId))
    for (const m of members) this.deleteDocument(m.personal_doc_id)
    this.deleteDocument(note.doc_id)
    this.live.forget(this.deviceIds(members.map((m) => m.user_id)), noteId)
    this.repo.shareConfigChanged()
  }

  signOutDevice(deviceId: string) {
    this.live.notice([deviceId], { kind: "signedOut" })
    this.store.run("DELETE FROM devices WHERE id = ?", deviceId)
    this.adapter.disconnectDevice(deviceId)
    this.live.disconnect(deviceId)
  }

  /** Locks a user until a time (ISO 8601), signing out all their devices. */
  lockUser(userId: number, until: string) {
    for (const d of this.store.devices(userId)) this.live.notice([d.id], { kind: "locked", until })
    this.store.run("UPDATE users SET locked_until = ? WHERE id = ?", until, userId)
    for (const d of this.store.devices(userId)) this.signOutDevice(d.id)
  }

  /**
   * Deletes a user ("When a user is deleted"): each shared note they own goes to whoever it was shared
   * with first; the rest are orphaned for the admin; they leave notes shared with them; their images
   * count against the new owner of a note that uses them.
   */
  deleteUser(userId: number) {
    const user = this.store.user(userId)
    if (!user) return
    if (user.admin && this.store.adminCount() <= 1) throw new HttpError(409, "last_admin", "There must always be at least one admin.")
    for (const d of this.store.devices(userId)) this.signOutDevice(d.id)
    const notes = this.store.notesOf(userId)
    const changes: { note: string; users: number[]; notice: object }[] = []
    transaction(this.db, () => {
      for (const m of notes) {
        if (m.role === "owner") {
          const heir = this.store.members(m.note_id).find((x) => x.user_id !== userId)
          if (heir) {
            this.store.run("UPDATE members SET role = 'owner' WHERE note_id = ? AND user_id = ?", m.note_id, heir.user_id)
            const owner = this.profile(this.store.user(heir.user_id)!)
            changes.push({ note: m.note_id, users: this.store.userIdsOf(m.note_id), notice: { kind: "owner", note: m.note_id, owner } })
          } else {
            this.store.run("UPDATE notes SET former_owner = ? WHERE id = ?", user.username, m.note_id)
          }
        } else {
          changes.push({ note: m.note_id, users: this.store.userIdsOf(m.note_id).filter((u) => u !== userId), notice: { kind: "left", note: m.note_id, user: this.profile(user) } })
        }
      }
      for (const img of this.db.prepare("SELECT name FROM images WHERE uploader_id = ?").all(userId) as { name: string }[]) {
        const heir = this.db.prepare(
          `SELECT m.user_id FROM note_images i JOIN members m ON m.note_id = i.note_id
           WHERE i.image = ? AND m.role = 'owner' AND m.user_id != ? LIMIT 1`,
        ).get(img.name, userId) as { user_id: number } | undefined
        this.store.run("UPDATE images SET uploader_id = ? WHERE name = ?", heir?.user_id ?? null, img.name)
      }
      this.store.run("DELETE FROM members WHERE user_id = ?", userId)
      this.store.run("DELETE FROM users WHERE id = ?", userId)
    })
    for (const m of notes) this.deleteDocument(m.personal_doc_id)
    for (const c of changes) this.notify(c.users, c.notice as any)
    this.repo.shareConfigChanged()
  }
}

export function bearer(req: IncomingMessage): string | null {
  const h = req.headers.authorization
  return h?.startsWith("Bearer ") ? h.slice(7).trim() : null
}
