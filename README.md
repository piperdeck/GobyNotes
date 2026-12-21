# Goby

Sticky notes that do more: lists and checklists, headings that fold, tables, images, link chips, and small widgets that add up, count and work out sums. Designed by Piper Deck and built with Claude Code. Called Stickler until 2026-12-21.

This repository holds every Goby app, the note format they share, and the specs that describe them.

| App | Folder | State |
| --- | --- | --- |
| macOS | [apps/macos](apps/macos) | In use. [Spec](specs/apps/macos.md) · [README](apps/macos/README.md) · [Changelog](apps/macos/CHANGELOG.md) |
| Android | [apps/android](apps/android) | Being built: [spec](specs/apps/android.md) · [progress](specs/initiatives/android-app.md) · [README](apps/android/README.md) |
| Goby Server | [apps/server](apps/server) | In use with the Mac: [spec](specs/apps/server.md) · [README](apps/server/README.md) |
| iOS, Windows, Linux, web | | Later: [iOS](specs/apps/ios.md), [Windows](specs/apps/windows.md), [Linux](specs/apps/linux.md), [web](specs/apps/web.md) |

- [specs/](specs) is the source of truth for what Goby does. [specs/project.md](specs/project.md) explains how the project and the specs are organised: a platform-neutral spec for each feature in [specs/features/](specs/features), a spec for each app in [specs/apps/](specs/apps) saying how it designs and builds every feature, long-running work in [specs/initiatives/](specs/initiatives), and retired specs in [specs/old/](specs/old).
- [format/](format) describes the note file format every app reads and writes ([NoteFormat.md](format/NoteFormat.md)), how notes sync and the server's protocol ([SyncFormat.md](format/SyncFormat.md)), and the synced settings ([Settings.md](format/Settings.md)), with fixtures each app is tested against.
- `scripts/check-all.sh` runs every app's tests and the format checks.

Work happens on branches named `<platform>/<feature>/<kind>` (like `macos/folding/bugs`), and the specs are updated when a branch is merged. See [CLAUDE.md](CLAUDE.md).

Licensed under the [GPL](LICENSE).
