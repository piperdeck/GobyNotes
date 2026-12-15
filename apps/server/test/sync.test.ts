import * as A from "@automerge/automerge"
import { readFileSync } from "node:fs"
import { after, before, test } from "node:test"
import assert from "node:assert/strict"
import { WebSocket } from "ws"
import { noteDocId } from "../src/store.ts"
import { note, noteFile } from "../src/mapping.ts"
import { call, client, live, startServer, until, user, sleep, type T, type DocumentId } from "./helpers.ts"

/** Scripted devices against a real server: uploading, sharing, permissions, live notices and DELETE. */
const fixtures = new URL("../../../format/fixtures/", import.meta.url).pathname
const NOTE = "00000000-0000-4000-8000-000000000004" // objects.json's id
let t: T

before(async () => (t = await startServer()))
after(async () => t.stop())

async function upload(token: string, id: string, fixture = "objects") {
  const r = await call(t, "POST", "/api/notes", token, { id })
  assert.equal(r.status, 201, r.text)
  const c = await client(t, token)
  const docId = noteDocId(id) as DocumentId
  c.repo.import(readFileSync(`${fixtures}sync/${fixture}.shared.automerge`), { docId }).doneLoading()
  await until(() => t.server.document(docId)?.text?.length > 0, 5000, "the upload")
  return { c, docId, entry: r.json }
}

test("a note goes up from one device and down to another of the same account, and its personal document too", async () => {
  const alex = await user(t, "alex")
  const { c, docId, entry } = await upload(alex.token, NOTE)
  assert.equal(entry.role, "owner")
  assert.equal(entry.document, docId)
  assert.ok(entry.personalDocument)

  const phone = await user(t, "alex2").then(() => call(t, "POST", "/api/sessions", null, { username: "alex", password: alex.password, deviceName: "Alex's Pixel", platform: "Android" }))
  const other = await client(t, phone.json.token)
  try {
    const handle = await other.repo.find(docId)
    const personal = await other.repo.find(entry.personalDocument as DocumentId)
    const device = JSON.parse(readFileSync(`${fixtures}notes/objects.json`, "utf8"))
    // The server's empty personal document reads with the format's defaults; the device keys are its own.
    const got = note(handle.doc(), personal.doc(), device)
    assert.equal(got.text, device.text)
    assert.deepEqual(got.links, device.links)
    assert.deepEqual(got.styles, device.styles)
    assert.deepEqual(personal.doc(), { props: {}, collapsed: [] })
    // The server reads the same note (it never writes it).
    assert.equal(noteFile(note(t.server.document(docId)!, null, device)).length > 0, true)
  } finally {
    // Open clients would keep the server from stopping, so a failure would hang the run.
    c.close()
    other.close()
  }
})

test("a new note is announced to its owner's other devices once its document has arrived", async () => {
  const mac = await user(t, "cr-a")
  const phone = await call(t, "POST", "/api/sessions", null, { username: "cr-a", password: mac.password, deviceName: "cr-a's Pixel", platform: "Android" })
  const [macLive, phoneLive] = [await live(t, mac.token), await live(t, phone.json.token)]
  const id = "6A1E5B2C-0000-4000-8000-000000000001"
  let arrivedFirst = false
  const watching = until(() => {
    const told = phoneLive.messages.some((m) => m.kind === "created" && m.note === id)
    if (told) arrivedFirst = t.server.document(noteDocId(id))?.text?.length > 0
    return told
  }, 5000, "the created notice")
  const { c } = await upload(mac.token, id)
  try {
    await watching
    assert.ok(arrivedFirst, "the document was on the server when the notice went")
    await sleep(200)
    assert.ok(!macLive.messages.some((m) => m.kind === "created"), "the device that made it isn't told")
  } finally {
    c.close()
  }
})

test("POST /api/notes is idempotent for its owner and refused to anyone else", async () => {
  const sam = await user(t, "sam")
  const id = "11111111-1111-4111-8111-111111111111"
  const first = await call(t, "POST", "/api/notes", sam.token, { id: id.toLowerCase() })
  const again = await call(t, "POST", "/api/notes", sam.token, { id })
  assert.equal(first.status, 201)
  assert.equal(again.status, 200)
  assert.equal(again.json.personalDocument, first.json.personalDocument)
  const eve = await user(t, "eve")
  assert.equal((await call(t, "POST", "/api/notes", eve.token, { id })).status, 409)
  assert.equal((await call(t, "POST", "/api/notes", eve.token, { id: "not-a-uuid" })).status, 400)
})

test("sharing: an editor's changes merge, a viewer's are dropped, and a stranger gets nothing", async () => {
  const owner = await user(t, "olive")
  const editor = await user(t, "ed")
  const viewer = await user(t, "vi")
  const stranger = await user(t, "stan")
  const id = "22222222-2222-4222-8222-222222222222"
  const { c, docId, entry } = await upload(owner.token, id, "text")

  const edLive = await live(t, editor.token)
  assert.equal((await call(t, "PUT", `/api/notes/${id}/shares`, owner.token, { username: "ed", role: "editor" })).status, 200)
  assert.equal((await call(t, "PUT", `/api/notes/${id}/shares`, owner.token, { username: "vi", role: "viewer" })).status, 200)
  await until(() => edLive.messages.some((m) => m.kind === "shared" && m.note === id), 2000, "the shared notice")
  const notice = edLive.messages.find((m) => m.kind === "shared")
  assert.equal(notice.by.username, "olive")
  assert.equal(notice.title, "Groceries 🛒")

  // Editors can't reshare.
  assert.equal((await call(t, "PUT", `/api/notes/${id}/shares`, editor.token, { username: "stan", role: "viewer" })).status, 403)
  const edNotes = (await call(t, "GET", "/api/notes", editor.token)).json
  assert.deepEqual(edNotes.map((n: any) => [n.id, n.role, n.owner.username]), [[id, "editor", "olive"]])
  assert.notEqual(edNotes[0].personalDocument, entry.personalDocument)

  const ed = await client(t, editor.token)
  const edHandle = await ed.repo.find<any>(docId)
  edHandle.change((d: any) => A.splice(d, ["text"], 0, 0, "Edited. "))
  await until(() => t.server.document(docId)!.text.startsWith("Edited. "), 3000, "the editor's change")

  const vi = await client(t, viewer.token)
  const viHandle = await vi.repo.find<any>(docId)
  await until(() => viHandle.doc().text.startsWith("Edited. "), 3000, "the viewer to receive")
  viHandle.change((d: any) => A.splice(d, ["text"], 0, 0, "Viewer! "))
  await sleep(500)
  assert.ok(!t.server.document(docId)!.text.startsWith("Viewer!"), "a viewer's change reached the server")
  // …and the owner's changes still reach the viewer afterwards.
  c.repo.find<any>(docId).then((h) => h.change((d: any) => A.splice(d, ["text"], d.text.length, 0, " Fin.")))
  await until(() => viHandle.doc().text.endsWith(" Fin."), 3000, "the owner's later change at the viewer")

  // Someone it isn't shared with can't have it, or anyone's personal document.
  const st = await client(t, stranger.token)
  await assert.rejects(st.repo.find(docId), /unavailable/)
  await assert.rejects(st.repo.find(entry.personalDocument), /unavailable/)
  // Nor can an editor have the owner's personal document.
  await assert.rejects(ed.repo.find(entry.personalDocument), /unavailable/)

  // Shares list, and the owner taking someone off.
  const shares = (await call(t, "GET", `/api/notes/${id}/shares`, viewer.token)).json
  assert.deepEqual(shares.map((s: any) => [s.user.username, s.role]), [["olive", "owner"], ["ed", "editor"], ["vi", "viewer"]])
  const viLive = await live(t, viewer.token)
  assert.equal((await call(t, "DELETE", `/api/notes/${id}/shares/vi`, owner.token)).status, 200)
  await until(() => viLive.messages.some((m) => m.kind === "removed" && m.note === id), 2000, "the removed notice")
  assert.deepEqual((await call(t, "GET", "/api/notes", viewer.token)).json, [])
  for (const x of [c, ed, vi, st]) x.close()
  edLive.close()
  viLive.close()
})

test("Make Owner turns the old owner into an editor", async () => {
  const a = await user(t, "mo-a")
  await user(t, "mo-b")
  const id = "33333333-3333-4333-8333-333333333333"
  await call(t, "POST", "/api/notes", a.token, { id })
  assert.equal((await call(t, "PUT", `/api/notes/${id}/shares`, a.token, { username: "mo-b", role: "owner" })).status, 400)
  await call(t, "PUT", `/api/notes/${id}/shares`, a.token, { username: "mo-b", role: "editor" })
  const r = await call(t, "PUT", `/api/notes/${id}/shares`, a.token, { username: "mo-b", role: "owner" })
  assert.deepEqual(r.json.map((s: any) => [s.user.username, s.role]), [["mo-a", "editor"], ["mo-b", "owner"]])
})

test("DELETE /api/notes/<id>: a sharee leaves, the owner deletes for everyone, and a retry still works", async () => {
  const owner = await user(t, "del-o")
  const sharee = await user(t, "del-s")
  const id = "44444444-4444-4444-8444-444444444444"
  const { c, docId, entry } = await upload(owner.token, id, "checklist")
  await call(t, "PUT", `/api/notes/${id}/shares`, owner.token, { username: "del-s", role: "editor" })
  const ownerLive = await live(t, owner.token)
  const shareeLive = await live(t, sharee.token)

  const theirs = (await call(t, "GET", "/api/notes", sharee.token)).json[0].personalDocument
  assert.equal((await call(t, "DELETE", `/api/notes/${id}`, sharee.token)).status, 204)
  await until(() => ownerLive.messages.some((m) => m.kind === "left" && m.user.username === "del-s"), 2000, "the left notice")
  assert.equal(t.server.store.member(id, t.server.store.userNamed("del-s")!.id), undefined)
  assert.equal(t.server.document(theirs), null)
  assert.ok(t.server.document(docId), "the note itself stays")
  assert.equal((await call(t, "DELETE", `/api/notes/${id}`, sharee.token)).status, 204)

  await call(t, "PUT", `/api/notes/${id}/shares`, owner.token, { username: "del-s", role: "viewer" })
  assert.equal((await call(t, "DELETE", `/api/notes/${id}`, owner.token)).status, 204)
  await until(() => shareeLive.messages.some((m) => m.kind === "deleted" && m.by.username === "del-o"), 2000, "the deleted notice")
  assert.equal(t.server.store.note(id), undefined)
  assert.equal(t.server.document(docId), null)
  assert.equal(t.server.document(entry.personalDocument), null)
  assert.equal((t.server.db.prepare("SELECT COUNT(*) AS n FROM chunks WHERE doc = ?").get(docId) as any).n, 0)
  assert.equal((await call(t, "DELETE", `/api/notes/${id}`, owner.token)).status, 204)
  c.close()
  ownerLive.close()
  shareeLive.close()
})

test("the owner trashing a note tells everyone it's shared with", async () => {
  const owner = await user(t, "tr-o")
  const sharee = await user(t, "tr-s")
  const id = "55555555-5555-4555-8555-555555555555"
  const { c, docId } = await upload(owner.token, id, "text")
  await call(t, "PUT", `/api/notes/${id}/shares`, owner.token, { username: "tr-s", role: "editor" })
  const l = await live(t, sharee.token)
  const h = await c.repo.find<any>(docId)
  h.change((d: any) => { d.props.trashedAt = "2026-12-03T10:00:00Z" })
  await until(() => l.messages.some((m) => m.kind === "trashed" && m.note === id && m.by.username === "tr-o"), 3000, "the trashed notice")
  h.change((d: any) => { delete d.props.trashedAt })
  await until(() => l.messages.some((m) => m.kind === "restored" && m.note === id), 3000, "the restored notice")
  c.close()
  l.close()
})

test("presence reaches the others in the note, and only them", async () => {
  const a = await user(t, "pr-a")
  const b = await user(t, "pr-b")
  const outsider = await user(t, "pr-x")
  const id = "66666666-6666-4666-8666-666666666666"
  await call(t, "POST", "/api/notes", a.token, { id })
  await call(t, "PUT", `/api/notes/${id}/shares`, a.token, { username: "pr-b", role: "viewer" })
  const [la, lb, lx] = await Promise.all([live(t, a.token), live(t, b.token), live(t, outsider.token)])
  la.send({ type: "presence", note: id, ranges: [[3, 0]] })
  lx.send({ type: "presence", note: id, ranges: [[1, 0]] }) // can't see it: ignored
  await sleep(100)
  lb.send({ type: "presence", note: id.toLowerCase(), ranges: [[5, 2]], version: ["ab".repeat(32), "not a hash"] })
  await until(() => la.messages.some((m) => m.type === "presence" && m.user.username === "pr-b"), 2000, "b's presence at a")
  // b, arriving, is told a is there.
  await until(() => lb.messages.some((m) => m.type === "presence" && m.user.username === "pr-a" && m.ranges[0][0] === 3), 2000, "a's presence at b")
  assert.equal(la.messages.find((m) => m.type === "presence").device.name, "pr-b's Mac")
  // The version the ranges are measured in goes along, hashes only.
  assert.deepEqual(la.messages.find((m) => m.type === "presence").version, ["ab".repeat(32)])
  assert.ok(!la.messages.some((m) => m.type === "presence" && m.user.username === "pr-x"))
  assert.ok(!lx.messages.some((m) => m.type === "presence"))
  lb.close()
  await until(() => la.messages.some((m) => m.type === "left" && m.note === id), 2000, "b leaving")
  la.close()
  lx.close()
})

test("a peer ID can't be taken over by another device", async () => {
  const a = await user(t, "peer-a")
  const b = await user(t, "peer-b")
  const ca = await client(t, a.token, "shared-peer-id")
  await sleep(200)
  // Raw join with the same peer ID from b's device: the server hangs up.
  const { cbor } = await import("@automerge/automerge-repo")
  const ws = new WebSocket(`ws://localhost:${t.port}/api/ws`, { headers: { authorization: `Bearer ${b.token}` } })
  await new Promise((r) => ws.once("open", r))
  const closed = new Promise<number>((r) => ws.once("close", (code) => r(code)))
  ws.send(cbor.encode({ type: "join", senderId: "shared-peer-id", peerMetadata: {}, supportedProtocolVersions: ["1"] }))
  assert.equal(await closed, 4003)
  ca.close()
})

test("a burst of separate changes doesn't stall the server or other documents", async () => {
  const a = await user(t, "burst")
  const id = "77777777-7777-4777-8777-777777777777"
  const other = "88888888-8888-4888-8888-888888888888"
  await call(t, "POST", "/api/notes", a.token, { id })
  await call(t, "POST", "/api/notes", a.token, { id: other })
  const c = await client(t, a.token)
  const h = c.repo.import(A.save(A.from<any>({ text: "", objects: {}, props: {} })), { docId: noteDocId(id) as DocumentId })
  h.doneLoading()
  for (let i = 0; i < 137; i++) h.change((d: any) => A.splice(d, ["text"], i, 0, "x"))
  const h2 = c.repo.import(readFileSync(`${fixtures}sync/text.shared.automerge`), { docId: noteDocId(other) as DocumentId })
  h2.doneLoading()
  await until(() => t.server.document(noteDocId(other))?.text?.length > 0, 10000, "the other document")
  await until(() => t.server.document(noteDocId(id))?.text?.length === 137, 15000, "all 137 changes")
  assert.ok(h2)
  c.close()
})

test("sockets refuse a missing or revoked token", async () => {
  const a = await user(t, "sock")
  const refused = (token: string) => new Promise<boolean>((r) => {
    const ws = new WebSocket(`ws://localhost:${t.port}/api/live?token=${token}`)
    ws.once("open", () => r(false))
    ws.once("error", () => r(true))
  })
  assert.equal(await refused("nope"), true)
  const l = await live(t, a.token)
  const closed = new Promise<number>((r) => l.ws.once("close", (code) => r(code)))
  assert.equal((await call(t, "DELETE", "/api/devices/current", a.token)).status, 204)
  assert.equal(await closed, 4001)
  assert.ok(l.messages.some((m) => m.kind === "signedOut"))
  assert.equal(await refused(a.token), true)
})

test("a device whose connection is cut mid-edit catches up after reconnecting, both ways", async () => {
  const a = await user(t, "drop-a")
  const b = await user(t, "drop-b")
  const id = "99999999-9999-4999-8999-999999999999"
  const { c, docId } = await upload(a.token, id, "text")
  await call(t, "PUT", `/api/notes/${id}/shares`, a.token, { username: "drop-b", role: "editor" })
  const cb = await client(t, b.token)
  const hb = await cb.repo.find<any>(docId)
  const ha = await c.repo.find<any>(docId)
  const bDevice = t.server.store.userNamed("drop-b")!.id
  for (let i = 0; i < 30; i++) {
    ha.change((d: any) => A.splice(d, ["text"], 0, 0, "a"))
    hb.change((d: any) => A.splice(d, ["text"], d.text.length, 0, "b"))
    // b's socket dies without a goodbye, a third of the way through.
    if (i === 10) for (const conn of t.server.adapter.connections.values()) if (conn.device.user_id === bDevice) conn.socket.terminate()
    await sleep(20)
  }
  const done = (h: any) => h.doc().text.startsWith("a".repeat(30)) && h.doc().text.endsWith("b".repeat(30))
  await until(() => done(ha) && done(hb), 15000, "both to have everything")
  assert.equal(ha.doc().text, hb.doc().text)
  assert.equal(t.server.document(docId)!.text, ha.doc().text)
  c.close()
  cb.close()
})

test("each connection is a new peer both ways, with no storage ID passed on", async () => {
  // So both sides start every connection with a fresh sync state: a stale one, which counted changes sent
  // into a dead connection as delivered, never sent them again (spikes/automerge/simulate.sh, "drop").
  const a = await user(t, "fresh")
  const { cbor } = await import("@automerge/automerge-repo")
  const join = async () => {
    const ws = new WebSocket(`ws://localhost:${t.port}/api/ws`, { headers: { authorization: `Bearer ${a.token}` } })
    await new Promise((r) => ws.once("open", r))
    const reply = new Promise<any>((r) => ws.once("message", (d) => r(cbor.decode(d as Uint8Array))))
    ws.send(cbor.encode({ type: "join", senderId: "same-peer", peerMetadata: { storageId: "client-storage", isEphemeral: false }, supportedProtocolVersions: ["1"] }))
    return { ws, peer: await reply }
  }
  const first = await join()
  first.ws.close()
  await sleep(100)
  const second = await join()
  for (const { peer } of [first, second]) {
    assert.equal(peer.type, "peer")
    assert.equal(peer.targetId, "same-peer")
    assert.equal(peer.peerMetadata.storageId, undefined)
    assert.equal(peer.peerMetadata.isEphemeral, true)
  }
  assert.notEqual(first.peer.senderId, second.peer.senderId)
  const seen = [...t.server.adapter.connections.values()].filter((c) => c.peer === "same-peer")
  assert.equal(seen.length, 1)
  assert.match(seen[0].id, /^same-peer~\d+$/)
  second.ws.close()
})
