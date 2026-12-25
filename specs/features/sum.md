# Sum

`:sum` adds up every number it can see ([widgets](widgets.md) says what it sees).

- **Numbers:** decimals, a minus sign and thousands commas (`-1,200.50`). Numbers inside words (`H2O`, `v2`) don't count.
- **Options:**
  - **Everything** (every number in a line; the default) or **End of line** (only a number that ends its line).
  - Ignore numbers in tables, in backticks (inline code and code blocks), in quotation marks (these three on to begin with), in headings, or in folded sections (off to begin with).
  - Up & Down, Up or Down.
- A [math](math.md) answer is a number at the end of its line like any other: End of line counts just the answer, Everything the answer and the line's other numbers.
- **Highlighting:** while the pointer is on a sum, the numbers it adds up are highlighted in the accent color, in tables too.
- The chip shows the total.

## Data

A `sum` widget with a `sum` options object. See `format/NoteFormat.md`.

## Changes

- Before 2026-11-19 — `:sum`, from the start.
- 2026-11-28 — Options for Everything or End of line, and ignoring tables, backticks and quotes; highlighting the numbers added up; math answers count.
- 2026-12-03 — Up & Down by default; ignoring headings and folded sections.
- 2026-12-04 — Spec written, from the Mac app, in the specs reorganisation.
- 2026-12-25 — Ignore Checklist Widgets, off by default. It skips [checklist widgets](checklist-widget.md) only, not checklist lines.
