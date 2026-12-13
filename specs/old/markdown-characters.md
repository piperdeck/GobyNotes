> **Old spec (moved here 2026-12-13).** Finished: the Mac keeps line styles beside its text, and formatVersion 2 is merged into `main` (not yet in a release). Android's editor and sync mapping 2 carry on in [initiatives/rust-core.md](../initiatives/rust-core.md).

# Initiative: Markdown characters out of the text

**Decided 2026-12-12:** this initiative ends with the Mac. Android isn't usable yet, so its editor waits until it's built on the [Rust core](../initiatives/rust-core.md), and sync mapping 2 is written once, in the core (its step 2), instead of in Swift, Kotlin and the server first. See rust-core.md, "Taken over from Markdown characters".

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
- **Older apps must stop syncing** once any device converts a document, or they'd write version 1 structure into its text. That needs the server to stop speaking protocol 1. Piper dropped the year-long promise of older protocol versions (2026-12-06): Stickler is unreleased.
- The server reads documents back for the admin panel and export, so its reader moves to mapping 2 too.

## Storage

The spike ([long/2026-12-05-automerge-storage-spike.md](../long/2026-12-05-automerge-storage-spike.md)) asked whether notes should be stored as Automerge documents only, instead of JSON files. The answer:

- **Keep one JSON file per note**, with `styles` as a key in it.
- **Make sync mapping version 2 Automerge's block model:** each paragraph starts with a block holding its style and its paragraph-level data. Every fixture round-trips through it byte for byte. Concurrent style changes merge cleanly, where markers in the text left stray characters (`[ ] > milk`, `#### Title`).
- **Automerge-only storage loads about 80× slower than JSON** with rendering, so All Notes would need an index. It also makes files binary and doesn't remove the mapping (the fixtures stay JSON). Revisit if live editing makes the mapping a bottleneck.
- **Library support:** Android writes and reads blocks with automerge-java as it is. The Mac's fork needs reading added (`get_in_list` allowing text, or `spans`) and its own xcframework build.

## Decisions

1. **The format above.** Decided in step 2 (see "Step 2: what was built").
2. **Breaking protocol 1.** Decided 2026-12-06: every device updates together; the year-long promise of older protocol versions is gone from `format/SyncFormat.md`, since Stickler is unreleased. Still ask Piper before step 5 cuts older apps off.
3. **Literal Markdown characters.** Confirmed 2026-12-06: undo straight after a trigger puts the characters back as text, and Plain Paste keeps a pasted `# ` as text.

## Steps

| # | Step | State |
| --- | --- | --- |
| 1 | The rule in the feature specs, and this plan | Done 2026-12-05 |
| 1.5 | Storage spike: Automerge-only storage against JSON, blocks in both bindings | Done 2026-12-05 (`cross-platform/formatting/spike`) |
| 2 | formatVersion 2 files: `format/`, and both apps reading and writing it, converting at the file | Done 2026-12-05 (`cross-platform/formatting/changes-2`) |
| 3 | Editors keep styles beside their text. Typed Markdown characters thrown away, no hidden heading marks, Plain Copy without them | Mac done 2026-12-06 (`cross-platform/formatting/markdown-phase-out`, unmerged). Android's moved to the [Rust core](../initiatives/rust-core.md) |
| 4 | ~~The Mac's automerge-swift fork reading blocks~~ | Dropped 2026-12-12: the Mac moves to the core's mapping instead |
| 5 | Sync mapping 2 (blocks) and protocol 2 | Moved 2026-12-12 to the [Rust core](../initiatives/rust-core.md), step 2, with the two skipped server tests |
| 6 | Merge the branches below into `main`, `specs/apps/macos.md` updated, and release the Mac. Android keeps converting at the file, and sync stays on mapping 1, so no app is cut off | Merged 2026-12-12 (with `cross-platform/tags/changes`); goes out in the next release |

## Step 2: what was built

- **Decided with Piper:** JSON files stay what apps store, with `styles` as in the sample; everything about a whole line is counted in lines (`styles`, `collapsed`, `anchors`, and smart-checklist items as their entry's `id`). The style key is `style` (a numbered item's `format` has its own `style`, nested, so they don't clash).
- **In memory, notes are still formatVersion 1** (markers in their text), converted at the file by `FormatV2` in each app. So the editors, export and sync mapping 1 run unchanged, and older apps keep syncing. (The Mac's in-memory note became formatVersion 2 in step 3, B1; Android's hasn't yet.)
- **Unknown data:** an unknown style, or unknown keys on a style entry, live in memory as line data on their paragraph (Mac `Note.lineData` and `.stLineData`; Android `FormatV2.LINE_DATA` as a `PlaceMark`) and go back into the entry. Mapping 1 can't carry them, so they don't sync.
- **Fixtures:** every note fixture is version 2; `v1-*.json` (with `.saved.json`) test the conversion; `styles.json` tests unknown styles and keys, a checklist item's id, a `• ` in a code block, an emoji before offsets, an empty styled line and a styled empty last line. A separate Python converter agreed with the Mac's output on every fixture.
- **Found on the way:** Markdown export writes a literal `• ` inside a code block as `- ` (`styles.expected.md`). It did this before formatVersion 2 too.

## Step 3: the Mac editor without markers

Piper chose the full rewrite, Mac first (2026-12-05). About 240 places in 23 files read a line's structure from its characters, nearly all through `LineParser.parse` (a `LinePrefix`: indent and marker) and `HeadingParser.level`. Tabs stay in the text as indentation; only markers and heading marks leave it. Every commit keeps the app working and every check passing.

**Phase A: one way to read a line's style (markers still in the text, nothing changes for users).**

- A1. `LinePrefix.heading`, worked out once in `LineParser.parse`, replacing `HeadingParser.level(ns, prefix)` at every call site. **Done** (`macos/formatting/changes`): `HeadingParser.level`/`marksRange` return `prefix.heading`/`headingMarks`; `LinePrefix.textStart` is where a line's words start.
- A2. `LineParser.parse` reads from a `LineSource` (the text plus a way to ask a paragraph's style) rather than a bare `NSString`, at every call site. For now the style still comes from the characters. **Done** (`macos/formatting/changes`): `LineSource` and `StoredLineStyle` in `LineParser.swift`; `LinePrefix.markerLength` (0 for a stored style). Every `SticklerKit` call reads from the attributed text it came from (`ownedStorage`, `storage`, `s`), as do `HeadingLinks.headings` and `NumberedLists.evaluate`. `NSAttributedString.storedStyle` returns nil until B2. `SticklerCore`'s own calls (WidgetEngine, Tags, CodeParser, FormatV2) still pass plain text: they move in B6. Safety net for phase B: drop `NSString`'s `LineSource` conformance (or make it explicit) so the compiler lists every call still reading from plain text.

**Phase B, as it's being done (`cross-platform/formatting/markdown-phase-out`).** Not the single flip planned below but one style at a time, each commit leaving the app working and every check passing. While notes are still formatVersion 1 in memory, the editor moves the styles it keeps beside its text out of the text at its boundary: `NoteDocument.styled` (in `setContent`, paste, and changes from sync) and back in with `NoteDocument.markedUp` (in `NoteDocument.content(of:)`, so saving, sync and fragments see formatVersion 1 unchanged). `LineStyleValue.migratedMarkers` lists the markers moved so far; headings always are. The pieces:

- `.stLineStyle` (a `LineStyleValue` wrapping a `LineStyle`) on each paragraph, read from its first character; an empty last line's in `NSAttributedString.trailingLineStyle` (an associated object, so the storage stays a plain `NSTextStorage`). An attributed string without `.stLineStyle` on a paragraph is formatVersion 1's form (read from its characters): shortcut until B1, when no attribute means body.
- `NSTextStorage.settleLineStyles`, from `flushPendingRestyle` (not inside the edit, where NSTextView would move the caret): text inserted without a style joins its paragraph, or is body text if it starts one; a last line left empty keeps the last line's style. Only new characters and the trailing style change, so undo restores styles.
- `NoteTextView.setLineStyles` (undoable), `markerChanges` (sets a style, or returns the text edits for a marker still written in the text) and `liftMarkers` (marker text that code inserts, through `applyEdits` or `insertLiftingMarkers`, becomes the line's style), so most writers were left as they were.
- Drawing: `markerRoom` in `NoteStyle.paragraphStyle` starts a line's first line a marker's width in; `.stLineMarker` on its first character (or its last tab) tells `NoteLayoutManager` where to draw the marker; `trailingMarkerRect` for an empty last line.
- Checks: `Editor.text`, `caret`, `select`, `attribute`, `toggleFold`, `foldedRanges` and `collapsedParagraphs` count in formatVersion 1's form (`NoteTextView.markedText`, `v1`, `v2`), so most checks are unchanged. `STICKLER_TRACE=1` prints each check's name and failures as they happen, and `STICKLER_AFTER=<name>` carries on after a check that crashed.
- Done: headings (with the heading-marks machinery removed); bullets, checklist items and quotes (2026-12-05, three commits). All 660 checks pass, and typing stays in budget (5.5–6.6 ms a keystroke): settling must never make an attribute edit for ordinary typing, which costs TextKit its layout of the rest of the note (24 ms a keystroke).
- Numbered items (2026-12-06): the line's `numbered` style holds its options (`LineStyle.numlist`, unknown keys in its `extras`); `NumberedLists.scan`/`evaluate` key items by paragraph start (an empty last line included) and `NumberedLists.Item.slot` is the room its succession needs. `NoteLayoutManager.drawNumlistLabel`/`numlistBox` draw labels from `.stLineMarker` and hit-test them; `refreshNumlists` widens a wide succession's first-line indent, wrapped lines and tab stops by the same amount, and redraws labels that changed. `indentEdit` writes a fresh marker that `liftMarkers` lifts (a fresh item for its new level). Plain Copy keeps an item's number from the editor (`.stNumlistNumber`, set by `styledFragment`).
- **B1 done (2026-12-06):** the in-memory `Note` is formatVersion 2: `text` plus `styles` (by line; a checklist item's `id` stays in its `ChecklistMark`). Unlike in a file, `collapsed`, `anchors` and smart-checklist items stay at character offsets (of the v2 text), as the editor keeps them. `FormatV2` converts memory ↔ file (`init(_:)`, `apply(to:)`), and formatVersion 1 ↔ 2 only for old files and sync mapping 1 (`Note(version1:)`, `note.version1`, used by `Note`'s `Codable` when there's no `formatVersion` or the encoder asks for 1). `lineData` and `.stLineData` are gone: unknown styles and keys live in `styles`, and on the editor's `LineStyleValue`. `NoteDocument.apply(_:to:)`/`styles(in:)` put styles on and take them off the editor's text; export, HTML, heading links, titles and previews read `styles` (`NoteDocument.styledText(of:)`, `Note+Display`). A change from sync that only changes styles goes in without clearing Undo (`applyChange` → `takeLineStyles`).
- Kept on purpose: `NoteDocument.styled` still lifts markers from text without styles (pasted Markdown after `normalizeLists`, and checks' formatVersion 1 text through `setContent`), so `LineSource`'s nil-means-read-the-characters stays for that. `markedUp`/`marks` moved to the checks (`Editor.text`, `v1`/`v2`), which also read saved notes in v1 form (`NoteTextView.v1Content`, `note.version1`) and build theirs with `Note(version1:)`.
- Fixture changed: `styles.expected.md` keeps a literal `• ` in a code block as text (the bug found in step 2). Android's export now skips code blocks too (`format/Markdown.kt`), so its JVM conformance test agrees.
- **B6 done (2026-12-06):** `NSString` is no longer a `LineSource`, so nothing reads a line's style from plain text by accident. Plain text is either `MarkedText` (formatVersion 1's form, styles in its characters: `FormatV2`'s conversion, `NoteDocument.styled` for pasted Markdown, table cells, and the checks' formatVersion 1 strings) or `StyledLines` (a `Note`'s text and `styles`; `Note.lines`). `CodeParser.fencedBlocks`, `QuoteParser.codeTest`, `TagParser.spans(_:inParagraphsOf:)`/`allSpans`/`tags(in:)` and `Note.tags` take a `LineSource`. Bug fixed on the way: math and count widgets read their lines from plain text, so `ignoreHeadings` didn't see headings since B1.
- **B5 leftovers done (2026-12-06):** gone are `LinePrefix.headingMarks`/`textStart`, `HeadingParser.marksRange`/`stripped`, `LineStyleValue.migratedMarkers`, the `.stMarker` attribute and its drawing, `NoteStyle.kern(for:)`, `NumlistCell` as an attachment cell (now an `enum` of the drawing helpers the layout manager uses), and `NumlistBlock`'s worked-out number, label and slot. `NumlistAttachment` stays only for formatVersion 1 text until `styled` lifts it. `markerChanges` now only sets styles and returns no edits (a `shortcut:` comment: its callers still apply them).
- **B7 done (2026-12-06):** most new-behaviour checks were already in (`LineStyleTests`, `HeadingTests`: triggers thrown away, undo after a trigger, Plain Copy of headings and bullets). `findDoesntSeeMarkers` now runs Find Next in a window (search string set the way Use Selection for Find sets it, the find pasteboard put back after) and checks words are found at their places and markers never; `IndentationTests.plainCopy` covers checklist items, quotes and numbered items.
- Corrected: Plain Copy leaves a numbered item's label out, like every other marker (copy-and-paste.md: "no Markdown characters for styles"). `.stNumlistNumber` only gives regular Copy's Markdown the item's number.
- **Next:** step 6, the merge. Android's step 3 and steps 4–5 went to the Rust core (2026-12-12).
- **At the merge:** `specs/apps/macos.md` gets the step 3 changes (styles beside the text, `MarkedText`/`StyledLines`, the anchor and Backspace rules).
- **Server tests (2026-12-06):** `test/sync.test.ts` compares the note read back through mapping 1 with `v1-objects.json` and closes its clients even when it fails, so `scripts/check-all.sh` no longer hangs. Still failing since step 2, for the same reason: `mapping.test.ts` ("every app's documents read as their notes") and `api.test.ts`'s export, which compare mapping 1's read-back (formatVersion 1's form) with the formatVersion 2 fixtures. Piper chose to skip them (`{ skip: … }`) until the server reads mapping 2: **step 5 must turn them back on.**
- Decided by Piper (2026-12-06), replacing two choices made without asking: a heading keeps its link anchor while its line keeps its style, even with all its text retyped (`keepAnchors`/`restoreKeptAnchors` in `HeadingLinks.swift`; heading-links.md); Backspace joining a line to the one above keeps the above line's style, even when it was empty (`deleteBackward`; editing.md). Both on the Mac (checks `anchorsSurviveRetypingAHeadingWhole`, `backspaceKeepsTheStyleOfTheLineAbove`); Android's step 3 needs them too.

**Piper's decisions for phase B** (2026-12-05):

- **Build on the unmerged branches; merge the whole migration at once at the end.** Work on a new branch, `cross-platform/formatting/markdown-phase-out`, off `macos/formatting/changes`, not `main`. It stacks on five unmerged branches (`cross-platform/formatting/audit`, `…/changes`, `…/spike`, `…/changes-2`, `macos/formatting/changes`). Don't merge any of them on the way: when the migration is done, Piper merges it all together.
- **Android device tests wait until Piper reconnects the Pixel.** Piper is using it, so don't run anything on it until they say it's connected. Then run `EditorTest` (with the new `lineStylesSurviveEditing`) as `specs/apps/android.md` describes (not `connectedDebugAndroidTest`, which wipes the notes), and install with `scripts/build.sh`.

B1–B5 land together (there's no working state between them); B6 and B7 can follow in their own commits.

**Phase B: the flip.**

- B1. The in-memory `Note` becomes formatVersion 2: `text` plus `styles` (`[LineStyle]`). `FormatV2` then converts only for sync mapping 1 (2 → 1 and back), and `lineData` folds into `styles`.
- B2. The text storage holds each paragraph's style as `.stLineStyle` over the whole paragraph, newline included. An empty last paragraph has no characters, so its style lives on the view (`trailingLineStyle`) and in typing attributes. `LineSource` reads these; a marker is zero characters long.
- B3. Writing styles: `toggleList`, `applyHeading`, `applyTextStyle`, typed triggers (the characters typed are thrown away; undo straight after puts them back as text), Return and Backspace in lists, paste (Markdown becomes styles), smart checklists' moves and copies, numbered lists.
- B4. Drawing: `NoteLayoutManager` draws bullets, boxes, quote bars and numbers from `.stLineStyle`, with room made by the paragraph's indent instead of kerning on marker characters. Numbered items lose their `numlist` attachment; their labels are drawn by the layout manager, and their options popover reads and writes the style.
- B5. Remove the heading-marks machinery (`.stHeadingMarks`, zero-advance glyphs, caret clamping, `takingHeadingMarks`).
- B6. `SticklerCore` and export read styles: `WidgetEngine` (`ignoreHeadings`, `ignoreQuotes`), `Tags`, `FoldParser`, `HeadingLinks`, `SmartChecklists`, `NoteHTML`, Markdown export, Plain Copy (no markers), titles and previews in All Notes.
- B7. Checks: `Editor.text` keeps rendering lines in formatVersion 1's form (markers written in from the styles) and `Editor.load` reads that form, so most checks' expectations stay readable and unchanged. Checks for the new behaviour: typed triggers throw characters away, Plain Copy, Find not matching markers, undo after a trigger.

## Things to know

- **Mac editor.** Its structure is parsed from text everywhere (`LineParser.parse`, `HeadingParser`, `QuoteParser`, `FoldParser`, `NumberedLists`, `SmartChecklists`, `WidgetEngine`'s `ignoreHeadings`/`ignoreQuotes`). The heading-marks machinery (`.stHeadingMarks`, zero-advance glyphs, caret clamping, `takingHeadingMarks`) goes away. A paragraph attribute on the text storage is TextKit's natural home for a line style. Undo must cover style changes with the text.
- **Android.** The same parsers are ported in `format/Parsers.kt`; `Styler` hides heading and quote marks with `Hidden` spans.
- **Shared rules.** `SticklerCore`'s parsers are shared with a future iOS app, so the style model belongs there.

## Changes

- 2026-12-05 — Started: the rule written into the feature specs, and the format proposed.
- 2026-12-05 — Storage spike: keep JSON files, with blocks as sync mapping version 2 ([long/2026-12-05-automerge-storage-spike.md](../long/2026-12-05-automerge-storage-spike.md)).
- 2026-12-05 — Step 2 done: formatVersion 2, with both apps converting at the file.
- 2026-12-05 — Step 3, phase A done on the Mac: every editor read of a line's style goes through `LineParser.parse` on a `LineSource`.
- 2026-12-05 — Step 3, phase B on the Mac, in part (`cross-platform/formatting/markdown-phase-out`): headings, bullets, checklist items and quotes kept beside the editor's text, one style at a time.
- 2026-12-06 — Phase B on the Mac: numbered items kept beside the text, and B1, the in-memory note is formatVersion 2 (`cross-platform/formatting/markdown-phase-out`).
- 2026-12-06 — Step 3 done on the Mac: B6 (readers take styles, not plain text), B5's leftovers removed, B7's checks (`cross-platform/formatting/markdown-phase-out`).
- 2026-12-12 — Ends with the Mac: Android's editor and sync mapping 2 (with protocol 2) move to the Rust core, the Mac's automerge-swift block reading is dropped, and the branch is renamed `cross-platform/formatting/markdown-phase-out`.
- 2026-12-13 — Finished, and moved to `old/`: everything is merged; Android's editor and sync mapping 2 carry on in the Rust core.
