import { createHash } from "node:crypto"
import { execFileSync } from "node:child_process"
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync } from "node:fs"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { after, before, test } from "node:test"
import assert from "node:assert/strict"
import { proxies } from "../src/config.ts"
import { noteDocId } from "../src/store.ts"
import { call, client, live, signIn, startServer, until, user, type T, type DocumentId } from "./helpers.ts"

const fixtures = new URL("../../../format/fixtures/", import.meta.url).pathname
let t: T

before(async () => (t = await startServer()))
after(async () => t.stop())

test("GET /api/info needs no sign-in", async () => {
  const r = await call(t, "GET", "/api/info")
  assert.equal(r.status, 200)
  assert.deepEqual(Object.keys(r.json).sort(), ["allowsHttp", "name", "protocols", "version"])
  assert.equal(r.json.name, "Test server")
  assert.deepEqual(r.json.protocols, [4])
})

test("signing in: wrong passwords, rate limits per username, too-old apps, and every other call needs a token", async () => {
  await user(t, "rate")
  for (let i = 0; i < 5; i++) assert.equal((await call(t, "POST", "/api/sessions", null, { username: "rate", password: "wrong-password", deviceName: "x", platform: "macOS" })).status, 401)
  const limited = await call(t, "POST", "/api/sessions", null, { username: "RATE", password: "rate-password", deviceName: "x", platform: "macOS" })
  assert.equal(limited.status, 429)
  assert.ok(Number(limited.headers.get("retry-after")) > 0)
  assert.equal((await call(t, "POST", "/api/sessions", null, { username: "nobody", password: "whatever-it-is", deviceName: "x", platform: "macOS" })).status, 401)
  assert.equal((await call(t, "POST", "/api/sessions", null, { username: "nobody", password: "whatever-it-is", deviceName: "x", platform: "macOS", protocol: 0 })).json.error, "app_too_old")
  assert.equal((await call(t, "POST", "/api/sessions", null, { username: "nobody", password: "whatever-it-is", deviceName: "x", platform: "macOS", protocol: 9 })).json.error, "server_too_old")
  for (const path of ["/api/me", "/api/notes", "/api/devices", "/api/settings", "/api/users?query=a"]) {
    assert.equal((await call(t, "GET", path)).status, 401, path)
    assert.equal((await call(t, "GET", path, "not-a-token")).status, 401, path)
  }
})

test("the profile, other people's profiles, and changing the password", async () => {
  const p = await user(t, "prof")
  const me = (await call(t, "GET", "/api/me", p.token)).json
  assert.deepEqual([me.username, me.displayName, me.admin, me.quota, me.photo], ["prof", "PROF", false, null, null])
  const photo = Buffer.from("89504e470d0a1a0a0000000d49484452", "hex") // the start of a PNG is enough to be one
  const changed = (await call(t, "PATCH", "/api/me", p.token, { displayName: "Pat", color: "#12a594", photo: photo.toString("base64") })).json
  assert.equal(changed.displayName, "Pat")
  assert.equal(changed.color, "#12A594")
  assert.match(changed.photo, /^\/api\/users\/prof\/photo\?v=/)
  const got = await fetch(t.base + changed.photo, { headers: { authorization: `Bearer ${p.token}` } })
  assert.equal(got.headers.get("content-type"), "image/png")
  assert.equal((await call(t, "PATCH", "/api/me", p.token, { photo: Buffer.from("<svg/>").toString("base64") })).status, 400)
  assert.equal((await call(t, "PATCH", "/api/me", p.token, { color: "red" })).status, 400)
  assert.deepEqual((await call(t, "GET", "/api/users?query=pa", p.token)).json.map((u: any) => u.username), ["prof"])
  assert.deepEqual((await call(t, "GET", "/api/users?query=%25", p.token)).json, [])

  assert.equal((await call(t, "POST", "/api/password", p.token, { current: "nope", new: "a-new-password" })).status, 401)
  assert.equal((await call(t, "POST", "/api/password", p.token, { current: p.password, new: "short" })).status, 400)
  assert.equal((await call(t, "POST", "/api/password", p.token, { current: p.password, new: "a-new-password" })).status, 200)
  await signIn(t, "prof", "a-new-password")
})

test("devices: listed, renamed, signed out from another device", async () => {
  const mac = await user(t, "dev")
  const phone = await signIn(t, "dev", undefined, "Dev's Pixel")
  const list = (await call(t, "GET", "/api/devices", mac.token)).json
  assert.deepEqual(list.map((d: any) => [d.name, d.current]), [["dev's Mac", true], ["Dev's Pixel", false]])
  assert.equal((await call(t, "PATCH", "/api/devices/current", phone.token, { name: "Pixel 8 Pro" })).json.name, "Pixel 8 Pro")
  const other = await user(t, "dev-other")
  assert.equal((await call(t, "DELETE", `/api/devices/${phone.device.id}`, other.token)).status, 404)
  assert.equal((await call(t, "DELETE", `/api/devices/${phone.device.id}`, mac.token)).status, 204)
  assert.equal((await call(t, "GET", "/api/me", phone.token)).status, 401)
})

test("settings merge key by key, and the account's other devices hear about it", async () => {
  const a = await user(t, "set")
  const b = await signIn(t, "set", undefined, "set's Pixel")
  const l = await live(t, b.token)
  assert.deepEqual((await call(t, "PUT", "/api/settings", a.token, { defaultColor: "mint", spellChecking: true })).json, { defaultColor: "mint", spellChecking: true })
  assert.deepEqual((await call(t, "PUT", "/api/settings", b.token, { spellChecking: null, widgetAliases: { s: "sum" } })).json, { defaultColor: "mint", widgetAliases: { s: "sum" } })
  assert.deepEqual((await call(t, "GET", "/api/settings", a.token)).json, { defaultColor: "mint", widgetAliases: { s: "sum" } })
  await until(() => l.messages.some((m) => m.kind === "settings"), 2000, "the settings notice")
  l.close()
})

test("images: the name must be the hash, the size is limited, and only people who can see a note using it can download it", async () => {
  const owner = await user(t, "img")
  const sharee = await user(t, "img-s")
  const stranger = await user(t, "img-x")
  const data = Buffer.from("GIF89a, or close enough for a test")
  const name = createHash("sha256").update(data).digest("hex").slice(0, 32) + ".gif"
  assert.equal((await call(t, "PUT", `/api/images/${"0".repeat(32)}.gif`, owner.token, new Uint8Array(data))).json.error, "hash_mismatch")
  assert.equal((await call(t, "PUT", "/api/images/../../etc.gif", owner.token, new Uint8Array(data))).status, 404)
  assert.equal((await call(t, "PUT", `/api/images/${name.replace(".gif", ".exe")}`, owner.token, new Uint8Array(data))).json.error, "bad_name")
  assert.equal((await call(t, "PUT", `/api/images/${name}`, owner.token, new Uint8Array(data))).status, 201)
  assert.equal((await call(t, "PUT", `/api/images/${name}`, stranger.token, new Uint8Array(data))).status, 204)
  const big = Buffer.alloc(1024 * 1024 + 1)
  const bigName = createHash("sha256").update(big).digest("hex").slice(0, 32) + ".png"
  assert.equal((await call(t, "PUT", `/api/images/${bigName}`, owner.token, new Uint8Array(big))).json.error, "too_large")

  const got = await call(t, "GET", `/api/images/${name}`, owner.token)
  assert.equal(got.status, 200)
  assert.equal(got.headers.get("content-type"), "image/gif")
  assert.equal((await call(t, "GET", `/api/images/${name}`, sharee.token)).status, 404)

  // Once a note the sharee can see uses it, they can have it.
  const id = "AAAAAAAA-0000-4000-8000-000000000001"
  await call(t, "POST", "/api/notes", owner.token, { id })
  await call(t, "PUT", `/api/notes/${id}/shares`, owner.token, { username: "img-s", role: "viewer" })
  const c = await client(t, owner.token)
  const h = c.repo.import(readFileSync(`${fixtures}sync/objects.shared.automerge`), { docId: noteDocId(id) as DocumentId })
  h.doneLoading()
  h.change((d: any) => { d.objects["images/0123456789abcdef"] = { file: name, alignment: "left" } })
  await until(async () => (await call(t, "GET", `/api/images/${name}`, sharee.token)).status === 200, 3000, "the sharee to see the image")
  assert.equal((await call(t, "GET", `/api/images/${name}`, stranger.token)).status, 404)
  // One in a checklist widget counts as the note's too.
  h.change((d: any) => { delete d.objects["images/0123456789abcdef"] })
  await until(async () => (await call(t, "GET", `/api/images/${name}`, sharee.token)).status === 404, 3000, "the image to be gone")
  h.change((d: any) => {
    d.objects["widgets/0123456789abcdef"] = { kind: "checklist", content: { objects: { "images/0123456789abcdef": { file: name, alignment: "left" } } } }
  })
  await until(async () => (await call(t, "GET", `/api/images/${name}`, sharee.token)).status === 200, 3000, "the sharee to see the list's image")
  c.close()
})

test("a quota stops images, not notes", async () => {
  const q = await user(t, "quota")
  t.server.store.run("UPDATE users SET quota_bytes = 10 WHERE username = 'quota'")
  const data = Buffer.from("more than ten bytes of image")
  const name = createHash("sha256").update(data).digest("hex").slice(0, 32) + ".png"
  assert.equal((await call(t, "PUT", `/api/images/${name}`, q.token, new Uint8Array(data))).json.error, "storage_full")
  assert.equal((await call(t, "GET", "/api/me", q.token)).json.quota, 10)
})

test("invites: one use, then gone; usernames are unique ignoring case", async () => {
  const code = t.server.store.createInvite().code
  const join = (username: string, c = code) =>
    call(t, "POST", `/api/invites/${c}/accept`, null, { username, displayName: "New", password: "long-enough-pw", deviceName: "x", platform: "Android" })
  await user(t, "Taken")
  assert.equal((await join("taken")).json.error, "username_taken")
  assert.equal((await join("bad name")).status, 400)
  const ok = await join("newbie")
  assert.equal(ok.status, 201)
  assert.equal(ok.json.user.username, "newbie")
  assert.equal((await join("another")).json.error, "invite_invalid")
  assert.equal((await join("another", "NOPE-NOPE")).json.error, "invite_invalid")
})

test("a temporary password must be changed before anything else", async () => {
  const { hashPassword } = await import("../src/auth.ts")
  t.server.store.createUser({ username: "temp", displayName: "Temp", passwordHash: await hashPassword("temporary-pw"), mustChangePassword: true })
  const s = await signIn(t, "temp", "temporary-pw")
  assert.equal((await call(t, "GET", "/api/me", s.token)).json.mustChangePassword, true)
  assert.equal((await call(t, "GET", "/api/notes", s.token)).json.error, "password_change_required")
  assert.equal((await call(t, "POST", "/api/password", s.token, { current: "temporary-pw", new: "my-own-password" })).status, 200)
  assert.equal((await call(t, "GET", "/api/notes", s.token)).status, 200)
})

test("deleting a user hands their shared notes to the first sharee and orphans the rest", async () => {
  const gone = await user(t, "gone")
  await user(t, "first")
  await user(t, "second")
  const shared = "BBBBBBBB-0000-4000-8000-000000000001", alone = "BBBBBBBB-0000-4000-8000-000000000002", theirs = "BBBBBBBB-0000-4000-8000-000000000003"
  await call(t, "POST", "/api/notes", gone.token, { id: shared })
  await call(t, "POST", "/api/notes", gone.token, { id: alone })
  await call(t, "PUT", `/api/notes/${shared}/shares`, gone.token, { username: "first", role: "viewer" })
  await call(t, "PUT", `/api/notes/${shared}/shares`, gone.token, { username: "second", role: "editor" })
  const second = await signIn(t, "second")
  await call(t, "POST", "/api/notes", second.token, { id: theirs })
  await call(t, "PUT", `/api/notes/${theirs}/shares`, second.token, { username: "gone", role: "editor" })
  const l = await live(t, second.token)

  t.server.deleteUser(t.server.store.userNamed("gone")!.id)
  const roles = (id: string) => t.server.store.members(id).map((m) => [t.server.store.user(m.user_id)!.username, m.role])
  assert.deepEqual(roles(shared), [["first", "owner"], ["second", "editor"]])
  assert.deepEqual(roles(theirs), [["second", "owner"]])
  assert.deepEqual(t.server.store.orphans().map((n) => [n.id, n.former_owner]), [[alone, "gone"]])
  assert.equal((await call(t, "GET", "/api/me", gone.token)).status, 401)
  await until(() => l.messages.some((m) => m.kind === "owner" && m.owner.username === "first") && l.messages.some((m) => m.kind === "left" && m.user.username === "gone"), 2000, "notices")
  l.close()
})

test("the last admin can't be deleted", async () => {
  // This server's only admin so far.
  await user(t, "boss", { admin: true })
  assert.throws(() => t.server.deleteUser(t.server.store.userNamed("boss")!.id), /at least one admin/)
})

test("locking signs out every device and stops signing in until unlocked", async () => {
  const l = await user(t, "locked")
  const sock = await live(t, l.token)
  t.server.lockUser(t.server.store.userNamed("locked")!.id, "9999-12-31T00:00:00Z")
  await until(() => sock.messages.some((m) => m.kind === "locked"), 2000, "the locked notice")
  assert.equal((await call(t, "GET", "/api/me", l.token)).status, 401)
  assert.equal((await call(t, "POST", "/api/sessions", null, { username: "locked", password: l.password, deviceName: "x", platform: "macOS" })).json.error, "locked")
  t.server.store.run("UPDATE users SET locked_until = NULL WHERE username = 'locked'")
  await signIn(t, "locked")
})

test("plain HTTP is refused unless allowed, except /api/info; HTTPS through a trusted proxy is fine", async () => {
  const s = await startServer({ allowHttp: false, trustedProxies: proxies("127.0.0.1,::1") })
  try {
    assert.equal((await call(s, "GET", "/api/info")).json.allowsHttp, false)
    assert.equal((await call(s, "POST", "/api/sessions", null, {})).json.error, "https_required")
    assert.equal((await fetch(s.base + "/admin")).status, 403)
    const viaProxy = await call(s, "POST", "/api/sessions", null, { username: "x", password: "y", deviceName: "d", platform: "p" }, { "x-forwarded-proto": "https" })
    assert.equal(viaProxy.status, 401) // it got as far as checking the password
  } finally {
    await s.stop()
  }
  const untrusted = await startServer({ allowHttp: false })
  try {
    assert.equal((await call(untrusted, "GET", "/api/me", null, undefined, { "x-forwarded-proto": "https" })).json.error, "https_required")
  } finally {
    await untrusted.stop()
  }
})

test("the admin panel: first-run setup, signing in, invites, users", async () => {
  const s = await startServer()
  try {
    assert.ok(s.server.setupToken)
    assert.equal((await fetch(`${s.base}/admin/setup/wrong`)).status, 404)
    const form = (o: Record<string, string>) => ({ method: "POST", body: new URLSearchParams(o), redirect: "manual" as const })
    const made = await fetch(`${s.base}/admin/setup/${s.server.setupToken}`, form({ username: "root", displayName: "Root", password: "root-password" }))
    assert.equal(made.status, 303)
    const cookie = made.headers.get("set-cookie")!.split(";")[0]
    assert.equal(s.server.store.userNamed("root")!.admin, 1)
    assert.equal(s.server.setupToken, null)

    const dash = await (await fetch(`${s.base}/admin`, { headers: { cookie } })).text()
    assert.match(dash, /Make Invite Code/)
    const csrf = /name="csrf" value="([\w-]+)"/.exec(dash)![1]
    const noCsrf = await fetch(`${s.base}/admin/invites`, { ...form({}), headers: { cookie } })
    assert.equal(noCsrf.status, 403)
    const inv = await fetch(`${s.base}/admin/invites`, { ...form({ csrf }), headers: { cookie } })
    assert.match(inv.headers.get("location")!, /^\/admin\?invite=/)
    assert.equal(s.server.store.invites().length, 1)

    const created = await fetch(`${s.base}/admin/users`, { ...form({ csrf, username: "kid", displayName: "Kid", password: "temporary-pw" }), headers: { cookie } })
    assert.equal(created.status, 303)
    assert.equal(s.server.store.userNamed("kid")!.must_change_password, 1)
    const page = await (await fetch(s.base + created.headers.get("location"), { headers: { cookie } })).text()
    assert.match(page, /Delete User/)
    // Non-admins can't sign in to it.
    const kidLogin = await fetch(`${s.base}/admin/login`, form({ username: "kid", password: "temporary-pw" }))
    assert.equal(kidLogin.status, 403)
    // Deleting needs the username typed.
    const kid = s.server.store.userNamed("kid")!
    assert.equal((await fetch(`${s.base}/admin/users/${kid.id}/delete`, { ...form({ csrf, confirm: "nope" }), headers: { cookie } })).status, 400)
    assert.equal((await fetch(`${s.base}/admin/users/${kid.id}/delete`, { ...form({ csrf, confirm: "KID" }), headers: { cookie } })).status, 303)
    assert.equal(s.server.store.userNamed("kid"), undefined)
  } finally {
    await s.stop()
  }
})

test("export writes a user's notes as note files with their images, and backup a tar", async () => {
  const s = await startServer()
  const out = mkdtempSync(join(tmpdir(), "goby-export-"))
  try {
    const a = await user(s, "exp")
    const id = "00000000-0000-4000-8000-000000000003" // text.json
    const r = await call(s, "POST", "/api/notes", a.token, { id })
    const c = await client(s, a.token)
    c.repo.import(readFileSync(`${fixtures}sync/text.shared.automerge`), { docId: noteDocId(id) as DocumentId }).doneLoading()
    const personal = await c.repo.find<any>(r.json.personalDocument)
    const theirs = (await import("@automerge/automerge")).load<any>(readFileSync(`${fixtures}sync/text.personal.automerge`))
    personal.change((d: any) => Object.assign(d.props, JSON.parse(JSON.stringify(theirs.props))))
    await until(() => s.server.document(r.json.personalDocument)?.props?.fontSize === 14, 3000, "the personal document")
    // Each change is stored as it arrives.
    await until(() => s.server.document(noteDocId(id))?.text?.length > 0, 3000, "the shared document")
    c.close()

    const main = new URL("../src/main.ts", import.meta.url).pathname
    const env = { ...process.env, GOBY_DATA: (s.server.config.dataDir) }
    execFileSync("node", [main, "export", "exp", out], { env })
    const want = JSON.parse(readFileSync(`${fixtures}notes/text.json`, "utf8"))
    const got = JSON.parse(readFileSync(join(out, "Notes", `${id}.json`), "utf8"))
    // Folds need the personal document's cursors, which this test copied as values only; the rest is the note.
    delete want.collapsed
    delete got.collapsed
    assert.deepEqual(got, want)

    execFileSync("node", [main, "backup", join(out, "backup.tar")], { env })
    const listing = execFileSync("tar", ["-tf", join(out, "backup.tar")]).toString()
    assert.match(listing, /goby\.db/)
    assert.match(listing, /images\//)
    assert.ok(existsSync(join(out, "backup.tar")))
  } finally {
    rmSync(out, { recursive: true, force: true })
    await s.stop()
  }
})

test("notes a user was taken off are listed, and images the server doesn't have", async () => {
  const s = await startServer()
  try {
    const [a, b] = [await user(s, "own"), await user(s, "member")]
    const [left, gone] = ["00000000-0000-4000-8000-0000000000A1", "00000000-0000-4000-8000-0000000000A2"]
    const removed = async (u: typeof a) => (await call(s, "GET", "/api/notes/removed", u.token)).json.sort()
    for (const id of [left, gone]) {
      await call(s, "POST", "/api/notes", a.token, { id })
      await call(s, "PUT", `/api/notes/${id}/shares`, a.token, { username: "member", role: "editor" })
    }
    assert.deepEqual(await removed(b), [])
    await call(s, "DELETE", `/api/notes/${left}/shares/member`, a.token)
    await call(s, "DELETE", `/api/notes/${gone}`, a.token)
    assert.deepEqual([await removed(a), await removed(b)], [[gone], [left, gone]])
    await call(s, "PUT", `/api/notes/${left}/shares`, a.token, { username: "member", role: "viewer" })
    assert.deepEqual(await removed(b), [gone], "shared again")
    s.server.deleteUser(s.server.store.userNamed("member")!.id)
    assert.equal((s.server.db.prepare("SELECT COUNT(*) AS n FROM removals").get() as any).n, 1, "a deleted user leaves none behind")

    const bytes = Buffer.from("image"), name = createHash("sha256").update(bytes).digest("hex").slice(0, 32) + ".png"
    await call(s, "PUT", `/api/images/${name}`, a.token, bytes)
    const other = "0".repeat(32) + ".png"
    assert.deepEqual((await call(s, "POST", "/api/images/missing", a.token, { names: [name, other] })).json, [other])
    assert.equal((await call(s, "POST", "/api/images/missing", a.token, { names: 1 })).status, 400)
    assert.equal((await call(s, "POST", "/api/images/missing", null, { names: [] })).status, 401)
  } finally {
    await s.stop()
  }
})
