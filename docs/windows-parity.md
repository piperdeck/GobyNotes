# What the Windows app still lacks

Compared with the Mac and Android apps and `specs/features/`, as of `windows/various/changes-2` at `198fc1f` (2026-12-26). How each one should look and work on Windows is in [specs/apps/windows.md](../specs/apps/windows.md).

Two sessions share this list. **The first half (1–9)** is the Windows work session's, on `windows/various/changes-2`, with installing and updates. **The second half (10–17)** is on `windows/various/changes-3`, which starts from that branch. Before starting a feature, look at the other branch.

## First half: in the note

| | Feature | What's missing | State |
|---|---|---|---|
| 1 | Images ([spec](../specs/features/images.md)) | Everything: shown as their file's name. Showing, pasting, dropping, sizing, aligning, backgrounds, copying, saving; in tables, checklists, All Notes and exports | Built, checked |
| 2 | Image cropping ([spec](../specs/features/image-cropping.md)) | Showing crops made elsewhere, and making them | Built, checked |
| 3 | Code coloring ([spec](../specs/features/code.md)) | Colors, line numbers, and the setting for them (decision 17 is open) | Built, checked |
| 4 | Sticky headings ([spec](../specs/features/headings.md)) | All of it, and its setting | Built, checked |
| 5 | Spelling ([spec](../specs/features/editing.md)) | Underlines, suggestions, and the setting | Built, checked |
| 6 | Dragging text and images ([spec](../specs/features/editing.md)) | Within a note, between notes, and to and from other apps | Built, checked |
| 7 | Reader layout ([spec](../specs/features/reader-layout.md)) | The column, the contents in the margin, and their settings | Built, checked |
| 8 | Break out to a new note ([spec](../specs/features/break-out.md)) | All of it | Built, checked |
| 9 | Screens and high contrast | Moving to a screen of another scale, Windows' text size, high contrast, and emoji below U+3000 in color | Built, checked |

## Second half: in and out of Goby, and together

| | Feature | What's missing | State |
|---|---|---|---|
| 10 | Sync ([spec](../specs/features/sync.md)) | Signing in and out, the first sync, reconnecting at start, notes changing under open windows, synced settings, Settings ▸ Sync | Built, checked against a test server |
| 11 | The sync indicator ([spec](../specs/features/sync.md)) | The indicator, and pausing a note | Built, checked |
| 12 | Sharing ([spec](../specs/features/sharing.md)) | Share…, "Shared by" in All Notes, view-only notes | Built, checked |
| 13 | Live editing ([spec](../specs/features/live-editing.md)) | Others' cursors and selections, their badges, sending this device's | Built, checked |
| 14 | The paste widget ([spec](../specs/features/paste-widget.md)) | Writing down copies, in text and in tables, and the tray icon saying so | Built, checked, pictures too |
| 15 | Start at sign-in | The setting | Built, checked (not by signing in to Windows) |
| 16 | Text size and contents for screen readers | Chips and tables' cells have no elements of their own | Chips and cells built, checked; not tried with Narrator. Text size is in 9 |
| 17 | PDF export ([spec](../specs/features/export.md)) | All of it, with WebView2 (decision 16) | Built with WebView2, checked on the desktop, images too |

Not on the list because no app has them yet: finding servers on the local network, trusting a self-signed certificate in the app, and notifications of shared notes.
