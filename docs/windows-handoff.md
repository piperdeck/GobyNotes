# Handing over the second half of the Windows list

2026-12-27. Items 10–17 of [windows-parity.md](windows-parity.md) go to the Windows work session, with this branch (`windows/various/changes-3`, from `198fc1f`). How each was built, what was chosen and what was checked is in [specs/long/2026-12-26-windows-sync-and-sharing.md](../specs/long/2026-12-26-windows-sync-and-sharing.md); this is only what's needed to carry on. Nothing is pushed or merged. Delete this file once the halves are together.

## Done

All of 10–17 are built, and `checks`, `checks_home`, `checks_forms`, `checks_share`, `checks_sync` and the core's tests passed in the VM on 2026-12-26.

## Not tested

A real server over the internet, sign-in by invite code, a photo, Narrator, starting by signing in to Windows, and `live.cmd` (typing speed among it). In `checks_chips`, `links_to_notes_and_headings` hangs and `text_is_found` and `highlights_take_colors` fail. All three do so at `198fc1f` too; `windows/various/changes-2` changes the checks for the last two.

## Left

- Putting this together with `windows/various/changes-2` (`0cd324c`). That branch's work after images hasn't been compiled or tested. `git merge-tree` finds 13 files in conflict: `CLAUDE.md`, `Cargo.toml`, `scripts/build.cmd`, `src/bin/checks_share.rs`, and `cells`, `export`, `form`, `home`, `lib`, `table`, `view` and `window.rs` in `apps/windows`, and `specs/apps/windows.md`. No merge of them exists: one was begun and undone.
- Once images are in: pictures in PDFs and other exports, and in what a `:paste` writes. A photo from a phone may come out sideways.
- Quitting in the few seconds a PDF takes leaves it unmade.

## Open questions, for Piper

- **PDFs:** made by the installed Microsoft Edge. Decision 16 recommended WebView2. Is Edge fine?
- Devices and Change Password open in place in Settings, not in windows of their own. Fine?
- The username isn't remembered after signing out. Fine?

## Pasted bold, italic and strikethrough

Being fixed in the core on the local branch `cross-platform/copy-and-paste/bugs`, for every app; it isn't tested or merged yet. When it reaches these branches, `Input::PasteRich { note }` in `view.rs` needs a second field: `plain: None` will do (undo then gives the pasted text without its formatting).
