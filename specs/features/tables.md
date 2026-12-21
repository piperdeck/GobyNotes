# Tables

A small spreadsheet in the note. What a cell can hold is in [table-cells](table-cells.md).

## Making one

`:table` and a space at the start of an empty line (or picked from the `:` list) makes a table of a single cell. Pasting a Markdown table makes one too.

## Moving around

- Going into a cell selects its text, so typing replaces it.
- **Next and previous cell:** Tab and Shift-Tab (right and left). **Return** goes down; like a spreadsheet, it goes back to the column you started tabbing from, which is faintly marked. A command with each arrow moves a cell that way.
- Tab from the last column adds a column; Return from the last row adds a row. Another command adds a row below or a column to the right and moves into it.
- **The arrow keys** move into a table from the line above or below, and through it as though its cells were one text: across cell edges, wrapping between rows, and out of the first or last cell. `↑` goes from anywhere on a cell's first line of text, and `↓` from anywhere on its last. Out of the top or bottom row they go to the line above or below (making one if there's none).
- **Leaving:** to the line after, to the line before (from the top row), or selecting the whole table.
- Empty columns at the right and empty rows at the bottom are dropped once no cursor is in them, anyone's: while someone else is in the table, none are.

## Rows and columns

- A slim grab handle sits above each column and beside each row: drag it to move the column or row, drag its outer edge to set the maximum size (double-click the edge for the automatic size again), or open its menu to insert, delete, freeze, or type an exact maximum. Rows and columns can also be moved and sized from the keyboard, 10 points at a time.
- Each column is as wide as its widest cell, up to a maximum (about 16 characters until set), past which its text wraps; each row is as tall as its tallest cell, or a maximum.
- **Freezing:** up to three rows and three columns. Frozen columns stay put while the rest scrolls sideways under them, and frozen rows stick to the top of the note as the table scrolls up past them, below any [headings stuck](headings.md) there.
- With [reader layout](reader-layout.md), a table wider than the column of text is centred in the note.
- A table wider than the note scrolls sideways. In a tall row, the shorter contents of its other cells slide down to stay in sight while the row scrolls.

## Selecting

- Drag across cells, extend from a cell, or extend with the keyboard (a cell's text first, then on into cells). Rows and columns are selected by their handles.
- Deleting empties the selected cells; a stronger delete removes the selected rows or columns, or the whole table when all of it is selected. Backspace in a table down to one empty cell deletes the table.
- Copying or cutting cells gives tab-separated text. Pasting text with tabs and line breaks (from a spreadsheet) fills cells from the current one, adding rows and columns as needed. With [several cursors](multi-cursor.md), each takes a line, in order, and the last pastes any left over this way.
- Undo takes back a cell's whole edit at once.
- Search in [All Notes](all-notes.md) finds text in tables. [Exported](export.md) and copied, a table is a Markdown table (a line break in a cell as `<br>`).

## Data

`tables` in the note file. See `format/NoteFormat.md`, "Table".

## Changes

- Before 2026-11-19 — Tables, from the start.
- 2026-11-19 — Line breaks in cells; adding a row or column and moving into it; size items apply to every selected row or column.
- 2026-11-28 — Extending a selection on from a cell's text into cells; deleting rows, columns and tables; double-click for automatic size.
- 2026-12-04 — Spec written, from the Mac app, in the specs reorganisation.
- 2026-12-04 — With reader layout, a table wider than the column is centred in the note (Mac).
- 2026-12-04 — Frozen rows stick below stuck headings, not under them.
- 2026-12-16 — `↑` and `↓` leave a cell from anywhere on its first or last line (Windows first; the Mac goes to the text's start or end before leaving).
- 2026-12-16 — Empty edges are dropped only once nobody's cursor is in them, and not when a note opens.
- 2026-12-17 — `↑` and `↓` leave a cell from anywhere on its first or last line on the Mac too.
- 2026-12-17 — Pasting more lines than there are cursors in a table puts what's left in the last cursor's cell and those below, adding rows.
