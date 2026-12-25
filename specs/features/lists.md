# Lists

Bulleted lists, and how Return works in every kind of list. [Checklists](checklists.md), [numbered lists](numbered-lists.md) and [quotes](quotes.md) build on this.

- `* ` or `- ` at the start of a line makes a bullet item, and is thrown away ([formatting](formatting.md), "Markdown characters"). It can also be set from the [text style](editing.md), for the selected lines.
- **Return** on an item starts the next item, at the same indentation, with the same marker. At the end of a line with lines nested under it, Return starts a new line at their level, with their marker.
- **Return on an empty item** ends the list: the marker goes and the line becomes body text.
- Backspace at the start of an item's text takes off a level of its indentation, with what's nested under it; once there's none, the marker; and then joins it to the line above.
- Items [indent and outdent](indentation.md), bringing their nested lines along. Plain lines nested under an item are indented from the item's text rather than its marker, and a thread line in the margin joins an item to what's nested under it.
- Copied to other apps and [exported](export.md), bullets are `- ` lines; pasting Markdown lists makes items again.

## Data

The line's `styles` entry: `{line, style: "bullet"}`, beside the text, which holds no marker. Leading tabs in the text are the indentation. See `format/NoteFormat.md`, "Lines".

## Changes

- Before 2026-11-19 — Bulleted lists, from the start.
- 2026-12-04 — Return at the end of a line with nested lines starts a line at their level. Plain lines under an item indent from its text. Spec written, from the Mac app, in the specs reorganisation.
- 2026-12-05 — A bullet is a line style, with no marker character kept in the text.
- 2026-12-05 — Stored as a line style (formatVersion 2).
- 2026-12-24 — Backspace at the start of a line takes off its indentation before its style, with what's nested under it (it was the style first).
