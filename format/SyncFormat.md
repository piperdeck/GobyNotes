# Stickler sync format

**Mapping version 1.** How a note ([NoteFormat.md](NoteFormat.md)) is kept in Automerge documents for Stickler Server (`specs/features/sync.md`; the server is `specs/apps/server.md`). The server reads notes back with this mapping too (for the admin panel and export) but never writes them. The macOS app's `apps/macos/Sources/SticklerSync/NoteSync.swift` is the reference implementation, Android's is `apps/android/app/src/main/java/app/stickler/android/sync/NoteSync.kt`, and the fixtures in [`fixtures/sync/`](fixtures/sync) are the tests. When this document and the fixtures disagree, the fixtures win.

**Notes in formatVersion 1's form.** Mapping version 1 predates formatVersion 2 and keeps a note as formatVersion 1 held it: markers and heading marks in `text`, `collapsed`, `anchors` and checklist items at character offsets, and numbered items as `numlist` widgets. Apps convert between the two (`NoteFormat.md`, "Reading formatVersion 1"), so documents are the same whichever version a device stores. What a line's `styles` entry holds that formatVersion 1 can't (unknown keys, a style an app doesn't know) isn't synced. Mapping version 2 is to keep line styles as Automerge blocks (`specs/initiatives/markdown-characters.md`).

How devices talk to the server is under "Protocol", below. `apps/server/` is its implementation, and its tests are scripted clients.

## Documents

A note is kept in two kinds of document:

- **The shared document**, one per note, whose ID is the note's UUID. Everyone the note is shared with syncs it.
- **A personal document** for each person and note, which only that person's devices sync. It holds the keys that are each person's own. The server makes it (with its empty `props` and `collapsed`, so no two devices ever make them at once) when the note is created or shared with that person, chooses its ID, and lists it with the note.

Keys that are **each device's own** (`frame`, `pinned`, `collapsedToBar`) are in neither. A device keeps them in its own copy of the note, and a note that arrives on a device for the first time has the defaults.

| Note key | Where |
| --- | --- |
| `text`, and `bold`, `italic`, `strikethrough`, `highlights` | Shared: `text` and its marks |
| `links`, `images`, `widgets`, `tables`, `stamps`, `tags`, `checklist`, `anchors` | Shared: `objects`, placed by marks |
| `color`, `fontSize`, `archivedAt`, `closed`, `starred` | Personal: `props` |
| `collapsed` | Personal: `collapsed`, as cursors |
| `trashedAt` | Shared `props` when the owner trashed the note, otherwise personal `props` |
| `frame`, `pinned`, `collapsedToBar` | Neither |
| Everything else (`id`, `createdAt`, `modifiedAt`, `customTitle`, `font`, `smartChecklists`, and every key the app doesn't know) | Shared: `props` |

A device that has a note but not its shared document (it had the note before it connected) loads the server's document and applies its note to it as a change. It never makes a second document for a note the server already has, since two documents' root `text` objects can't merge.

## The shared document

```
text      Text   the note's text, with marks
objects   Map    "<list>/<key>" → Map: one object's fields
props     Map    every other shared key → its JSON value
```

All three are made with the document, so no device ever makes them concurrently with another, which would lose one side.

**Offsets.** The note format counts UTF-16 code units. A document counts in whatever its text encoding is: unicode scalars for any document loaded from bytes, and for those made by `automerge-repo-swift` and `automerge-java`. Every app converts each offset in one place (`Offsets` in both apps).

### Formatting

`bold`, `italic` and `strikethrough` are marks of those names with the value `true`, and `highlights` are marks named `highlight` whose value is the color. They expand after (`expand: after`): text typed at the end of a run takes its formatting, as on the Mac, where formatting comes from the character before the caret. Removing formatting is a mark with the value `null` and no expansion.

Read back, each name's marks become its list in text order, with touching runs of the same value joined. That's the format's canonical order.

Marks with names an app doesn't know are left as they are, and so are marks for objects in lists it doesn't know.

### Objects

Each object in `links`, `images`, `widgets`, `tables`, `stamps`, `tags`, `checklist` and `anchors` is an entry in `objects`, keyed by its list, `/` and a random key (16 lowercase hex digits): `links/3f2a9c1b77d04e15`. The entry holds the object's fields as they are in the note, except `location`, nested objects and arrays as Automerge maps and lists.

Its place is a **one-character mark named for its key**, with the value `true` and no expansion:

- on its U+FFFC, for links, images, widgets, tables, stamps, tags, and checklist `done` and `copy` marks,
- on its paragraph's first character, for anchors and checklist `item` marks. Read back, these are wherever that paragraph now starts, even when the mark has ended up mid-paragraph (someone typed at its start).

An object at the very end of the text, where there's no character to mark (an anchor on an empty last paragraph), has no mark and keeps `"location": "end"` in its entry. Read back, that's the start of the last paragraph.

Deleting the character deletes its mark, so the object goes with it: an entry with no mark is skipped when reading, and removed by the next save.

Read back, each list is sorted by location (then by key).

**Tables:** a table's `cells` is a list of rows, each a list of Automerge texts, so typing in different cells, or in the same cell, merges character by character. Adding or removing rows and columns changes the lists. Everything else in a table (`formatting`, the objects in its cells, sizes) is plain values. So a cell's formatting and objects keep their offsets: when two people edit the same cell at once, they can end up slightly off. Mapping version 2 could make them marks too.

**Tags** (since 2026-12-12): every save also writes `tagsAreObjects: true` into the shared `props`. Read back, that key is dropped, and a document that has it is a note with `tags` (empty if it has none). A document without it was saved when tags were `#tag` text, and is read as a file without `tags` is (`NoteFormat.md`, "Reading files without `tags`"). Android keeps tags as text in memory and doesn't write the key yet. Mapping version 2 won't need it.

### Other keys

`props` holds every other shared key with its JSON value: strings, numbers (whole numbers as integers, others as floats), booleans, `null`, and objects and arrays as Automerge maps and lists. Since maps merge key by key, two people changing different keys, or different keys of the same object, both win.

**Two people changing the same key at once:** Automerge keeps both values and picks one, the same one on every device, but not necessarily the later edit. That's what happens for every key but one: `modifiedAt` reads back as the **latest** of its values (they're ISO 8601 strings in UTC, so the latest sorts last), since a note that saved at 10:00 on one device and 9:00 on another was modified at 10:00. The next save writes it as a single value again.

## The personal document

```
props      Map    this person's own keys → their JSON values
collapsed  List   one entry per folded paragraph
```

Each fold is the bytes of an Automerge **cursor** into the shared document's `text`, at the paragraph's first character, or the string `"end"` for a paragraph at the very end of the text. A cursor survives its character being deleted by moving to a neighbour, and one that lands mid-paragraph means that paragraph. Read back, folds are sorted, without repeats.

**Trash:** when the owner trashes a note, `trashedAt` goes in the shared `props`, so it's trashed for everyone, and restoring it removes it. When anyone else trashes it, it goes in their personal `props`. Read back, the shared `trashedAt` wins.

A personal document that's still empty (a note just shared with them) reads with no personal keys, so the note has the format's defaults until their device writes theirs.

## Saving

On each save, a device writes its note into the documents as the **difference** from what they hold, so a save that changed one word changes one word:

- `text` as its difference from the document's: Automerge's `updateText` on the Mac (by grapheme), and a longest-common-subsequence diff by code point on Android, whose binding has no `updateText`. They can make different changes for the same edit, which merge the same way.
- Formatting by comparing each character's marks with the note's ranges, and marking only the runs that differ.
- Objects by matching the note's to the document's by list and location (after the text change has moved them). A match keeps its key, its fields are updated key by key, and its mark is moved if it isn't where it should be (a paragraph's mark that drifted). Objects with no match are added, and the document's unmatched ones removed.
- Maps key by key, and texts in table cells with `updateText`. Other lists are replaced whole when they differ.
- Folds are rewritten when they differ.

All of it is **one change** per document (one commit), so a save syncs as one message. Applying a note that hasn't changed changes nothing.

**One change, even with a repo watching.** A repo library (`automerge-repo-swift`, `org.automerge.repo`) syncs a document as soon as it changes, and generating a sync message commits whatever is pending. So a save written straight into the repo's document could go out as several changes, without its message. A burst of separate changes stalled the stock server in the spike, and Stickler Server survives one, but a save is still one change. So a device writes each save into a **fork** of the repo's document that nothing watches, commits it there once, with its message, and then merges the fork back into the repo's document. The repo then sees one finished change. The same goes for changes that aren't saves, such as a fold or a restore from Version History.

### Who made a change

Every change a device makes carries a **commit message** saying who made it, for Version History (`specs/apps/server.md`, "Keeping notes safe"), whose design is still to come. The message is a JSON object:

```json
{"user":"piper","device":"3f2a9c1b77d04e15"}
```

`user` is the account's username, and `device` is the device's ID, as `GET /api/devices` lists it. A later version may add keys; readers ignore keys they don't know. The change's own time is the time it was made (Automerge records it with the change).

The server writes `{"server":true}` on the only changes it makes, the empty personal documents. A change with no message, or one that isn't such an object, was made before this rule (the documents in `fixtures/sync/`, or made before a device connected): Version History shows it without a person.

The server doesn't check messages: a device can pass on changes other devices made, so the sender isn't always the author. Attribution is as trustworthy as the devices, like everything on a server whose people trust each other.

`automerge-java` 0.0.9 can't set a commit message (its `Transaction.commit()` takes none, down to its native layer), so Android can't do this yet: see "Automerge support" in the spec.

Reading the documents back gives a note in the format's canonical form, which is how every app writes its note file.

## Protocol

**Protocol version 1.** How a device talks to Stickler Server. The protocol version is separate from the app and server versions: a server lists the versions it speaks in `GET /api/info`, a device sends the one it speaks when it signs in, and a device that speaks none of them can't sync until it's updated. There's no promise to keep speaking older versions while Stickler is unreleased.

Every request but `GET /api/info`, signing in and accepting an invite carries the device's token as `Authorization: Bearer <token>`. WebSocket clients that can't set headers put it in the URL instead: `/api/ws?token=<token>`. Everything else is HTTPS only, unless the server sets `STICKLER_ALLOW_HTTP`.

Bodies are JSON. An error is a status and `{"error": "<code>", "message": "<plain words to show>"}`, sometimes with more fields. Codes a device acts on:

| Status | `error` | Meaning |
| --- | --- | --- |
| 401 | `signed_out` | The token isn't valid: the device was signed out, or its account deleted. Sign in again. |
| 401 | `wrong_password` | |
| 403 | `https_required` | The request came over plain HTTP. |
| 403 | `locked` | The account is locked (`until`: when it unlocks; `9999-…` until the admin unlocks it). |
| 403 | `password_change_required` | Only `GET /api/me`, `POST /api/password` and `DELETE /api/devices/current` work until the password is changed. |
| 426 | `app_too_old`, `server_too_old` | The protocol versions don't overlap (`protocols`: the server's). |
| 429 | `too_many_attempts` | Too many failed sign-ins (`retryAfter`: seconds, also in `Retry-After`). |
| 507 | `storage_full` | An image would go over the account's quota. |

A **profile** is `{username, displayName, color, photo}`: `color` is `#RRGGBB`, and `photo` is a path to fetch it from (`GET`, with the token) or `null`.

### Finding a server and signing in

- `GET /api/info` → `{name, version, protocols: [1], allowsHttp}`. Answers over plain HTTP too, so a device can tell "this server doesn't accept unencrypted connections" apart from "no server here".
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

- `GET /api/notes` → `[{id, document, role, personalDocument, sharedAt, owner}]`: every note the account can see. `id` is the note's UUID, `document` its shared document's automerge-repo ID (the UUID's 16 bytes), `role` is `owner`, `editor` or `viewer`, `personalDocument` the ID of this person's personal document for it, and `owner` a profile (`null` for an orphaned note).
- `POST /api/notes` `{id}` → 201 and the note's entry, as above. A device calls it before it first sends a note's shared document: the server only syncs documents it knows. The server makes the owner's personal document then. Posting a note this account already has answers 200 with its entry; one another account has answers 409 `note_taken`.
- `DELETE /api/notes/<id>`: from the owner, deletes the note for everyone (its shared document, every personal document, its shares), and the others get a `deleted` notice. From anyone else, removes them from it (their share and personal document), and the owner gets a `left` notice. Always 204, even for a note that's already gone, so a queued call can be retried.
- `GET /api/notes/<id>/shares` → `[{user, role, sharedAt}]`, owner first, then by when it was shared with them. Anyone the note is shared with can read it.
- `PUT /api/notes/<id>/shares` `{username, role}`: the owner shares the note or changes someone's role (`editor`, `viewer`), and returns the shares. The person gets a `shared` notice (or `role`). `role: "owner"` is **Make Owner**: only for someone it's shared with already, and the old owner becomes an editor.
- `DELETE /api/notes/<id>/shares/<username>`: the owner takes someone off. They get a `removed` notice.

### Images

- `PUT /api/images/<name>` with the image's bytes: `<name>` is as in the note format (the first 32 hex digits of the bytes' SHA-256, `.`, the extension), checked against the bytes. 201 when stored, 204 when the server already has it; 400 `hash_mismatch` or `bad_name`, 413 `too_large` (over `STICKLER_MAX_IMAGE_MB`), 507 `storage_full`.
- `GET /api/images/<name>` (or `HEAD`): for whoever uploaded it, or anyone who can see a note that uses it. Otherwise 404.

### `/api/ws`: documents

A WebSocket speaking `automerge-repo`'s protocol, for the shared documents and personal documents. Each `join` binds its peer ID to the signed-in device, and the server refuses (closes with 4003) a peer ID another device holds. Every document a device asks for or sends is checked against its permission:

- a note's shared document: everyone it's shared with, read-only for viewers (their changes are dropped, and the rest of their sync messages still answered);
- a personal document: only its own person's devices;
- anything else: `doc-unavailable`.

Each connection is a new peer, both ways: the server answers a `join` with a peer ID of its own for that connection, and neither side's storage ID is passed on. So a device starts every connection with a fresh sync state, and must not keep one from an earlier connection: one that counted changes sent into a connection that had died as delivered would never send them again.

The server announces nothing: a device asks for what `GET /api/notes` lists. Ephemeral messages aren't relayed (presence is on `/api/live`). Signing a device out closes its sockets with 4001.

### `/api/live`: presence and notices

A second WebSocket, of small JSON messages. On opening, the server sends `{"type": "hello", user, device}`, where `user` is a profile and `device` is `{id, name, platform}`.

A device sends:

- `{"type": "presence", "note": <id>, "ranges": [[location, length], …]}`: where its cursors and selections are in the note, as UTF-16 ranges of `text` (a caret has length 0). It sends one when it opens the note and whenever they move. Up to 100 ranges.
- `{"type": "leave", "note": <id>}`, when it closes the note. Closing the socket leaves every note.

The server sends each presence message, with the sender's `user` and `device` added, to the other devices in that note that can see it. A device arriving in a note is sent everyone already there. `{"type": "left", note, device}` says a device left.

Notices are `{"type": "notice", "kind": …}`:

| `kind` | Fields | When |
| --- | --- | --- |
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

A device that was offline doesn't get the notices it missed: on reconnecting, it catches up from `GET /api/notes` and `GET /api/settings`.

## Fixtures

[`fixtures/sync/`](fixtures/sync) holds:

- `<name>.<app>.shared.automerge` and `<name>.<app>.personal.automerge`: each app's documents (`mac`, `android`) for each note in [`fixtures/notes/`](fixtures/notes). Every app, and the server, reads **every app's** back as that note, byte for byte (the device's own keys taken from the note file), so a document one app writes in a way another misreads fails a check.
- `merges/<scenario>/`: `base.json`, and `a.json` and `b.json` made from it on two devices at once. Every app writes `base` into new documents, saves them, applies `a` and `b` to two forks of them, merges, and reads the result back as `merged.json`, byte for byte, with the device's own keys taken from `base`. Two sides never change the same key, since which side Automerge picks then depends on the documents' random actor IDs, except `modifiedAt`, whose rule decides (`modified-at`).

Every app also checks that each note fixture goes into new documents and reads back as itself, byte for byte, both in memory and after saving and loading the documents, as one change each, and that applying it again changes nothing.

On the Mac, `swift run SticklerChecks Sync` runs these checks, and `swift run SticklerChecks sync-fixtures` rewrites the Mac's documents, the merge inputs (in the Mac's form) and each `merged.json`. On Android, `./gradlew :app:testDebugUnitTest` runs them, and `STICKLER_WRITE_SYNC_FIXTURES=1 ./gradlew :app:testDebugUnitTest --tests '*SyncMappingTest*' --rerun` rewrites Android's documents. The server reads them with `npm test` in `apps/server` (it has no writer, so it reads the merge scenarios' results but doesn't make them). Review the diff: the documents change on every run (new actor IDs and times), so only commit them when the mapping changed, and then from every app.

## Versions

The mapping version is recorded here. A document doesn't record it: mapping version 1 is any document without a `version` key at its root. A change that an app on the older mapping would read wrongly, or write in a way that loses something, adds that key and bumps the version.
