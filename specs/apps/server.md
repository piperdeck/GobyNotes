# Goby Server

A self-hosted server that syncs Goby between devices, lets people with accounts on it share notes, and lets several of them edit a note at once. It runs as one Docker container.

Unlike the client app specs, this one doesn't go feature by feature: the server stores and relays notes and never edits them, so most features don't touch it. It covers what the server is designed to do, and how. The features that depend on it are [sync](../features/sync.md), [sharing](../features/sharing.md) and [live editing](../features/live-editing.md). The protocol devices speak is in `format/SyncFormat.md` ("Protocol"), and the synced settings in `format/Settings.md`.

Code in `apps/server/`. Running it, for people: `apps/server/README.md`. For sessions: `apps/server/CLAUDE.md`.

## What it does

- Keeps the source-of-truth copy of every note, as Automerge documents, with their full history.
- Accounts, devices and sign-in; invite codes; an admin panel.
- Syncs each note's documents with every device allowed to see them, live, over a WebSocket, and catches devices up when they connect.
- Sharing: who can see and edit which note, and making and removing each person's personal documents.
- Presence (cursors, who's in a note) and notices (shared, removed, trashed, locked, settings changed) on a second WebSocket.
- Images, content-addressed, with per-user quotas.
- Backup and export.

It **reads notes, but never writes them**: it checks only who may send and receive changes. It reads a note back from its documents only to show its title in the admin panel and for export, through the Rust core built to WebAssembly (`src/mapping.ts`), which keeps unknown keys, so a new note format version needs no server update (a new mapping version does). It indexes the images each note's shared document uses, so the people a note is shared with can download them. The only documents it writes are the empty personal documents it makes.

## Running it

- One container, one volume: everything is in `/data`, an SQLite database (accounts, devices, shares, settings, note documents) and `images/`.
- One port (8080) for the API, both WebSockets and the admin panel. HTTPS comes from a reverse proxy (the README shows Caddy). `X-Forwarded-Proto` and `-For` are trusted only from `GOBY_TRUSTED_PROXIES`.
- Settings are environment variables: `GOBY_SERVER_NAME`, `GOBY_PUBLIC_URL`, `GOBY_TRUSTED_PROXIES`, `GOBY_ALLOW_HTTP` (default `false`; without it, requests that didn't arrive over HTTPS are refused), `GOBY_MAX_IMAGE_MB` (25), `GOBY_USER_QUOTA_GB` (none), `GOBY_ADVERTISE` (`true`: Bonjour `_goby._tcp`, which needs host networking), `PORT`.
- Settings from before the rename to Goby (`STICKLER_*`) still count, with `GOBY_*` winning (`configFromEnv`), and `stickler.db` (with its WAL files) is renamed `goby.db` on start (`db.ts` `open`), so a deployment from before keeps working unchanged.
- Left from the rename: the deployment keeps its public address from before, since every device has it saved and changing it means signing in again. Its old container, images and volume are kept, stopped, until Piper says they can go. The `STICKLER_*` fallback can go once no deployment uses those settings (none of Piper's does).
- Images for `linux/amd64` and `linux/arm64`, tagged with the full version, the release and `latest`.
- Updating is pulling a new image and restarting; the database is migrated on start, after a copy goes to `/data/backups/`.
- Size: a family or small team, about 50 accounts and 10,000 notes each, on a Raspberry Pi 4. A document stays in memory once a device has synced it, until the server restarts.

## Accounts and devices

- On first start with an empty `/data`, the server prints a one-time setup link; it makes the first account, an admin.
- An account has a username (unique, case-insensitive, letters, digits, `.`, `_`, `-`), display name, photo, color and password (10 characters or more, Argon2id). Display names, photos and colors are visible to everyone on the server.
- People join with an **invite code** (one use, 7 days) or are **made by the admin** with a temporary password, changed at first sign-in (until then only a few calls work).
- Sign-in is rate-limited: 5 failures per username and 30 per address in 15 minutes.
- Signing in gives a **device token**. A device can be signed out from another of the user's devices or by the admin.

## The admin panel

At `/admin`, for admins, signed in with their Goby username and password: plain HTML forms with a session and CSRF tokens.

- **Users:** display name, storage and quota (settable), last seen, status; their devices (with app and protocol versions, warnings for devices too old, Sign Out); **Lock** (until unlocked or a date: devices signed out, notes kept and still usable by others); **Delete** (typing the username to confirm); **Reset password**; **Make admin / Remove admin** (always at least one).
- **Orphaned notes** (left by deleted users with nobody to pass them to): title, old owner, size; **Assign to…** or **Delete**.
- **Invites**, **Create user**, and **Server** (version, protocol versions, storage, the backup and export commands).

## When a user is deleted

Each shared note they own passes to the person it was shared with first (skipping deleted ones); unshared notes become orphaned. They're removed from notes shared with them; devices signed out; account, profile and settings deleted. Their images stay while a note uses them, and count against that note's new owner.

## The API

HTTP for everything but note editing; the full protocol is in `format/SyncFormat.md`.

- `GET /api/info` (no sign-in): name, version, protocol versions, whether plain HTTP is accepted.
- `POST /api/sessions` (sign in), `POST /api/invites/<code>/accept`.
- `GET /api/notes`: every note the account can see, with its role and the ID of the account's personal document for it. `POST /api/notes` registers a note before its first upload (the device becomes owner; the server makes its personal document). `DELETE /api/notes/<id>`: from the owner, deletes it for everyone; from anyone else, leaves it. Deleting a note that's gone succeeds, so queued calls can be retried.
- `GET /api/notes/removed` (notes the account had and was taken off, or that were deleted) and `POST /api/images/missing` (which of these images the server lacks): how a device tells that a server was restored from a backup, and keeps or sends again what it lost.
- `PUT`/`GET /api/images/<name>` (the hash must match the name; any image a note you can see uses is downloadable).
- `GET/PUT/DELETE /api/notes/<id>/shares`, `GET /api/users?query=`, `GET/PATCH /api/me`, `GET/PATCH/DELETE /api/devices`, `GET/PUT /api/settings` (PUT merges keys; `null` removes one), `POST /api/password`.
- **`GET /api/ws`**: Goby's own protocol (protocol 3, `format/SyncFormat.md`): CBOR messages carrying Automerge's sync messages, one exchange per document, for the shared and personal documents. The token is checked when it opens (as a header, or `?token=` for clients that can't set headers), and the share policy checks every document asked for or sent: a note's shared document for everyone it's shared with (read-only for viewers), a personal document only for its person. A viewer's sync state is Automerge's read-only one, so nothing it sends is taken in.
- **`GET /api/live`**: our own WebSocket for presence and notices, as small JSON messages. Presence for a note goes only to devices that can see it; positions are UTF-16 offsets, with the note's `version` they're measured in relayed as sent (hex hashes only).
- The **protocol version** decides whether a device and server can sync. While Goby is unreleased, a server needn't keep speaking older ones.

## Keeping notes safe

- Not end-to-end encrypted; whoever runs the server can read notes, and devices say so. Connections are encrypted by the proxy; encryption at rest is the host's disk encryption.
- Full history is kept (Automerge keeps it anyway), and every change says who made it, ready for Version History.
- `goby-server backup <file>` writes a consistent snapshot while running; `goby-server export <user> <folder>` writes a person's notes as ordinary note files.

## Implementation

- **One Rust program** on the core: `axum` for HTTP and WebSockets, `rusqlite` with SQLite built in, `argon2`, `mdns-sd` for Bonjour. Sync is the core's on both ends: the server runs its `SyncServer` (`core/src/sync_server.rs`), and reads notes with its `sync::read`.
- `src/main.rs` (the server and the `backup`/`export` commands, in `commands.rs`), `http.rs` (what every request goes through: proxies, HTTPS, errors), `api/` (the HTTP API), `admin/` (the panel: `mod.rs` does things, `pages.rs` is its HTML), `sockets.rs` (both WebSockets), `server.rs` (what the server knows and does, whoever asks), `sync.rs` (documents, with the core, and the share policy), `live.rs` (presence and notices), `store.rs` (queries), `documents.rs` (documents as the core's chunks in a `documents` table, and the notes in them), `db.rs` (opening and migrating, with a backup first; `schema.sql`), `passwords.rs`, `docid.rs` (base58check document IDs), `config.rs` (environment).
- **One lock around the database and the documents**, so each request sees and leaves them as they are together. It's never held while waiting for the network or hashing a password.
- **Stored before sent.** If a change can't be stored, or a document makes Automerge panic, the document is dropped from memory and read again from storage, and the devices syncing it are disconnected, so they start it again and send what's missing.
- When a note's shared document changes, the server reads the note (as the apps would) for the images it uses and whether its owner has trashed it. It knows nothing of how documents keep a note.
- **Each connection starts every document's sync again**, with a fresh sync state: a change sent into a dead connection is never counted as delivered.
- Images no note uses are kept, and still count against their uploader.
- **Tests:** `apps/server/tests/` starts a real server on an empty folder and drives it from outside, over HTTP and WebSockets, so the same tests run against any `goby-server` (`GOBY_SERVER` names it). `core/tests/server_sync.rs` (`scripts/check-all.sh` runs it) syncs three devices on the core through one.
- **The Node server** it replaced (`src/*.ts`) is in the repository until step 3 of [encrypted-sync](../initiatives/encrypted-sync.md) is done. Both use the same database, so either can take over from the other.

## Later

**End-to-end encryption:** [initiatives/encrypted-sync.md](../initiatives/encrypted-sync.md).

A web app served by the server (keep the API free of native-client assumptions), online only ([web.md](web.md)), which needs a summaries endpoint for its note grid and search, and cookie sign-in for the API, WebSockets and images; passkeys; sharing by tag; mentions; a hosted version (keep storage behind interfaces, SQLite → Postgres and the images folder → object storage, and a note's live editing in one process at a time).

## Changes

- 2026-12-03 — The first Stickler Server (0.5): accounts, invites, devices, `/api/ws` and `/api/live`, sharing, quotas, the admin panel, backup and export, Docker images for amd64 and arm64. Fixed stale per-peer sync state after a dropped connection by making each connection a new peer. Designed in [old/stickler-server.md](../old/stickler-server.md).
- 2026-12-04 — This spec written in the specs reorganisation.
- 2026-12-06 — No promise to keep speaking older protocol versions while Stickler is unreleased (was: at least a year).
- 2026-12-11 — Planned for the web app: a summaries endpoint and cookie sign-in ([web.md](web.md)).
- 2026-12-13 — Protocol 2 only (mapping 2): reads notes through the Rust core's WebAssembly build; the image is built from the repository's root ([long/2026-12-13-sync-on-the-core.md](../long/2026-12-13-sync-on-the-core.md)).
- 2026-12-13 — 0.6.1: documents are no longer dropped from memory when idle; doing so emptied small ones in storage ([long/2026-12-13-sync-fixes-after-deploying.md](../long/2026-12-13-sync-fixes-after-deploying.md)).
- 2026-12-13 — Known bugs listed: export can fail on an upgraded note's folds.
- 2026-12-13 — Exported notes are written by the Rust core's WebAssembly build; `appleJson.ts` is gone.
- 2026-12-14 — The `created` notice: a note a device registers is announced to its owner's other devices once its shared document has arrived (`Server.announcing`), so they fetch it at once; before, they only found it at their next catch-up, which on the Mac meant relaunching.
- 2026-12-15 — `/api/live` relays presence's `version` (the shared document's heads its ranges are measured in) ([long/2026-12-15-live-editing-typing-and-cursors.md](../long/2026-12-15-live-editing-typing-and-cursors.md)).
- 2026-12-16 — The Settings notice about privacy now says notes are encrypted on their way to the server and that whoever runs it can read them, marked Beta (`cross-platform/sync/tweaks-2`).
- 2026-12-21 — Stickler Server is now Goby Server; `STICKLER_*` settings and `stickler.db` still work. See [long/2026-12-21-rename-to-goby.md](../long/2026-12-21-rename-to-goby.md).
- 2026-12-21 — The image copies `core/cxx`, a member of the core's workspace, which cargo needs to build the core (it had stopped building since the edit API).
- 2026-12-21 — What the rename left on the server side (the public address, the old deployment kept, the `STICKLER_*` fallback) noted under "Running it".
- 2026-12-23 — Protocol 3 (0.9): `/api/ws` is Goby's own protocol, run by the core's `SyncServer` through WebAssembly; automerge-repo is gone, and documents move to a `documents` table once. See [long/2026-12-23-protocol-3.md](../long/2026-12-23-protocol-3.md).
- 2026-12-23 — Brought up to date after 0.9: no automerge-repo left in "Running it" or the tests; `server_sync.rs` is what to run after changing `sync.ts`.
- 2026-12-25 — Planned: the server as one Rust program, then end-to-end encryption ([initiatives/encrypted-sync.md](../initiatives/encrypted-sync.md)).
- 2026-12-25 — Rewritten in Rust as one program: same protocol, database, settings and commands. "Known bugs" is gone: export no longer fails on a note whose folds make Automerge panic. See [long/2026-12-25-rust-server.md](../long/2026-12-25-rust-server.md).
- 2026-12-25 — The image no longer copies `core/cxx`, deleted with the Qt app.
- 2026-12-27 — The server remembers who was taken off which note (the `removals` table, filled by triggers on `members`; database version 3) and says which images it doesn't have, so devices cope with a restored backup (`GET /api/notes/removed`, `POST /api/images/missing`).
- 2026-12-27 — The Rust server has all of that too, with the same migration, so either server still opens the other's database. `scripts/test-server.sh` can be restored from a backup (`backup` and `restore` on its input), which `server_sync.rs` uses.
- 2026-12-30 — The Rust server's first release is prepared without the encrypted store (`server/rust-server/changes-2`), so the Node server in `main` can take its database back; a released Node 0.10 can't, and needs the copy made in `backups/` first. Checked on a copy of real data, both ways, and in Docker on ARM and emulated Intel/AMD.
- 2026-12-30 — 0.11 released, the first with the Rust server. No image or program is published yet: a server is built from the repository.
