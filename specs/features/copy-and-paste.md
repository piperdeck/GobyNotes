# Copy and paste

What leaves a note when it's copied, and what pasting turns into.

## Copying to other apps

Copied text goes out as plain text in Markdown and as rich text (and HTML where the platform takes it):

- Each line's style is written as Markdown: headings get `#` marks, bullets `- `, checklist items `- [ ] `/`- [x] `, numbered items `1. `, quotes `> `. None of these are in the note's text ([formatting](formatting.md), "Markdown characters"); they're added on the way out.
- Bold, italic, strikethrough and highlights as `**`, `*`, `~~` and `==` (and real formatting in rich text).
- Link chips as `[title](address)`, or the bare address when the chip is all that's copied. Tags as `#tag`. Date stamps as text in the stamp format (`[2026-11-19 14:30]`). Widgets as their names (`:sum`, with an arrow when not the default direction), rules as `---`.
- Tables as Markdown tables (with their formatting and links). Images as images, and a cropped image as just the part shown, as PNG.

**Plain copy** copies the selection's text as it shows, with no Markdown characters for styles or formatting (code's backticks stay: they're part of the text).

## Pasting into a note

- Markdown becomes structure: headings, lists, checklists, numbered items, quotes, `**bold**`, `*italic*`, `~~strikethrough~~`, `==highlights==`, `[title](url)` links, rules, Markdown tables, and widget names on lines of their own (or a widget's [alias](widgets.md)).
- A web address becomes a [link chip](links.md), unless it's pasted into code or in the middle of other text. `#tag` text stays text (only typing makes a [tag](tags.md); tags copied within Goby stay tags), and stamp text in any of the formats [settings](settings.md) offer becomes a [date stamp](date-stamps.md).
- `**`, `*` and `~~` pair up as CommonMark has them, but not when both are inside words, so `2*3*4` and `src/*.js, lib/*.js` stay as they are. So do those after a `\`, in code and in web addresses.
- A paste that Markdown or its own formatting changed is two undo steps: the first undo leaves the plain text as it was copied, the second takes that back too. A paste with nothing to format, and one copied within Goby, is one. (Several lines or columns filling a table's cells from one cursor are one step too, for now.)
- Images (screenshots, images copied from a browser, image files) become images.
- Nothing is converted inside a code block.
- Pasted lines take the indentation of the line they're pasted on ([indentation](indentation.md)).
- **Plain paste** pastes the clipboard's plain text exactly as it is.
- Copying within Goby (between notes, or note and table) keeps everything: formatting, objects, image crops and settings.

## Planned

Decided 2026-12-17, not built: Copy and Paste will each offer three choices, as plain text, as Markdown and as rich text. Until then each app copies text as it does now (the Mac's has `==` for highlights and no `**` or `*`, which the rich text beside it carries; Windows' has them all).

## Changes

- Before 2026-11-19 — Markdown copy and paste, from the start.
- 2026-11-28 — Highlights and strikethrough copied and pasted as Markdown.
- 2026-12-04 — Plain Copy and Plain Paste. Spec written, from the Mac app, in the specs reorganisation.
- 2026-12-05 — Markdown characters for line styles are added on copy rather than kept in the text; Plain Copy copies the text without them.
- 2026-12-12 — Pasted `#tag` text stays text; tags copied within Stickler stay tags.
- 2026-12-17 — Pasting on the Mac is the core's, text with formatting included (specs/old/edit-api.md).
- 2026-12-17 — Planned: copying and pasting as plain text, Markdown or rich text.
- 2026-12-21 — Stickler is now Goby. See [long/2026-12-21-rename-to-goby.md](../long/2026-12-21-rename-to-goby.md).
- 2026-12-27 — Pasted `**bold**`, `*italic*` and `~~strikethrough~~` become formatting, as this spec already said, and a paste's formatting is an undo step of its own. In the core, `Input::PasteRich` has a `plain` note: what the first undo leaves (none: the text of `note`).
