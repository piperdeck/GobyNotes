# Goby Monitor

**Aspirational** (2026-12-12): set aside until there's a team. This is a placeholder, so the plan has a home; give it a real spec (structure, design, and how it does each part of [markdown folders](../features/markdown-folders.md)) before starting.

## Plan

- In `apps/monitor/`. The Rust core ([initiatives/rust-core.md](../initiatives/rust-core.md)) without a window, plus a Markdown converter and a file watcher (Rust's `notify` crate: FSEvents, inotify, the Windows equivalent).
- On Mac, Windows and Linux, installed optionally with Goby. Runs as a **per-user background agent**, not a system service, so it can reach the person's folders and sign-in: a launchd agent on the Mac (registered with `SMAppService`), started at login on Windows, a systemd user service on Linux.
- Syncs through whichever [sync](../features/sync.md) the person uses: a device of its own on Goby Server (it appears in their device list), or a [P2P](../features/p2p-sync.md) peer. Running all the time, it's also the peer phones can catch up from.
- Set up from Goby's settings (choose a folder, turn Monitor on or off, see its state), and from a small settings window or tray menu of its own.
- Writes files atomically, ignores the changes it writes itself, and waits for a file to settle before reading it. Uses `NSFileCoordinator` for folders in iCloud Drive.

## Features

None built.

## Changes

- 2026-12-12 — Planned: an optional background app that keeps a Markdown folder in step with Stickler.
- 2026-12-12 — Set aside as aspirational, until there's a team.
- 2026-12-21 — Stickler is now Goby. See [long/2026-12-21-rename-to-goby.md](../long/2026-12-21-rename-to-goby.md).
