# Several cursors

Typing in several places at once.

## In the text

- Another cursor or selection can be added alongside the ones already there; adding one where a cursor is takes it away, and adding one inside a selection puts a caret there in its place. Whole words or paragraphs can be added as selections too.
- Whatever's typed goes in at every cursor, replacing their selections, and starts a list or heading at each as it would at one (Android leaves the characters as typed until it moves onto the core's editor). Backspace, Delete and moving the caret (by character, word or line, extending or not) act at each. Return carries on each one's list, and indenting acts on every line with a cursor, and the lines nested under it.
- Formatting, Clear Formatting, Code, lists and headings apply at every selection. Typed brackets and quotes wrap every selection and pair at every caret. Every caret types with the main caret's formatting.
- Cursors that run into each other become one. A run of typing at several cursors is undone in one go, and undo puts the cursors back.
- **Copy** takes every selection, in order, one per line. **Paste** shares out text of several lines a line per cursor, from the top (the last cursor takes any extra lines; extra cursors get nothing). Text without a line break goes in at every cursor. Images and tables are pasted at the newest cursor only.
- Selecting a [math](math.md) variable's name where it's set puts a cursor at every use of it, to rename it.
- Going back to one cursor: a plain click, Escape, or anything else that sets the selection.
- While there are several cursors, the [widget](widgets.md) list stays out of the way, and spelling is marked but not corrected.

## In a table

- A table's cells can hold several cursors too: adding one in a cell without one selects that cell's text; in a cell with one, it's a caret where it lands. Each cell with a cursor is outlined.
- Typing, deleting, moving the caret, line breaks, copy, cut and paste act at every cursor, crossing into neighbouring cells as one cursor would. Moving to the next cell takes every cursor along, selecting its text. A cursor at the table's edge stays put, so no rows or columns are added.
- Pasting lines gives one to each cursor, in order. When there are more lines than cursors, the last cursor pastes what's left as it would alone: over its own cell and the ones below, adding rows as needed. (With two cursors in that cell, each takes a line and the rest starts in the cell below.)
- A table's cursors stay in that table; adding one in the note's text starts afresh, and the other way round.
- Link chips still open, and images still select, when clicked while adding cursors.

## Changes

- 2026-11-28 — Several cursors, in notes and tables.
- 2026-12-03 — Word and paragraph selections; formatting, lists, headings, Code, pairing and typing formatting at every cursor.
- 2026-12-04 — Spec written, from the Mac app, in the specs reorganisation.
- 2026-12-16 — Typing `- `, `# ` and the like starts a list or heading at every cursor, and indenting takes nested lines along (Windows first).
- 2026-12-17 — In a table, the lines left over from a paste go into the cells below the last cursor.
