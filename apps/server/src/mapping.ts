import * as A from "@automerge/automerge"
import type { Json } from "./appleJson.ts"

/**
 * The documents → note half of the note ↔ Automerge mapping (format/SyncFormat.md, mapping version 1),
 * ported from the apps' `NoteSync`. The server only reads notes (for the admin panel and export); it
 * never writes them. Every key it doesn't know goes through as it is.
 *
 * JS Automerge counts text in UTF-16, as the note format does, so offsets need no converting.
 */
export const MAPPING_VERSION = 1

const rangeMarks: [string, string][] = [["bold", "bold"], ["italic", "italic"], ["strikethrough", "strikethrough"], ["highlights", "highlight"]]
const placedLists = ["links", "images", "widgets", "tables", "stamps", "checklist", "anchors", "tags"]
/** A shared prop every save writes: the document's tags are objects. Without it, its `#tag` text is its tags. */
const tagsAreObjects = "tagsAreObjects"
const deviceKeys = ["frame", "pinned", "collapsedToBar"]

type Doc = A.Doc<any>
type JsonObject = { [key: string]: Json }

/** A new, empty personal document: the only document the server ever writes, so its one change says so. */
export function newPersonalDocument(): Uint8Array {
  return A.save(A.change(A.init<any>(), { message: JSON.stringify({ server: true }) }, (d) => {
    d.props = {}
    d.collapsed = []
  }))
}

/** A plain JSON value from a document value (Automerge's strings, texts, lists and maps). */
export function plain(v: any): Json {
  if (v === null || v === undefined) return null
  if (A.isImmutableString(v)) return v.val // not instanceof: that fails if the module is loaded twice
  if (typeof v === "string" || typeof v === "number" || typeof v === "boolean") return v
  if (Array.isArray(v)) return v.map(plain)
  if (v instanceof Uint8Array) return null
  const out: JsonObject = {}
  for (const k of Object.keys(v)) out[k] = plain(v[k])
  return out
}

/** Whether a document has the shared document's shape. */
export function isSharedDocument(doc: Doc): boolean {
  return typeof doc?.text === "string" && doc.objects && doc.props && typeof doc.objects === "object"
}

/**
 * The note the documents hold, as its file's JSON. [personal] is null before this person has one;
 * [device] is a device's copy of the note, for the keys each device keeps itself (none on the server).
 */
export function note(shared: Doc, personal: Doc | null, device: JsonObject | null = null): JsonObject {
  if (!isSharedDocument(shared)) throw new Error("not a note document")
  const text: string = shared.text
  const json: JsonObject = { text }

  if (personal) {
    for (const [k, v] of Object.entries(personal.props ?? {})) json[k] = plain(v)
    const folds = foldStarts(personal, shared, text)
    if (folds.length) json.collapsed = folds
  }
  for (const [k, v] of Object.entries(shared.props)) json[k] = plain(v)
  // Two devices that saved at once both set modifiedAt: the later time wins, whichever value Automerge picked.
  const times = Object.values(A.getConflicts(shared.props, "modifiedAt") ?? {}).map(plain).filter((t) => typeof t === "string")
  if (times.length) json.modifiedAt = times.sort().at(-1)!
  for (const k of deviceKeys) if (device && k in device) json[k] = device[k]

  const marks = A.marks(shared, ["text"])
  const ranges: Record<string, Json[][]> = {}
  for (const mark of marks) {
    const key = rangeMarks.find(([, name]) => name === mark.name)?.[0]
    if (!key) continue
    const range: Json[] = [mark.start, mark.end - mark.start]
    const v = mark.value as any
    if (key !== "highlights" && v === true) {
      // a plain run
    } else if (key === "highlights" && typeof plain(v) === "string") {
      range.push(plain(v))
    } else continue
    // Touching runs of the same value are one range.
    const list = (ranges[key] ??= [])
    const last = list.at(-1)
    if (last && last.length === range.length && (last[0] as number) + (last[1] as number) === mark.start && last[2] === range[2]) {
      last[1] = (last[1] as number) + (range[1] as number)
    } else list.push(range)
  }
  Object.assign(json, ranges)

  const placeOf = new Map<string, number>()
  for (const m of marks) if (m.name.includes("/") && m.value !== null) placeOf.set(m.name, m.start)
  const lists: Record<string, [number, string, JsonObject][]> = {}
  for (const [key, value] of Object.entries(shared.objects)) {
    const list = key.slice(0, key.indexOf("/"))
    if (!placedLists.includes(list) || !value || typeof value !== "object" || Array.isArray(value)) continue
    const fields = plain(value) as JsonObject
    const atEnd = fields.location === "end"
    delete fields.location
    let at = atEnd ? text.length : placeOf.get(key)
    if (at === undefined) continue // its character was deleted, so the object went with it
    if (list === "anchors" || (list === "checklist" && fields.kind === "item")) at = paragraphStart(at, text)
    ;(lists[list] ??= []).push([at, key, { ...fields, location: at }])
  }
  for (const [list, items] of Object.entries(lists)) {
    json[list] = items.sort((a, b) => a[0] - b[0] || (a[1] < b[1] ? -1 : a[1] > b[1] ? 1 : 0)).map((i) => i[2])
  }
  if (tagsAreObjects in json) {
    delete json[tagsAreObjects]
    json.tags ??= []
  }
  return withDefaults(json)
}

/**
 * The keys the format always writes, filled in when the documents don't have them (a personal document
 * not yet written, or a device's own keys), and `closed`/`starred` dropped from notes that aren't active,
 * as every app saves them. Everything else is left as it is.
 */
function withDefaults(json: JsonObject): JsonObject {
  json.bold ??= []
  json.italic ??= []
  json.fontSize ??= 14
  json.pinned ??= false
  json.color ??= "yellow"
  json.font ??= "sans"
  if (json.archivedAt != null || json.trashedAt != null) {
    delete json.closed
    delete json.starred
  }
  return json
}

function paragraphStart(at: number, text: string): number {
  let i = Math.min(at, text.length)
  while (i > 0 && text[i - 1] !== "\n") i--
  return i
}

/** The UTF-16 starts of the folded paragraphs, sorted, without repeats. */
function foldStarts(personal: Doc, shared: Doc, text: string): number[] {
  const out = new Set<number>()
  for (const v of personal.collapsed ?? []) {
    if (v instanceof Uint8Array) {
      const cursor = cursorString(v)
      if (!cursor) continue
      try {
        out.add(paragraphStart(A.getCursorPosition(shared, ["text"], cursor as A.Cursor), text))
      } catch {
        // A cursor from another document isn't ours to read.
      }
    } else if (plain(v) === "end") out.add(paragraphStart(text.length, text))
  }
  return [...out].sort((a, b) => a - b)
}

/**
 * The apps store cursors as Automerge's binary form, `01 03 <actor length> <actor> <LEB128 counter>
 * <move flag>`; JS Automerge takes the string form `<counter>@<actor hex>`.
 */
export function cursorString(bytes: Uint8Array): string | null {
  if (bytes[0] !== 1 || bytes[1] !== 3) return null
  const n = bytes[2]
  const actor = Buffer.from(bytes.subarray(3, 3 + n)).toString("hex")
  let counter = 0, shift = 0, i = 3 + n
  for (; i < bytes.length; i++) {
    counter += (bytes[i] & 0x7f) * 2 ** shift
    shift += 7
    if (!(bytes[i] & 0x80)) break
  }
  return i < bytes.length ? `${counter}@${actor}` : null
}
