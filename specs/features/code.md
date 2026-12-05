# Code

Inline code and code blocks.

## Inline code

- Typing a backtick around text makes it inline code, as does typing a backtick with text selected, or the Code command (which works at every selection).
- A run of backticks is closed by the next run of exactly the same length; a run with no partner is literal text.
- Inline code is drawn in the code font on a tinted, rounded background.
- Inline code can be in a line of any text style (heading, list item, quote…), but is never bold, italic, struck through or highlighted ([formatting](formatting.md), "Formatting and text styles").
- Unlike every other kind of formatting, its backticks are shown, as part of the text.

## Code blocks

- ```` ``` ```` on its own line and Return makes a code block, as does selecting whole lines and typing a backtick, or the [text style](editing.md). A code block is a text style, not formatting: the Code command isn't on in one, and every formatting command is unavailable there.
- Inside a block nothing is parsed: no markers, headings, quotes, tags, widgets or links. Lines made into a block lose their list markers and heading marks first, since a line has one text style.
- **Syntax coloring:** a language named after the opening fence (```` ```swift ````, ```` ```py ````) colors the code by it.
- **Line numbers**, if turned on in [settings](settings.md), starting again in each block.
- Tab stops are four spaces of the code font, and leading tabs are in the code font.

## Data

Plain text: backticks and fences. See `format/NoteFormat.md`, "Text".

## Changes

- Before 2026-11-19 — Inline code and code blocks, from the start.
- 2026-11-20 — Inline code at a line's start or on the last line draws its background whole.
- 2026-11-28 — Syntax coloring in 51 languages; line numbers.
- 2026-12-03 — Code at every selection with several cursors.
- 2026-12-04 — A code block is a text style: Code isn't on in one, and formatting is unavailable there. Spec written, from the Mac app, in the specs reorganisation.
- 2026-12-05 — Inline code works in every text style; lines made into a code block lose their markers and heading marks.
