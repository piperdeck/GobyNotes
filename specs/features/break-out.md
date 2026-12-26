# Break out to a new note

Moving part of a note into a note of its own, leaving a link to it behind.

- **Break Out to New Note** works on the selection: the selected text goes into a brand new note, and is replaced where it was by a [link chip](heading-links.md) to that note.
- With [several cursors](multi-cursor.md), every cursor's selection is cut from where it was and they go into the new note in order, separated by line breaks. The link chip goes only at the primary cursor; the other selections are just removed.
- Everything in the selection comes along as it was: formatting, structure, and objects (links, tags, images, tables, widgets, date stamps).
- The new note is an ordinary [active](note-states.md) note, with the default color, font and size, and it opens.
- It needs a selection: with nothing selected, there's nothing to break out.
- Undo puts the text back in the first note; the new note stays.

## Changes

- 2026-12-04 — Break Out to New Note, on the Mac (`cross-platform/various/changes`). Android is to follow.
- 2026-12-26 — On Windows, through the core (`Input::BreakOut`), which the other apps can use too (`windows/various/changes-2`).
