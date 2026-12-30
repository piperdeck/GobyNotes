# Goby sync format

**Mapping version 2.** How a note ([NoteFormat.md](NoteFormat.md), formatVersion 2) is kept in Automerge documents for Goby Server (`specs/features/sync.md`; the server is `specs/apps/server.md`). The server reads notes back with this mapping too (for the admin panel and export) but never writes them. There's one implementation, in the Rust core (`core/`, `specs/old/rust-core.md`), which every app and the server use. The fixtures in [`fixtures/sync/`](fixtures/sync) are its tests. When this document and the fixtures disagree, the fixtures win.

**Lines are blocks.** Each line of the note starts with an Automerge **block** in the shared `text` that holds its style, the way Automerge's rich text keeps paragraphs. So a line's style is one value: two people changing it at once leave one of their choices, never stray characters, and a line's data goes with the line when text is typed or lines are joined (`specs/long/2026-12-05-automerge-storage-spike.md`).

How devices talk to the server is under "Protocol", below. `apps/server/` is its implementation, and its tests are scripted clients.

## Documents

A note is kept in two kinds of document:

- **The shared document**, one per note, whose ID is the note's UUID. Everyone the note is shared with syncs it.
- **A personal document** for each person and note, which only that person's devices sync. It holds the keys that are each person's own. The server makes it (with its empty `props` and `collapsed`, so no two devices ever make them at once) when the note is created or shared with that person, chooses its ID, and lists it with the note.

Keys that are **each device's own** (`frame`, `pinned`, `collapsedToBar`) are in neither. A device keeps them in its own copy of the note, and a note that arrives on a device for the first time has the defaults.

| Note key | Where |
| --- | --- |
| `text`, and `bold`, `italic`, `strikethrough`, `highlights` | Shared: `text` and its marks |
| `styles`, `anchors` | Shared: each line's block in `text` |
| `links`, `images`, `widgets`, `tables`, `stamps`, `tags`, `checklist` | Shared: `objects`, placed by marks |
| `color`, `fontSize`, `archivedAt`, `closed`, `starred` | Personal: `props` |
| `collapsed` | Personal: `collapsed`, as cursors |
| `trashedAt` | Shared `props` when the owner trashed the note, otherwise personal `props` |
| `frame`, `pinned`, `collapsedToBar` | Neither |
| `formatVersion` | Neither: documents are always formatVersion 2's form |
| Everything else (`id`, `createdAt`, `modifiedAt`, `customTitle`, `font`, `smartChecklists`, and every key the app doesn't know) | Shared: `props` |

**Documents from mapping version 1** (no `version` key) aren't read. A device that has the note writes it into the document in mapping 2 as one change: it replaces `text`, `objects` and `props` with new ones, sets `version`, and empties the personal document's `collapsed`, whose cursors pointed into the old text. A device that doesn't have the note leaves it until one that does has done that.

A device that has a note but not its shared document (it had the note before it connected) loads the server's document and applies its note to it as a change. It never makes a second document for a note the server already has, since two documents' root `text` objects can't merge.

## The shared document

```
version   Int    2, the mapping version (see "Versions")
text      Text   the note's text, a block starting each line, with marks
objects   Map    "<list>/<key>" → Map: one object's fields
props     Map    every other shared key → its JSON value
```

All four are made with the document, so no device ever makes them concurrently with another, which would lose one side.

### Lines

The document's text is the note's text with **a block at the start of every line**, the first included, in place of each `\n`. So an empty note is one block, and the character at note offset *n* is at index *n* + 1 in the document.

A block is a map in the text with:

```
type     string   the line's style: "paragraph" (body text), "heading", "bullet", "checklist", "quote",
                  "numbered", or any style an app doesn't know, kept as it is
parents  List     always empty: indentation is the tabs at the start of the line, which stay in the text
attrs    Map      the line's styles entry's other keys (all but line and style) → their JSON values:
                  level, checked, id, start, format, and every key an app doesn't know
anchor   Map      only on a line with an anchor: the anchor's keys but line
```

Read back, a block of type `paragraph` gives no `styles` entry, and any other gives one, with its `line` and `style` and its attrs' keys. A line inside a code block is a `paragraph`. A block's `type` may be an Automerge text or a string (JavaScript writes text): readers take either.

**Offsets.** The note format counts UTF-16 code units, and so does every reader of these documents: the core uses the `automerge` crate's `utf16-indexing`, and JavaScript counts that way already. A block counts as one, as the `\n` it stands for does.

### Formatting

`bold`, `italic` and `strikethrough` are marks of those names with the value `true`, and `highlights` are marks named `highlight` whose value is the color. They expand after (`expand: after`): text typed at the end of a run takes its formatting, as on the Mac, where formatting comes from the character before the caret. Removing formatting is a mark with the value `null` and no expansion.

Read back, each name's marks become its list in text order, with touching runs of the same value joined. That's the format's canonical order.

Marks with names an app doesn't know are left as they are, and so are marks for objects in lists it doesn't know.

### Objects

Each object in `links`, `images`, `widgets`, `tables`, `stamps`, `tags` and `checklist` is an entry in `objects`, keyed by its list, `/` and a random key (16 lowercase hex digits): `links/3f2a9c1b77d04e15`. The entry holds the object's fields as they are in the note, except `location`, nested objects and arrays as Automerge maps and lists.

Its place is a **one-character mark named for its key** on its U+FFFC, with the value `true` and no expansion. That's every object in these lists: `links`, `images`, `widgets`, `tables`, `stamps`, `tags` and `checklist` (whose marks are `done` and `copy`). Anchors and smart-checklist items belong to lines, so they're in their line's block (above).

Deleting the character deletes its mark, so the object goes with it: an entry with no mark is skipped when reading, and removed by the next save.

Read back, each list is sorted by location (then by key).

**Tables:** a table's `cells` is a list of rows, each a list of Automerge texts, so typing in different cells, or in the same cell, merges character by character. Adding or removing rows and columns changes the lists. Everything else in a table (`formatting`, `styles`, the objects in its cells, sizes) is plain values. So a cell's formatting and objects keep their offsets: when two people edit the same cell at once, they can end up slightly off. A later mapping version could make them marks too.

**Checklist widgets:** a widget of kind `checklist` keeps its `content` (`NoteFormat.md`, "Checklist widgets") as a note's text is kept, so people typing in one checklist at once merge character by character, and checking an item changes one value in its line's block. In its entry, `content` is a map:

```
text      Text   the content's text, a block starting each line, with marks, as the note's own ("Lines", "Formatting")
objects   Map    "<list>/<key>" → Map: its links, images, tags and stamps, placed by marks in this text ("Objects")
props     Map    every other key of the content → its JSON value
```

**Converting Done sections:** every device makes a note's old Done sections checklist widgets by itself (`NoteFormat.md`, "Text", ChecklistMark), so the same change can be made more than once. The widget keeps the Done header's U+FFFC and its random key (`checklist/3f2a9c1b77d04e15` becomes `widgets/3f2a9c1b77d04e15`), and the lines around it are deleted, so two conversions merge into one widget. The change also has no message, the time of the latest change before it, counted keys (`0000000000000000`, …) for the objects in the list, and an actor taken from its own hash, so that devices whose documents are the same make the same change exactly. When their documents differ, one device's list stays, and what the other had that it didn't is lost: sync every device before updating.

All three are made with the widget. A `content` that isn't such a map is read as a plain value, and written as one by the next save.

**Tags** are always objects: a mapping 2 document is a note with `tags` (empty if it has none).

### Other keys

`props` holds every other shared key with its JSON value: strings, numbers (whole numbers as integers, others as floats), booleans, `null`, and objects and arrays as Automerge maps and lists. Since maps merge key by key, two people changing different keys, or different keys of the same object, both win.

**Two people changing the same key at once:** Automerge keeps both values and picks one, the same one on every device, but not necessarily the later edit. That's what happens for every key but one: `modifiedAt` reads back as the **latest** of its values (they're ISO 8601 strings in UTC, so the latest sorts last), since a note that saved at 10:00 on one device and 9:00 on another was modified at 10:00. The next save writes it as a single value again.

## The personal document

```
props      Map    this person's own keys → their JSON values
collapsed  List   one entry per folded paragraph
```

Each fold is the bytes of an Automerge **cursor** into the shared document's `text`, at its line's block. A cursor survives its block being deleted (the line joined onto the one above) by moving to a neighbour, and one that lands mid-line means that line. Read back, folds are lines, sorted, without repeats, and a cursor that doesn't resolve is dropped.

**Trash:** when the owner trashes a note, `trashedAt` goes in the shared `props`, so it's trashed for everyone, and restoring it removes it. When anyone else trashes it, it goes in their personal `props`. Read back, the shared `trashedAt` wins.

A personal document that's still empty (a note just shared with them) reads with no personal keys, so the note has the format's defaults until their device writes theirs.

## Saving

On each save, a device writes its note into the documents as the **difference** from what they hold, so a save that changed one word changes one word:

- `text` as its difference from the document's, by grapheme, with each line's block standing for its `\n`: a new line is a new block, and a line joined onto the one above deletes its block. A block that stays is updated key by key, so a style change changes only the style.
- Formatting by comparing each character's marks with the note's ranges, and marking only the runs that differ. A block stands for its `\n`, so a range over the `\n` marks the block. The first block stands for no character: a mark on it is ignored.
- Objects by matching the note's to the document's by list and location (after the text change has moved them). A match keeps its key, its fields are updated key by key, and its mark is moved if it isn't where it should be (a paragraph's mark that drifted). Objects with no match are added, and the document's unmatched ones removed. A line's anchor is matched to its block.
- Maps key by key, and texts in table cells with `updateText`. Other lists are replaced whole when they differ.
- Folds are rewritten when they differ.

All of it is **one change** per document (one commit), so a save syncs as one message. Applying a note that hasn't changed changes nothing.

**One change, even with a repo watching.** A repo syncs a document as soon as it changes, so a save written in several steps could go out as several changes, without its message. The core writes each save inside one transaction on the repo's document (`samod`'s `with_document`) and commits it once, with its message, so the repo only ever sees finished changes. The same goes for changes that aren't saves, such as a fold or a restore from Version History.

### Who made a change

Every change a device makes carries a **commit message** saying who made it, for Version History (`specs/apps/server.md`, "Keeping notes safe"), whose design is still to come. The message is a JSON object:

```json
{"user":"piper","device":"3f2a9c1b77d04e15"}
```

`user` is the account's username, and `device` is the device's ID, as `GET /api/devices` lists it. A later version may add keys; readers ignore keys they don't know. The change's own time is the time it was made (Automerge records it with the change).

The server writes `{"server":true}` on the only changes it makes, the empty personal documents. A change with no message, or one that isn't such an object, was made before this rule (the documents in `fixtures/sync/`, or made before a device connected): Version History shows it without a person.

The server doesn't check messages: a device can pass on changes other devices made, so the sender isn't always the author. Attribution is as trustworthy as the devices, like everything on a server whose people trust each other.

Reading the documents back gives a note in the format's canonical form, which is how every app writes its note file.

## Protocol

**Protocol version 4.** How a device talks to Goby Server. Version 4 is version 3 with checklist widgets in the documents ("Objects"): an app without them would go on moving checked items into Done sections in shared notes, so it has to be updated to sync. Version 3 was version 2 with Goby's own `/api/ws` in place of automerge-repo's (below); version 2 was version 1 with documents in mapping version 2. Servers speak only 4, so apps on protocol 3 stop syncing until they're updated. The protocol version is separate from the app and server versions: a server lists the versions it speaks in `GET /api/info`, a device sends the one it speaks when it signs in, and a device that speaks none of them can't sync until it's updated. There's no promise to keep speaking older versions while Goby is unreleased.

Every request but `GET /api/info`, signing in and accepting an invite carries the device's token as `Authorization: Bearer <token>`. WebSocket clients that can't set headers put it in the URL instead: `/api/ws?token=<token>`. Everything else is HTTPS only, unless the server sets `GOBY_ALLOW_HTTP`.

Bodies are JSON. An error is a status and `{"error": "<code>", "message": "<plain words to show>"}`, sometimes with more fields. Codes a device acts on:

| Status | `error` | Meaning |
| --- | --- | --- |
| 401 | `signed_out` | The token isn't valid: the device was signed out, or its account deleted. Sign in again. |
| 401 | `wrong_password` | |
| 403 | `https_required` | The request came over plain HTTP. |
| 403 | `locked` | The account is locked (`until`: when it unlocks; `9999-…` until the admin unlocks it). |
| 403 | `password_change_required` | Only `GET /api/me`, `POST /api/password` and `DELETE /api/devices/current` work until the password is changed. |
| 426 | `app_too_old`, `server_too_old` | The protocol versions don't overlap (`protocols`: the server's). |
| 429 | `too_many_attempts` | Too many wrong passwords, signing in or changing one (`retryAfter`: seconds, also in `Retry-After`). |
| 507 | `storage_full` | An image would go over the account's quota. |

A **profile** is `{username, displayName, color, photo}`: `color` is `#RRGGBB`, and `photo` is a path to fetch it from (`GET`, with the token) or `null`.

### Finding a server and signing in

- `GET /api/info` → `{name, version, protocols: [4], allowsHttp}`. Answers over plain HTTP too, so a device can tell "this server doesn't accept unencrypted connections" apart from "no server here".
- `POST /api/sessions` `{username, password, deviceName, platform, appVersion?, protocol?}` → 201 `{token, device, user}`. `device` is as in `GET /api/devices`, and `user` as in `GET /api/me`. Signing in is rate-limited per username and per address.
- `POST /api/invites/<code>/accept` `{username, displayName, password, deviceName, platform, appVersion?, protocol?}` → 201, as signing in. A username is 1–40 letters, digits, `.`, `_` and `-`, unique ignoring case. A password is at least 10 characters.

### The account

- `GET /api/me` → a profile and `{admin, mustChangePassword, quota, used}` (bytes; `quota` is `null` for none).
- `PATCH /api/me` `{displayName?, color?, photo?}`: `photo` is a base64 PNG or JPEG (up to 1 MB), or `null`.
- `GET /api/users?query=<text>` → up to 10 profiles whose username or display name contains it.
- `POST /api/password` `{current, new}`.
- `GET /api/devices` → `[{id, name, platform, appVersion, protocol, lastSeen, current}]`, this account's.
- `PATCH /api/devices/<id>` `{name?, appVersion?, protocol?}`, and `DELETE /api/devices/<id>` signs it out (revokes its token and closes its sockets). `current` stands for the calling device.
- `GET /api/settings` → the synced settings, one JSON object. `PUT /api/settings` merges keys into it (`null` removes one) and returns it all; the account's other devices get a `settings` notice.

### Notes

- `GET /api/notes` → `[{id, document, role, personalDocument, sharedAt, owner}]`: every note the account can see. `id` is the note's UUID, `document` its shared document's ID (the UUID's 16 bytes in base58check, as automerge-repo wrote document IDs), `role` is `owner`, `editor` or `viewer`, `personalDocument` the ID of this person's personal document for it, and `owner` a profile (`null` for an orphaned note).
- `GET /api/notes/removed` → `[<id>, …]`: notes this account had and doesn't any more, because they were deleted or it was taken off them. A device removes a note that's missing from `GET /api/notes` only if it's here. If it isn't, the server was restored from a backup and doesn't know of it: the owner's device registers it again, and anyone else's keeps it as it is, without registering it, until it's shared with them again. (An owner's note that isn't in the trash is registered again either way.) A server from before this answers 404, and then a missing note is a removed one.
- `POST /api/notes` `{id}` → 201 and the note's entry, as above. A device calls it before it first sends a note's shared document: the server only syncs documents it knows. The server makes the owner's personal document then. Posting a note this account already has answers 200 with its entry; one another account has answers 409 `note_taken`.
- `DELETE /api/notes/<id>`: from the owner, deletes the note for everyone (its shared document, every personal document, its shares), and the others get a `deleted` notice. From anyone else, removes them from it (their share and personal document), and the owner gets a `left` notice. Always 204, even for a note that's already gone, so a queued call can be retried.
- `GET /api/notes/<id>/shares` → `[{user, role, sharedAt}]`, owner first, then by when it was shared with them. Anyone the note is shared with can read it.
- `PUT /api/notes/<id>/shares` `{username, role}`: the owner shares the note or changes someone's role (`editor`, `viewer`), and returns the shares. The person gets a `shared` notice (or `role`). `role: "owner"` is **Make Owner**: only for someone it's shared with already, and the old owner becomes an editor.
- `DELETE /api/notes/<id>/shares/<username>`: the owner takes someone off. They get a `removed` notice.

### Images

- `PUT /api/images/<name>` with the image's bytes: `<name>` is as in the note format (the first 32 hex digits of the bytes' SHA-256, `.`, the extension), checked against the bytes. 201 when stored, 204 when the server already has it; 400 `hash_mismatch` or `bad_name`, 413 `too_large` (over `GOBY_MAX_IMAGE_MB`), 507 `storage_full`.
- `POST /api/images/missing` `{names}` → the ones of those the server doesn't have. A device asks once each time it connects, about the images it knows it sent, and sends these again: a server restored from a backup may have lost them. A server from before this answers 404.
- `GET /api/images/<name>` (or `HEAD`): for whoever uploaded it, or anyone who can see a note that uses it. Otherwise 404.

### `/api/ws`: documents

A WebSocket for the shared documents and personal documents, the same code at both ends (the core's `protocol` and `sync_server`). Each message is binary: one CBOR map, whose keys a receiver doesn't know it skips.

- `{type: "sync", doc, data}`, both ways: an Automerge sync message (`data`, bytes) for the document `doc` (its ID, a string).
- `{type: "unavailable", doc}`, from the server: there's no such document, or this device may not have it (any more). The device stops syncing it.

The device starts: it sends a sync message for each document it wants, as `GET /api/notes` lists them (for a new note's shared document, after `POST /api/notes`, with what it has). The server answers, and from then on sends the connection whatever changes in those documents. It announces nothing else. Every document a device sends a message for is checked against its permission:

- a note's shared document: everyone it's shared with, read-only for viewers (the server's sync state for it is Automerge's read-only one: it takes none of their changes and says so, so they stop sending them, and they still get everyone else's);
- a personal document: only its own person's devices;
- anything else: `unavailable`.

Each connection starts fresh, both ways: neither side keeps a sync state from an earlier connection, whose messages may never have arrived, so a device starts every document again when it reconnects. When someone's permission for a note changes, the server starts that document again on their connections (or says it's unavailable).

A message that can't be read closes the connection with 4400. Signing a device out closes its sockets with 4001. Presence is on `/api/live`.

### `/api/live`: presence and notices

A second WebSocket, of small JSON messages. On opening, the server sends `{"type": "hello", user, device}`, where `user` is a profile and `device` is `{id, name, platform}`.

A device sends:

- `{"type": "presence", "note": <id>, "ranges": [[location, length], …], "version": [<hash>, …]}`: where its cursors and selections are in the note, as UTF-16 ranges of `text` (a caret has length 0). It sends one when it opens the note and whenever they move. Up to 100 ranges. `version` is the shared document's heads (hex) that the ranges are measured in: the note as the device last saved or received it. Presence and the document's changes travel separately, so a device receiving it moves the ranges from that version to the note as it has it (a caret stays after the character it followed), and waits for changes it doesn't have yet before placing them. Without `version` (older devices), the ranges are taken as they are.
- `{"type": "leave", "note": <id>}`, when it closes the note. Closing the socket leaves every note.

The server sends each presence message, with the sender's `user` and `device` added, to the other devices in that note that can see it. A device arriving in a note is sent everyone already there. `{"type": "left", note, device}` says a device left.

Notices are `{"type": "notice", "kind": …}`:

| `kind` | Fields | When |
| --- | --- | --- |
| `created` | `note` | Another of this account's devices made a note, and its shared document is on the server: catch up to fetch it |
| `shared` | `note`, `by` (a profile, `null` when the admin assigned it), `role`, `title` | A note was shared with this account |
| `role` | `note`, `role` | Its role in a note changed |
| `removed` | `note` | It was taken off a note, or left it from another of its devices |
| `deleted` | `note`, `by` | The owner deleted the note for everyone |
| `left` | `note`, `user` | Someone left a note this account owns, or was deleted |
| `owner` | `note`, `owner` | A note has a new owner (Make Owner, or the old owner was deleted) |
| `trashed`, `restored` | `note`, `by` | The owner trashed the note, or restored it |
| `settings` | | Another of this account's devices changed the synced settings |
| `signedOut` | | This device was signed out; the socket closes next |
| `locked` | `until` | This account was locked; the socket closes next |

A device catches up on a notice of a kind it doesn't know. A device that was offline doesn't get the notices it missed: on reconnecting, it catches up from `GET /api/notes` and `GET /api/settings`.

## Fixtures

[`fixtures/sync/`](fixtures/sync) holds:

- `<name>.shared.automerge` and `<name>.personal.automerge`: the core's documents for each note in [`fixtures/notes/`](fixtures/notes). The core and the server read them back as that note, byte for byte (the device's own keys taken from the note file).
- `merges/<scenario>/`: `base.json`, and `a.json` and `b.json` made from it on two devices at once. The core writes `base` into new documents, saves them, applies `a` and `b` to two forks of them, merges, and reads the result back as `merged.json`, byte for byte, with the device's own keys taken from `base`. Two sides never change the same key, since which side Automerge picks then depends on the documents' random actor IDs, except `modifiedAt`, whose rule decides (`modified-at`).

The core also checks that each note fixture goes into new documents and reads back as itself, byte for byte, both in memory and after saving and loading the documents, as one change each, and that applying it again changes nothing.

`cargo test` in `core/` runs these checks, and `GOBY_WRITE_SYNC_FIXTURES=1 cargo test` rewrites the documents and each `merged.json`. The server reads the documents with `npm test` in `apps/server`. The documents change on every run (new actor IDs and times), so only commit them when the mapping changed.

## Versions

The mapping version is recorded here and in each shared document's `version`. Mapping version 1 is any document without a `version` key at its root. A change that an app on the older mapping would read wrongly, or write in a way that loses something, adds that key and bumps the version.
