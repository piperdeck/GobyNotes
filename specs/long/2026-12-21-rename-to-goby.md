# 2026-12-21 — Stickler renamed Goby

Branch `cross-platform/various/changes-4`. Step 3 of [initiatives/rename-to-goby.md](../initiatives/rename-to-goby.md): the repository. Step 4, the cutover outside it, comes later.

## Decided (Piper, 2026-12-21)

- The app is called **Goby**, and so are Goby Server, Goby Sync and Goby Monitor.
- IDs are **`app.gobynotes.*`**, after gobynotes.app.
- **Nothing keeps the old name.** Every stored identifier was renamed, with a migration where there's data to carry over.
- **Only the repository changed.** The GitHub repo and its remote, the checkout folder (and so Claude's memory path), the server's deployment and the host `ubuntu@stickler`, the `stickler` emulator and the "Stickler Dev" signing certificate keep the old name until the cutover.

## What changed

- **Links**: links to notes are written `goby://note/<UUID>[#anchor]`. `stickler://` links are read the same way, forever, and left as they are: in the core (`display.rs`, `editor/markdown.rs`), the Mac (`NoteLinkTarget`, and both URL schemes in `Info.plist`) and Android (`NoteLinkTarget`). There's no formatVersion change, since an older app keeps a `goby://` link as an ordinary link. `objects.json` holds a `goby://` link, and the `v1-objects` fixtures a `stickler://` one. The sync fixtures were written again from `objects.json`.
- **Names**: the crates are `goby-core`/`goby_core` and `goby-core-cxx`, with the C++ namespace `goby::`. The Mac's targets are `Goby`, `GobyCore`, `GobyKit`, `GobySync`, `GobyChecks` and `GobyRust`, and its bundle ID is `app.gobynotes.Goby`. Android's package and `applicationId` are `app.gobynotes.android`. Windows has `goby.exe`. The server's image and command are `goby-server`. The env vars are `GOBY_*`, the attribute and pasteboard keys `app.gobynotes.*`, the Bonjour type `goby`, and the admin cookie `goby_admin`. The updater is `Update Goby.command`.
- **Migrations**:
  - Mac: `LegacyMigration` moves the notes folder, copies the old user defaults once, and moves the PDF stylesheet. The sync token moves from the `Stickler Server` keychain item the first time it's read. `build.sh install` quits Stickler and removes `/Applications/Stickler.app`. Checked by `legacyMigration.*` in GobyChecks.
  - Server: `STICKLER_*` settings still count, with `GOBY_*` winning, and `stickler.db` is renamed `goby.db` on start. Checked by `test/rename.test.ts`.
  - Windows: the scratch note's folder moves, and `install.cmd` removes the old install, its shortcut and its scheduled tasks.
  - Android: none is possible, because a new `applicationId` makes a new app. People let Stickler sync, sign in to sync in Goby, then uninstall Stickler.
  - The updater: a copy kept in `~/Stickler` is still used. An updater from before the rename ends by trying to open Stickler, which is gone; Goby is installed by then.

## Left for the cutover (step 4)

Rename the GitHub repo and the `GitHub` remote, then the clone URL in `Update Goby.command` and the schema `$id`s. On the server: the container, image and env, then remove the `STICKLER_*` fallback. Optionally, the checkout folder with Claude's memory, the emulator, the VM's `C:\src\stickler` clone and the signing certificate. New icon artwork wasn't part of this.
