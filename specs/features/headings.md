# Headings

Six levels of heading, written in the text as Markdown.

- `# ` to `###### ` (one to six `#`s and a space) typed at the start of a line makes it a heading of that level, in front of existing text too, and the `#`s and space are thrown away ([formatting](formatting.md), "Markdown characters"). Seven or more `#`s are text. Typed at the start of a heading, they change its level. A `#` typed in front of a word never makes a [tag](tags.md), so `#`s typed before a line's first word wait for the space. Headings can also be set from the [text style](editing.md).
- **No marks.** A heading's text is only its words: there are no `#` marks in it to hide or step over. Backspace at a heading's start makes it body text.
- Return at the start of a heading's text moves the heading down a line, leaving an empty line above.
- List items are never headings.
- Copied, a heading gets its `#` marks written back, so it's still a heading when pasted into a Markdown editor (and pasted in Goby it's a heading anyway). Plain Copy leaves them off.
- A heading's section can be [folded](folding.md): everything up to the next heading of the same or a higher level.
- **Sticky headings.** As the note scrolls, a heading whose line reaches the top of the note sticks there for as long as any of its section (everything up to the next heading of the same or a higher level) still shows. Headings inside it stick below it, one under another, so three headings deep shows three headings at the top. When a section ends, its heading (with any stuck under it) is pushed up and out by the text after it. A heading whose section is [folded](folding.md) doesn't stick. A stuck heading is drawn on the note's color, so the text scrolling under it doesn't show through, and keeps its fold control: folding or unfolding it there scrolls the note so the heading stays where it is on screen. They can be turned off in [Settings](settings.md).
- Headings can be linked to ([heading-links](heading-links.md)), listed by a [table of contents](table-of-contents.md), and ignored by [widgets](widgets.md) that choose to.

## Data

The line's `styles` entry: `{line, style: "heading", level}`, beside the text, which holds no `#` marks. See `format/NoteFormat.md`, "Lines".

## Changes

- Before 2026-11-19 — Headings, from the start.
- 2026-12-03 — Heading marks hidden, with the caret stepping over them. Return at a heading's start moves it down a line.
- 2026-12-04 — Spec written, from the Mac app, in the specs reorganisation.
- 2026-12-04 — Six levels instead of three (`cross-platform/headings/changes`).
- 2026-12-04 — Sticky headings (`cross-platform/headings/changes-2`).
- 2026-12-05 — The `#` marks aren't kept: typing them sets the level and they're thrown away; copying writes them back.
- 2026-12-05 — Stored as a line style (formatVersion 2).
- 2026-12-12 — `#`s typed in front of a line's first word are never a tag, so they wait for the space that makes the heading.
- 2026-12-21 — Stickler is now Goby. See [long/2026-12-21-rename-to-goby.md](../long/2026-12-21-rename-to-goby.md).
