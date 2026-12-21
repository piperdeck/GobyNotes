# Paste widget

`:paste` writes out everything the person copies, in any app (its own note included), while its note is open.

## In the text

- Each copy goes where the widget is, and the widget moves on the way it points: down, the newest copy ends up last, just above it; up, first, just below it.
- **Insert Lines** (the default) gives each copy a new line of its own.
- **Overwrite Lines** puts each copy in place of the next line instead, keeping that line's indentation, list marker or heading marks, and hops over images, tables and other widgets. At an `:end` it turns into an insert widget and carries on inserting there; past the end of the note it adds lines.
- Text keeps its formatting, web addresses become chips and images come in as images. Each write is its own undo step.
- While it watches, a dot in the accent color pulses on its chip. Where the platform has one, a status icon (a menu bar icon on the Mac) says how many are watching, brings Goby forward, or deletes them all (undoable in each note), and shows "Pasted from your clipboard" briefly at each write.
- Where the platform only lets apps read the clipboard in the foreground, it works only while its note is in front, and says so.

## In a table cell

Typed in an otherwise empty cell (or picked from the `:` list), it puts each copy in a cell of its own, stepping in one of four directions (down, left, up, right, turned in that order):

- **Insert** adds a row (or a column, pointing sideways) where the widget is.
- **Overwrite** writes over the next cell the widget points at, whatever is in it, and adds a row or column at the table's edge. Frozen rows and columns count as the edge, unless the widget starts in one.
- **Back and Forth** overwrites along the row a number of cells (1–99, 3 to begin with), then goes back to the column it started in, a row down, adding rows and columns at the edge. It points right; its direction flips between right and left. Once started, its options offer Reset Position instead, to start counting again from where it is.
- A copy of several lines goes a line to a cell, across the widget's way: along the row when it points up or down, down the column when it points left or right. Several images likewise.

## With sync

A `:paste` writes only on the device where it was made or last chosen. Elsewhere it shows no pulsing dot, and reads **Paste: <username>** (someone else's) or **Paste: <device name>** (yours on another device). Choosing it there (in a note you can edit) makes that device the one that writes. *Not built yet: the widget's `device` and `user` keys.*

## Data

A `paste` widget with `{overwrite, backAndForth?, crossed?}`. In a table, in the table's `widgets` with `row` and `column`. See `format/NoteFormat.md`.

## Changes

- 2026-11-28 — `:paste`, inserting or overwriting lines, with the menu bar icon.
- 2026-12-03 — `:paste` in table cells, in four directions, inserting or overwriting; Back and Forth. Designed to write on one device at a time with sync ([old/stickler-server.md](../old/stickler-server.md)).
- 2026-12-04 — Spec written, from the Mac app, in the specs reorganisation.
- 2026-12-21 — Stickler is now Goby. See [long/2026-12-21-rename-to-goby.md](../long/2026-12-21-rename-to-goby.md).
