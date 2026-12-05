# Initiative: Markdown characters out of the text

**Goal:** a note's text holds only what's shown. Line styles (headings, quotes, bullets, checklist items, numbered items) are stored beside the text rather than as characters in it, as [features/formatting.md](../features/formatting.md), "Markdown characters", describes. Code's backticks and fences stay in the text.

**Started:** 2026-12-05, `cross-platform/formatting/changes`.

## Where things are now

`format/NoteFormat.md` (formatVersion 1) makes `text` the source of truth for structure: each paragraph can start with tabs, then a marker (`• `, `[ ] `, `[x] `, `> `, or U+FFFC U+2002 for a numbered item, the U+FFFC being a `numlist` widget), and a marker-less paragraph starting `# ` to `###### ` is a heading. Both apps parse every line from its characters (`LineParser`, `HeadingParser`), and their editors hide or draw over them. So does the sync mapping (`format/SyncFormat.md`, mapping version 1), since structure rides in the shared `text`.

## Proposed format (formatVersion 2), for Piper to confirm

- **`text`** holds only what's shown: no markers, no heading marks, no numbered items' U+FFFC. Leading **tabs stay**, as each line's indent (indentation isn't a style, and nested lines need it). Code fences and backticks stay.
- **`formatVersion: 2`** written in every note file. It's needed: a v1 file whose text starts `# Groceries` is a heading, a v2 one is literal text, and nothing else tells them apart.
- **`styles`**: `[{location, style, …}]`, one entry per paragraph that isn't body text, `location` the paragraph's start (as `anchors` and `collapsed` already work), sorted. `style` is `heading` (with `level` 1–6), `bullet`, `checklist` (with `checked`), `quote`, or `numbered` (with `start` and the optional `format` that the `numlist` widget holds today). Written when not empty. An entry with a `style` an app doesn't know is kept and the line shown as body text.
- **Code blocks** stay as fences in the text: a line inside a block has no `styles` entry.
- **The `numlist` widget kind goes:** its options move to the `numbered` style entry.
- **Reading old files:** every app reads formatVersion 1 (no `formatVersion` key) and converts it on load: markers and heading marks out of the text, into `styles`, with every offset (formatting ranges, objects, `collapsed`, `anchors`, `checklist`) moved to match. Apps always write version 2. One-way: an older app reading a version 2 file shows every line as body text. It keeps `styles` as an unknown key, but its offsets go stale once that app edits the note.
- **Markdown export doesn't change:** the fixtures' `.expected.md` files should come out byte for byte the same. That's the check that nothing was lost.

### Sync (mapping version 2)

- `styles` entries are objects with a mark at their paragraph's first character, like `anchors` today, or `"location": "end"` for an empty last paragraph. Typing at a paragraph's start mustn't detach its style. Check that against the existing paragraph-mark drift handling.
- A device on mapping 2 converts a mapping 1 document the first time it opens it, as one change.
- **Older apps must stop syncing** once any device converts a document, or they'd write version 1 structure into its text. That needs the server to stop speaking protocol 1. `format/SyncFormat.md` promises older protocol versions for at least a year, so this breaks that promise, while every device is still in beta.
- The server reads documents back for the admin panel and export, so its reader moves to mapping 2 too.

## Storage

The spike ([long/2026-12-05-automerge-storage-spike.md](../long/2026-12-05-automerge-storage-spike.md)) asked whether notes should be stored as Automerge documents only, instead of JSON files. The answer:

- **Keep one JSON file per note**, with `styles` as a key in it.
- **Make sync mapping version 2 Automerge's block model:** each paragraph starts with a block holding its style and its paragraph-level data. Every fixture round-trips through it byte for byte. Concurrent style changes merge cleanly, where markers in the text left stray characters (`[ ] > milk`, `#### Title`).
- **Automerge-only storage loads about 80× slower than JSON** with rendering, so All Notes would need an index. It also makes files binary and doesn't remove the mapping (the fixtures stay JSON). Revisit if live editing makes the mapping a bottleneck.
- **Library support:** Android writes and reads blocks with automerge-java as it is. The Mac's fork needs reading added (`get_in_list` allowing text, or `spans`) and its own xcframework build.

## Decisions needed

1. **The format above.** In particular: tabs stay in the text, and `styles` keyed by paragraph start rather than one list entry per paragraph (an index list falls apart when two devices add lines at once).
2. **Breaking protocol 1.** Every device must update together, and the year-long promise in `format/SyncFormat.md` is dropped for this change.
3. **Literal Markdown characters.** Undo straight after a trigger puts the characters back as text (assumed in the feature specs). Plain Paste also keeps a pasted `# ` as text.

## Steps

| # | Step | State |
| --- | --- | --- |
| 1 | The rule in the feature specs, and this plan | Done 2026-12-05 |
| 1.5 | Storage spike: Automerge-only storage against JSON, blocks in both bindings | Done 2026-12-05 (`cross-platform/formatting/spike`) |
| 2 | `format/`: NoteFormat.md, schema, fixtures (version 2, plus version 1 inputs for the conversion), CHANGELOG | Waiting on decisions |
| 2.5 | The Mac's automerge-swift fork: reading blocks (`get_in_list` on text, or `spans`), its own `automergeFFI.xcframework` build | Not started |
| 3 | Mac: model, the conversion on load, the editor (styles as paragraph attributes; no hidden marks), copy and Plain Copy, checks | Not started |
| 4 | Sync mapping 2, protocol 2: `format/SyncFormat.md`, the Mac's `NoteSync`, the server's reader and protocol list | Not started |
| 5 | Android: model, the conversion, `NoteEditText` and `Styler`, copy, sync mapping | Not started |
| 6 | Release on every platform at once | Not started |

## Things to know

- **Mac editor.** Its structure is parsed from text everywhere (`LineParser.parse`, `HeadingParser`, `QuoteParser`, `FoldParser`, `NumberedLists`, `SmartChecklists`, `WidgetEngine`'s `ignoreHeadings`/`ignoreQuotes`). The heading-marks machinery (`.stHeadingMarks`, zero-advance glyphs, caret clamping, `takingHeadingMarks`) goes away. A paragraph attribute on the text storage is TextKit's natural home for a line style. Undo must cover style changes with the text.
- **Android.** The same parsers are ported in `format/Parsers.kt`; `Styler` hides heading and quote marks with `Hidden` spans.
- **Shared rules.** `SticklerCore`'s parsers are shared with a future iOS app, so the style model belongs there.

## Changes

- 2026-12-05 — Started: the rule written into the feature specs, and the format proposed.
- 2026-12-05 — Storage spike: keep JSON files, with blocks as sync mapping version 2 ([long/2026-12-05-automerge-storage-spike.md](../long/2026-12-05-automerge-storage-spike.md)).
