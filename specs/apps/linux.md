# Goby for Linux

**Not started.** This is a placeholder, so the plan has a home; give it a real spec (structure, design, and a section per feature) before starting.

## Plan

- A GTK front end on the Rust core ([core/README.md](../../core/README.md)), of its own rather than shared with [Windows](windows.md) (decided 2026-12-23). *Suggested, not decided:* GTK 4 from Rust (`gtk4-rs`), which calls the core with no bridge. GTK is under the LGPL, as Qt is; the desktop usually supplies it.
- Notes are windows, as on the Mac, so [pinning](../features/pinning.md) and [collapsed notes](../features/collapsed-notes.md) apply where the desktop allows. Floating above other windows depends on the window manager (X11 and Wayland compositors differ), which the spec needs to settle; no toolkit can override it on Wayland.
- Follows the desktop's conventions for look and interaction, as far as GTK allows.
- Syncs through Goby Server like the other apps.
- Distributed as an AppImage and as a snap, the AppImage first (Piper, 2026-12-27).

## Features

None built.

## Changes

- 2026-12-02 — Planned in [old/monorepo.md](../old/monorepo.md).
- 2026-12-04 — Added as a future platform, with this placeholder spec.
- 2026-12-11 — Plan changed: Qt on the Rust core, shared with Windows ([old/rust-core.md](../old/rust-core.md)).
- 2026-12-21 — Stickler is now Goby. See [long/2026-12-21-rename-to-goby.md](../long/2026-12-21-rename-to-goby.md).
- 2026-12-23 — Plan changed: Linux gets a GTK front end of its own, no longer sharing Windows' (which has since dropped Qt too).
- 2026-12-27 — Decided: distributed as an AppImage first, then as a snap too.
