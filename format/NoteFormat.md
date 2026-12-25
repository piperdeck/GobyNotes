# Goby note format

**formatVersion 2.** This is the platform-neutral description of a Goby note file, which every Goby app reads and writes. The macOS app's model (`apps/macos/Sources/GobyKit`: `Note.swift`, `NoteImage.swift`, `LinkChip.swift`, `NoteWidget.swift`, `NumberedList.swift`, `DateStamp.swift`, `NoteTable.swift`, `TableLinks.swift`, `HeadingLinks.swift`, `SmartChecklists.swift`) is the reference implementation, and the fixtures in [`fixtures/notes/`](fixtures/notes) are the tests. Every app reads and writes note files through the Rust core (`core/src/note.rs`), which does what the Mac's model does to a file. When this document and the fixtures disagree, the fixtures win, and this document gets fixed.

Changing the format means changing this document, the fixtures, [`schema/note.schema.json`](schema/note.schema.json) and [`CHANGELOG.md`](CHANGELOG.md) **in the same commit** as the code.

## Versions

The format version is recorded here and in `CHANGELOG.md`, and from version 2 in each note file as `formatVersion`. A file without it is version 1 (see "Reading formatVersion 1"). Bump the **major** version for any change an older app can't safely ignore, and the **minor** version (1.1, 1.2, …) for additions that older apps keep, as unknown keys, and can ignore.

## Files

A note file (`<UUID>.json`, the UUID in upper case) is the form a note takes outside the library: the fixtures, export and import, paste between apps, and the apps' interfaces to the core. **The library itself keeps no note files** (since 2026-12-22): each note is its two Automerge documents ([SyncFormat.md](SyncFormat.md)), which the core keeps (`core/src/library.rs`):

```
<library>/Notes/docs/<UUID>/shared/{snapshot,incremental}/<n>     the shared document, in chunks
<library>/Notes/docs/<UUID>/personal/{snapshot,incremental}/<n>   the personal document
<library>/Notes/docs/<UUID>/device                                this device's own keys (frame, pinned, collapsedToBar), as JSON
<library>/Notes/docs/<UUID>/read                                  a cache of the note as last read, never the truth
<library>/Notes/docs/<UUID>/personal-id                           the server's personal document's ID, once synced
<library>/Notes/json-backup/<UUID>.json                           note files from before, moved here unchanged when migrated
<library>/Notes/Images/<name>                                     image files, shared between notes
```

A library with note files (`Notes/<UUID>.json`) is migrated once when the core loads it: each becomes documents, is checked to read back the same, and moves to `json-backup/`; one that fails the check is left where it is and not loaded. Each note's text, formatting and line data are as this document describes, in the documents' form.

On the Mac, `<library>` is `~/Library/Application Support/Goby`. An image's file name is the first 32 hex digits (lower case) of the SHA-256 of its bytes, then `.` and its format's usual extension (`png`, `jpeg`, `gif`, `heic`, `webp`, `tiff`, `pdf`, `svg`), so the same image pasted on two devices is one file. Images are kept exactly as they were pasted. Write every file atomically: write a temporary file in the same folder, then rename it.

## JSON

A note file is UTF-8 JSON in exactly the form Apple's `JSONEncoder` writes with `[.prettyPrinted, .sortedKeys]`, so that a note saved unchanged is byte-identical on every platform and diffs stay small:

- Keys sorted by their UTF-8 bytes, at every level.
- Two-space indentation, `"key" : value` (a space on both sides of the colon), and one element per line in arrays.
- An empty array is written as `[`, an empty line, then the indented `]`; an empty object likewise with `{` and `}`.
- `/` is escaped as `\/`. Other non-ASCII characters (U+FFFC, emoji) are written as themselves, not as `\u` escapes. `\n`, `\t`, `"` and `\\` are escaped as usual.
- Numbers: whole numbers without a decimal point (`14`, not `14.0`); others in their shortest round-trip form (`80.5`, `0.25`).
- Dates: ISO 8601 in UTC with no fractional seconds, `2026-11-22T16:49:16Z`.
- No newline at the end of the file.
- Lists in text order: `bold`, `italic`, `strikethrough` and `highlights` sorted by `location`, with no two ranges overlapping or touching (two touching highlights only when their colors differ), every list of objects (`links` … `checklist`, `tags`) sorted by `location`, and `styles`, `anchors` and `collapsed` sorted by line. That's how a note comes back from sync, which doesn't keep order (see `format/SyncFormat.md`). Apps read lists in any order.

## Note keys

| Key | Type | When written | Meaning |
| --- | --- | --- | --- |
| `id` | string | always | UUID, upper case |
| `formatVersion` | number | always | `2` |
| `text` | string | always | What the note shows (see "Text") |
| `bold`, `italic` | `[[location, length], …]` | always, even when empty | UTF-16 ranges of `text` |
| `strikethrough` | `[[location, length], …]` | when not empty | |
| `highlights` | `[[location, length, "color"], …]` | when not empty | Colors: `yellow green blue pink purple`. A missing color is `yellow` |
| `links` | `[Link]` | when not empty | Link chips |
| `images` | `[Image]` | when not empty | |
| `widgets` | `[Widget]` | when not empty | |
| `tables` | `[Table]` | when not empty | |
| `stamps` | `[Stamp]` | when not empty | Date stamps |
| `tags` | `[Tag]` | always, even when empty | Tags. A file without it was written before tags were objects (see "Reading files without `tags`") |
| `styles` | `[LineStyle]` | when not empty | Each styled line's text style (see "Lines") |
| `collapsed` | `[line, …]` | when not empty | Folded lines |
| `anchors` | `[{line, id}]` | when not empty | Lines (headings) that links point to: `id` is used in `goby://note/<UUID>#<id>` |
| `checklist` | `[ChecklistMark]` | when not empty | Old: smart checklists' Done sections, from before checklist widgets (see below) |
| `fontSize` | number | always | Points. The default is 14 |
| `frame` | `[[x, y], [width, height]]` | when set | The Mac's window frame, in screen coordinates. Apps without windows keep it as it is |
| `pinned` | bool | always | Floats above other apps' windows |
| `collapsedToBar` | bool | when true | The Mac shows only a strip along the top |
| `color` | string | always | `yellow coral peach mint sage fog storm dusk blossom clay chalk`. Unknown: `yellow` |
| `font` | string | always | `sans serif mono`. Unknown: `sans` |
| `customTitle` | string | when not empty | A title set by hand; otherwise the first line is the title |
| `createdAt`, `modifiedAt` | date | always | |
| `archivedAt` | date | when archived | |
| `trashedAt` | date | when in the trash | Deleted for good 30 days later |
| `closed` | `true` | when active with no window | An active note listed in All Notes but not on screen |
| `starred` | `true` | when starred | Only active notes are starred; the flag is dropped on loading an archived or trashed note |
| `smartChecklists` | bool | when set | Old: smart checklists on or off for this note. Read by nothing; dropped when a note's Done sections are converted |

Old keys, read but never written: `floating` is the old name for `pinned`, read when `pinned` is missing.

A note is in one of four states: in a window (no `archivedAt`, `trashedAt` or `closed`), active without a window (`closed`), archived (`archivedAt`) or trashed (`trashedAt`, which wins over `archivedAt`).

### Objects in the text

Links, images, widgets, tables, stamps and tags, and smart checklists' Done headers and copies, each sit on a single U+FFFC character in `text`, at their `location`: its UTF-16 offset. Offsets are UTF-16 code units throughout the format (an emoji outside the Basic Multilingual Plane counts as 2). An object whose `location` doesn't land on a U+FFFC is ignored when the note is displayed.

**Link**: `{location, url, title, icon?}`. `icon` is base64 PNG data. A link to a note is `goby://note/<UUID>`, and to a heading in it `goby://note/<UUID>#<anchor id>`. Links written before the rename to Goby use `stickler://` instead: apps read them the same way, forever, and leave them as they are.

**Image**: `{location, file, maxWidth?, alignment, background?, crop?}`. `file` is a name in `Images/`. `maxWidth` is points (missing: the width of the note). `alignment` is `left center right` (missing: `left`). `background` is `white light gray dark black`. `crop` is `{x, y, width, height}` as fractions of the image, with the origin at the **top left**; it's clipped to the unit square, and an empty one is dropped. An image sits on a line of its own.

**Tag**: `{location, name}`. `name` is the tag without its `#`: letters, digits, `_` and `-`, with at least one letter. Tags are compared ignoring case. A tag is only ever this object: `#word` in `text` is text (`specs/features/tags.md`).

**Stamp**: `{location, kind, date}`. `kind` is `now` (a date and time) or `today` (a date; `date` still holds the time it was made).

**Widget**: `{location, kind, direction, count?, sum?, math?, paste?, numlist?}`.

- `kind`: `sum count math end hr paste toc checklist`. `wc` is read as `count`. (`numlist` was a numbered item in formatVersion 1; in 2 it's a line style.) Any other kind is kept as it is (see "Unknown data").
- `direction`: `down up both left right`. Every widget has one; it only means something for `sum`, `count`, `math` and `paste` (default `both`, except `paste`: `down`). `left` and `right` are only for a `paste` in a table cell.
- `count`: `{mode, whitespace, punctuation, blankLines, pattern, ignoreCase, ignoreHeadings, ignoreCode, ignoreCollapsed, ignoreTables, ignoreChecklistWidgets}`, all written. `mode` is `words characters lines sentences regex`. Defaults: `words`, `true`, `true`, `false`, `""`, `false`, and the five `ignore…` keys `false`. Old files have `characters: true` instead of `mode`.
- `sum`: `{endOfLine, ignoreTables, ignoreCode, ignoreQuotes, ignoreHeadings, ignoreCollapsed, ignoreChecklistWidgets}`. Defaults: `false true true true false false false`. (`ignoreChecklistWidgets` leaves out checklist widgets, never lines of the note styled as checklist items.) Missing keys take their defaults.
- `math`: `{fractions, improper, ignoreHeadings}`. Defaults: `false false true`.
- `paste`: `{overwrite, backAndForth?, crossed?}`. `backAndForth` (1–99) is the cells to write across a row before going back to the starting column a row down (only in a table cell; implies `overwrite`). `crossed` is how many cells it has written in this row so far.
- `numlist` (formatVersion 1; in 2, a `numbered` line style's keys): `{start, format?}`. `start` is `auto resume restart`. `format` is `{style, punctuation, background, backgroundColor?}`: `style` is `numbers upperRoman lowerRoman upperLetters lowerLetters`, `punctuation` is `period parenthesis parentheses dash none circle square`, `background` a bool, `backgroundColor` an index into the app's widget colors (missing: grey). Missing `format`: the app's setting for the item's indentation.

**Checklist widgets**: a widget of kind `checklist` has `content`, the checklist's text in the form a note's is: `{text, styles, bold?, italic?, strikethrough?, highlights?, links?, images?, tags?, stamps?}`, each as in a note and counted in the content's own `text`, and each list but `text` written only when it holds something.

- Every line with no indentation is a `checklist` line. Lines nested under one are `checklist`, `bullet` or body text. An image is on a line of its own, as in a note. There are no headings, quotes, code blocks, tables or widgets. A reader shows whatever it finds, since two people editing at once can leave a line otherwise.
- **Done isn't stored.** A line is in Done when it, or a line it's nested under, is a checklist item, and every checklist item in that one's subtree is checked. The rest are in the list. The order is the text's.
- The widget's own line is in the note's `collapsed` while its Done is folded.
- `doneSection` (beside `content`; missing: `true`) is `false` for a widget with no Done section: nothing is in Done, and checked items stay in the list.
- Keys an app doesn't know in `content` are kept.

**Table**: `{location, cells, formatting?, styles?, images?, links?, widgets?, stamps?, columnWidths?, rowHeights?, frozenRows?, frozenColumns?}`.

- `cells` is a rectangular `[[String]]`, row by row, with at least one cell. A cell's text can hold U+FFFC objects, and line breaks.
- `formatting` (written only when some cell has some) is a grid the same shape as `cells`, of objects `{"<kind>": [[location, length], …]}` with ranges in the cell's text. Kinds: `bold`, `italic`, `strikethrough`, `highlight-<color>`. Kinds an app doesn't know are kept.
- `styles` (written only when some cell has one) is a grid the same shape as `cells`, of each cell's text style as a LineStyle (below) without `line`, and `{}` for body text: `{"style": "checklist", "checked": true}`. A cell's text is one line, so it has one style: `heading`, `checklist` or `quote`. A `style` an app doesn't know is kept, and the cell shown as body text. A heading in a cell is in no table of contents and has nothing under it. An app from before this keeps the grid as it was, so one that isn't the cells' shape is read as far as it goes.
- `images`, `links`, `widgets` and `stamps` are flat lists of the object with its cell's `row` and `column` added: `{"row": 1, "column": 0, "location": 4, "url": …}`. A table image has no `location` or size (it fills its cell): `{row, column, file, background?, crop?}`. Only `paste` widgets go in cells. Objects in cells that don't exist are dropped.
- `columnWidths` and `rowHeights` are arrays of points or `null` (no limit), written only when one isn't `null`.
- `frozenRows` and `frozenColumns` (0–3) are written only when above 0.

**ChecklistMark**: `{location, kind, id?, text?}`. `kind` is `done` (a Done section's header: a U+FFFC on a line of its own) or `copy` (a U+FFFC standing in for an item's text, with that item's `id` and its `text` as last seen). An item with a copy is its line's `styles` entry with that `id`.

ChecklistMarks are from before checklist widgets, and are only read, to convert them: a library makes each checklist with a Done section a checklist widget, once, when it loads the note or the note arrives (never for someone who can only view it). The widget takes the Done header's place, every item goes in its list with its check (one from Done after those that weren't, or back under the item its copy stood for), and the copies and `id`s go. A checklist holding something a widget can't becomes ordinary lines. A checklist with no Done section stays as it is.

## Text

`text` is what the note shows, with lines separated by `\n`. A U+2028 (⇧⏎) breaks a line without ending it, so it stays one item, heading or quote. Markdown characters for line styles aren't in it: no `# ` marks, list markers or quote marks (`specs/features/formatting.md`, "Markdown characters"). Code is the exception: its backticks and fences are text.

- A line can start with any number of tabs: its indent level.
- A line that is ```` ``` ```` (after any indent), optionally followed by a language name, opens a fenced code block, and the next such line closes it. A fence with no closing partner is plain text. Lines in a block, fences included, have no style.
- Inline code is a run of backticks closed by the next run of exactly the same length. A run with no partner is literal.
- Tags are objects (see "Objects in the text"), so `#word` text is text. In a file without `tags`, `#tag` text is read as tags (see "Reading files without `tags`").
- Consecutive quote lines make one quote. A quote line indented deeper than the shallowest line of its quote is quoted inside it.
- Folded lines (`collapsed`) hide what's nested under them: deeper-indented lines, or for a heading, everything up to the next heading of the same or a higher level.

## Lines

A **line** is a paragraph of `text`: what's between two `\n`s, counted from 0. A text ending in `\n` has an empty last line, and an empty text has one empty line. Everything about a whole line is counted in lines, not characters: `styles`, `collapsed` and `anchors`. A line number past the last line is ignored.

**LineStyle**: `{line, style, …}`, at most one per line, for each line that isn't body text:

| `style` | Other keys | Shown as |
| --- | --- | --- |
| `heading` | `level`: 1–6 | A heading |
| `bullet` | | A bullet item |
| `checklist` | `checked`: bool; `id` (old): a smart checklist item's id, when it has a copy in a Done section | A checklist item |
| `quote` | | A quote line |
| `numbered` | `start` and `format`, as a `numlist` widget's options (below), both optional | A numbered item |

A `style` an app doesn't know is kept exactly, and its line shown as body text. A line in a code block has no style.

## Reading formatVersion 1

A file without `formatVersion` is version 1, read and saved as version 2:

- Its `text` held each line's style. Each line could start with tabs, then one marker: `• ` (bullet), `[ ] ` (unchecked), `[x] ` or `[X] ` (checked), `> ` (quote) or U+FFFC U+2002 (a numbered item, whose `numlist` widget is the U+FFFC). A line without a marker whose text then started with one to six `#`s and a space was a heading of that level. Lines in fenced code blocks had none of these.
- Each marker or heading's marks come out of the text, and the line gets a `styles` entry. A numbered item's widget becomes its entry: the widget's `numlist` options, and any keys of the widget or its options an app doesn't know, are keys of the entry.
- Every offset after a removed marker moves back with the text. A range or object that started inside a marker starts where the marker was.
- `collapsed` and `anchors` were UTF-16 offsets of a paragraph's start; they become its line. A ChecklistMark of kind `item` (at its paragraph's start) becomes its line's entry's `id`, its unknown keys keys of the entry.

The fixtures `v1-*.json` with their `.saved.json` test this.

## Reading files without `tags`

Before tags were objects, `#tag` text was a tag: `#` then letters, digits, `_` and `-`, with at least one letter, at the start of a line's text (after its tabs) or after whitespace or one of `( [ { " ' “ ‘ «`, or straight after another tag (`#one#two`). Nothing in code was a tag. A file without `tags` (any formatVersion 1 file, and version 2 files written before 2026-12-12) is read that way, once: each such tag's `#` becomes a U+FFFC with a `Tag` object, and its name leaves the text, with every offset after it moving back to match (a line-counted key doesn't move: no line breaks are removed). Saved, the note has `tags`, and its `#word` text is text from then on.

`text.json`'s tags and the `v1-*.json` fixtures test this.

## Markdown export

Each fixture's `.expected.md` is its Markdown export, generated by the Mac. The conformance tests write stamps in UTC, in the default ISO format (`[2026-11-22]`, `[2026-11-23 09:05]`). Images are left out; tags are written as `#name`; widgets are written as their names (`:sum`, with an arrow when not the default direction, and `---` for a rule); tables as Markdown tables; links as `[title](url)`, with links to a heading in the same note as `[title](#heading-slug)`.

## Unknown data

An app keeps every key it doesn't know, with its value exactly as it was, and writes it back when it saves the object, even after the note is edited. This applies to every object in a note file: the note itself, links, images and their crops, widgets and their option objects (`count`, `sum`, `math`, `paste`, `numlist` and a numbered list's `format`), tables, table images, links, widgets and stamps in cells (where a cell object's `row` and `column` are its cell, not unknown keys), date stamps, tags, line styles, anchors and checklist marks. Unknown keys are how a minor format version adds things.

A widget whose `kind` an app doesn't know is kept too: everything but its `location` is written back exactly as it was read, it shows as a plain chip reading "Unknown Widget: <kind>", other widgets see past it, and it can be deleted like any other. In Markdown it's written as `:<kind>`. Its kind can't be typed.

The fixtures `unknown.json` and `unknown-widget.json` cover all of this.

One thing isn't kept: a highlight color an app doesn't know shows as yellow, and becomes `yellow` when the note is saved.
