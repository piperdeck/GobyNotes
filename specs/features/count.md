# Count

`:count` counts what it can see ([widgets](widgets.md) says what it sees). `:wc` is its old name, and still works.

- **Modes:** words (the default), characters (with or without spaces, and with or without punctuation), lines (with or without blank ones), sentences, or matches of a regular expression (optionally case-insensitive, with a link to a syntax cheat sheet). A bad expression shows `?`.
- Any mode can ignore headings, code, folded sections or tables (all off to begin with).
- It reads tables' cells too, each line of a cell a line of its own.
- Widgets, images, links, indentation, list markers, heading marks and line breaks never count.
- The chip reads like a sum's: Count, what it counts, then the number.

## Data

A `count` widget with a `count` options object (old files have `characters: true` instead of `mode`). See `format/NoteFormat.md`.

## Changes

- Before 2026-11-19 — `:wc`, from the start.
- 2026-11-19 — Options to count words or characters, with or without spaces and widgets.
- 2026-12-03 — `:wc` became `:count`, with lines, sentences and regular expressions, ignore options, tables read, and widgets, images and links never counted.
- 2026-12-04 — Spec written, from the Mac app, in the specs reorganisation.
- 2026-12-25 — Ignore Checklist Widgets, off by default. It skips [checklist widgets](checklist-widget.md) only, not checklist lines.
