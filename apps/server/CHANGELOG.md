# Changelog

Stickler Server shares its version line with the Stickler apps (`specs/project.md`, "Versions"): Stickler Server 0.5 and Stickler 0.5 are the same release.

## Unreleased

## 0.6 - 2026-12-13

### Tweaks

- The admin panel and export read tags saved as objects by newer apps.

## 0.5 - 2026-12-03

### Features

- The first Stickler Server: one Docker container (`linux/amd64` and `linux/arm64`) with one `/data` volume. Accounts with invite codes and a first-run setup link, devices, notes synced through `automerge-repo` on `/api/ws`, presence and notices on `/api/live`, sharing to edit or view, storage quotas, and an admin panel at `/admin`.
- `stickler-server backup` writes a consistent snapshot while it runs, and `stickler-server export <username>` writes one person's notes as ordinary note files.
