# Sync on the Rust core (2026-12-13)

Branch `cross-platform/sync/changes-2`: step 2 of [the Rust core](../initiatives/rust-core.md). Every app and the server now sync through one implementation in `core/`, speaking sync mapping 2 and protocol 2 (`format/SyncFormat.md`).

## What changed

- **Mapping 2 and protocol 2.** A line is an Automerge block holding its style, so a line's style is one value that merges cleanly. Servers speak only protocol 2, so older apps stop syncing until they're updated. The first protocol 2 device with a note rewrites its mapping 1 document as mapping 2. A note only the server has stays unreadable until such a device syncs it.
- **The core** (`core/src`):
  - `sync.rs` is the mapping.
  - `engine.rs` is the engine, on `samod`, the Rust automerge-repo, over `/api/ws`.
  - `api.rs` is the HTTP API.
  - `live.rs` is `/api/live`.
  - `session.rs` covers status, presence, notices, pausing, synced settings and signing out.
  - `ffi.rs` is the UniFFI API: `Server`, `startSync`, `SyncClient`, and `SyncHost` as a trait each app implements.
  - The core runs on its own Tokio runtime. It trusts the device's certificates through `rustls-platform-verifier`.
- **The server** reads notes through the core built to WebAssembly, in place of its TypeScript reader. Its Docker image is built from the repository's root.
- **Android** syncs on the core:
  - `LibraryHost` and `Sync`, with the token in the Keystore and catch-up in the background every 15 minutes at most.
  - Settings ▸ Sync, Share…, presence and others' cursors, pausing, read-only notes for viewers, and "Shared by" on cards.
  - automerge-java is gone, and the app is 64-bit only.
- **The Mac** syncs on the core: `CoreHost` over the `NoteStore`, `SyncSession` on `SyncClient`, and `ServerAPI` over `Server`. Synced settings now sync, through `SyncedSettings` over user defaults. The Swift engine, its mapping, automerge-swift and automerge-repo-swift are gone. The Swift engine's old `.automerge` files are deleted at launch.

## Problems found and fixed on the way

- **Saves undid changes from elsewhere.** A save was written over the documents' latest state. So a change from elsewhere that the app hadn't shown yet was undone, and an edit flushed from the editor just before a read was lost. Now a save is written from where the app's copy was last read (`sync::save_at`, forking at those heads) and merged. A render writes the flushed edit before reading.
- **Images arrived late.** Images in a change from elsewhere were fetched only at catch-up. Between two accounts sharing a note, an image one person put in didn't reach the other. Now they're fetched when the change arrives, and a device's images go up before the change that uses them.
- **Android lost keystrokes typed while a change from elsewhere was on its way.** Now they're typed again into the incoming text (`retype`). Keys arriving in bursts a few milliseconds apart can still lose one (`shortcut:` until step 8).
- **Signing out left empty folders.** It left the core's document folders behind, empty. The hosts now remove a folder once it's empty.
- **Names.** The core's `Host`, `Event`, `Status` and `Range` clashed with Swift's and Foundation's, so they're `SyncHost`, `SyncEvent`, `SyncStatus` and `TextRange`.
- **The wrong side blamed.** An app on a server that only speaks older protocols now says the server needs updating (`server_too_old`), not the app.

## How it was checked

- `core/tests/server_sync.rs` syncs three devices through a real server, two of one account and one of another. It covers:
  - settings, notes and live edits
  - typing that races a change from elsewhere
  - pausing
  - sharing as an editor, and taking someone off a note
  - presence
  - images within one account and between the two
  - trash and delete
  - a device signed out from elsewhere
- `swift run SticklerChecks server-sync` does the same with three Macs through `CoreHost`.
- Android's `SyncTest` syncs two libraries through a real server.
- On a Pixel 8 Pro, against a local server, with a second device and a second account on the core, these worked:
  - signing in, and the first upload
  - edits both ways, live
  - cursors
  - pausing
  - Share… both ways
  - a viewer's note being read-only and showing "Shared by"
  - signing out
- Not tried by hand: the Mac's own sync screens, and sync over a slow or dropping connection.

## Updating a server

Deploy the new server and update every app together. Back up the server's `/data` first: each note's document is rewritten by the first device that syncs it. Then let a device that has every note sync before signing in a new one.
