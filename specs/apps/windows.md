# Stickler for Windows

**Not started.** This is a placeholder, so the plan has a home; give it a real spec (structure, design, and a section per feature) before starting.

## Plan

- A Qt front end on the Rust core ([initiatives/rust-core.md](../initiatives/rust-core.md)), shared with [Linux](linux.md), in a folder both use. To settle: Qt Widgets or QML, and linking Qt dynamically (LGPL).
- Notes are windows, as on the Mac, so [pinning](../features/pinning.md) and [collapsed notes](../features/collapsed-notes.md) apply; whether `frame` and `pinned` are shared with the Mac or kept per platform needs deciding.
- Follows Windows conventions for look and interaction.

## Building and testing

Code is written on the Mac; Windows only pulls and builds. Never commit or push from Windows unless there's no other way, and then only to a branch of its own (`git push origin HEAD:windows/<something>`), never to the branch checked out on the Mac, then merge it on the Mac.

- **The VM:** Windows 11 in Parallels, on Shared networking, at `10.211.55.18`. Log in from the Mac with `ssh wvm`, which needs no password. OpenSSH Server runs in it, with an inbound firewall rule for port 22 on every profile. The account is an administrator with no password, so SSH only works by key: the Mac's `~/.ssh/id_ed25519.pub` is in `C:\ProgramData\ssh\administrators_authorized_keys` (ASCII, permissions for Administrators and SYSTEM only).
- **The code:** the Mac's checkout is shared into the VM by Parallels as `\\Mac\Home\Documents\stickler`, marked as a `safe.directory` in the VM's Git config, and cloned from there, so `origin` in the VM is the Mac's checkout, not GitHub. Use the `\\Mac\` path rather than a mapped drive letter, which doesn't exist in SSH sessions. To build a branch: `git fetch` then `git switch <branch>` (or `git pull`) in the VM's clone.

## Features

None built.

## Changes

- 2026-12-02 — Planned in [old/monorepo.md](../old/monorepo.md).
- 2026-12-04 — Placeholder spec written in the specs reorganisation.
- 2026-12-11 — Plan changed: Qt on the Rust core, shared with Linux ([initiatives/rust-core.md](../initiatives/rust-core.md)).
- 2026-12-14 — The Windows VM for building: SSH by key, and the code pulled from the Mac's checkout through Parallels' shared folder, never pushed from Windows unless there's no other way.
