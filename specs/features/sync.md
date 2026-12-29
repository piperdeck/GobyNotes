# Sync

## Ways to sync

Goby's apps are free and fully usable without paying for anything, however a person syncs:

| Way | For | Gives | Needs |
| --- | --- | --- | --- |
| None | One device | Notes on this device | Nothing |
| [P2P](p2p-sync.md) (aspirational) | Free sync, no server | A person's own devices, directly | A LAN or a VPN of their own (such as Tailscale); a phone's changes arrive only while another peer is reachable |
| Goby Server, self-hosted (below) | Sharing, and phones' changes always arriving | Sync, [sharing](sharing.md), [live editing](live-editing.md) | Running a server |
| Hosted Goby Sync | Sync with nothing to set up | The same as a server | An account (planned, possibly paid) |

[Markdown folders](markdown-folders.md) (aspirational), through Goby Monitor, keep a folder of Markdown files in step with Goby, and work with any of these. The rest of this spec is about Goby Server, and the hosted version is the same thing run for the person.

## Goby Server

Notes sync between a person's devices through **Goby Server**, a server they (or someone they trust) run themselves. How the server works is in [apps/server.md](../apps/server.md); what the data looks like is in `format/SyncFormat.md`. Sharing with other people is in [sharing](sharing.md), and editing together in [live-editing](live-editing.md).

## Connecting

1. In the sync settings, choose Goby Server, and pick a server found on the local network or type its address (`notes.example.com`, `notes.example.com:8443`, `https://…/goby`, an IP address; `https://` is assumed).
2. Goby looks for it and shows its name, or says plainly why it can't: no server there, a server that needs a newer Goby, an untrusted certificate, one that refuses unencrypted connections, or an address that can't be reached.
3. Sign in with a username and password, or join with an invite code. Signing in gives the device a token, kept in the platform's secure storage; staying signed in never needs the password. An app may remember what was typed in the form for the next sign-in, the password only in the platform's secure storage and only for the server and username it signed in with (the Mac and Android do). The device sends its name and platform. If the password is a temporary one from the admin (a new account, or a reset), the sign-in form asks for a new one, typed twice, and then signs in with it.
4. Before the first sync, Goby says what will happen ("Upload 31 notes from this Mac and download 12 from the server?"), offers to replace this device's notes with the server's instead, and backs up the local library first.
5. Every note and image either side doesn't have goes across. Notes are matched by id; one on both sides is merged, never duplicated.

A device has one account on one server. **Encrypted connections only**, unless the server allows plain HTTP: then a device warns once, and connects only to private addresses. A self-signed certificate can be trusted once, with a warning if it ever changes. *Not built yet: finding servers on the local network (the server already advertises itself as `_goby._tcp` with Bonjour), and trusting self-signed certificates. Since the apps sync on the Rust core, a certificate the device already trusts works (the Keychain on the Mac, user certificates on Android). Trusting one in the app should pin the root of its chain (or its public key), not the server's own certificate: Caddy's local authority replaces that about every 12 hours, and its intermediate weekly.*

## While connected

- Settings show the server, the person's **profile** (display name, photo, color), **this device's name**, the connection state (Connected, Connecting…, Offline · changes saved here, or an error), when it last synced, storage used against any quota, the person's **devices** (each can be signed out), Sync Now, Change Password and Sign Out. And, plainly: "Beta: Your notes are encrypted on their way to the server. Whoever runs the server can read them, so don't store anything you wouldn't want them to see."
- **Changes go up** each time a note saves (and every 100 ms while someone else is in the note). Offline, they wait on the device, surviving quits and restarts, and go up when it reconnects.
- **Changes come down** as they happen, and the device catches up on launch, on waking and on reconnecting. An open note takes others' changes in place, keeping the caret and scroll, and keeping undo for the person's own edits where it can.
- Edits on two devices at once merge without losing either: notes are Automerge documents.
- **Synced settings** follow the person ([settings](settings.md)). *Not built yet.*

## The sync indicator

In the front note, a small indicator:

- **Alone in the note:** a faint icon, clearer under the pointer, saying Syncing, Connected, Disconnected or Paused.
- **With others in the note:** their badges ([live-editing](live-editing.md)).
- **Pausing:** choosing the indicator pauses syncing that note on this device: its changes stay here, and others' don't arrive (others see the person leave). Choosing it again resumes, merging both ways. A paused note stays paused across relaunches.

## What syncs

Content and look sync; window position, pins and collapsed-to-strip stay on each device. Each person has their own color, text size, state, star and folds for a note ([sharing](sharing.md) lists them).

## Signing out

Keeps every note the person owns on the device, with its history. Notes others shared with them are removed, and Goby says so first. The device's token is revoked.

## Later

Version History (every change already says who made it), a web app, passkeys.

**End-to-end encryption** (needed before a hosted service, not for a self-hosted server among friends). Possible with sync, sharing and live editing kept, because Automerge merges on devices: each note gets its own key, changes are encrypted before they leave a device, sharing encrypts the note's key to the other person's public key, and removing someone moves the note to a new key. Ink & Switch's Keyhive (keys and access) and Beelay (a sync server that can't read what it syncs) are built for this; check how mature they are first. What it costs:
- The server stops being an Automerge peer and stores encrypted chunks; devices compact history.
- Everything the server does by reading notes goes: admin titles, export from the server, and the web app's summaries and search ([web.md](../apps/web.md)). **Until this is decided, don't add server features that read notes.**
- A forgotten password loses notes unless there's a recovery key.
- People need a way to check they're sharing with the right key (codes to compare, as in Signal).
- The web app is the weak point: a compromised server could serve code that takes keys.
- Who shares with whom, note sizes and timing stay visible to the server.
The encryption would live in the Rust core (`core/`). The stopgap for hosting without it is encryption on the server's disks and an honest privacy policy. Syncing a raw library folder through Dropbox or iCloud ([old/folder-sync.md](../old/folder-sync.md)) is replaced by [P2P sync](p2p-sync.md) and [markdown folders](markdown-folders.md).

## Changes

- 2026-12-03 — Sync with Stickler Server on the Mac: connecting, the first sync, syncing both ways and offline, the indicator, profile, devices. See [old/stickler-server.md](../old/stickler-server.md). Folder sync ([old/folder-sync.md](../old/folder-sync.md)) put on pause.
- 2026-12-04 — The indicator shows only in the front note, as a faint icon; pausing a note. Spec written in the specs reorganisation.
- 2026-12-12 — Ways to sync: none, P2P, a self-hosted Stickler Server, and hosted Stickler Sync (planned), with Markdown folders through Stickler Monitor alongside any of them.
- 2026-12-12 — P2P and Markdown folders marked aspirational. End-to-end encryption's design and costs recorded under Later.
- 2026-12-13 — Protocol 2 (sync mapping 2): every app syncs through the Rust core. The Mac and Android sync the synced settings, and images in a change from elsewhere arrive with it ([long/2026-12-13-sync-on-the-core.md](../long/2026-12-13-sync-on-the-core.md)).
- 2026-12-13 — 0.6.1: a device that has a note rewrites it from mapping 1 even when unchanged, and makes again a document the server has nothing for; one unreadable note no longer stops a catch-up ([long/2026-12-13-sync-fixes-after-deploying.md](../long/2026-12-13-sync-fixes-after-deploying.md)).
- 2026-12-14 — The server-sync initiative finished and moved to `old/`; what it left open (finding servers, self-signed certificates, with how to pin one) is in this spec.
- 2026-12-15 — Presence carries the note's version its ranges are measured in, and the core places others' cursors from it; rendering a change from elsewhere reads the note under the same locks as its heads, so it isn't written back ([long/2026-12-15-live-editing-typing-and-cursors.md](../long/2026-12-15-live-editing-typing-and-cursors.md)).
- 2026-12-16 — The Settings notice about privacy now says notes are encrypted on their way to the server and that whoever runs it can read them, marked Beta (`cross-platform/sync/tweaks-2`).
- 2026-12-16 — Signing in with an admin's temporary password asks for a new one in the sign-in form, on the Mac and Android; it used to fail with nowhere to type one (`cross-platform/sync/bugs-2`).
- 2026-12-21 — Stickler is now Goby. See [long/2026-12-21-rename-to-goby.md](../long/2026-12-21-rename-to-goby.md).
- 2026-12-22 — Sync works from the library's own documents (every note's are Automerge, synced or not), so there's one copy on disk; a note made signed out keeps its history and its personal values when it first syncs. See [long/2026-12-22-automerge-library.md](../long/2026-12-22-automerge-library.md).
- 2026-12-23 — An app may remember the sign-in form's fields, the password in the platform's secure storage; it was never stored before. The Mac does (`macos/sync/improvements`).
- 2026-12-23 — Android remembers the sign-in form's fields too (`android/sync/changes`).
- 2026-12-23 — Protocol 3 (0.9), Goby's own, with the core on both ends; apps and servers on protocol 2 can't sync with it. See [long/2026-12-23-protocol-3.md](../long/2026-12-23-protocol-3.md).
- 2026-12-25 — An edit saved while a note was still being handed to the app for the first time was counted as already sent, and didn't go up until the note changed again; it goes up straight away now, on every platform (`cross-platform/sync/bugs-3`).
- 2026-12-27 — After a server is restored from a backup, notes shared since then stay on the devices of the people they were shared with (they used to be removed), and images added since then go up again (they never did). A kept note doesn't sync until its owner's device has put it back and they've shared it again; nothing in the app says so. Needs the server and the apps both updated (`cross-platform/sync/bugs-4`).
- 2026-12-27 — A device signed out elsewhere while its app wasn't running says so when it's next started, rather than "Connecting…" for good (in the core, so in every app once it's rebuilt).
- 2026-12-29 — A new note's images go up before its text does, as they already did for a note that's synced before: an image in a note the first time it went up waited for the next change or reconnection. In the core, so in every app once it's rebuilt (`cross-platform/sync/bugs-5`).
