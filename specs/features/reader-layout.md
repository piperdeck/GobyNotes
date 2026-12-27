# Reader layout

In a wide note, lines stop at a comfortable length instead of running across the whole window. Desktop platforms only (the Mac and Windows): on a phone, a note is never wider than a line should be.

- **The column.** Lines are at most the **maximum line length** long (a [setting](settings.md), 680 points to start with). In a note narrower than that, lines fill the note as usual. In a wider one, the text keeps to a column that long in the middle of the note, with the rest of the width as margins either side.
- **[Tables](tables.md)** ignore the line length. A table no wider than the column starts at the text's left edge, with the text; a wider one is centred in the note (and still scrolls sideways when wider than the note).
- **[Images](images.md)** ignore it too. A left-aligned image no wider than the column sits at the column's left edge, a right-aligned one at its right edge, and a centred one in the middle; an image wider than the column is centred in the note, whatever its alignment. A pasted or dropped image starts at its own width, but no wider than the column. An image set to fill the width fills the column, and **filling the width** (double-clicking an image, or its menu) sets its maximum width to the line length rather than the note's width.
- **Contents in the margin.** Once the left margin has room for it, it lists the note's [headings](headings.md), indented by level, top-level ones bold. Choosing one goes to the heading, as a [heading link](heading-links.md) does. The heading the middle of the note is under (the last one starting above it) is faintly marked, following the note as it scrolls. The list sits at the top of the note, and doesn't scroll with the text; it's as tall as its headings, and scrolls by itself when they reach the bottom of the note. A note with no headings shows nothing there. It can be turned off for every note in [Settings](settings.md), or hidden in one note (from the note's menu; remembered on that device, not synced).
- Reader layout can be turned off in [Settings](settings.md); lines then always fill the note.

## Data

Nothing in the note. The settings (reader layout, the line length, showing the table of contents) and which notes hide their table of contents are per-device, not synced, since they're about the screen.

## Changes

- 2026-12-04 — Reader layout, on the Mac (`macos/reader-layout/changes`).
- 2026-12-26 — On Windows (`windows/various/changes-2`).
