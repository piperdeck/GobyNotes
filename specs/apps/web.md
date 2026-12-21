# Goby for the web

**Not started.** This is a placeholder, so the plan has a home; give it a real spec (structure, design, and a section per feature) before starting.

## Plan

- Served by Goby Server itself ([server.md](server.md), "Later"), so it needs an account on a server, and works only with one.
- Automerge runs in the browser, so the web app can be a peer like any device, on the same `/api/ws` and `/api/live`. Keep the server's API free of native-client assumptions until then.
- **Online only.** Notes live on the server; the browser stores none (no IndexedDB, no service worker). Working offline is what the native apps are for. Documents are held in memory while the tab is open, so signing out or closing the tab leaves nothing behind.
- A note's documents are loaded when it's opened. The note grid and search come from the server, as summaries (titles and previews) read through its documents → note mapping, so the server still reads notes but never writes them. End-to-end encryption would take these summaries away ([sync](../features/sync.md), "Later"): devices would have to upload encrypted ones, and search would happen in the browser.
- When the connection drops, the editor shows it's reconnecting and keeps unsent edits in memory; closing the tab with unsynced changes asks first.
- The app's files are served by the server on the same origin, with a Content Security Policy that allows `wasm-unsafe-eval` and nothing broader.
- Sign-in is an `HttpOnly` session cookie with CSRF protection, accepted by the API, both WebSockets and `/api/images` (an `<img>` can't send a token). The web app signs in as a device of its own, so it can be signed out like any other.
- The editor is built on an editor framework (ProseMirror, Lexical or CodeMirror 6, to choose), with widgets and chips as inline atom nodes. Positions are UTF-16 offsets, as in `/api/live`.
- If the note logic is written once in Rust (`specs/project.md`, "Shared code"), its WebAssembly build serves both the web app and the server's mapping.

## Features

None built.

## Changes

- 2026-12-03 — Planned as a later addition in [old/stickler-server.md](../old/stickler-server.md).
- 2026-12-04 — Placeholder spec written in the specs reorganisation.
- 2026-12-11 — Decided: online only, with the note grid and search served as summaries by the server.
- 2026-12-12 — Noted that end-to-end encryption would replace the server's summaries.
- 2026-12-21 — Stickler is now Goby. See [long/2026-12-21-rename-to-goby.md](../long/2026-12-21-rename-to-goby.md).
