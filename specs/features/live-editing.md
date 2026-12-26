# Live editing

Several people (or one person on several devices) editing the same note at once, seeing each other.

- While two or more have a note open, each sees the others' **cursors and selections** in each person's color, with their name in a small flag above the cursor that fades after a couple of seconds without movement. A person's other devices show too, labeled with the device's name.
- The [sync indicator](sync.md) shows a dot and the badges of whoever else is in the note (photo, or initials on their color), one per person and one per other device of yours. Choosing it lists who's in the note and on which device, with a button to pause syncing the note.
- Changes go up as you type, about every 100 ms, while anyone else is in the note.
- **Undo** undoes only your own changes.
- Nothing else about a note changes because it's being edited together: no per-paragraph authorship.
- Widgets, numbered lists and tables of contents are worked out on each device from the shared text, so everyone sees the same answers. People typing in one [checklist widget](checklist-widget.md) merge as they do in the note, and its Done section is worked out on each device too.
- Two people typing at the same spot don't interleave letter by letter: each keeps their caret after their own text.

## Changes

- 2026-12-03 — Live editing on the Mac: others' changes in place, cursors and selections with name flags, badges in the indicator. See [old/stickler-server.md](../old/stickler-server.md).
- 2026-12-04 — Spec written in the specs reorganisation.
- 2026-12-15 — Typing from another device is no longer written back doubled by a device watching it, and others' cursors stay with the text while they type: presence says which version of the note it's measured in, and each device places it in the note as it has it ([long/2026-12-15-live-editing-typing-and-cursors.md](../long/2026-12-15-live-editing-typing-and-cursors.md)).
- 2026-12-23 — Others' carets sit on their character on indented lines (the Mac); a device taking in someone's change no longer saves it again as its own edit, so nothing is sent back for each change.
- 2026-12-25 — Checklist widgets, whose lists merge as the note's text does.
- 2026-12-25 — Someone who closes a note, or pauses syncing it, is no longer shown as still in it: a cursor on its way out could reach the server after the leave. The core now sends, takes in and clears presence one at a time (`Session`'s `presence` lock), on every platform (`cross-platform/various/bugs`).
