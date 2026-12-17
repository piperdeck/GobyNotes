# Table cells

What a [table](tables.md)'s cell can hold: text with formatting, link chips, an image, date stamps, and a `:paste` widget.

## Text

- A cell can hold several lines: a line break (Shift-Return) breaks the line.
- **Formatting:** bold, italic, strikethrough, highlights and inline code, as in the note's text ([formatting](formatting.md), [highlights](highlights.md), [code](code.md)): on the selected text, or what's typed next, each its own undo step. With several cells, rows or columns selected, formatting applies to all their text, and Code makes each cell's whole text code. Clear Formatting works the same way. The caret shows what's coming, as in the note.
- Copying keeps formatting: into another cell, a table, a note, or another app (as rich text, or Markdown with `**`, `*`, `==`). Formatted text from a note keeps its formatting in a cell.

## Text styles

Decided 2026-12-16, and built on Windows and the Mac with the core's edit API ([initiatives/edit-api.md](../initiatives/edit-api.md)). Android keeps a cell's style and shows it as body text until it moves onto it.

- A cell's text is always one line (its line breaks don't end it), and that line can have a text style: Body, Heading 1–6, Checklist or Quote. Other styles (bullets, numbered items, code blocks) aren't available in a cell.
- **Headings in a cell** look like headings, but they're nothing more: they aren't in any [table of contents](table-of-contents.md), and no text counts as being under them (they don't fold, and nothing below is in their section). The table as a whole is in the section of the nearest heading above it, as it is now.
- **Typing triggers** work at the start of a cell's text for its styles: `# ` to `###### `, `-[` or `- [`, and `> ` ([editing](editing.md)). Others (`- `, `* `, `1. `) stay as typed.
- **A checklist item in a cell** just ticks when checked, with or without [smart checklists](smart-checklists.md): a cell has no group or Done section.
- **Widgets that ignore headings** ([widgets](widgets.md)) skip a heading cell's text too.
- **As Markdown** (exported or copied), a checklist cell is `[ ] text` or `[x] text`, a heading cell `**text**`, and a quote cell plain text. `[ ] ` or `[x] ` at the start of text pasted into a cell makes it a checklist item again.

## Typing

Brackets and quotes [close themselves](auto-pairing.md) in a cell, smart quotes work, and text pasted into one is read as it is in the note ([copy and paste](copy-and-paste.md)). Everything done in a cell until it's left is one undo step, but for formatting, styles, pasting and the like, which are steps of their own.

## Link chips

As in the note's text ([links](links.md)): pasting an address or `[title](url)`, or the Insert Link command. Clicking a chip opens it; clicking beside it edits the cell's text. Copied out of a cell, a chip is `[title](address)`, or its address alone.

## Images

- A cell can hold an image instead of text: paste one into it (several go down the column, one to a cell, adding rows). Typing in the cell replaces the image; deleting takes it out.
- An image fills its cell edge to edge, and has no size of its own: a column with an image is as wide as its maximum, which is what makes the image bigger or smaller. The row is as tall as the image needs, up to the row's maximum.
- Cropping, background, copying, saving, deleting and removing the crop work as in the note ([image-cropping](image-cropping.md)). An image copied from a note keeps its crop and background.
- Several image cells copy (or drag out) like several images: other apps get each image; a note gets them a line each; another table gets them back as cells, in the same places.
- [Exported](export.md) or copied as text, an image's cell is empty.

## Date stamps

`:now` and `:today` work in a cell as in the note ([date-stamps](date-stamps.md)). Stamp text pasted into a cell becomes a stamp.

## `:paste`

A `:paste` typed in an otherwise empty cell collects copies into cells: see [paste-widget](paste-widget.md). It's the only widget a cell can hold.

## Data

The table's `formatting`, `styles`, `images`, `links`, `stamps` and `widgets`, each object with its cell's `row` and `column`. See `format/NoteFormat.md`, "Table".

## Changes

- 2026-11-28 — Formatting, images and link chips in cells; GIFs play in cells.
- 2026-12-03 — Date stamps and `:paste` in cells.
- 2026-12-04 — Spec written, from the Mac app, in the specs reorganisation.
- 2026-12-16 — Planned: a cell's single line can be Body, a heading, a checklist item or a quote.
- 2026-12-16 — Text styles in cells, on Windows first, saved in the table's `styles`.
- 2026-12-17 — Text styles in cells on the Mac. Typing in a cell there follows the note's rules (brackets and quotes that close themselves, triggers), and bold and the like take the place of inline code.
