# Format changelog

One entry per `formatVersion` of the note format ([NoteFormat.md](NoteFormat.md)). A major version is a change an older app can't safely ignore; a minor version adds things older apps keep, as unknown keys, and can ignore.

## 1 - 2026-12-02

The note format as the macOS app wrote it at 0.4 and after, written down: note files, text structure, links, images, widgets, numbered lists, tables, date stamps, anchors and smart checklists. Old keys still read: `floating` (now `pinned`), the `wc` widget kind (now `count`) and a count's `characters` flag (now `mode`).

Schema fix, 2026-12-03: a widget of a kind the schema doesn't know is checked only for `location` and `kind`, since apps keep everything else in it as it is. Its `direction` and options were being checked as if it were a known kind, so `unknown-widget.json` failed.

Six heading levels, 2026-12-04: `#### ` to `###### ` now make headings of levels 4–6 (before, only 1–3). No version change: the marks are plain text, so an older app keeps them and shows the line as text.

Sticky headings, 2026-12-04: the synced settings gain `stickyHeadings` (`format/Settings.md`), on by default. Settings version 1 still: older apps keep the key and ignore it.

## 2 - 2026-12-05

Markdown characters out of the text (`specs/features/formatting.md`, "Markdown characters"). `text` holds only what the note shows: list markers, quote marks, heading marks and numbered items' U+FFFC are gone, and each styled line has a `styles` entry (`heading` with `level`, `bullet`, `checklist` with `checked`, `quote`, `numbered` with the options its `numlist` widget had). Everything about a whole line is counted in lines rather than characters: `styles`, `collapsed`, `anchors`, and smart-checklist items (now the `id` of their line's entry). Each file says `formatVersion: 2`. A major version: an older app reads a version 2 note's lines as body text, and its line data in the wrong places. Apps read version 1 files and save them as 2; the `v1-*.json` fixtures test that, and `styles.json` the new parts. Sync is unchanged (mapping version 1 keeps notes in version 1's form).

Tags as objects, 2026-12-12: a tag is a `Tag` object (`{location, name}`) on a U+FFFC, in a new `tags` key written in every file, even empty; `#word` text is text. A file without `tags` (version 1, and version 2 from before this) has its `#tag` text read as tags, once. Sync carries `tags` like the other objects, with a `tagsAreObjects` prop (`SyncFormat.md`). No version change: version 2 hasn't been released.

Protocol promise dropped, 2026-12-06: servers no longer promise to speak older protocol versions for a year. Stickler is unreleased, so a protocol change can cut off older apps; they sync again once updated. No version change.

Sync mapping 2 and protocol 2, 2026-12-13: documents keep notes in formatVersion 2's form, each line a block holding its style, anchor and smart-checklist id (`SyncFormat.md`, "Lines"), with `version: 2` at the shared document's root, every offset in UTF-16, and folds as cursors to their line's block. One implementation, in the Rust core, writes the fixtures (`fixtures/sync/<name>.shared.automerge`), which replace each app's. Protocol 2 is protocol 1 with mapping 2, and servers speak only 2, so apps on protocol 1 stop syncing until they're updated. A mapping 1 document is rewritten as mapping 2 by the first device that has its note. No formatVersion change: note files are unchanged.

The `created` notice, 2026-12-14: a device that registers a note has its owner's other devices told once the note's shared document is on the server, so they fetch it then rather than at their next catch-up (the Mac only caught up on launch, waking and reconnecting). Protocol 2 still: devices catch up on a notice they don't know, which is all `created` asks of them.

Presence's version, 2026-12-15: presence on `/api/live` gains `version`, the shared document's heads its ranges are measured in (`SyncFormat.md`, "`/api/live`"). Receivers place the ranges from it; presence without it is taken as before, so older apps keep working.

Cell styles, 2026-12-16: a table gains `styles`, a grid of each cell's text style (a heading, a checklist item or a quote), in `cell-styles.json`. No version change: an older app keeps the key and shows the cells as body text. Sync carries it as it does `formatting`. Markdown exports write a checklist cell as `[ ] text` and a heading cell in bold once an app is on the core's editor; the fixture has no `.expected.md` until they all are.

Goby links, 2026-12-21: Stickler is now Goby, and a link to a note is written `goby://note/<UUID>[#anchor]`. Apps read `stickler://note/…` links the same way, forever, and leave them as they are (the fixtures keep one). No version change: an older app keeps a `goby://` link as an ordinary link, so nothing is lost; it just can't open it.

The library is Automerge documents, 2026-12-22: the apps keep each note as its shared and personal Automerge documents (`NoteFormat.md`, "Files"), synced or not, and no longer as `Notes/<UUID>.json`. A library's note files are migrated once and moved, unchanged, to `Notes/json-backup/`. The note file stays the format of the fixtures, export, import and paste. No version change, since the files and the documents are as they were, but **an older app sees an empty library** after this, unless the files in `json-backup/` are moved back by hand (and then sees the notes as they were at migration). See `specs/long/2026-12-22-automerge-library.md`.

Protocol 3, 2026-12-23: `/api/ws` is Goby's own protocol (`SyncFormat.md`, "Protocol"): CBOR messages carrying the `automerge` crate's sync messages, one exchange per document, in place of automerge-repo's. Documents and the mapping are unchanged (mapping 2). Apps and servers on protocol 2 can't sync with ones on 3; the server tells an older app to update.

Checklist widgets and protocol 4, 2026-12-23: a widget of the new kind `checklist` holds a checklist as its `content`, a text in the form a note's is (`NoteFormat.md`, "Checklist widgets"), with its Done section worked out rather than stored (or none, with `doneSection` `false`). In the documents the content is an Automerge text of its own (`SyncFormat.md`, "Objects"), an addition to mapping 2. `sum` and `count` gain `ignoreChecklistWidgets`, `false` when missing. No formatVersion change: an older app keeps the widget as one it doesn't know. Protocol 4 is protocol 3 with these: an app on protocol 3 would go on moving checked items into Done sections, so it stops syncing until it's updated. Old notes' Done sections are converted (`NoteFormat.md`, ChecklistMark; `SyncFormat.md`, "Converting Done sections"). The synced settings gain `autoChecklistWidgets` (`Settings.md`), `true` by default, in place of `smartChecklists`.

Restored servers, 2026-12-27: `GET /api/notes/removed` and `POST /api/images/missing` (`SyncFormat.md`, "Notes" and "Images"), so a device can tell a note it was taken off from one a restored server doesn't know, and sends again the images it lost. Protocol 4 still: a device works as before with a server that has neither, and the other way round.
