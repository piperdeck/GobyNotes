# Links to notes and headings

A [link chip](links.md) can go to another note, or to a heading in this note or another.

## Making one

- In the link editor, typing in the address field lists the notes whose titles hold every word typed, and the headings that hold some of them (with their note's title holding the rest), each heading under its note: this note first, then the open notes, then archived ones, with those starting with what was typed at the top. Nothing is listed for something that looks like a web address.
- **Copy Link to This Heading** (from a heading) and **Copy Link to This Note** copy a link; pasted into a note, it becomes a chip.
- The address is `goby://note/<note id>#<anchor id>` (or without `#…` for a note). Links made before the rename to Goby (2026-12-21) start `stickler://` instead: they're read and followed the same way, forever, and kept as they are. It works from other apps too. Typed by hand, a heading's text or its Markdown name (`#shopping-list`) also works after the `#`.

## The chip

- It has a note icon. Unless given a title of its own it shows the note's title, then a faded #, then the heading (just the heading when it's also the note's title), as they are now, following them as they're edited.
- **Following it** brings the note forward (opening it if it's collapsed or archived), scrolls the heading to the top (or as near it as the note's end allows, never leaving the note where it can't be scrolled back), unfolds any folded section hiding it and its own, and puts the caret at its end.
- The link keeps finding the heading however its text changes, even all of it retyped, as long as its line keeps its style and the heading isn't deleted whole (or moved to another note). Then the chip is greyed out with an ✕ for its icon, and says Missing Heading unless it has its own title; likewise for a deleted note. It can be pointed somewhere else.
- A copied heading doesn't take its anchor with it.
- In a shared note, a link to a note the reader can't see says "Note not shared with you" and does nothing.
- The notes that link to a note are listed with it: see [linked-from](linked-from.md) (planned).
- [Exported](export.md), a link to a heading in the same note is `[title](#heading-name)`; one to another note keeps its `goby://` (or older `stickler://`) address.

## Data

A heading that's linked to gets an anchor in `anchors`: `{line, id}`. See `format/NoteFormat.md`.

## Changes

- 2026-11-28 — Links to headings and notes, with suggestions in the link editor, Copy Link items and dead links greyed out.
- 2026-12-03 — Links to notes not shared with the reader.
- 2026-12-04 — Spec written, from the Mac app, in the specs reorganisation.
- 2026-12-05 — Anchors are stored by line number (formatVersion 2).
- 2026-12-06 — A heading keeps its anchor when all its text is retyped, as long as its line keeps its style.
- 2026-12-21 — Links are written `goby://note/…`; `stickler://` links are still read and kept, forever. See [long/2026-12-21-rename-to-goby.md](../long/2026-12-21-rename-to-goby.md).
- 2026-12-29 — Said what happens to a heading near the note's end, after Windows scrolled past it and got stuck.
