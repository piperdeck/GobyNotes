# Formatting

Bold, italic and strikethrough on ranges of text, and clearing them. [Highlights](highlights.md) and [inline code](code.md) have their own specs, but follow the rules here. This spec also sets out how formatting and text styles differ, which every platform follows.

## Formatting and text styles

Goby marks up text in two ways, and every platform keeps them apart.

**Formatting** applies to a span of text within a line:

- Bold
- Italic
- Strikethrough
- Highlight ([highlights](highlights.md))
- Inline code ([code](code.md))*

Formatting can start and end anywhere in a line, and never carries over to the next line. Bold, italic, strikethrough and highlight mix freely: a span can have any combination of them.

**Text styles** apply to whole lines, one or more at a time:

- Body
- Heading 1 to Heading 6 ([headings](headings.md))
- Bullet ([lists](lists.md))
- Numbered list ([numbered-lists](numbered-lists.md))
- Checklist ([checklists](checklists.md))
- Quote ([quotes](quotes.md))
- Code block ([code](code.md))*

A line has exactly one text style. Text styles don't combine: giving a line a new style replaces its old one, so a heading made a bullet stops being a heading (its `#` marks go, rather than showing as text), and a list item made a heading loses its marker. A line's indentation isn't a style, and stays. Every text style except the code block can hold any formatting.

**\*Code is the exception on both sides.**

- **Inline code** can sit in a line of any text style (a heading, a list item, a quote), but it can't mix with any other formatting: code is never bold, italic, struck through or highlighted.
- **A code block** can't hold any formatting at all, inline code included: backticks in a block are just text, and the formatting commands are unavailable there. Inside it nothing is parsed, so it holds no other text style either.
- **The backticks show.** Every other kind of formatting and text style is marked up without extra characters on screen (heading marks, list markers and quote marks are hidden or drawn as bullets, boxes, numbers and bars). Code alone shows the backticks and fences that make it, as part of the note's visible text.

### Markdown characters

Markdown is a quick way to set text styles and formatting, not a way of storing them. Typed at the start of a line, `# ` to `###### ` make a heading, `> ` a quote, `- ` or `* ` a bullet, `-[` or `- [` a checklist item, and `1. ` (or another first label) a numbered item: the line takes the style and the characters are thrown away. Pasted Markdown is read the same way. Undo straight after puts the typed characters back as text, which is how a line can start with a literal `# `.

So a note's text holds only what's shown. A line's style and a span's formatting are stored beside the text, never as characters in it, and no app shows, hides or steps the caret over marks. Code is the exception again: its backticks and fences are typed, kept and shown as text.

Markdown characters come back when text leaves Goby: copying to other apps writes each line's style and each span's formatting as Markdown ([copy-and-paste](copy-and-paste.md)), as does [export](export.md). **Plain Copy** doesn't: it copies the text as it shows, without them.

The note format keeps styles beside the text (`format/NoteFormat.md`, "Lines"). The editors don't yet: in both apps the text being edited still holds the characters, so typing them doesn't throw them away yet ([old/markdown-characters.md](../old/markdown-characters.md)).

Where the rules on this page talk about "formatting", they mean bold, italic, strikethrough and highlight; inline code follows its own rules above.

## Behaviour

- **Bold, italic, strikethrough** apply to the selection, or, with no selection, to what's typed next. Applied to several selections ([multi-cursor](multi-cursor.md)), they apply to all of them.
- **Carrying on:** typing straight after formatted text carries the formatting on. A new line starts without it: formatting stays on its line.
- **The caret shows what's coming:** it's thicker for bold, leans for italic, and has a small ~ across its middle for strikethrough.
- **Struck-through text** is drawn a little fainter than quoted text (a checked item stays as faint as the rest of the item). Strikethrough leaves list markers and heading marks alone.
- **Clear Formatting** takes bold, italic, strikethrough and highlighting off the selection, off what's typed next, or off all the text of selected table cells. Code, headings, lists, quotes and links stay.
- **Code is never formatted.** Turning text into code removes its formatting (so it doesn't come back when the backticks go), and turning formatting on takes code off: inline code in the selection loses its backticks, and a caret in inline code steps out of it (before it from its start, past it from anywhere else). In a code block, formatting isn't available at all.
- Formatting works the same in [table cells](table-cells.md).
- Copied to other apps: `**bold**`, `*italic*`, `~~strikethrough~~` in plain text, and real formatting in rich text. Pasting those Markdown forms formats the text ([copy-and-paste](copy-and-paste.md)).

## Data

`bold`, `italic` and `strikethrough` in the note file: sorted, non-overlapping UTF-16 ranges. In table cells, `formatting`. See `format/NoteFormat.md`.

## Changes

- Before 2026-11-19 — Bold and italic, from the start.
- 2026-11-28 — Strikethrough, with its ~ caret. Clear Formatting. Code never keeps formatting, and turning formatting on turns code off.
- 2026-12-03 — Formatting applies at every selection with several cursors.
- 2026-12-04 — A code block is a text style: formatting is unavailable in one. Spec written, from the Mac app, in the specs reorganisation.
- 2026-12-05 — Formatting and text styles set out as two kinds of markup: formatting on spans within a line, mixing freely; one text style per line, replacing the old one when changed; code the exception on both sides, with its backticks showing.
- 2026-12-05 — Markdown characters set styles and formatting but aren't kept in the text (except code's backticks); copying writes them back, Plain Copy doesn't. Format change in progress: [old/markdown-characters.md](../old/markdown-characters.md).
- 2026-12-05 — The note format keeps line styles beside the text (formatVersion 2); the editors are still to follow.
- 2026-12-21 — Stickler is now Goby. See [long/2026-12-21-rename-to-goby.md](../long/2026-12-21-rename-to-goby.md).
