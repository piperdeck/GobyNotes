# Links

Web links, shown as chips with the page's icon and title.

- **Making one:** paste a web address, or a Markdown link `[title](https://…)`, or use the Insert Link command, which starts from the address on the clipboard and uses any selected text as the title. Works in [table cells](table-cells.md) too.
- Goby looks up the page's title (`og:title`, else `<title>`) and icon (`apple-touch-icon`, else the page's `icon` links, else `/favicon.ico`), and keeps the icon as a small PNG. A chip with no title shows the site's name.
- Addresses pasted into code, or in the middle of other text, stay as text.
- **Opening:** clicking (tapping) the chip opens the address.
- **Editing:** the chip's title, address and icon can be changed; keeping or discarding the changes is explicit.
- A chip is a single object: it can't be edited as text, only deleted whole.
- Copied to other apps, a chip is its address, or `[title](address)` along with the text around it. Search in [All Notes](all-notes.md) matches link titles and addresses.
- Links can also go to notes and headings: see [heading-links](heading-links.md).

## Data

`links` in the note file: `{location, url, title, icon?}`, on a U+FFFC. In tables, the table's `links`, with `row` and `column`.

## Changes

- Before 2026-11-19 — Link chips, from the start.
- 2026-11-28 — Link chips in table cells; a link pasted into a cell becomes a chip.
- 2026-12-04 — Spec written, from the Mac app, in the specs reorganisation.
- 2026-12-21 — Stickler is now Goby. See [long/2026-12-21-rename-to-goby.md](../long/2026-12-21-rename-to-goby.md).
