# 2026-12-04: the specs library

`specs/` was reorganised from seven free-form specs into a library with a fixed shape, and the specs became the source of truth for what Stickler does, in place of the Mac app. Done on branch `specs-reorg`.

## Why

The Mac app had every feature, so it had been the reference: "read the Mac sources, they're the source of truth for behaviour" (the Android spec). With Android built and more platforms planned, that made every feature's meaning live in Swift, and every session working on another platform had to read Mac code to learn what a feature does. The specs now say it, platform-neutrally, and each app spec says how that app does it.

## What moved where

| Old spec | Now |
| --- | --- |
| `All Notes Window.md` | [features/all-notes.md](../features/all-notes.md), [features/note-states.md](../features/note-states.md); original in [old/all-notes-window.md](../old/all-notes-window.md) |
| `Smart Checklists Spec.md` | [old/smart-checklists-done-sections.md](../old/smart-checklists-done-sections.md); original in [old/smart-checklists.md](../old/smart-checklists.md) |
| `Monorepo.md` | [project.md](../project.md) (layout, versions, format rules, shared code), [apps/ios.md](../apps/ios.md) and [apps/windows.md](../apps/windows.md) (future apps); original in [old/monorepo.md](../old/monorepo.md) |
| `Stickler Sync.md` (folder sync, on pause) | [old/folder-sync.md](../old/folder-sync.md). Its answers that carried over are in [features/sync.md](../features/sync.md) |
| `Stickler Server.md` | [features/sync.md](../features/sync.md), [features/sharing.md](../features/sharing.md), [features/live-editing.md](../features/live-editing.md), [apps/server.md](../apps/server.md), the Mac's sync sections in [apps/macos.md](../apps/macos.md), and the remaining steps in initiatives/server-sync.md (now [old/server-sync.md](../old/server-sync.md)); original in [old/stickler-server.md](../old/stickler-server.md) |
| `Stickler for Android.md` | [apps/android.md](../apps/android.md) and [initiatives/android-app.md](../old/android-app-initiative.md) (moved to `old/` 2026-12-13); original in [old/android-app.md](../old/android-app.md) |
| `Editor Performance.md` | [long/2026-12-04-macos-editor-performance.md](2026-12-04-macos-editor-performance.md), summarised in [apps/macos.md](../apps/macos.md), "Performance" |

New: 39 feature specs written from the Mac app (its README, changelog and code), each with a changes list backfilled from `apps/macos/CHANGELOG.md` by release date (0.2.1 2026-11-19, 0.3 2026-11-20, 0.4 2026-11-28, 0.5 2026-12-03, and Unreleased as 2026-12-04). Features from before the changelog are dated "Before 2026-11-19". App specs for macOS, Android and the server, and placeholders for iOS, Windows and the web.

`format/` stays where it is: it's the data contract, next to the fixtures and schemas that test it, and the specs link to it.

## Rules that came with it

In the root `CLAUDE.md` and [project.md](../project.md): read only the relevant specs; one branch per session named `<platform>/<feature>/<kind>`; update the specs when a branch merges, with longer entries in `long/`; ask whether a behaviour change is for every platform or one; and record "from now on" instructions in `project.md`. The older `feature/…` and `fix/…` branch names, and the rule to name a platform in a feature branch (`feature/android-tables`), are replaced.
