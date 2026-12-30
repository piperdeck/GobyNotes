import { createHash } from "node:crypto"
import { existsSync, readFileSync, renameSync, writeFileSync } from "node:fs"
import { join } from "node:path"
import { hashPassword, passwordProblem, usernameProblem, verifyPassword } from "./auth.ts"
import { PROTOCOLS, VERSION } from "./config.ts"
import { now, transaction } from "./db.ts"
import { HttpError, Router, body, json, jsonBody, noContent, str, type Ctx } from "./http.ts"
import { type Device, type Member, type User, isUuid, noteDocId } from "./store.ts"
import { bearer, type Server, type Signed } from "./server.ts"

/** The HTTP API (format/SyncFormat.md, "Protocol"). */
type ApiCtx = Ctx & Partial<Signed>

const IMAGE_TYPES: Record<string, string> = {
  png: "image/png", jpeg: "image/jpeg", gif: "image/gif", heic: "image/heic", webp: "image/webp",
  tiff: "image/tiff", pdf: "application/pdf", svg: "image/svg+xml",
}
const IMAGE_NAME = /^([0-9a-f]{32})\.(png|jpeg|gif|heic|webp|tiff|pdf|svg)$/

export function apiRoutes(s: Server): Router<ApiCtx> {
  const r = new Router<ApiCtx>()

  /** The signed-in device and user, or 401. Until the password is changed, only a few calls work. */
  function auth(c: ApiCtx, allowPasswordChange = false): Signed {
    const signed = s.signedIn(bearer(c.req))
    if (!signed) throw new HttpError(401, "signed_out", "This device isn't signed in.")
    if (signed.user.must_change_password && !allowPasswordChange) {
      throw new HttpError(403, "password_change_required", "Choose a new password to keep using this account.")
    }
    return signed
  }

  function deviceJson(d: Device, current?: Device) {
    return {
      id: d.id, name: d.name, platform: d.platform, appVersion: d.app_version, protocol: d.protocol,
      lastSeen: d.last_seen, current: d.id === current?.id,
    }
  }

  function meJson(u: User) {
    const quota = u.quota_bytes ?? s.config.userQuotaBytes
    return { ...s.profile(u), admin: !!u.admin, mustChangePassword: !!u.must_change_password, quota, used: s.store.usage(u.id) }
  }

  function noteJson(m: Member) {
    const owner = s.store.owner(m.note_id)
    return {
      id: m.note_id, document: noteDocId(m.note_id), role: m.role, personalDocument: m.personal_doc_id, sharedAt: m.shared_at,
      owner: owner ? s.profile(s.store.user(owner.user_id)!) : null,
    }
  }

  /** The device a sign-in makes, and what the client needs to start. */
  function signedInJson(token: string, device: Device, user: User) {
    return { token, device: deviceJson(device, device), user: meJson(user) }
  }

  function deviceFields(b: any) {
    const protocol = b.protocol === undefined ? null : Number(b.protocol)
    if (protocol !== null && !PROTOCOLS.includes(protocol)) {
      throw new HttpError(426, protocol < PROTOCOLS[0] ? "app_too_old" : "server_too_old",
        protocol < PROTOCOLS[0] ? "Update Goby to keep syncing." : "The server needs updating.", { protocols: PROTOCOLS })
    }
    return {
      name: str(b.deviceName, "deviceName", 100),
      platform: str(b.platform, "platform", 100),
      appVersion: typeof b.appVersion === "string" ? b.appVersion.slice(0, 40) : null,
      protocol,
    }
  }

  // Finding the server and signing in

  r.on("GET", "/api/info", (c) => json(c.res, 200, { name: s.config.name, version: VERSION, protocols: PROTOCOLS, allowsHttp: s.config.allowHttp }))

  /** Checked after a password too, or many guesses sent at once would all be answered before the first counted. */
  function checkAttempts(username: string, ip: string) {
    const wait = Math.max(s.userLimit.wait(username.toLowerCase()), s.ipLimit.wait(ip))
    if (wait) throw new HttpError(429, "too_many_attempts", "Too many attempts. Try again in a few minutes.", { retryAfter: wait })
  }

  r.on("POST", "/api/sessions", async (c) => {
    const b = await jsonBody(c.req)
    const username = str(b.username, "username", 40)
    const fields = deviceFields(b)
    checkAttempts(username, c.ip)
    const user = s.store.userNamed(username)
    const ok = await verifyPassword(String(b.password ?? ""), user?.password ?? DUMMY_HASH)
    checkAttempts(username, c.ip)
    if (!user || !ok) {
      s.userLimit.fail(username.toLowerCase())
      s.ipLimit.fail(c.ip)
      throw new HttpError(401, "wrong_password", "The username or password is wrong.")
    }
    if (s.store.isLocked(user)) throw new HttpError(403, "locked", "This account is locked.", { until: user.locked_until })
    s.userLimit.clear(username.toLowerCase())
    const { token, device } = s.store.createDevice(user.id, fields)
    json(c.res, 201, signedInJson(token, device, user))
  })

  r.on("POST", "/api/invites/:code/accept", async (c) => {
    const b = await jsonBody(c.req)
    const wait = s.ipLimit.wait(c.ip)
    if (wait) throw new HttpError(429, "too_many_attempts", "Too many attempts. Try again in a few minutes.", { retryAfter: wait })
    const invite = s.store.validInvite(c.params.code)
    if (!invite) {
      s.ipLimit.fail(c.ip)
      throw new HttpError(404, "invite_invalid", "That invite code isn't valid, or has expired.")
    }
    const problem = usernameProblem(b.username) ?? passwordProblem(b.password)
    if (problem) throw new HttpError(400, "bad_request", problem)
    const fields = deviceFields(b)
    const displayName = str(b.displayName, "displayName", 100)
    const passwordHash = await hashPassword(b.password)
    const created = transaction(s.db, () => {
      if (!s.store.validInvite(invite.code)) throw new HttpError(404, "invite_invalid", "That invite code isn't valid, or has expired.")
      if (s.store.userNamed(b.username)) throw new HttpError(409, "username_taken", "That username is taken.")
      s.store.run("DELETE FROM invites WHERE code = ?", invite.code)
      const user = s.store.createUser({ username: b.username, displayName, passwordHash })
      return { user, ...s.store.createDevice(user.id, fields) }
    })
    json(c.res, 201, signedInJson(created.token, created.device, created.user))
  })

  // The account

  r.on("GET", "/api/me", (c) => json(c.res, 200, meJson(auth(c, true).user)))

  r.on("PATCH", "/api/me", async (c) => {
    const { user } = auth(c)
    const b = await jsonBody(c.req, 2 * 1024 * 1024)
    if ("displayName" in b) s.store.run("UPDATE users SET display_name = ? WHERE id = ?", str(b.displayName, "displayName", 100), user.id)
    if ("color" in b) {
      if (typeof b.color !== "string" || !/^#[0-9A-Fa-f]{6}$/.test(b.color)) throw new HttpError(400, "bad_request", "A color is “#RRGGBB”.")
      s.store.run("UPDATE users SET color = ? WHERE id = ?", b.color.toUpperCase(), user.id)
    }
    if ("photo" in b) {
      // A square PNG or JPEG, base64, up to 1 MB; null removes it.
      const photo = b.photo === null ? null : Buffer.from(str(b.photo, "photo", 1_400_000), "base64")
      if (photo && !isPngOrJpeg(photo)) throw new HttpError(400, "bad_request", "A photo is a PNG or JPEG.")
      s.store.run("UPDATE users SET photo = ? WHERE id = ?", photo, user.id)
    }
    json(c.res, 200, meJson(s.store.user(user.id)!))
  })

  r.on("GET", "/api/users/:username/photo", (c) => {
    auth(c)
    const u = s.store.userNamed(c.params.username)
    if (!u?.photo) throw new HttpError(404, "not_found", "No photo.")
    const png = isPng(Buffer.from(u.photo))
    c.res.writeHead(200, { "content-type": png ? "image/png" : "image/jpeg", "cache-control": "private, max-age=86400" })
    c.res.end(c.req.method === "HEAD" ? undefined : Buffer.from(u.photo))
  })

  r.on("GET", "/api/users", (c) => {
    auth(c)
    const query = (c.url.searchParams.get("query") ?? "").trim()
    json(c.res, 200, query ? s.store.searchUsers(query.slice(0, 100)).map((u) => s.profile(u)) : [])
  })

  r.on("POST", "/api/password", async (c) => {
    const { user } = auth(c, true)
    const b = await jsonBody(c.req)
    checkAttempts(user.username, c.ip)
    const ok = await verifyPassword(String(b.current ?? ""), user.password)
    checkAttempts(user.username, c.ip)
    if (!ok) {
      s.userLimit.fail(user.username.toLowerCase())
      s.ipLimit.fail(c.ip)
      throw new HttpError(401, "wrong_password", "The current password is wrong.")
    }
    const problem = passwordProblem(b.new)
    if (problem) throw new HttpError(400, "bad_request", problem)
    s.store.run("UPDATE users SET password = ?, must_change_password = 0 WHERE id = ?", await hashPassword(b.new), user.id)
    json(c.res, 200, meJson(s.store.user(user.id)!))
  })

  // Devices

  r.on("GET", "/api/devices", (c) => {
    const { user, device } = auth(c)
    json(c.res, 200, s.store.devices(user.id).map((d) => deviceJson(d, device)))
  })

  function ownDevice(c: ApiCtx, signed: Signed): Device {
    const id = c.params.id === "current" ? signed.device.id : c.params.id
    const d = s.store.device(id)
    if (!d || d.user_id !== signed.user.id) throw new HttpError(404, "not_found", "There's no such device.")
    return d
  }

  r.on("PATCH", "/api/devices/:id", async (c) => {
    const signed = auth(c)
    const d = ownDevice(c, signed)
    const b = await jsonBody(c.req)
    if ("name" in b) s.store.run("UPDATE devices SET name = ? WHERE id = ?", str(b.name, "name", 100), d.id)
    if ("appVersion" in b) s.store.run("UPDATE devices SET app_version = ? WHERE id = ?", String(b.appVersion).slice(0, 40), d.id)
    if ("protocol" in b) s.store.run("UPDATE devices SET protocol = ? WHERE id = ?", Number(b.protocol) || null, d.id)
    json(c.res, 200, deviceJson(s.store.device(d.id)!, signed.device))
  })

  r.on("DELETE", "/api/devices/:id", (c) => {
    const signed = s.signedIn(bearer(c.req))
    if (!signed) throw new HttpError(401, "signed_out", "This device isn't signed in.")
    s.signOutDevice(ownDevice(c, signed).id)
    noContent(c.res)
  })

  // Settings: one JSON object per account. PUT merges keys into it; a null value removes one.

  r.on("GET", "/api/settings", (c) => json(c.res, 200, s.store.settings(auth(c).user.id)))

  r.on("PUT", "/api/settings", async (c) => {
    const { user, device } = auth(c)
    const settings = s.store.settings(user.id)
    for (const [k, v] of Object.entries(await jsonBody(c.req))) {
      if (v === null) delete settings[k]
      else settings[k] = v
    }
    s.store.saveSettings(user.id, settings)
    s.live.notice(s.deviceIds([user.id]).filter((d) => d !== device.id), { kind: "settings" })
    json(c.res, 200, settings)
  })

  // Notes

  r.on("GET", "/api/notes", (c) => {
    const { user } = auth(c)
    json(c.res, 200, s.store.notesOf(user.id).map(noteJson))
  })

  r.on("GET", "/api/notes/removed", (c) => json(c.res, 200, s.store.removedNotes(auth(c).user.id)))

  r.on("POST", "/api/notes", async (c) => {
    const { user, device } = auth(c)
    const b = await jsonBody(c.req)
    const id = str(b.id, "id", 36).toUpperCase()
    if (!isUuid(id)) throw new HttpError(400, "bad_request", "A note's ID is a UUID.")
    const existing = s.store.member(id, user.id)
    if (existing) return json(c.res, 200, noteJson(existing))
    if (s.store.note(id)) throw new HttpError(409, "note_taken", "Another account has a note with this ID.")
    const personal = await s.newPersonalDocument()
    try {
      transaction(s.db, () => s.store.createNote(id, user.id, personal))
    } catch (e) {
      s.deleteDocument(personal)
      if (s.store.member(id, user.id)) return json(c.res, 200, noteJson(s.store.member(id, user.id)!))
      throw s.store.note(id) ? new HttpError(409, "note_taken", "Another account has a note with this ID.") : e
    }
    s.announcing.set(id, device.id)
    json(c.res, 201, noteJson(s.store.member(id, user.id)!))
  })

  r.on("DELETE", "/api/notes/:id", (c) => {
    const { user } = auth(c)
    const id = c.params.id.toUpperCase()
    const m = s.store.member(id, user.id)
    // Already gone (or never theirs): it worked, so a queued call can be retried.
    if (!m) return noContent(c.res)
    if (m.role === "owner") {
      const others = s.store.userIdsOf(id)
      s.deleteNote(id)
      s.notify(others, { kind: "deleted", note: id, by: s.profile(user) })
    } else {
      const owner = s.store.owner(id)
      s.removeMember(id, user.id)
      if (owner) s.notify([owner.user_id], { kind: "left", note: id, user: s.profile(user) })
      s.notify([user.id], { kind: "removed", note: id })
    }
    noContent(c.res)
  })

  // Sharing

  function memberOf(c: ApiCtx, userId: number) {
    const m = s.store.member(c.params.id.toUpperCase(), userId)
    if (!m) throw new HttpError(404, "not_found", "There's no such note.")
    return m
  }

  function sharesJson(noteId: string) {
    return s.store.members(noteId).map((m) => ({ user: s.profile(s.store.user(m.user_id)!), role: m.role, sharedAt: m.shared_at }))
  }

  r.on("GET", "/api/notes/:id/shares", (c) => {
    const m = memberOf(c, auth(c).user.id)
    json(c.res, 200, sharesJson(m.note_id))
  })

  r.on("PUT", "/api/notes/:id/shares", async (c) => {
    const { user } = auth(c)
    const m = memberOf(c, user.id)
    if (m.role !== "owner") throw new HttpError(403, "not_owner", "Only the note's owner can share it.")
    const b = await jsonBody(c.req)
    const role = b.role
    if (!["editor", "viewer", "owner"].includes(role)) throw new HttpError(400, "bad_request", "A role is “editor”, “viewer” or “owner”.")
    const other = s.store.userNamed(str(b.username, "username", 40))
    if (!other) throw new HttpError(404, "no_such_user", "There's nobody with that username on this server.")
    if (other.id === user.id) throw new HttpError(400, "bad_request", "That's you.")
    if (role === "owner") {
      // Make Owner: only someone it's already shared with. The old owner becomes an editor.
      if (!s.store.member(m.note_id, other.id)) throw new HttpError(400, "bad_request", "Share the note with them first.")
      transaction(s.db, () => {
        s.store.run("UPDATE members SET role = 'editor' WHERE note_id = ? AND user_id = ?", m.note_id, user.id)
        s.store.run("UPDATE members SET role = 'owner' WHERE note_id = ? AND user_id = ?", m.note_id, other.id)
      })
      s.sync.recheck([s.store.note(m.note_id)!.doc_id])
      s.notify(s.store.userIdsOf(m.note_id), { kind: "owner", note: m.note_id, owner: s.profile(other) })
    } else {
      const isNew = await s.share(m.note_id, other, role)
      s.notify([other.id], isNew
        ? { kind: "shared", note: m.note_id, by: s.profile(user), role, title: s.noteTitle(m.note_id) }
        : { kind: "role", note: m.note_id, role })
    }
    json(c.res, 200, sharesJson(m.note_id))
  })

  r.on("DELETE", "/api/notes/:id/shares/:username", (c) => {
    const { user } = auth(c)
    const m = memberOf(c, user.id)
    if (m.role !== "owner") throw new HttpError(403, "not_owner", "Only the note's owner can change who it's shared with.")
    const other = s.store.userNamed(c.params.username)
    if (other && other.id !== user.id && s.store.member(m.note_id, other.id)) {
      s.removeMember(m.note_id, other.id)
      s.notify([other.id], { kind: "removed", note: m.note_id })
    }
    json(c.res, 200, sharesJson(m.note_id))
  })

  // Images

  r.on("POST", "/api/images/missing", async (c) => {
    auth(c)
    const { names } = await jsonBody(c.req)
    if (!Array.isArray(names) || names.some((n) => typeof n !== "string")) throw new HttpError(400, "bad_request", "“names” is a list of images' names.")
    json(c.res, 200, names.filter((n) => !s.store.image(n)))
  })

  r.on("PUT", "/api/images/:name", async (c) => {
    const { user } = auth(c)
    const match = IMAGE_NAME.exec(c.params.name)
    if (!match) throw new HttpError(400, "bad_name", "An image's name is 32 hex digits of its SHA-256 and its extension.")
    const data = await body(c.req, s.config.maxImageBytes)
    if (createHash("sha256").update(data).digest("hex").slice(0, 32) !== match[1]) {
      throw new HttpError(400, "hash_mismatch", "The image doesn't match its name.")
    }
    if (s.store.image(c.params.name)) return noContent(c.res)
    const quota = user.quota_bytes ?? s.config.userQuotaBytes
    if (quota !== null && s.store.usage(user.id) + data.length > quota) throw new HttpError(507, "storage_full", "Your storage is full.")
    const path = join(s.config.dataDir, "images", c.params.name)
    if (!existsSync(path)) {
      writeFileSync(path + ".part", data)
      renameSync(path + ".part", path)
    }
    s.store.run("INSERT OR IGNORE INTO images (name, uploader_id, size, created_at) VALUES (?, ?, ?, ?)", c.params.name, user.id, data.length, now())
    c.res.writeHead(201).end()
  })

  r.on("GET", "/api/images/:name", (c) => {
    const { user } = auth(c)
    const match = IMAGE_NAME.exec(c.params.name)
    if (!match || !s.store.image(c.params.name) || !s.store.canSeeImage(user.id, c.params.name)) {
      throw new HttpError(404, "not_found", "There's no such image.")
    }
    const data = readFileSync(join(s.config.dataDir, "images", c.params.name))
    c.res.writeHead(200, {
      "content-type": IMAGE_TYPES[match[2]], "content-length": data.length,
      "cache-control": "private, max-age=31536000, immutable", "content-security-policy": "default-src 'none'",
      "x-content-type-options": "nosniff",
    })
    c.res.end(c.req.method === "HEAD" ? undefined : data)
  })

  return r
}

// A hash of a random password, so a wrong username takes as long as a wrong password.
const DUMMY_HASH = "$argon2id$v=19$m=19456,t=2,p=1$c3RpY2tsZXJzdGlja2xlcg$Qw3m0lJ8GzqT1Xh2C1jRUhJ3gHqvPq1L5n9Cz7cJm1A"

const isPng = (b: Buffer) => b.subarray(0, 8).equals(Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]))
const isPngOrJpeg = (b: Buffer) => isPng(b) || (b[0] === 0xff && b[1] === 0xd8 && b[2] === 0xff)
