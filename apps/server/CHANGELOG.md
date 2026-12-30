# Changelog

Goby Server (called Stickler Server until 2026-12-21) shares its version line with the Goby apps (`specs/project.md`, "Versions"): Goby Server 0.5 and Goby 0.5 are the same release.

## Unreleased

## 0.11 - 2026-12-30

### Changes

- The server is one small program, written in Rust, instead of running on Node. Nothing about using it changes: the same image name, settings, commands, admin panel and `/data` volume. It can also run without Docker, on 64-bit Linux.
- Updating changes the database, so Goby Server 0.10 and earlier can't open it afterwards. To go back to one, restore the copy the update makes in `/data/backups/`, which won't have anything newer.

### Bugs

- When a deleted user's note goes to someone who could only look at it, their devices can change it at once, not only after reconnecting.
- Guessing passwords is limited when many guesses are sent at once, and when changing a password from a signed-in device.
- `goby-server backup /data/backups/goby.tar`, as the admin panel suggests, works on a server without a `backups` folder, and a backup that's interrupted never leaves half a file under that name.
- `goby-server export` no longer fails on a note with folds from before it was moved to a newer format.
- A change that can't be stored (a full disk) is sent again by the device that made it, rather than lost when the server restarts.
- After restoring a backup, notes shared since it was made are no longer removed from the devices of the people they were shared with, and images added since then are sent again. Both need the apps updated too. Notes shared since the backup have to be shared again.

## 0.10 - 2026-12-26

### Changes

- Sync protocol 4, for checklist widgets. Goby 0.9 and earlier can't sync with this server and are told to update: sync every device first, then update the server and every device together.

## 0.9 - 2026-12-23

### Changes

- A new sync protocol (protocol 3), Goby's own, run by the same code as the apps. Goby 0.8 and earlier can't sync with this server and are told to update: update the server and every device together.
- The first start moves the stored notes into a new layout, once, after backing up the database. The old table is kept as `chunks_automerge_repo`.
- Smaller: the server no longer depends on automerge-repo.

## 0.8 - 2026-12-21

### Bugs

- The Docker image builds again: it was missing part of the core's workspace.

### Tweaks

- Stickler Server is now Goby Server: the `goby-server` image and command, `GOBY_*` settings (`STICKLER_*` ones still work), `goby.db` (renamed from `stickler.db` on start), the `goby` Bonjour service, and the admin's sign-in cookie (admins sign in again).

## 0.7.2 - 2026-12-15

### Bugs

- Cursors in a note carry the version of the note they were measured in, so devices place them where the person is typing.

## 0.7.1 - 2026-12-14

### Bugs

- A note made on one device now shows up on the account's other devices straight away, rather than when they next catch up (on the Mac, only after Stickler restarted or woke). The server tells them once the note has arrived.

## 0.7 - 2026-12-14

No changes of its own: released with Stickler 0.7.

## 0.6.1 - 2026-12-13

### Bugs

- Small notes' documents were emptied in storage when they'd gone unused for ten minutes (dropping them from memory saved an empty copy over them). Documents now stay in memory. An app with the note sends it up again; one no device has can only come back from a backup.

## 0.6 - 2026-12-13

### Tweaks

- Speaks sync protocol 2 only: update every app at the same time. Older apps are told to update; the first updated device with each note rewrites it in the new form.
- Reads notes through Stickler's shared core (built to WebAssembly). The Docker image is built from the repository's root: `docker build -f apps/server/Dockerfile .`
- The admin panel and export read tags saved as objects by newer apps.

## 0.5 - 2026-12-03

### Features

- The first Stickler Server: one Docker container (`linux/amd64` and `linux/arm64`) with one `/data` volume. Accounts with invite codes and a first-run setup link, devices, notes synced through `automerge-repo` on `/api/ws`, presence and notices on `/api/live`, sharing to edit or view, storage quotas, and an admin panel at `/admin`.
- `stickler-server backup` writes a consistent snapshot while it runs, and `stickler-server export <username>` writes one person's notes as ordinary note files.
