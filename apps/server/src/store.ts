import { randomBytes } from "node:crypto"
import { noteDocId } from "./docid.ts"
import { type DB, now } from "./db.ts"
import { newToken, tokenHash } from "./auth.ts"

/** The queries the server runs, on the tables in `db.ts`. */

export type User = {
  id: number
  username: string
  display_name: string
  color: string
  photo: Uint8Array | null
  password: string
  must_change_password: number
  admin: number
  locked_until: string | null
  quota_bytes: number | null
  created_at: string
  last_seen: string | null
}

export type Device = {
  id: string
  user_id: number
  name: string
  platform: string
  app_version: string | null
  protocol: number | null
  created_at: string
  last_seen: string | null
}

export type Role = "owner" | "editor" | "viewer"
export type Member = { note_id: string; user_id: number; role: Role; personal_doc_id: string; shared_at: string }
export type Note = { id: string; doc_id: string; former_owner: string | null; trashed: number; created_at: string }

export const COLORS = ["#E5484D", "#F76B15", "#FFC53D", "#46A758", "#12A594", "#0090FF", "#6E56CF", "#D6409F"]

export { noteDocId, newDocId } from "./docid.ts"
export const isUuid = (s: string) => /^[0-9A-F]{8}-[0-9A-F]{4}-[0-9A-F]{4}-[0-9A-F]{4}-[0-9A-F]{12}$/i.test(s)

export class Store {
  readonly db: DB
  constructor(db: DB) {
    this.db = db
  }

  private one<T>(sql: string, ...args: any[]): T | undefined {
    return this.db.prepare(sql).get(...args) as T | undefined
  }
  private all<T>(sql: string, ...args: any[]): T[] {
    return this.db.prepare(sql).all(...args) as T[]
  }
  run(sql: string, ...args: any[]) {
    return this.db.prepare(sql).run(...args)
  }

  // Users

  userCount = () => this.one<{ n: number }>("SELECT COUNT(*) AS n FROM users")!.n
  user = (id: number) => this.one<User>("SELECT * FROM users WHERE id = ?", id)
  userNamed = (username: string) => this.one<User>("SELECT * FROM users WHERE username = ?", username)
  users = () => this.all<User>("SELECT * FROM users ORDER BY username")
  adminCount = () => this.one<{ n: number }>("SELECT COUNT(*) AS n FROM users WHERE admin = 1")!.n

  createUser(u: { username: string; displayName: string; passwordHash: string; admin?: boolean; mustChangePassword?: boolean }): User {
    const color = COLORS[this.userCount() % COLORS.length]
    const { lastInsertRowid } = this.run(
      "INSERT INTO users (username, display_name, color, password, admin, must_change_password, created_at) VALUES (?, ?, ?, ?, ?, ?, ?)",
      u.username, u.displayName, color, u.passwordHash, u.admin ? 1 : 0, u.mustChangePassword ? 1 : 0, now(),
    )
    return this.user(Number(lastInsertRowid))!
  }

  searchUsers(query: string, limit = 10): User[] {
    const like = `%${query.replace(/[\\%_]/g, (c) => "\\" + c)}%`
    return this.all<User>(
      "SELECT * FROM users WHERE username LIKE ? ESCAPE '\\' OR display_name LIKE ? ESCAPE '\\' ORDER BY username LIMIT ?",
      like, like, limit,
    )
  }

  isLocked = (u: User) => u.locked_until !== null && u.locked_until > now()

  /** Bytes the user's images and owned notes' documents take. */
  usage(userId: number): number {
    const images = this.one<{ n: number }>("SELECT COALESCE(SUM(size), 0) AS n FROM images WHERE uploader_id = ?", userId)!.n
    const docs = this.one<{ n: number }>(
      `SELECT COALESCE(SUM(length(c.data)), 0) AS n FROM documents c
       WHERE c.doc IN (SELECT n.doc_id FROM notes n JOIN members m ON m.note_id = n.id WHERE m.user_id = ? AND m.role = 'owner'
                       UNION SELECT personal_doc_id FROM members WHERE user_id = ?)`,
      userId, userId,
    )!.n
    return images + docs
  }

  // Devices

  createDevice(userId: number, d: { name: string; platform: string; appVersion?: string | null; protocol?: number | null }) {
    const token = newToken()
    const id = randomBytes(8).toString("hex")
    this.run(
      "INSERT INTO devices (id, user_id, token_hash, name, platform, app_version, protocol, created_at, last_seen) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
      id, userId, tokenHash(token), d.name, d.platform, d.appVersion ?? null, d.protocol ?? null, now(), now(),
    )
    return { token, device: this.device(id)! }
  }

  device = (id: string) => this.one<Device>("SELECT id, user_id, name, platform, app_version, protocol, created_at, last_seen FROM devices WHERE id = ?", id)
  devices = (userId: number) => this.all<Device>(
    "SELECT id, user_id, name, platform, app_version, protocol, created_at, last_seen FROM devices WHERE user_id = ? ORDER BY created_at", userId)
  deviceForToken = (token: string) => this.one<Device>(
    "SELECT id, user_id, name, platform, app_version, protocol, created_at, last_seen FROM devices WHERE token_hash = ?", tokenHash(token))

  seen(device: Device) {
    const at = now()
    this.run("UPDATE devices SET last_seen = ? WHERE id = ?", at, device.id)
    this.run("UPDATE users SET last_seen = ? WHERE id = ?", at, device.user_id)
  }

  // Notes and members

  note = (id: string) => this.one<Note>("SELECT * FROM notes WHERE id = ?", id.toUpperCase())
  noteByDoc = (docId: string) => this.one<Note>("SELECT * FROM notes WHERE doc_id = ?", docId)
  member = (noteId: string, userId: number) => this.one<Member>("SELECT * FROM members WHERE note_id = ? AND user_id = ?", noteId, userId)
  members = (noteId: string) => this.all<Member>("SELECT * FROM members WHERE note_id = ? ORDER BY shared_at, rowid", noteId)
  memberByPersonalDoc = (docId: string) => this.one<Member>("SELECT * FROM members WHERE personal_doc_id = ?", docId)
  owner = (noteId: string) => this.one<Member>("SELECT * FROM members WHERE note_id = ? AND role = 'owner'", noteId)
  notesOf = (userId: number) => this.all<Member & { doc_id: string }>(
    "SELECT m.*, n.doc_id FROM members m JOIN notes n ON n.id = m.note_id WHERE m.user_id = ? ORDER BY n.created_at", userId)
  orphans = () => this.all<Note>("SELECT * FROM notes WHERE id NOT IN (SELECT note_id FROM members WHERE role = 'owner') ORDER BY created_at")

  createNote(id: string, ownerId: number, personalDocId: string): Note {
    this.run("INSERT INTO notes (id, doc_id, created_at) VALUES (?, ?, ?)", id, noteDocId(id), now())
    this.addMember(id, ownerId, "owner", personalDocId)
    return this.note(id)!
  }

  addMember(noteId: string, userId: number, role: Role, personalDocId: string) {
    this.run("INSERT INTO members (note_id, user_id, role, personal_doc_id, shared_at) VALUES (?, ?, ?, ?, ?)", noteId, userId, role, personalDocId, now())
  }

  /** Notes a user had and doesn't any more: deleted, or they were taken off them. */
  removedNotes = (userId: number) => this.all<{ note_id: string }>("SELECT note_id FROM removals WHERE user_id = ?", userId).map((r) => r.note_id)

  /** Users (ids) who can see a note. */
  userIdsOf = (noteId: string) => this.members(noteId).map((m) => m.user_id)

  // Images

  image = (name: string) => this.one<{ name: string; uploader_id: number | null; size: number }>("SELECT * FROM images WHERE name = ?", name)

  /** Whether a user may download an image: they uploaded it, or a note they can see uses it. */
  canSeeImage(userId: number, name: string): boolean {
    return !!this.one(
      `SELECT 1 FROM images WHERE name = ? AND uploader_id = ?
       UNION SELECT 1 FROM note_images i JOIN members m ON m.note_id = i.note_id WHERE i.image = ? AND m.user_id = ?`,
      name, userId, name, userId,
    )
  }

  setNoteImages(noteId: string, images: Set<string>) {
    this.run("DELETE FROM note_images WHERE note_id = ?", noteId)
    for (const image of images) this.run("INSERT OR IGNORE INTO note_images (note_id, image) VALUES (?, ?)", noteId, image)
  }

  // Settings

  settings(userId: number): Record<string, unknown> {
    const row = this.one<{ json: string }>("SELECT json FROM settings WHERE user_id = ?", userId)
    return row ? JSON.parse(row.json) : {}
  }

  saveSettings(userId: number, settings: Record<string, unknown>) {
    this.run("INSERT INTO settings (user_id, json) VALUES (?, ?) ON CONFLICT (user_id) DO UPDATE SET json = excluded.json", userId, JSON.stringify(settings))
  }

  // Invites

  createInvite(days = 7): { code: string; expires_at: string } {
    // Five groups of four from an unambiguous alphabet: easy to read out, about 100 bits.
    const alphabet = "23456789ABCDEFGHJKLMNPQRSTUVWXYZ"
    const bytes = randomBytes(20)
    const code = [...bytes].map((b) => alphabet[b % 32]).join("").match(/.{4}/g)!.join("-")
    const expires = new Date(Date.now() + days * 86400_000).toISOString().replace(/\.\d+Z$/, "Z")
    this.run("INSERT INTO invites (code, created_at, expires_at) VALUES (?, ?, ?)", code, now(), expires)
    return { code, expires_at: expires }
  }

  invites = () => this.all<{ code: string; created_at: string; expires_at: string }>("SELECT * FROM invites WHERE expires_at > ? ORDER BY created_at", now())
  validInvite = (code: string) => this.one<{ code: string }>("SELECT code FROM invites WHERE code = ? AND expires_at > ?", code.toUpperCase().trim(), now())
}
