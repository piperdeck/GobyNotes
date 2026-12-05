# Quotes

Quoted text, with a bar in the margin, that can nest.

- `> ` at the start of a line makes it a quote line (and is thrown away: [formatting](formatting.md), "Markdown characters"), as does the [text style](editing.md) for the selected lines. `> ` typed at the start of a list item makes it a quote line too.
- Quote lines one after another make one quote, drawn with a bar in the margin and slightly quieter text.
- **Nesting:** a quote line indented further than the start of its quote is a quote within it, with a bar of its own beside the outer one. Indenting nests a quote inside the one above it.
- **Return** carries the quote on to the next line. Return on an empty quote line under text keeps the quote going, with a blank line in it; Return on a second empty quote line ends the quote, turning both lines back into body text (a nested quote steps out a level).
- Quotes hold text rather than lists: `- ` typed in one stays as it is.
- In code, `> ` is just text.
- Copied to other apps and [exported](export.md), quotes are Markdown (`> `, and `> > ` for a quote within a quote); pasting Markdown quotes makes quote lines again.

## Data

Today: plain text, `> ` at the start of a paragraph, after its tabs. See `format/NoteFormat.md`, "Text". Moving out of the text: [initiatives/markdown-characters.md](../initiatives/markdown-characters.md).

## Changes

- 2026-11-20 — Quotes, nesting by indentation, copied and pasted as Markdown.
- 2026-12-04 — An empty quote line keeps the quote going; a second one ends it. Spec written, from the Mac app, in the specs reorganisation.
- 2026-12-05 — `> ` isn't kept: typing it makes a quote line and it's thrown away.
