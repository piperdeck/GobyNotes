# All Notes

All Notes is Goby's home: every note in one place, to find, open and sort out.

## What it shows

- **Which notes:** Active Notes, Archive or Trash, one at a time (see [note-states](note-states.md)). Exactly one is chosen (apps may also show a tag as a view of its own: see the app specs).
- **Two layouts:** a list (each note's title, if it has one, with its tags beside it, then as much of its text as fits, and small thumbnails of its images) and a grid (the top of each note as it looks, with its title and date). Heading marks aren't shown in either.
- **Order:** by when notes were last changed, when they were made, or by their [date stamps](date-stamps.md) (notes without one last). **Starred notes always come first**, set apart from the rest by a small gap, without a heading.
- **A note's title** in All Notes is the title set by hand; without one, a heading on its first line (skipping a line of nothing but tags); otherwise the note shows no title, and its entry starts with its text.
- Active notes that are open show that they are. Trashed notes show how long they have left. Notes shared with you say who shared them ([sharing](sharing.md)).

## Tags

Beside the notes, a list of the tags used by the notes being shown, with how many notes use each.

- Choosing a tag shows only notes with it; choosing it again shows them all.
- Tags stay where they are in the list when chosen.
- Tags sort alphabetically, by how many notes use them, by when they were last used, or by hand.
- A tag can be renamed or deleted in every note it's in, or given a color ([tags](tags.md)).

## Search and filters

- Search matches notes' text, titles, link titles and addresses, text in tables, and date stamps (as shown, or as written out, `2026-11-19`). A word starting with `#` finds notes with a tag that starts with the rest (`#gard` finds `#garden`).

## Acting on notes

- Select one note or several. Open the selection (opening brings notes out of the trash; archived notes open in the archive, see [note-states](note-states.md)).
- Star or unstar, archive, unarchive, move to the trash, put back, delete for good (after asking), and empty the trash, as each state allows. Where the platform drags, notes can be dragged onto Active Notes, Archive or Trash.
- Add a tag to a note (a new tag or one already used; it goes after the tags on the note's first line, or on a new first line of its own), and change its color.
- [Export](export.md) one note, or several at once into a folder.
- Make a new note.

## Changes

- Before 2026-11-28 — An Archive window listed archived notes, with search, a tag menu and export.
- 2026-11-28 — All Notes replaced the archive: Active Notes, Archive and Trash; list and grid; sorting with starred notes first; the tag sidebar with sorting, renaming, deleting and colors; date stamp filters; Add Tag; dragging to the sidebar. See [old/all-notes-window.md](../old/all-notes-window.md).
- 2026-12-03 — Notes shared with you say who shared them.
- 2026-12-04 — Spec written, from the Mac app, in the specs reorganisation. Confirmed by Piper: a note without a title of its own shows its first-line heading as its title, or no title.
- 2026-12-04 — The date filter was removed: it didn't work well, and a calendar view is to take its place (to be designed).
- 2026-12-04 — Tags stay in place when chosen (they used to move to the top). Starred notes are set apart by a gap, not a heading. Opening an archived note keeps it archived. On `cross-platform/various/changes`.
- 2026-12-21 — Stickler is now Goby. See [long/2026-12-21-rename-to-goby.md](../long/2026-12-21-rename-to-goby.md).
