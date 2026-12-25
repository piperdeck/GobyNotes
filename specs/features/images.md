# Images

Pictures in a note, kept exactly as they were added.

## Adding

- Paste an image (a screenshot, an image copied from a browser, image files), drag one in, or pick one with the platform's picker or camera.
- PNG, JPEG, GIF, HEIC, WebP, TIFF, PDF and SVG. Animated GIFs, PNGs and WebPs play. A format a platform can't show is kept, with its settings, and shown as a placeholder.
- Images sit on lines of their own, never beside text. A line's marker (a checkbox, say) is level with the top of its image.

## Size and look

- An image is shown at its own size, or narrower to fit the note. Its **maximum width** can be set by dragging its edge or corner. It can be set to **fill the note's width**, growing and shrinking with the note. With [reader layout](reader-layout.md), filling the width sets the maximum width to the line length, and an image can be wider than the column of text.
- **Alignment:** left, center or right.
- **Background:** white, light, gray, dark or black, behind transparent images.
- **Cropping:** see [image-cropping](image-cropping.md).

## Using it

- Selecting an image lets it be deleted or copied. It can be saved out exactly as it was added, in its original format, and copied.
- Images can be moved by dragging, between paragraphs ([editing](editing.md)).
- [Exported](export.md) as Markdown, images are left out; in PDF and HTML they're included.
- Images in [table cells](table-cells.md) have rules of their own.

## Data

`images` in the note file: `{location, file, maxWidth?, alignment, background?, crop?}` on a U+FFFC. The file is in `Notes/Images/`, named by the first 32 hex digits of its SHA-256, so the same image added twice, anywhere, is one file. An image no note uses is deleted later.

## Changes

- Before 2026-11-19 — Images, from the start.
- 2026-11-19 — Shift-click selects through an image; several images copied together paste whole.
- 2026-11-28 — Cropping. Images stop piling up in memory.
- 2026-12-04 — Spec written, from the Mac app, in the specs reorganisation.
- 2026-12-04 — With reader layout, images can be wider than the column, and filling the width fills the column (Mac).
- 2026-12-24 — A checkbox or other marker is level with the top of its image, not the bottom (Mac first). Images can be in checklist widgets.
