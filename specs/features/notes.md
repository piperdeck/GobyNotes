# Notes

A note is a sticky note: a page of rich text in a color of its own. Everything else in Goby lives in notes.

## What a note has

- **Text**, which holds its structure: paragraphs, indentation, list markers, headings, quotes and code are all written in the text itself, and inline objects (link chips, images, widgets, tables, date stamps) each take one character of it. See `format/NoteFormat.md`, "Text".
- **Formatting** on ranges of the text: [bold, italic, strikethrough](formatting.md) and [highlights](highlights.md).
- **A color**, one of eleven: yellow, coral, peach, mint, sage, fog, storm, dusk, blossom, clay and chalk. Each app maps the names to colors that suit its platform, in light and dark mode.
- **A font**: sans, serif or mono. Which typeface each one is depends on the platform and its [settings](settings.md).
- **A text size**, in points, for the whole note (14 to begin with). It can be made bigger or smaller, and reset to the default for new notes.
- **A title**, optional. A note without one is known by its first line: a heading on its first line, or its first line of text (a line of nothing but [tags](tags.md) is skipped).
- **Dates**: when it was made, and when it was last changed.
- Where it is in its life ([note-states](note-states.md)), and whether it's starred ([all-notes](all-notes.md)), [pinned](pinning.md) or [collapsed](collapsed-notes.md).

## Making and keeping notes

- A new note starts empty, in the default color, font and text size for new notes, and opens straight away, ready to type in.
- **There's no saving.** A note is saved a moment after typing stops, when the person leaves it, and when the app quits or goes to the background. Where there's a save command, it saves pending edits at once and says that notes save themselves.
- A new note left empty when it's closed is discarded.
- Notes that were open come back where they were when the app starts again.
- Each note is one file (`<library>/Notes/<UUID>.json`), and images are files beside them, named by a hash of their contents. An image no note uses any more is deleted later (with sync, only once it's safe: see [sync](sync.md)).

## Changes

- Before 2026-11-19 — Notes, colors, fonts, text size, titles and saving were in Stickler from the start, before the changelog.
- 2026-11-19 — The save command says notes save themselves, and saves pending edits at once.
- 2026-11-28 — A line of nothing but tags is no longer a note's title.
- 2026-12-04 — Spec written, from the Mac app, in the specs reorganisation.
- 2026-12-21 — Stickler is now Goby. See [long/2026-12-21-rename-to-goby.md](../long/2026-12-21-rename-to-goby.md).
