# Sync

## Ways to sync

Stickler's apps are free and fully usable without paying for anything, however a person syncs:

| Way | For | Gives | Needs |
| --- | --- | --- | --- |
| None | One device | Notes on this device | Nothing |
| [P2P](p2p-sync.md) | Free sync, no server | A person's own devices, directly | A LAN or a VPN of their own (such as Tailscale); a phone's changes arrive only while another peer is reachable |
| Stickler Server, self-hosted (below) | Sharing, and phones' changes always arriving | Sync, [sharing](sharing.md), [live editing](live-editing.md) | Running a server |
| Hosted Stickler Sync | Sync with nothing to set up | The same as a server | An account (planned, possibly paid) |

[Markdown folders](markdown-folders.md), through Stickler Monitor, keep a folder of Markdown files in step with Stickler, and work with any of these. The rest of this spec is about Stickler Server, and the hosted version is the same thing run for the person.

## Stickler Server

Notes sync between a person's devices through **Stickler Server**, a server they (or someone they trust) run themselves. How the server works is in [apps/server.md](../apps/server.md); what the data looks like is in `format/SyncFormat.md`. Sharing with other people is in [sharing](sharing.md), and editing together in [live-editing](live-editing.md).

## Connecting

1. In the sync settings, choose Stickler Server, and pick a server found on the local network or type its address (`notes.example.com`, `notes.example.com:8443`, `https://…/stickler`, an IP address; `https://` is assumed).
2. Stickler looks for it and shows its name, or says plainly why it can't: no server there, a server that needs a newer Stickler, an untrusted certificate, one that refuses unencrypted connections, or an address that can't be reached.
3. Sign in with a username and password, or join with an invite code. The password is never stored: signing in gives the device a token, kept in the platform's secure storage. The device sends its name and platform.
4. Before the first sync, Stickler says what will happen ("Upload 31 notes from this Mac and download 12 from the server?"), offers to replace this device's notes with the server's instead, and backs up the local library first.
5. Every note and image either side doesn't have goes across. Notes are matched by id; one on both sides is merged, never duplicated.

A device has one account on one server. **Encrypted connections only**, unless the server allows plain HTTP: then a device warns once, and connects only to private addresses. A self-signed certificate can be trusted once, with a warning if it ever changes. *Not built yet: finding servers on the local network, and trusting self-signed certificates.*

## While connected

- Settings show the server, the person's **profile** (display name, photo, color), **this device's name**, the connection state (Connected, Connecting…, Offline · changes saved here, or an error), when it last synced, storage used against any quota, the person's **devices** (each can be signed out), Sync Now, Change Password and Sign Out. And, plainly: "Stickler does not have at-rest encryption. All notes can be read by the server admin. Do not use Stickler to store sensitive information."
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

Keeps every note the person owns on the device. Notes others shared with them are removed, and Stickler says so first. The device's token is revoked.

## Later

Version History (every change already says who made it), a web app, passkeys. Syncing a raw library folder through Dropbox or iCloud ([old/folder-sync.md](../old/folder-sync.md)) is replaced by [P2P sync](p2p-sync.md) and [markdown folders](markdown-folders.md).

## Changes

- 2026-12-03 — Sync with Stickler Server on the Mac: connecting, the first sync, syncing both ways and offline, the indicator, profile, devices. See [old/stickler-server.md](../old/stickler-server.md). Folder sync ([old/folder-sync.md](../old/folder-sync.md)) put on pause.
- 2026-12-04 — The indicator shows only in the front note, as a faint icon; pausing a note. Spec written in the specs reorganisation.
- 2026-12-12 — Ways to sync: none, P2P, a self-hosted Stickler Server, and hosted Stickler Sync (planned), with Markdown folders through Stickler Monitor alongside any of them.
