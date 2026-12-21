# Export

Saving a note as a file other apps can read: Markdown, plain text, PDF or HTML.

## Formats

- **Markdown** (`.md`, `.txt`, or an extension of the person's own): headings keep their `#`; lists become `- `, `- [ ] `, `- [x] `; numbered items `1. `, `2. `… (always numbers); quotes `> ` (`> > ` nested); `**`, `*`, `~~`, `==`; links `[title](address)` (a link to a heading in the same note `[title](#heading-name)`; to another note, its `goby://` (or older `stickler://`) address); tags `#tag`; widgets their names; rules `---`; date stamps in square brackets in the stamp format; tables as Markdown tables (`<br>` for a line break in a cell). Images are left out. Every app's export of a note is the same, byte for byte (the fixtures' `.expected.md`).
- **PDF and HTML:** the note set out as a document rather than as it looks on screen: headings, paragraphs, lists with their nesting, quotes, code blocks, tables, images, rules, sums, counts and tables of contents (as links), with formatting, highlights, inline code, links, tags, date stamps and math answers in the lines. Folded sections are printed open. Links stay clickable, and a link to a heading in the same note goes to it. A heading is never left at the foot of a page without what follows. An HTML file holds everything, images and styles included.

## Stylesheets

PDF and HTML are styled by Goby's stylesheet, then the person's own (`~/.goby/goby-pdf.css` unless [settings](settings.md) say otherwise). Goby makes it the first time it's needed, filled with a style for every part of a note and notes on how an exported note is put together, in nested CSS. The export offers to show it. Changes apply at the next export; deleting the file brings back the defaults. `@page { margin }` sets margins, and `--paper-size` on `:root` sets the paper: `auto` (Letter or A4 by region), `letter`, `legal`, `tabloid`, `a3`–`a6`, `b5`, or a size like `6in 9in`, any followed by `landscape`.

## Several notes

From [All Notes](all-notes.md), several notes export into a folder in one format, each named by its title (or id), with 1, 2, 3… added where names clash.

## Sharing

On platforms with a share sheet, a note can be shared as Markdown text.

## Changes

- 2026-11-19 — Markdown export, from a note and from the archive.
- 2026-11-28 — PDF and HTML export, with the person's stylesheet.
- 2026-12-04 — Spec written, from the Mac app, in the specs reorganisation.
- 2026-12-21 — Stickler is now Goby. See [long/2026-12-21-rename-to-goby.md](../long/2026-12-21-rename-to-goby.md).
