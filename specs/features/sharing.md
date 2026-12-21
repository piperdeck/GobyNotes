# Sharing

People with accounts on the same [Goby Server](../apps/server.md) can share notes with each other. Sharing is with individual people only.

## Sharing a note

- **Share…** on a note opens a panel: a field to type a username (suggesting matching usernames and display names on the server) and who has the note already.
- Each person gets **Can edit** or **Can view**. The owner can change it or remove them at any time.
- Only the owner shares. Editors can't reshare. The owner can **Make Owner** someone it's shared with; the old owner becomes an editor.
- The suggestions are the only place you see who's on the server. Nobody sees who's online, except in a note they share.

## Receiving one

- A note shared with you arrives as an active note without a window, shown in [All Notes](all-notes.md) with "Shared by Alex". It doesn't open by itself.
- A notification says "Alex shared “Groceries” with you"; choosing it opens the note. *Not built yet.*
- A **Can view** note is read-only: you can select, copy, follow links and fold, but not edit. Widgets still show their results.

## Shared and personal

Shared: text, formatting, objects, checklist marks, anchors, title, font. **Personal** (each person has their own, synced between their devices): color, text size, archived, trashed, active without a window, starred, folds. Personal and per device: window frame, pinned, collapsed to a strip. A note shared with you starts with your defaults for a new note.

## Trashing

- **The owner** trashing a note trashes it for everyone ("Alex deleted this note"); restoring restores it for everyone; when it leaves the owner's trash, it's gone for everyone.
- **Anyone else** trashing it trashes it for themselves only; when it leaves their trash, they leave the note, and the owner sees they left. The confirmation says so.

## Links and images

A link to a note the reader can't see shows "Note not shared with you". An image is downloadable by anyone who can see a note that uses it, and counts against the quota of whoever uploaded it. An image over a quota or size limit stays on its device, marked "Not synced", and others see a placeholder.

## Data

Shares live on the server. Personal values are in each person's personal document (`format/SyncFormat.md`).

## Changes

- 2026-12-03 — Sharing to edit or view, read-only notes for viewers, "Shared by" in All Notes, on the Mac. See [old/stickler-server.md](../old/stickler-server.md).
- 2026-12-04 — Spec written in the specs reorganisation.
- 2026-12-21 — Stickler is now Goby. See [long/2026-12-21-rename-to-goby.md](../long/2026-12-21-rename-to-goby.md).
