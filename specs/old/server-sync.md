> **Old initiative (moved here 2026-12-14).** Finished: every app syncs through Stickler Server on the Rust core, and the server is deployed. What it left open is in other specs: finding servers and self-signed certificates in [features/sync.md](../features/sync.md); the "shared with you" notification in [features/sharing.md](../features/sharing.md); `:paste`'s `device` and `user` keys in [features/paste-widget.md](../features/paste-widget.md); Version History in features/sync.md and [apps/server.md](../apps/server.md); a fake-server test for the sync engine in [initiatives/rust-core.md](../initiatives/rust-core.md) (step 2). Sync's code and its rules are in features/sync.md, the app specs and the rust-core initiative.

# Initiative: sync through Stickler Server

**Goal:** every Stickler app syncs through [Stickler Server](../apps/server.md), with [sharing](../features/sharing.md) and [live editing](../features/live-editing.md), as [features/sync.md](../features/sync.md) describes.

**Started:** 2026-12-03. The original plan, with its reasoning and the questions it answered, is [old/stickler-server.md](../old/stickler-server.md) ("Building it", and "Automerge support" for the libraries' catches).

## Steps

| # | Step | State |
| --- | --- | --- |
| 1 | Spike Automerge in Swift and Java (`spikes/automerge/`) | Done 2026-12-03 |
| 2 | The note ↔ document mapping, `format/SyncFormat.md`, fixtures; Mac then Android | Done 2026-12-03 |
| 3 | The server (`apps/server/`), protocol, TypeScript reader | Done 2026-12-03 |
| 4 | Mac sync: connecting, syncing, live changes, the indicator, sharing, presence | Done 2026-12-03 (0.5) |
| 4.5 | Mac sync, the rest (below) | In progress |
| 5 | Android sync | Done 2026-12-13, on the Rust core |
| — | Version History | Not designed |

## Step 4.5: Mac, the rest

- [x] **Pausing a note** from the indicator (2026-12-04, `feature/sync-ui-toolbar`): `SyncEngine.pause`/`resume` with forked documents, `State.paused`.
- [ ] **Finding servers** with Bonjour (`_stickler._tcp`). The server already advertises.
- [ ] **Self-signed certificates.** Since 2026-12-13 the core trusts what the device trusts, so one trusted in the Keychain works; pinning one in the app is still not built. Pin the root of the chain (or its public key), not the server's certificate: Caddy's local authority replaces the leaf about every 12 hours and its intermediate weekly. Catch: `automerge-repo-swift` 0.3.2 opens `/api/ws` on `URLSession.shared` (`WebSocketProvider.swift`), which can't trust a certificate, so it needs an upstream change, our fork, or a `NetworkProvider` of our own. Meanwhile a certificate trusted in the Keychain, or a real one, works.
- [ ] **The "Alex shared “Groceries” with you" notification.**
- [x] **Synced settings** (2026-12-13, on the Rust core).
- [ ] **`:paste`'s `device` and `user` keys** ([paste-widget](../features/paste-widget.md)): a minor note format version, with `format/` updated in the same commit.

## Step 5: Android

1. First, `automerge-java` 0.0.9 can't give a change a commit message (`Transaction.commit()` takes none, down to its native layer), which `format/SyncFormat.md` ("Who made a change") requires. **Decided 2026-12-12:** rather than patching it, Android syncs through the Rust core's mapping ([rust-core](../initiatives/rust-core.md), steps 1–3), which uses the `automerge` crate directly.
2. Then the engine, the API client, the core's `samod` on `/api/ws` instead of `org.automerge.repo` (decided 2026-12-13, [rust-core](../initiatives/rust-core.md)), `/api/live`, settings, the indicator, sharing, presence; WorkManager catch-up at most every 15 minutes in the background.
3. Test the engine against an in-memory fake server that delays, drops and reorders messages and goes offline, as the Mac's `SyncEngineTests` do.

## Things to know

- The Mac's `automerge-swift` is our fork (`stickler/0.7.2-cursor-bytes`, 72d288c), pinned through a SwiftPM mirror, until automerge/automerge-swift#252 (`Cursor(bytes:)`) is released; then depend on the release and delete the mirror (`apps/macos/CLAUDE.md`).
- Save into documents only through `NoteSync.save(…, by:)`: one change per save, saying who made it.
- Offsets are code points in both Automerge bindings and UTF-16 in the format; each app's mapping converts in one place.
- Use `WebSocketProvider(.default)`: `reconnectOnError: false` drops the connection after one message.
- Each editor keeps its caret on the character before it while others' changes arrive.

## Changes

- 2026-12-03 — Steps 1–4 done; see [old/stickler-server.md](../old/stickler-server.md).
- 2026-12-04 — Pausing a note done. Initiative written in the specs reorganisation, from the old server spec.
- 2026-12-12 — Android's sync goes through the Rust core's mapping instead of a patched `automerge-java`.
- 2026-12-13 — Android syncs through the Rust core's `samod`, not `org.automerge.repo`.
- 2026-12-13 — Step 5 done, and the Mac moved, on the Rust core ([long/2026-12-13-sync-on-the-core.md](../long/2026-12-13-sync-on-the-core.md)). The Things to know about automerge-swift, `NoteSync` and `WebSocketProvider` are history now.
