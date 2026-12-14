> **Old spec (moved here 2026-12-04).** Superseded by [features/sync.md](../features/sync.md), [features/sharing.md](../features/sharing.md), [features/live-editing.md](../features/live-editing.md), [apps/server.md](../apps/server.md) and [old/server-sync.md](server-sync.md) (itself finished).

#spec #stickler

Stickler Server is a self-hosted server that syncs Stickler between devices. It runs as a Docker container. It:

- keeps the source-of-truth copy of all your notes,
- lets people who keep their notes on the same server share notes with each other,
- lets several people edit the same note at once, live, with each other's cursors showing, like Google Docs.

It's a choice in Settings ▸ Sync. **It's the golden path for sync.** The folder-based sync in `specs/Stickler Sync.md` is on pause: nothing in this spec should make it impossible later (see "Later"), but nothing is built for it now. Where this spec says "Sync Q7", it means question 7 in that spec, whose answers mostly carry over.

# On a device

## Connecting

1. In Settings ▸ Sync, choose **Stickler Server**.
2. Below the address field, Stickler lists servers it finds nearby (see "Finding servers"). Choose one, or type an address. Accept any of `notes.example.com`, `notes.example.com:8443`, `https://notes.example.com/stickler` or an IP address. With no scheme, assume `https://`.
3. Stickler looks for the server by requesting `GET <address>/api/info`. While it looks, it shows a spinner and "Looking for server…". When it finds one, it shows the server's name (set by whoever runs it) and asks for a **username** and **password**, with **Have an invite code?** below for someone joining for the first time (see "Accounts"). If it can't find one, it says why in plain words: "No server at this address", "This is a Stickler Server, but it needs a newer version of Stickler", "The server's certificate isn't trusted", "This server doesn't accept unencrypted connections", or "Can't reach this address".
4. Signing in exchanges the username and password for a **device token**. The password is never stored. The token goes in the Keychain (Apple) or Keystore-backed storage (Android), as in Sync Q21. The device sends its name and platform ("Piper's MacBook Air, macOS") so it can be listed and revoked later.
5. Stickler shows what's about to happen, as in Sync Q22: "Upload 31 notes from this Mac and download 12 from the server?", with **Sync** and **Cancel**. When the server account is empty it skips straight to uploading. It also offers "Replace this Mac's notes with the server's", for a device that should start fresh.
6. Before either, Stickler copies its local library to a dated backup folder.
7. It then uploads every note and image on the device that the server doesn't have, and downloads every note and image on the server that the device doesn't have. Notes are matched by UUID. A note that exists on both sides is merged (see "How notes merge"), never duplicated.

A device has **one account on one server**. To use another, sign out first. A device that later moves to another kind of sync (once folder sync exists) goes through the same steps 5 to 7.

## Finding servers

- The server advertises itself with Bonjour/mDNS (`_stickler._tcp`) on the local network, and devices list what they find.
- That's all the discovery there is. Over a VPN like Tailscale, or across the internet, you type the address.

## Encrypted and unencrypted connections

- Devices expect `https://`. HTTPS normally comes from a reverse proxy in front of the server (see "Running it").
- A server with a self-signed certificate works: Stickler shows the certificate's fingerprint and asks whether to trust it. If you do, it trusts that certificate for that server only, and warns if it ever changes.
- **Plain HTTP is off unless the server allows it** (`STICKLER_ALLOW_HTTP=true`). A server that doesn't allow it refuses requests that didn't arrive over HTTPS. Even when the server allows it, a device warns once before connecting over plain HTTP, and only to a private address (192.168.x.x, 10.x.x.x, 100.64.0.0/10 for Tailscale, `.local`, `.ts.net`).

## Connected

While connected, Settings ▸ Sync shows:

- the server's name and address,
- **your profile**: display name, photo and color, each changeable here. The photo and color are what other people see on your cursor and in a note's sync indicator. With no photo, your initials on your color are used.
- **this device's name**, editable. It's what you see on your other devices' cursors and on `:paste` widgets, and what the admin sees in the device list. It defaults to the system's device name.
- the notice "Stickler does not have at-rest encryption. All notes can be read by the server admin. Do not use Stickler to store sensitive information." (see "Keeping notes safe"),
- the connection state: **Connected**, **Connecting…**, **Offline · changes saved here**, or an error (signed out, account locked, server too old or too new, storage full),
- "Last synced: 2 minutes ago", and the last error when there is one,
- **storage used**, when the account has a quota: a progress bar with "1.2 GB of 5 GB",
- **Devices…**: your other devices, with name, platform, app version and when each was last online, and **Sign Out** for each,
- **Sync Now**, **Change Password…** and **Sign Out**.

There's no sync interval setting: the device keeps a live connection to the server while the app is running.

## When changes go up and come down

- **Up:** every time a note saves, its changes go to the server if the device is online. If it's offline, they queue on the device and go up, in order, when it reconnects. Nothing is lost by quitting or restarting while offline.
- **Live:** while a note is open on more than one device (yours or someone else's), changes go up as you type, in batches about every 100 ms, not only on save. That's what makes the editing live.
- **Down:** the server pushes changes to every connected device as they happen. On launch, on waking and on reconnecting, the device catches up on everything it missed.
- **In the background:** the Mac keeps its connection while it runs. Android can't hold a connection in the background, so it catches up on opening, and with WorkManager at most every 15 minutes otherwise, as in the Android spec.

## The sync indicator in a note

At the bottom right of the note in front (only that one), a small indicator shows:

- **Alone in the note**: a faint grey icon, fully opaque under the pointer, whose tooltip says what it means: two arrows in a circle, "Syncing"; a cloud with a checkmark, "Connected"; a cloud with an X, "Disconnected"; a cloud with a pause mark, "Syncing paused for this note". Clicking it pauses syncing the note, or resumes it.
- **With others in the note**: a green dot, and the badges of whoever else is in it (photo, or initials on their color), one per person, plus one per other device of yours with its device name. Clicking it lists who's in the note and on which device, with a **Pause Syncing for This Note** button.

While a note is paused, its changes stay on the device and changes from others don't arrive. Others just see you leave the note, nothing more. Anyone can pause a note, editor or viewer, on any device, and it pauses for that device only. Resuming merges both ways, as after being offline. A paused note stays paused across relaunches until resumed.

## Signing out

Sign Out keeps every note you own on the device, as local notes. Notes other people shared with you are removed from the device, since they aren't yours. Stickler says so before signing out: "Notes shared with you (3) will be removed from this Mac." The device's token is revoked on the server.

# Settings

Most settings sync through the server, stored per account. Some belong to each device.

| Synced | Per device |
| --- | --- |
| Default note color, font and text size | Appearance (light, dark, match system) |
| Auto-pairs, and which pairs are off | Font families (they differ between platforms) |
| Spell checking | Default note size (it's in points on a screen) |
| Smart checklists | Auto-hide title bars |
| Code line numbers | PDF stylesheet path |
| Widget aliases | Global keyboard shortcuts |
| Date stamp formats, including custom ones | The device name |
| Numbered list formats per level | |

A new setting is synced unless it's about the device's screen, platform, files or keyboard. So tag colors and the highlighter's color sync too, and All Notes' layout and sort stay on each device. The keys and values are in `format/Settings.md`.

# Sharing

Sharing only works between accounts on the same server, and only with individual people.

## Sharing a note

- A note's ⋯ menu (and right-click in All Notes) has **Share…**. It opens a small panel: a field to type a username (it suggests matching usernames and display names on the server), and a list of who has the note already, with their photos.
- Each person gets one of two permissions: **Can edit** or **Can view**. The owner can change it or remove the person at any time.
- The suggestions are the only place you see who has an account on the server. Nobody can see who's online, except in a note you're both in.
- Only the owner shares a note or changes who it's shared with. Editors can't reshare.
- The owner can **Make Owner** someone it's shared with. The old owner becomes an editor.

## Receiving a shared note

- A note shared with you arrives as an active note without a window (`closed`), listed in All Notes with a small shared badge and "Shared by Alex". It doesn't open a window by itself.
- Stickler shows a notification: "Alex shared “Groceries” with you". Clicking it opens the note.
- A **Can view** note opens read-only: you can select, copy, follow links and fold, but not edit. Widgets still show their results.

## What's shared and what's yours

| Attribute | Syncs |
| --- | --- |
| Text (`text`) | Shared |
| Formatting (bold, italic, strikethrough, highlights) | Shared |
| Objects (links, images, widgets, tables, stamps) | Shared |
| Checklist marks, smart or not | Shared |
| Anchors | Shared |
| Title (`customTitle`) | Shared |
| Font (`font`) | Shared |
| Color (`color`) | Personal |
| Text size (`fontSize`) | Personal |
| Archived (`archivedAt`) | Personal |
| Trashed (`trashedAt`) | Personal, except when the owner trashes it |
| Active without a window (`closed`) | Personal |
| Starred (`starred`) | Personal |
| Folded text (`collapsed`) | Personal |
| Window frame (`frame`) | Personal, and per device (Sync Q14) |
| Pinned (`pinned`) | Personal, and per device |
| Collapsed note (`collapsedToBar`) | Personal, and per device |

"Personal" means each person has their own value, and it syncs between that person's devices. When a note is shared with you, its personal values start as yours would for a new note: your default color and text size for new notes, not archived, trashed or starred, nothing folded, the default size, and not pinned. (It's also `closed`: see "Receiving a shared note".) Keys a device doesn't know are shared (they're kept and written back unchanged, as the format requires).

Trashing:

- **When the owner trashes a note**, it's trashed for everyone, and each of them sees "Alex deleted this note". Restoring it restores it for everyone. When it leaves the owner's trash, it's gone for everyone: the owner's device deletes it on the server (`DELETE /api/notes/<id>`, see "The API").
- **When someone else trashes a shared note**, it goes to their own trash only. Restoring it brings it back. When it leaves their trash (emptied, or after 30 days), their device removes them from the note (the same `DELETE /api/notes/<id>`), and the owner sees that they left. The confirmation says so: "Move to Trash? You'll stop getting Alex's changes when it's deleted from your Trash."

## Links between notes

A shared note can link to a note (`stickler://note/<UUID>`) that the reader can't see. That link chip shows as "Note not shared with you" and does nothing when clicked.

## Images

Images stay content-addressed (`<hash>.<ext>`, as in `format/NoteFormat.md`), and the server keeps one copy of each, however many notes use it. A user can download an image if any note they can see uses it. An image counts against the quota of the person who uploaded it.

An image that would go over the uploader's quota, or over the server's size limit, stays in the note on that device with a small "Not synced: too large" (or "Not synced: storage full") badge. The rest of the note syncs. Others see a placeholder in its place.

# Live editing

- While two or more people have a note open, each sees the others' **cursors and selections**, in each person's color, with their name in a small flag above the cursor that fades after a couple of seconds without movement. Their badges show in the sync indicator.
- Your own devices count too: the same note open on your Mac and your phone shows both cursors, labeled with the device name.
- Nothing else about a note changes because it's shared or being edited together. There's no per-paragraph authorship, and Version History covers "who changed this".
- **Undo** undoes only your own changes, never someone else's.
- Widgets (`:sum`, `:count`, `:math`, `:toc`, numbered lists) are computed on each device from the shared text, so everyone sees the same answers without the server running them.
- Smart checklists' moves (checking an item sends it to the Done section) are ordinary edits, so they merge like any other.

## `:paste` widgets

A `:paste` widget only writes on the device where it was created, or last clicked (Sync Q27). On every other device it looks different: no pulsing dot, and its label is

- **Paste: \<username\>** when it's someone else's,
- **Paste: \<device name\>** when it's yours on another device.

Clicking it there (in a note you can edit) makes this device the one that writes. This needs two new keys on the widget's `paste` object, `device` and `user` (the device ID and username that writes). That's a minor format version: older apps keep them as unknown keys.

# How notes merge

Every note is an **Automerge** document: a CRDT, so concurrent edits merge the same way on every device, in any order, without either side losing a character.

- `text` is an Automerge text with **marks** for bold, italic, strikethrough and highlights, so formatting moves with the text instead of being stored as offsets. Objects (links, images, widgets, tables, stamps, checklist marks, anchors) are kept in a map by object ID. Each object's place, in place of `location`, is a one-character **mark** named for its ID on its U+FFFC, or, for anchors and checklist items, on the first character of its paragraph. A mark moves with the text, and deleting the character deletes the mark, so the object goes with it. A paragraph's mark that ends up mid-paragraph (someone typed at the paragraph's start) means that paragraph's start. Table cells are their own texts. Note properties are map keys, merged field by field.
- Personal attributes (see "What's shared and what's yours") aren't in the shared document. They're in a small **personal document**, one per person and note, that only that person's devices sync. The server makes it, with an ID it chooses, when the note is created or shared with that person, and lists it with the note (`GET /api/notes`). Folded paragraphs (`collapsed`) point into the shared text from there, so they're Automerge **cursors** into the shared document (see Q29).
- **Order isn't kept**: marks come back in text order, and objects by place. So a note comes back with its lists in the format's canonical order (sorted, touching ranges joined: see "JSON" in `format/NoteFormat.md`), which is how both apps already save.
- **Unknown keys survive** (the format's "Unknown data" rule): every key a device doesn't know is stored in the document as its JSON value and written back unchanged.
- **The note file doesn't change.** Each device keeps its notes in `Notes/<UUID>.json` exactly as today, and keeps the Automerge document beside it (`Notes/Sync/<UUID>.automerge`). On save, it diffs the note against the document and applies the difference as **one change** (one transaction), so a save syncs as one message and not one per field. On receiving changes, it renders the document back into the note. So the editors, widgets, export and fixtures keep working on the format they know.
- **The server reads notes, but never writes them.** It stores and relays Automerge changes, and checks only who's allowed to send and receive them. It reads a note back from its documents only where it has to show or hand over one: a note's title in the admin panel ("Orphaned notes") and `stickler-server export`. For that it has the documents → note half of the mapping, in TypeScript, checked against the same `format/fixtures/sync/` documents as the apps. That half keeps every key it doesn't know as it is, so a new note format version still needs no server update; a new mapping version does. The only documents it writes are the empty personal documents it makes.
- The mapping between the note format and an Automerge document is part of `format/`: written down in `format/SyncFormat.md`, with fixtures in `format/fixtures/sync/` that every app checks (`note.json` → document → `note.json`, byte for byte).

# The server

## Running it

```sh
docker run -d --name stickler-server \
  -p 8080:8080 \
  -v stickler-data:/data \
  -e STICKLER_SERVER_NAME="Deck family notes" \
  ghcr.io/<owner>/stickler-server:1
```

- **One container, one volume.** Everything it keeps is in `/data`: an SQLite database (accounts, devices, sharing, settings, note documents) and an `images/` folder.
- It listens on one port, for its API, its WebSocket and the admin panel. HTTPS comes from a reverse proxy in front of it (Caddy, Traefik, nginx), and the README shows a Caddy example. It trusts `X-Forwarded-Proto` only from the proxies listed in `STICKLER_TRUSTED_PROXIES`.
- Settings are environment variables: `STICKLER_SERVER_NAME`, `STICKLER_PUBLIC_URL`, `STICKLER_TRUSTED_PROXIES`, `STICKLER_ALLOW_HTTP` (default `false`), `STICKLER_MAX_IMAGE_MB` (default 25), `STICKLER_USER_QUOTA_GB` (default none; the admin can set one per user), `STICKLER_ADVERTISE` (default `true`: Bonjour, which needs host networking).
- A `docker-compose.yml` example in the README, with the reverse proxy.
- Images for `linux/amd64` and `linux/arm64` (a Raspberry Pi or a NAS), tagged with the full version (`0.5.1`), the release it belongs to (`0.5`) and `latest`. The server's version is on the apps' version line (the Monorepo spec's "Versions"), so Stickler 0.5 and Stickler Server 0.5 are the same release.
- **Updating** is pulling a new image and restarting. The database is migrated automatically on start, after a backup copy of it is made in `/data/backups/`.
- **Size:** built for a family or a small team: up to about 50 accounts and 10,000 notes each, on a Raspberry Pi 4. A note's document is in memory only while a device has it open or is syncing it.

## Accounts

- On first start with an empty `/data`, the server prints a one-time setup link to its log. Opening it creates the first account, which is an **admin**.
- An account has a username (unique, case-insensitive, letters, digits, `.`, `_`, `-`), a display name, a photo, a color, and a password (at least 10 characters, hashed with Argon2id). Display names, photos and colors are visible to everyone on the server.
- People join in one of two ways:
  - **Invite code.** The admin makes one in the admin panel and gives it to them. On a device, "Have an invite code?" asks for the code, then a username, display name and password. A code works once, and expires after 7 days.
  - **Made by the admin**, with a temporary password that must be changed at the first sign-in.
- Signing in is rate-limited per username and per IP address.
- A device's token can be revoked from another of the user's devices, or by the admin, which signs that device out.
- Passkeys come later (see "Later"). The sign-in screen should leave room for them.

## The admin panel

A small web UI at `/admin`, for admins only, signed in with their Stickler username and password. It has:

- **Users**: every account, with display name, storage used (and quota, which the admin can set per user), last seen, and status. For each user:
  - their **devices**: name, platform, app version, protocol version and last seen, with a warning on any device too old for the server, and **Sign Out** for each,
  - **Lock**: signs out all their devices and stops them signing in, until unlocked or until a chosen date. Their notes stay, and notes they share stay usable by others.
  - **Delete**, after typing their username to confirm. Their notes aren't deleted with them (see "When a user is deleted").
  - **Reset password**, which gives a new temporary password,
  - **Make admin** / **Remove admin**. There's always at least one admin.
- **Orphaned notes**: notes left behind by deleted users with nobody to pass them to (see "When a user is deleted"), with their title, old owner and size. For each, **Assign to…** a user, who becomes its owner, or **Delete**.
- **Invites**: make a code, see unused codes and when they expire, cancel one.
- **Create user**: username, display name, temporary password.
- **Server**: its version, the protocol versions it speaks, storage used, and the backup and export commands.

## When a user is deleted

- Each note they own that's shared goes to the person it was shared with first (by when it was shared with them), who becomes its owner. If that person has been deleted too, it goes to the next, and so on. Everyone else keeps their permission.
- Notes they own that weren't shared, or whose sharees have all been deleted, are kept as **orphaned notes** until the admin deletes them or assigns them to a user (see "The admin panel").
- They're removed from notes other people shared with them. Their devices are signed out, and their account, profile and settings are deleted.
- Their images stay while any note uses them, and count against the quota of the note's new owner.

## The API

A small HTTP API for everything but note editing, and one WebSocket per device for note changes.

- `GET /api/info`: server name, server version, the protocol versions it speaks, and whether it accepts plain HTTP. No sign-in needed. It's how a device "finds" a server.
- `POST /api/sessions`: username, password, device name and platform → device token. `POST /api/invites/<code>/accept`: the same, creating the account.
- `GET /api/notes`: every note the account can see, with its role (owner, editor, viewer) and the ID of the account's personal document for it.
- `POST /api/notes`: a device registers a note it's about to upload, before it sends the note's document, and becomes its owner. The server makes the owner's personal document then, and syncs only documents it knows.
- `DELETE /api/notes/<id>`: from the owner, deletes the note for everyone: its shared document, every personal document for it, and its shares, telling everyone it was shared with (a notice on `/api/live`). From anyone else, removes them from the note: their share and their personal document, telling the owner they left. A device calls it when a note leaves its Trash (see "Trashing"), and queues it while offline. A note that's already gone answers as if it worked, so a queued call can be retried.
- `PUT /api/images/<name>` and `GET /api/images/<name>`. The server checks that an uploaded image's hash matches its name.
- `GET/PUT/DELETE /api/notes/<id>/shares`, `GET /api/users?query=`, `GET/PATCH /api/me` (profile, quota and usage), `GET/PATCH/DELETE /api/devices`, `GET/PUT /api/settings`, `POST /api/password`.
- `GET /api/ws`: the WebSocket. It speaks `automerge-repo`'s protocol, so the apps use `automerge-repo-swift` and `org.automerge.repo` for connecting, catching up and queueing changes offline. It carries Automerge sync messages for each note and for the personal documents. The device token is checked when the socket opens, and the share policy checks every document a device asks for or sends against its permission: a note's shared document for everyone it's shared with (read-only for viewers), and a personal document only for its own person's devices.
- `GET /api/live`: a second WebSocket, ours, for **presence** (cursors, selections, who's in a note, on which device) and **notices** (a note shared with you, removed, trashed; this account locked), as small JSON messages. Not `automerge-repo` ephemeral messages: `org.automerge.repo` has no API for them, and the repo libraries own `/api/ws` and drop message types they don't know. The device token is checked when it opens, and presence for a note goes only to devices that can see it. Presence positions are UTF-16 offsets into the note's text, as the format counts them, so a cursor that's a few keystrokes stale lands close enough until the next update.
- A document a device starts sending and never finishes (a dropped connection, a burst of changes) is given up on after a timeout and asked for again later. It never stalls other documents or stops the server. (The stock `automerge-repo` server crashes on that timeout: see "Automerge support".)

Every request but `/api/info`, sign-in and accepting an invite carries the device token. The **protocol version** is separate from the app and server versions, which share one line so that their numbers show how close they are; the protocol version is what decides whether they can sync. A server keeps speaking older protocol versions for at least a year. A device that's drifted too far gets a clear message ("The server needs updating" or "Update Stickler to keep syncing") and keeps saving locally.

## Keeping notes safe

- Notes on the server are **not end-to-end encrypted**. The server is self-hosted, so whoever runs it is trusted, and connections are encrypted (see "Encrypted and unencrypted connections"). Settings ▸ Sync says so plainly: "Stickler does not have at-rest encryption. All notes can be read by the server admin. Do not use Stickler to store sensitive information." For encryption at rest, use the host's disk encryption.
- The server keeps every note's full history (Automerge keeps it anyway). A note's ⋯ menu has **Version History…** (Sync Q30), listing versions by time and person, with **Restore**, which is itself a new change, so restoring can be undone.
- **Backups:** back up the `/data` volume. The container also has `stickler-server backup <file>`, which writes a consistent snapshot while the server runs, and `stickler-server export <user> <folder>`, which writes a user's notes as ordinary note files and images, readable by any Stickler without the server.

# Where it lives

`apps/server/`, written in **TypeScript** (Node) on `automerge-repo`, Automerge's reference sync server, with sign-in, device tokens, the per-note permission check (its share policy), personal documents, images and the admin panel added around it. It has its own `CLAUDE.md` (how to build, test and run the container locally) and its own tests. The clients' sync code lives in each app. The protocol and the note ↔ document mapping are in `format/`, with fixtures every app and the server test against.

# Building it

1. **Spike Automerge first** (see "Automerge support"): a note round-trips through both bindings byte for byte, with UTF-16 offsets on both sides, and a document saved by one loads in the other. It also tries `automerge-repo-swift` and Java's `org.automerge.repo` (new in 0.0.9) against an `automerge-repo` server. If the documents don't round-trip, stop and report back. If only a repo library isn't ready, that app falls back as "The API" describes. **Done** (2026-12-03, `spikes/automerge/`): they round-trip, both ways and through a server, once lists are in canonical order. Its README has the details. The decisions it led to are written into this spec (objects placed by marks, offsets converted in both apps, `/api/live` for presence, one change per save) and `format/NoteFormat.md` (canonical order); Q29 is still open.
2. The note ↔ document mapping, `format/SyncFormat.md` and its fixtures, implemented on the Mac. **Done** (2026-12-03): `apps/macos/Sources/SticklerSync/NoteSync.swift`, checked by `swift run SticklerChecks Sync` against `format/fixtures/sync/` (every note fixture round-trips, the committed documents read back, and three merge scenarios merge as recorded). It decided what the spec left open: a personal document per person and note; `frame`, `pinned` and `collapsedToBar` in no document; objects in one flat map, keyed `<list>/<key>`, so no list's map is ever made by two devices at once; table cells' formatting and objects stay offsets for now. Then (same day) Android got the mapping too (`apps/android/.../sync/NoteSync.kt`, with its own text diff, since `automerge-java` 0.0.9 has no `updateText`); both apps commit their documents to `format/fixtures/sync/` and each reads the other's; and `modifiedAt` reads back as the latest of concurrent values, while every other key takes Automerge's pick. Android's mapping also runs on a device (`SyncOnDeviceTest`, on a Pixel 8 Pro).
3. The server: accounts, devices, the API (including `DELETE /api/notes/<id>`), the WebSocket, storage, personal documents, the admin panel, Docker image. Also the protocol, written into `format/SyncFormat.md`, and the documents → note half of the mapping in TypeScript, checked against every app's documents in `format/fixtures/sync/`. **Done** (2026-12-03): `apps/server/` (Node 24, TypeScript without a build step, `node:sqlite`, Argon2id from `node:crypto`, `automerge-repo` 2.5.6), with scripted-client tests, and the protocol in `format/SyncFormat.md`. The Swift and JVM spike clients sync through it in its container, and 137 separate changes from Swift, which crashed the stock server, arrive whole. It decided what the spec left open: a device registers a note with `POST /api/notes` before uploading it; WebSocket clients that can't set headers pass their token as `?token=`; `PUT /api/settings` merges keys; the server notices the owner trashing a note itself and sends the notice; deleted users' images go to the owner of a note that uses them; images no note uses are kept, and still count against their uploader.
4. Mac sync: connecting, uploading and downloading, live changes, the indicator, sharing, presence. Work on `stickler-server`. What's ready for it:
   - The mapping, `SticklerSync/NoteSync.swift`. Save into the repo's documents with `NoteSync.save(_:to:personal:owner:by:at:)`, never by writing into them directly: it makes each save one change, in a fork with the document's own actor, merged back once, and says who made it (`format/SyncFormat.md`, "Saving" and "Who made a change"). Every other local change (a fold, a restore) goes the same way.
   - The protocol (`format/SyncFormat.md`, "Protocol") and the synced settings (`format/Settings.md`).
   - A real server: `apps/server/CLAUDE.md` runs its container, and `spikes/automerge/simulate.sh` shows `automerge-repo-swift` against it, and the catches it found (see "Automerge support").
   - Version History has no design yet, so only its groundwork: every change names its author.
   - `:paste`'s `device` and `user` keys (a minor note format version, see "`:paste` widgets").

   **Done** (2026-12-03): `apps/macos/Sources/SticklerSync`, and its parts in `SticklerKit`. The API client; the engine (each note's documents in `Notes/Sync/`, every save going up as one change, offline changes kept in the documents across relaunches, changes coming down rendered into the note and its open window, catching up on each connection, deletes queued while offline, images up and down); `automerge-repo-swift` on `/api/ws`; `/api/live` for notices and presence; the token in the Keychain; Settings ▸ Sync (address, sign in or join with an invite, plain HTTP only to private addresses with a warning, the first-sync question with a backup first and Replace, profile with photo, name and color, this Mac's name, the connection's state, storage used, Devices…, Change Password…, Sync Now, Sign Out removing notes shared with you); live editing (others' changes put into the open text where they happened, others' cursors and selections with name flags, saves going up every 100 ms while anyone else is in the note); the sync indicator with who's in the note; Share… (in a note's ⋯ menu and All Notes), read-only notes for viewers, and "Shared by" in All Notes. Checked by `SyncEngineTests` against a fake server that drops messages and goes offline, `LiveEditTests`, and `SticklerChecks server-sync` through a real server (sync, presence, and with a second account, sharing). It decided:
   - An owner's note the server no longer lists is uploaded again unless it's in the Trash, so a server that forgot a note never deletes it from the Mac.
   - A change from elsewhere is found by diffing the text, not from Automerge's patches. Undo is kept when the change starts after everything your own edits reached, and cleared otherwise, since NSTextView's Undo keeps offsets. A change to formatting outside the edited text replaces the whole text (clearing Undo). Both are marked `shortcut:` in `NoteTextView+Changes.swift`.
   - Profile colors are picked from eight that read on every note color.
   - A note shared with you takes your default color and text size when its personal document is still empty; another of your devices may have set them already.
   - Viewers' notes are read-only in the editor and title. Anything else that changes a note locally still isn't sent (the engine never writes a viewer's note).
4.5. Mac sync, the rest, after step 4:
   - Finding servers with Bonjour (`_stickler._tcp`, "Finding servers").
   - Self-signed certificates ("Encrypted and unencrypted connections"). Pin the root of the certificate chain (or its public key), not the server's own certificate: Caddy's local authority, for one, replaces the server's certificate about every 12 hours and its intermediate weekly, so pinning those would warn twice a day. A truly self-signed certificate is its own root, so the same rule covers it. Catch: `automerge-repo-swift` 0.3.2 opens `/api/ws` on `URLSession.shared` (`WebSocketProvider.swift`), which has no hook for trusting a certificate, so it needs a change upstream or in our fork, or a `NetworkProvider` of our own. Until then, a certificate trusted in the Keychain works everywhere, and a real one (Let's Encrypt, which Caddy gets by itself for a domain) needs nothing.
   - Pausing a note ("The sync indicator in a note").
   - The "Alex shared “Groceries” with you" notification ("Receiving a shared note").
   - Synced settings (`format/Settings.md`).
   - `:paste`'s `device` and `user` keys ("`:paste` widgets").
5. Android sync, the same. First, `automerge-java` has to be able to give a change a commit message (see "Automerge support").

Each stage gets tests: the server against scripted clients, and each app's sync engine against an in-memory fake server that can delay, drop and reorder messages and go offline (as in Sync Q29).

# Later

Not now, but don't make any of these harder:

- **Folder sync.** Keep the sync engine's transport behind an interface, so a folder that stores the same Automerge documents (`Notes/<UUID>.automerge`) can be another transport, without live editing, sharing or presence.
- **A web app**, served by the server. Automerge runs in the browser; keep the API free of native-client assumptions.
- **Passkeys**, after username and password.
- **Sharing by tag**: settings to share everything with a tag with certain people. No groups.
- **Mentions** (`@username` in a note, notifying them). No comments or suggestions. Maybe an inline mark showing who wrote some text.
- **A hosted, paid version** that scales to any number of users and notes. Keep storage behind interfaces (SQLite → Postgres, the images folder → object storage), and keep a note's live editing in one process at a time, so it could be spread over many servers later.

# Automerge support

Checked on 2026-12-03 against the bindings' source, then tried in `spikes/automerge/` (its README has the details).

| Needed | `automerge-swift` 0.7.2 (Dec 2025; core 0.12 only on its main) | `automerge-java` 0.0.9 (Apr 2026, core 0.8), for Android |
| --- | --- | --- |
| Text with marks (bold, italic, a highlight color as the mark's value) | `mark(obj:start:end:expand:name:value:)`, `marks(obj:)` | `mark(…, markName, value, ExpandMark)`, `unmark`, `marks(obj)` |
| Places for objects: one-character marks | `mark(…, expand: .none, …)`, `marks(obj:)` | `mark(…, ExpandMark.NONE)`, `marks(obj)` |
| Stable positions (folded paragraphs, from the personal document) | `cursor(obj:position:)`, `position(obj:cursor:)`, and `Cursor(bytes:)` from our fork until it's released (Q29) | `makeCursor`, `lookupCursorIndex`, `Cursor.fromBytes` |
| The sync protocol | `SyncState`, `generateSyncMessage`, `receiveSyncMessage` | `SyncState`, `generateSyncMessage`, `receiveSyncMessage` |
| Version History (reading a note as it was) | `heads`, `getHistory`, `forkAt(heads:)`, `marksAt` | `getHeads`, `fork(heads)`, `text(obj, heads)`, `marks(obj, heads)`, `diff` |
| Android | n/a | Prebuilt for `arm64-v8a` and `armeabi-v7a` |

So everything the design needs is there, with these catches:

- **Offsets are in code points in both apps, not UTF-16.** The format uses UTF-16 offsets everywhere. `automerge-java` always counts in Unicode code points. Swift can make a document that counts in UTF-16 (`Document(textEncoding: .utf16)`), but `Document(bytes)` takes no encoding and `automerge-repo-swift` makes and loads every document with the default, code points. So each app's mapping converts every offset in one place (Android with `String.offsetByCodePoints` and `codePointCount`; the Mac from whatever `textEncoding` the document reports), and the fixtures include emoji outside the Basic Multilingual Plane to prove it. The documents themselves don't depend on this: it's only how positions are counted in the API.
- **`automerge-java` is pre-1.0 and lags the core** (0.8 against Swift's 0.12). The spike checks that documents pass between them both ways. If it ever falls too far behind, building its JNI library ourselves against a newer core, with the `utf16-indexing` feature on, would fix both catches.
- **A cursor survives its character being deleted** (it moves to a neighbour), which is one reason objects use marks: a deleted U+FFFC takes its mark with it. A folded paragraph's cursor that lands mid-paragraph means that paragraph.
- **Mark expansion** (whether typing at the edge of a bold run is bold) is chosen per mark. Use what the Mac does today, in both apps.
- **Swift can't rebuild a saved cursor:** `Cursor` has no public initializer (0.7.2 or main). Objects don't need one (they use marks), but folded paragraphs do, so we're adding `Cursor(bytes:)` upstream (Q29).
- **Presence:** `org.automerge.repo` 0.0.9 has no public API for ephemeral messages, and in the spike no ephemeral message left `automerge-repo-swift` either. So presence and notices have their own WebSocket (`/api/live`, see "The API").
- **A burst of separate changes stalls the stock server.** Changes made one at a time in a repo's document each sync separately. In the spike, 137 of them left the stock server's copy stuck loading until it timed out, and the timeout crashed it. Hence one change per save, and a server that survives the timeout.
- **`automerge-repo-swift` drops its connection after one message with `reconnectOnError: false`**, so the Mac uses `WebSocketProvider(.default)`. Seen in `spikes/automerge/simulate.sh`, which has up to five people edit one note at once through the server: typing, formatting, going offline, the connection dropping, the server restarting, and slow links.
- **`automerge-java` 0.0.9 can't give a change a commit message**, which says who made it (`format/SyncFormat.md`, "Who made a change"): `Transaction.commit()` takes none, down to its native layer, and there's no API for reading a change's message either. Before Android syncs, add it upstream (as with Swift's `Cursor(bytes:)`, Q29) or build the JNI library ourselves. Swift has `commitWith(message:timestamp:)` and `Change.message`.
- **A reconnection has to start a fresh sync.** Both repo libraries keep sync state per peer ID, and count changes sent into a connection that has died, unnoticed, as delivered, so they're never sent again. The server makes each connection a new peer both ways, with no storage ID passed on (`format/SyncFormat.md`, "`/api/ws`"), so the apps use the libraries as released.
- **Each editor keeps its caret on the character before it** (an Automerge cursor on the character just typed) while others' changes arrive. On the character after it, two people typing at the same spot interleave letter by letter.
- Both also have an `automerge-repo` layer (`automerge-repo-swift`, and `org.automerge.repo` with `automerge-websocket` in Java 0.0.9), wire-compatible with the JavaScript `automerge-repo` sync server, which the server is built on (Q28).

# Questions and suggestions

Q1 to Q29 are answered, and the spec above follows the answers.

**Q29.** Folded paragraphs (`collapsed`) are personal, so they live in the personal document but point into the shared one's text, which needs Automerge cursors. `automerge-swift` 0.7.2 can make a cursor but can't rebuild one from saved bytes.

**Answered:** fix it upstream. A pull request to `automerge-swift` makes `Cursor.bytes` public and adds `Cursor(bytes:)`, and the Mac uses a fork of 0.7.2 with that commit until it's released. The spike checks it (`folds` in `spikes/automerge/run.sh`): a cursor made in Swift and one made in Java for the same character have the same bytes, and each side rebuilds the other's and finds the paragraph, following it through edits. The fork is github.com/piperdeck/automerge-swift: branch `stickler/0.7.2-cursor-bytes` (72d288c) is what we pin, through a SwiftPM mirror of the upstream URL so `automerge-repo-swift` gets it too, and `cursor-from-bytes` is the pull request's branch, off upstream main. The pull request is automerge/automerge-swift#252 (https://github.com/automerge/automerge-swift/pull/252). When it's released, drop the fork and the mirror and depend on the release.
