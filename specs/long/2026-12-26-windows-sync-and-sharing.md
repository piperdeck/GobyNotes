# Windows: sync, sharing, the paste widget, PDFs and screen readers

2026-12-26, on `windows/various/changes-3`. The second half of [docs/windows-parity.md](../../docs/windows-parity.md).

## What there is

- **Sync** (`sync.rs`, `sync_form.rs`): Settings ▸ Sync has the address, signing in or an invite code, the first sync's question, the profile, this PC's name, the state, storage, devices, the password, Sync Now and Sign Out. The core's `SyncClient` does the syncing. The device's own token, from the server, is in Credential Manager, and the rest of the account in the registry; the password is never kept. Goby reconnects with the token, until this PC is signed out, here or from another device's Devices. Before a first sync that replaces notes, they're copied to a folder in `Backups`, beside `Notes`.
- **The indicator** (`peers.rs`): at the bottom right of a note, with badges of who's there; a click has who they are and pausing. ⋯ ▸ Sync has pausing too.
- **Sharing** (`share.rs`): Share… in ⋯ and All Notes' right-click menu; "Shared by" in All Notes; a viewer's notes can be read and copied from, not changed.
- **Live editing** (`peers.rs`): others' cursors and selections, with a name for 2 seconds after they move.
- **`:paste`**: where a copy goes is worked out in the core (`editor/paste_widget.rs`), for any app that wants it. `app.rs` listens to the clipboard, waits 120 ms, and tries for 5 seconds if it can't be read yet. The tray icon says how many are watching, shows their notes, deletes them all, and shows "Pasted from your clipboard".
- **Start at sign-in**: Settings ▸ General, by the `Run` key in the registry; one turned off in Task Manager shows as off. It isn't offered to a copy with a notes folder of its own.
- **PDF**: the HTML export loaded in a WebView2 nobody sees, which writes the PDF (`webview2-com` 0.39.1, whose loader is linked in, so there's no DLL to ship). Windows 11 comes with WebView2; without it, making a PDF says so. Scripts can't run in the page, by a content security policy.
- **Screen readers** (`access.rs`): each chip is a button or a link that can be pressed, and each table a grid of cells that can be gone to.

## Chosen without asking

- Devices and Change Password open in place in Settings, rather than in windows of their own. **Confirmed** (Piper, 2026-12-27).

The username is remembered after signing out, and filled in once the server's found (Piper, 2026-12-27); never the password.

## Checked

In the VM, over SSH or on its desktop: `checks`, `checks_home`, `checks_forms`, `checks_share` and the core's tests pass. `checks_sync` passes: signing in, notes both ways, typing in an open note, cursors, settings, a note shared by someone else, sharing, deleting elsewhere, and signing out. Two copies from another program were written by a `:paste` in the real app. Since the halves were merged (2026-12-27), every check program passes, `checks_chips` included, and so do the core's tests against a real server. `checks_sync` also checks that Goby goes on with its token when it's started again, that the token goes on signing out, and that a PC taken off the list in Devices can't go on.

A device signed out elsewhere while Goby wasn't running kept saying "Connecting…" once it was started: the server refuses its socket, and nothing asked why. The core now asks, and says it's signed out (`connection.rs`, for every app).

**Neither Credential Manager nor WebView2 can be used over SSH** signed in by key, so `checks_sync` and the PDF checks have to run on the VM's desktop, by a scheduled task as `live.cmd` does. It needs a fresh test server each time.

## Not done or not checked

- Not tried: a real server over the internet, sign-in by invite code, a photo, Narrator, starting with Windows by signing in, and the live checks (`live.cmd`), typing speed among them.
- A photo from a phone may come out sideways. (`:paste` writes pictures, and exports have images, since the halves were merged on 2026-12-27.)
- A `:paste` writes on every device with its note open: the `device` and `user` keys aren't built on any app.
- Quitting Goby in the few seconds a PDF takes leaves it unmade.
- **Found, not changed:** pasted `**bold**`, `*italic*` and `~~strikethrough~~` stay as typed, on every app that pastes by the core, where [copy-and-paste](../features/copy-and-paste.md) says they become formatting. Being fixed in the core on the local branch `cross-platform/copy-and-paste/bugs`; once that's here, `Input::PasteRich { note }` in `view.rs` needs `plain: None` too.
