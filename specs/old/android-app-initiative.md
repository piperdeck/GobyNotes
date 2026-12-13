> **Old initiative (moved here 2026-12-13).** Its phases are done or tracked elsewhere: sync shipped in 0.6 ([initiatives/server-sync.md](../initiatives/server-sync.md), step 5); the gaps and features not built are in each feature's section of [apps/android.md](../apps/android.md); the polish is that spec's last section; what's next for Android is in the roadmap (`specs/project.md`) and [initiatives/rust-core.md](../initiatives/rust-core.md).

# Initiative: Stickler for Android

**Goal:** an Android app with every feature, as [apps/android.md](../apps/android.md) designs it.

**Started:** 2026-12-02. The original spec is [old/android-app.md](android-app.md). Its sync phase described folder sync, which is on pause: Android syncs through Stickler Server instead ([server-sync.md](../initiatives/server-sync.md), step 5).

## Phases

| # | Phase | State |
| --- | --- | --- |
| 1 | Format and basics: the model with lossless round-trips, grid, editor, archive, text features, images shown, widgets/tables/stamps read-only, settings, export | Done 2026-12-03 (0.5, `feature/android`) |
| 2 | Full editing: widgets, stamps, image resizing and cropping, the table editor, folding, undo, Markdown paste and rich copy, share-to-Stickler, keyboard shortcuts | Done 2026-12-03 (0.5) |
| 3 | Sync, through Stickler Server | Not started: see [server-sync.md](../initiatives/server-sync.md), step 5 |
| 4 | Polish: home screen widget, performance (50,000 characters, 30 images), accessibility | Not started |
| — | Features added on the Mac since, or skipped so far (below) | Not started |

## Gaps left from phases 1 and 2

- Number highlights for sums aren't shown.
- Frozen rows and columns in the table editor are tinted but scroll with the rest.
- Wide tables in the note view are clipped, not scrolled.
- Cell formatting isn't drawn in the note view.
- Markdown in pasted table cells stays as text.
- The image card preview ignores the crop.
- `:paste` in table cells isn't built.
- Saving images needs Android 10 or later.
- All Notes cards don't use a first-line heading as the title when there's no title set by hand.
- Tables are kept raw, without the format's normalising.
- Instrumented tests: run them without uninstalling (see [apps/android.md](../apps/android.md), "Building and testing").

## Features not built yet

Each one's section in [apps/android.md](../apps/android.md) says what's missing: pinning (bubbles), smart checklists, several cursors, numbered list options, syntax coloring and line numbers, tag colors, links to headings, the ⋯ stop on folded lines, Collapse/Expand all, Plain Copy and Paste, the text style picker, line breaks (⇧⏎), the Tab setting, All Notes' list layout, sorting, date filter and tag management, animated images, PDF and HTML export, palette harmonization with dynamic color, break out to a new note, opening archived notes without unarchiving them.

## Decisions

Confirmed by Piper (2026-12-04): Delete on a card moves it to the trash; a new note left blank is deleted on leaving; dismissing a pinned note's bubble unpins it. Return on an empty item removes the marker but keeps the tabs.

## Changes

- 2026-12-02 — Spec written and answered: Material-native look, per-platform pins, shared stars, one version line.
- 2026-12-03 — Phases 1 and 2 done and merged (654e33a). Sync mapping done (`NoteSync.kt`).
- 2026-12-04 — Initiative written in the specs reorganisation. Piper confirmed the choices made without asking, and the All Notes title rule (a gap on Android).
- 2026-12-04 — Added to the features not built: break out to a new note, archived notes opening in the archive (from `cross-platform/various/changes`).
