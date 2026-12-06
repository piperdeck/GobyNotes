import * as A from "@automerge/automerge"
import { existsSync, readdirSync, readFileSync } from "node:fs"
import { test } from "node:test"
import assert from "node:assert/strict"
import { write } from "../src/appleJson.ts"
import { newPersonalDocument, note } from "../src/mapping.ts"

const format = new URL("../../../format/fixtures/", import.meta.url).pathname
const notes = readdirSync(format + "notes").filter((f) => f.endsWith(".json") && !f.endsWith(".saved.json"))

/** What the apps save a fixture as (old files save in today's form). */
function expected(name: string): string {
  const saved = `${format}notes/${name}.saved.json`
  return readFileSync(existsSync(saved) ? saved : `${format}notes/${name}.json`, "utf8")
}

test("every app's documents read as their notes, byte for byte", { skip: "until the server reads sync mapping 2: mapping 1 reads back in formatVersion 1's form, the fixtures are formatVersion 2 (specs/initiatives/markdown-characters.md)" }, () => {
  assert.ok(notes.length >= 10)
  for (const file of notes) {
    const name = file.replace(/\.json$/, "")
    const device = JSON.parse(readFileSync(`${format}notes/${file}`, "utf8"))
    device.pinned ??= device.floating // a device's copy has already read the old name

    for (const app of ["mac", "android"]) {
      const shared = A.load(readFileSync(`${format}sync/${name}.${app}.shared.automerge`))
      const personal = A.load(readFileSync(`${format}sync/${name}.${app}.personal.automerge`))
      assert.equal(write(note(shared, personal, device)), expected(name), `${name}.${app}`)
    }
  }
})

test("the merge scenarios' documents read as merged.json", () => {
  // The server doesn't write notes, so it reads each merged.json's own bytes back: the writer is checked
  // on every shape the merges produce.
  for (const dir of readdirSync(format + "sync/merges")) {
    const want = readFileSync(`${format}sync/merges/${dir}/merged.json`, "utf8")
    assert.equal(write(JSON.parse(want)), want, dir)
  }
})

test("modifiedAt reads as the latest of concurrent values", () => {
  const base = A.load<any>(readFileSync(`${format}sync/text.mac.shared.automerge`))
  const a = A.change(A.clone(base), (d: any) => { d.props.modifiedAt = "2026-12-03T10:00:00Z" })
  const b = A.change(A.clone(base), (d: any) => { d.props.modifiedAt = "2026-12-03T09:00:00Z" })
  for (const merged of [A.merge(A.clone(a), b), A.merge(A.clone(b), a)]) {
    assert.equal(note(merged, null).modifiedAt, "2026-12-03T10:00:00Z")
  }
})

test("a note without its personal document has the format's defaults and no device keys", () => {
  const shared = A.load(readFileSync(`${format}sync/window.mac.shared.automerge`))
  const n = note(shared, null)
  assert.equal(n.color, "yellow")
  assert.equal(n.fontSize, 14)
  assert.equal(n.pinned, false)
  assert.ok(!("frame" in n) && !("collapsedToBar" in n))
})

test("the server's empty personal document is one change, which says the server made it", () => {
  const doc = A.load(newPersonalDocument())
  assert.deepEqual(doc, { props: {}, collapsed: [] })
  const changes = A.getAllChanges(doc).map((c) => A.decodeChange(c))
  assert.equal(changes.length, 1)
  assert.deepEqual(JSON.parse(changes[0].message!), { server: true })
})
