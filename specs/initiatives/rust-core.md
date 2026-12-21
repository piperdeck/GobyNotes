# Initiative: one engine in Rust, native front ends

## Steps

Extract, don't rewrite. Each step moves one piece into `core/`, replacing Android's Kotlin port first (it's smaller), then the Mac's `GobyCore` and `GobySync`. Each step's done when `scripts/check-all.sh` passes with the fixtures unchanged.

| # | Step | State |
| --- | --- | --- |
| 1 | Spike: `core/` crate, UniFFI into both apps, a WebAssembly build, and how it fits each build (an XCFramework for SwiftPM, `cargo-ndk` for Gradle) | Done 2026-12-13 ([writeup](../long/2026-12-13-rust-core-spike.md)) |
| 2 | The note ↔ Automerge mapping as **mapping version 2 (blocks)**, on the `automerge` crate directly: **used for Android's sync** ([server-sync](../old/server-sync.md), step 5), by the Mac in place of `GobySync`'s mapping, and by the server through the WebAssembly build. Protocol 2 cuts older apps off (approved 2026-12-13). Sync moves into the core on `samod` | Done 2026-12-13 ([writeup](../long/2026-12-13-sync-on-the-core.md)) |
| 3 | Note storage: the core owns the library, as Automerge documents on disk, behind a storage interface each platform supplies (files on desktops and phones, the server on the web). Done with step 2 if Android's sync needs it | Decided 2026-12-14 (see "Decided (2026-12-14)"): the Automerge documents become the library, with a JSON file written beside each for reading and recovery. Built as step 7.5, after Windows and before iOS. **Includes the links table** for [Linked from](../features/linked-from.md) |
| 4 | Loading, normalising and writing notes: formatVersion conversion, and JSON byte-identical to today's (`AppleJson`) | Done 2026-12-14 ("Step 4: where it's got to") |
| 5 | Parsers (line, code, quote, heading, fold, tag), titles, previews and search | Done 2026-12-14 ("Step 5: where it's got to") |
| 6 | Widgets: evaluation, dependencies, the display model, actions | Done 2026-12-14 ("Step 6: where it's got to") |
| 7 | **Windows**: the editing rules and undo move into the core as an edit API (decided 2026-12-14, so the Windows editor doesn't port them to C++), then the Qt front end on it ([windows.md](../apps/windows.md)) | Spec written 2026-12-14. The edit API ([edit-api.md](../old/edit-api.md)) done 2026-12-20, with Windows, the Mac and Android on it, on `cross-platform/rust-core/changes-6`, ready to merge. Next for Windows: All Notes, settings, sync and the note window's bar |
| 7.5 | Complete step 3: Automerge documents owned by the core become the source of truth. | Not done |
| 8 | **iOS** ([ios.md](../apps/ios.md)), the edit API's second user | Not started |
| Later | The web client ([web.md](../apps/web.md)); Linux on the Windows front end | Not started |
| Aspirational | [P2P sync](../features/p2p-sync.md) and [Goby Monitor](../apps/monitor.md), if there's ever a team | — |

## Goal and state

**Goal:** a note's logic is written once, in Rust, in `core/`, and every app is a front end on top of it. That logic is loading, normalising and converting notes, the parsers, widgets, folding and numbering, the editing rules, and the note ↔ Automerge mapping. Adding a platform then means writing its front end, not porting the model again. Today Android is a line-by-line port of the Mac's model (`Parsers.kt`, `WidgetEngine.kt`, `FormatV2`, `NoteSync.kt`), and the server keeps a third copy of the mapping (`apps/server/src/mapping.ts`).

**State (2026-12-20):** steps 1, 2, 4, 5 and 6 are done, in `main` and released (the last of them in the Mac's 0.7.2 and Android's 0.7.3) and pushed. **Windows (step 7) is under way:** the edit API is finished (all five phases: the rules and undo in the core, and Windows, the Mac and Android on it), merged into `main` on 2026-12-20 and released in the Mac's 0.7.3 and Android's 0.7.4 ([edit-api.md](../old/edit-api.md)). Windows' Qt app has a note's editor but nothing around it yet (All Notes, settings, sync: [windows.md](../apps/windows.md), "What's built"). Step 3 is decided (Automerge documents as the library with a JSON copy beside each, and the links table for [Linked from](../features/linked-from.md); "Decided (2026-12-14)") and is built as step 7.5, after Windows and before iOS (step 8), as the roadmap in `specs/project.md` orders them. The initiative took over [markdown-characters](../old/markdown-characters.md)'s last steps (see "Taken over from Markdown characters").

## The shape

- **`core/`**, one Rust crate (or a few), with bindings:
  - **UniFFI** for Swift (Mac, iOS) and Kotlin (Android).
  - **`cxx`** for Qt (Windows, Linux), since UniFFI doesn't generate C++ (decided 2026-12-14, [windows.md](../apps/windows.md), decision 3).
  - **wasm-bindgen** for the browser ([web](../apps/web.md)) and for the server, which runs on Node.
- **Native front ends** on the Mac (AppKit), iOS (UIKit) and Android (the custom `EditText`), because the editor is the product. Text input, keyboards, accessibility and the platform's look are where cross-platform toolkits fall short, and worst on phones.
- **Windows and Linux** share one Qt front end ([Windows](../apps/windows.md), [Linux](../apps/linux.md)). Qt isn't used on the Mac, phones or the web.
- **The web** is the core built to WebAssembly, with a browser editor ([web.md](../apps/web.md)).
- **The format's fixtures** (`format/fixtures`) are the core's conformance tests. The format's rules don't change: unknown data is kept and written back unchanged.

## Where the engine ends and the front end begins

The engine decides **what** the note is and what an edit does. The front end decides **how** it looks, and reports what the person did.

- **Engine:** the note model and its JSON, parsing, widget evaluation (sum, count, math, variables, the table of contents, the graph's data), tracking what each widget depends on, and the editing rules. The editing rules are "given this text, selection and key, here's the edit", covering things like Enter in a list, auto-pairing, indenting and breaking out.
- **Engine → front end:** a **display model** for each object, with no pixels in it: its kind, label, value text, state (such as an error) and colour *roles* (not colours). After each edit, the engine also says which widgets changed.
- **Front end:** the text view, fonts, input and the keyboard (IME), and the U+FFFC attachments and spans that draw the display model, measured and drawn natively. Also selection, dark mode, accessibility labels, hit-testing, popovers and sheets.
- **Front end → engine:** **actions**, such as tapping a widget, changing its options or pasting. Each returns new object JSON or an edit to apply. The front end never changes a note's data itself.
- **No images or HTML from the engine.** Images break fonts, dark mode, screen resolution and accessibility. HTML would force a web view into every editor.

### API rules

- **Positions are UTF-16 offsets**, as in the format and `/api/live`. Swift's `NSString`, Kotlin and JavaScript count in UTF-16, while Rust counts in UTF-8 bytes, so the core converts in one place.
- **Front ends send edits, not the whole note**, once per keystroke at most. UniFFI copies data across the boundary, so many small calls, or the whole note on each keystroke, would show up in typing speed.
- **Performance isn't the reason for this initiative.** Typing speed is mostly text layout and drawing, which stay native. Widget maths takes microseconds in any language. Redrawing only the widgets that changed comes from dependency tracking, which could be added to the current apps too. Measure with the Mac's `TypingPerf` before and after each step.

## How each step went

### Step 6: where it's got to

Branch `cross-platform/rust-core/changes-3`, started 2026-12-13 from `android/rust-core/changes`; merged into `main` and released in 0.7 on 2026-12-14.

**Done: evaluation.** `core/src/widgets.rs` is a port of the Mac's `WidgetEngine.swift` (sums, counts, math: numbers, expressions, `:=` lines, math areas, sightlines), reading lines through a `Lines` trait: the open note's text and styles (`OpenNote.widgets`), or text in formatVersion 1's form (`Marked`; `widgets_in_marked_text`, which the Mac's checks use). Its tests are the Mac's widget checks, as Android's `WidgetEngineTest` had them, with the same inputs and answers. Words and sentences are counted with `unicode-segmentation`; numbers and `:count`'s regular expressions use `fancy-regex` (look-around and back-references, as ICU has).
- **Android:** `WidgetEngine` is a thin adapter over `OpenNote.widgets`; the Kotlin engine is gone. Completions use the core's `mathNeedsParentheses` and `formatNumber`.
- **The Mac:** `WidgetEngine.evaluate` (GobyKit, `WidgetEngine+Core.swift`) asks the editor's `OpenNote`, or one made for other text; Swift's evaluation is gone. `GobyCore` keeps the result types, `Numbers.format`, `MathLine` and math's term and name helpers (`termRanges`, `variableName`, `needsParentheses`), which editing math used (boxes, Tab, renaming, `@` operations) until the editing rules moved into the core (gone since 2026-12-17, step 7). 646 checks pass (the 7 that tested the Swift engine's internals are the core's tests now); `typing-perf` 4.9–5.7 ms a keystroke.

**Done: speed.** Evaluating every widget cost 16.8 ms an edit in 44,000 characters with a sum, a count and math (`core/tests/widget_speed.rs`, ignored; `--release --ignored --nocapture`), more than the Mac's whole keystroke budget; now 4.3 ms, and 1.8 ms in a note of prose. A sum's numbers are found by hand, as the Mac's pattern finds them (checked against the regex over 20,000 strings: its look-behind made `fancy-regex` slow); the numbers in a line, and a line's words, sentences or characters, are remembered by a hash of the line's text, so a keystroke works out again only the lines it changed. This is the "dependencies" part of the step, done per line rather than per widget: front ends already redraw only the widgets whose values changed. Math is now the biggest part (about 2 ms there): its lines depend on the variables above them, so it isn't remembered.

**Done: the display model.** `WidgetResults.displays`: each widget as the front ends draw it, with no pixels or colours: its kind (an unknown one's own name kept), what it shows beside its name (a count's unit or regex, a paste's mode), its value, whether that's an error, and which way it looks. The words around them stay each platform's (the Mac's `Σ`, Android's "Sum"). Android's chips draw from it; the Mac's still read its own typed options (`WidgetBlock`), which say the same.

**Done: an action.** `widget_with_option`: a widget's JSON with one option set, its group written whole as the apps' encoders write it, unknown keys kept, a count's old `characters` dropped, and a paste's rules applied. Android's options sheet uses it; the Mac's still sets its typed options (`NoteWidget`, whose `Codable` keeps unknown keys the same way).

**Done: the table of contents** (branch `cross-platform/rust-core/changes-5`, merged 2026-12-14). `OpenNote.widgets` takes the text of the objects in the note (`ObjectText`: a tag's, a date stamp's or a link chip's, by its U+FFFC; only the editor knows them) and, when a `:toc` is among the widgets, gives `WidgetResults.headings` (level, text with the objects' text in place, trimmed of spaces and tabs, location; none in code or empty) and each `:toc` display's `current` (the heading it's under). The Mac's `refreshWidgets` draws from them, gathering the objects' text only when the note has a `:toc`; a debug build asserts they match `HeadingLinks.headings` (647 checks pass). Android passes no objects and still draws only a "Contents" chip: drawing the entries and going to a heading are Android's front-end work. Speed: `widget_speed.rs`'s `a_table_of_contents_in_a_long_note` (500 headings, 43,500 characters) costs 0.36 ms an edit against 0.34 ms with no `:toc` (a `HashMap` of the objects had made it 0.6 ms; they're a sorted list now). The Mac's `typing-perf` (debug, whose note has a `:toc`) was 6.6–7.4 ms against `main`'s 6.0–6.9 ms the same day: about 0.2 ms gathering objects (debug Swift) and 0.1 ms the debug assertion.

**Done: `:paste`'s placement** (same branch). Watching the clipboard and making what was copied into rich text stay each platform's; where it goes is the core's:
- **In the text,** `OpenNote.paste_edit(widget, blocks, ends, copied_blocks)` gives the range to replace and what with, as pieces in order (`Existing` text of the note, `Break`, `Indent`, `Copied` with what happens to its first line's list markers and the paragraph whose line style the line keeps), and `then_insert` when the widget has reached an `:end`. The front end says where every image, table and widget is (`blocks`) and every `:end` (`ends`), since the core sees only U+FFFC. The Mac (`pasteEdit` in `NoteTextView+Paste.swift`) and Android (`NoteEditText.pasteEntry`) assemble the pieces; their own `pasteTarget`s are gone.
- **In a table cell,** `cell_paste_step(widget, table, row, column)` (`core/src/table_paste.rs`) gives a plan: the row or column to add, frozen rows or columns to restore, where the pieces go and which way, where the widget's cell moves and where the widget ends up, and back-and-forth's new `crossed`. The Mac's `TableContent.pasteStep` carries it out; Android has no `:paste` in cells yet.
- **Checks:** the core's tests (`paste_widgets_insert_or_overwrite`, `table_paste`), the Mac's 24 paste and 19 table-paste checks, and Android's new `EditorTest.pasteWidgetOverwritesUntilEndThenInserts` (all 24 on-device tests passed on Piper's phone on 2026-12-14, its data backed up and restored around them with `run-as … tar`; the sync sign-in can't be restored, since its key goes with the app).

**Done: the Mac on the display model and the actions** (same branch).
- **Chips:** `WidgetCell.label` draws from the core's display: `WidgetBlock.display`, set by `refreshWidgets` from `WidgetResults.displays` (a chip whose display changed is laid out again), or `widget_display` (the core, from the widget's JSON alone) for one not worked out: a `:paste` in a table cell, or a copy whose options just changed, until the next refresh. `WidgetBlock.value` and `pasteStatus` are gone; the HTML export and the checks read the display too. Each block's JSON (`WidgetBlock.json`, which `refreshWidgets` now passes the core whole) is kept until an option changes, which kept `typing-perf` where it was. A debug build asserts the display agrees with the typed options (a count's unit, a paste's mode, an unknown kind's name, the direction): it found a copy carrying its old display, now fixed. Remove the assertion once trusted, as step 5's was.
- **Options:** the Mac's setters (sum, count, math, paste, direction; in cells, paste and turning) go through `widget_with_option`, an option at a time (`NoteWidget.setting(_:to:)`: removed options first, so stopping back and forth comes before turning overwriting off), and read the widget back. The core now drops a `crossed` set to null as well as 0. A check covers a cell's `:paste` going from back and forth to inserting.
- **A tap on the arrow:** `widget_turned` (in the text, up or down; in a cell, clockwise, or right and left going back and forth); the Mac's `flipped`, `clockwise` and `vertical` are gone. Android has no arrow to tap; its options sheet now sets the direction through `widget_with_option` too.
- **Found on the way:** `core/scripts/build.sh android` deleted the Maven repository Gradle reads the certificate verifier from, failing Android builds at random (`check-all.sh` twice in a row); it's now kept and brought up to date with `rsync`.

Step 6 is done. Front ends will need more actions as they're built (Windows' chips and options, Android's `:paste` in cells on `cell_paste_step`); add them to the core as they come up.

Speed to keep: `core/tests/widget_speed.rs` (4.3 ms an edit), the Mac's `typing-perf` (8 ms budget), Android's `TypingPerf` (slow already, see apps/android.md).

**Not checked:** the core's size with `fancy-regex` on each platform; the options sheet on a phone's screen (its change goes through the core, which its tests check).

### Step 5: where it's got to

Started 2026-12-13. The detail, what was learned, and the plan for Android: [long/2026-12-13-open-note.md](../long/2026-12-13-open-note.md).

**Decided (2026-12-13):**
- The core holds the open notes (`core/src/library.rs`, `NoteLibrary`), loading and saving them through the app's storage (`NoteFiles`), with the files on disk as they are. Apps ask it by id rather than sending whole notes across. This is the in-memory half of step 3; what's on disk is still step 3's question.
- The note open in an editor is mirrored in the core (`core/src/open_note.rs`, `OpenNote`), which answers questions about its structure. **The Mac went first** (its model was already formatVersion 2, and its checks and `TypingPerf` test it without a phone); Android follows.

**Done:**
- **In `main`:** `core/src/display.rs` (titles, previews, tags, search: a port of the Mac's `Note+Display.swift`), and Android's `Library` on `NoteLibrary`.
- **Merged into `main`** (from `cross-platform/rust-core/changes-2`, 2026-12-13): `OpenNote` (fenced code blocks, folds, quote runs, numbering). The Mac's editor mirrors every edit to it (`NoteTextView+Core.swift`), and every Mac caller asks it: other text gets one made for it. The Mac's Swift `QuoteParser`, `FoldParser` folds and `NumberedLists.evaluate` are gone. All 653 checks pass. `TypingPerf`: 5.4–6.1 ms a keystroke, from 5.1–5.8.

**Android, stage 1 done** on `android/rust-core/changes` (2026-12-13; merged and released in 0.7 on 2026-12-14): a `Note` in memory is formatVersion 2's (`FormatV2.kt` and `FileOffsets` gone); the parsers read styles kept beside the text through a `LineSource`, as the Mac's do (`LinePrefix.heading`, `markerLength`); the editor keeps each line's style as a `LineStyleMark` span (its `styles` entry, unknown keys kept) over the line, `INCLUSIVE_EXCLUSIVE`, in a `NoteText` (its `Editable`, a `LineSource`); `NoteEditText.settle` gives the lines an edit touched their styles; the `Styler` draws bullets, checkboxes and numbers in the leading margin (`LineMarker`); tags are objects, made by choosing from the list (with a `Create` row); exports write markers back (`Styled.marked`). Unit tests and the device tests (`EditorTest`, with new ones for the rules and `rendersLineStyles`, which draws every style to `cache/render.png`) pass on the Pixel.

**Choices made without asking** (stage 1), to confirm:
- An empty last line with a style holds one U+200B in the editor only (`NoteContent.TRAILER`), since Android lays out an empty last line without its paragraph's spans. Never saved; the caret is kept before it.
- Backspace at a styled line's text start (after its tabs) takes the style off; any other deletion of one line break joins, the upper line keeping its style. Deleting whole lines from a line's start leaves the line after them its own style.
- Return at the start of an item's or heading's text moves it down a line (before, an indented item's ended the list).
- List items' tabs take no room of their own: the indent is the item's leading margin, so a wrapped item's lines line up after its marker.
- Decided by Piper (2026-12-13): a chosen tag has no space after it, and typed first labels (`1. `, `a) `, `(i) `…) start a numbered list, as on the Mac (`NumberedLists.typedStart`).

**Android, stage 2 done** on the same branch (2026-12-13): each editor keeps an `OpenNote` (`NoteEditText.core`). `NoteText` records the range its text, line styles and objects changed in (as `NSTextStorage.editedRange`); every text edit goes to the core from the `TextWatcher` as it's made, and the touched paragraphs' styles (`NoteContent.paragraphStyle`: style, Done header, numbering options, `:end`) after each change, or before any question asked mid-change (`structure()`), so Android needs no preview. Code blocks, folds, quote runs, numbering and sticky headings come from the core; `Folding.kt` is gone. A debug build compares the core's code blocks and quote runs with the Kotlin parsers still used elsewhere (`CodeParser` for the widget engine, paste and export; `QuoteParser` and `NumberedLists.evaluate` for export, until stage 3) after every change, and the device tests fail on a difference (`coreAgreesOnEveryFixture` edits every fixture). Folds and numbering were checked the same way before their ports went.
- **Typing speed** (`TypingPerf`, a device test, 42,000 characters, debug build): 1.1 s a keystroke, from 6.3 s on `main`. Nearly all of it is the `Styler` removing and setting every display span on each keystroke, which Android lays out again span by span: it should set only the spans that differ. Not fixed yet.
- **Sync-thread aborts fixed:** callbacks from the core's threads that call back into the core (`LibraryHost.saveNote` → `NoteLibrary.save` → `NoteFiles.write`) keep the thread attached (`Native.detach(false)`); JNA detached it as the inner callback returned and Android aborted the app.

**Android, stage 3 done** on the same branch (2026-12-13): `Styled` (the exports' and paste's text) keeps each line's style on its characters, and an empty last line's in `trailingStyle`, as the Mac's `.stLineStyle` and `trailingLineStyle`. Paste's Markdown (lists, quotes, and now headings) sets styles instead of writing markers, so `NoteContent.lineStyled` is gone. The Markdown export writes markers from styles, with numbering, quote nesting and code blocks from an `OpenNote` made for the note (`Note.coreNote()`); `QuoteParser` and `NumberedLists.evaluate` are gone. Completions already read styles through the editor's `LineSource`. Left: `CodeParser` (the widget engine, paste, and the debug check) until step 6, and `Styled.marked`, which writes `•` and `[ ]` into the rich-text copy (`NoteHtml`), as before.

**Next: Android**, in four stages, each leaving it working (detail in the write-up):
1. ~~Styles beside the text~~ (done, above): formatVersion 2 in memory (`FormatV2.kt` and `LINE_DATA` go), with the editor (`NoteEditText`, `Styler`, `NoteContent`) drawing line styles from spans, and the Mac's editing rules.
2. ~~The structure from an `OpenNote`~~ (done, above) mirrored from the editor; `Folding.kt` and the parser ports go once checked against the core.
3. ~~Export, paste and completions~~ (done, above) read styles, with an `OpenNote` where they need structure.
4. The widget engine waits for step 6.

**Done 2026-12-14** on `cross-platform/rust-core/changes-4`: every answer about a whole text is the core's. `CodeParser.fencedBlocks`, the last, asks an `OpenNote` made for the text's lines (`coreNote(lines:)` in GobyCore, `coreNote(s)` in Android's `Parsers.kt`), now that the widget engines it was kept for are the core's; the debug checks of it against the native scan went with it (they still check the mirror's text).

**Native on purpose:** what's answered about one line, which costs less than a call into the core: `LineParser.parse` (a line's prefix), `CodeParser.isFence` and `inlineSpans`, `TagParser`'s name rules and spans for typing and search, `HeadingParser`'s marks in text that has them (pasted Markdown). And the Mac's titles and previews (`Note+Display.swift`): it reads them from notes in memory, the open one included; Android's are the core's (`NoteLibrary`).

**For Windows (step 7):** a Qt front end calls into Rust without JNA's or Swift's cost per call, so it should use the core's one-line answers rather than port these again: the core would export a line's prefix, inline code and tag spans as functions of a text and its styles, as it does fenced blocks.

### Step 4: where it's got to

Branch `cross-platform/rust-core/changes`, started 2026-12-13.

**Done:** note files are read and written by the core on every platform (`core/src/note.rs`, with `core/src/parse.rs` for the line, heading, code and tag parsers it needs). `load` reads any format version as formatVersion 2's note: formatVersion 1 converted, tags written as text made objects, keys normalised as the Mac's decoder does them, and whole lines' data tidied as the Mac writes it back. `save` writes it byte for byte as `JSONEncoder` does. `core/tests/note_fixtures.rs` checks every shared fixture. Against 212 real notes, 106 a phone's and 106 a Mac's, formatVersion 1 files among them, its output matched the Mac's byte for byte.
- **Android:** `AppleJson` and `Note.normalize`'s rules are gone; `Note.load`, `encode` and `normalize` call the core.
- **The server** writes exported notes with the core's WebAssembly build; `appleJson.ts` is gone.
- **The Mac:** `NoteStore` reads and writes files through the core.

**Done 2026-12-14** on `cross-platform/rust-core/changes-4`:
- **The Mac converts formatVersion 1 through the core.** `Note(version1:)` (the welcome note, and the checks that build notes from text with markers) writes the note as a formatVersion 1 file for `readNoteFile` and takes the converted text, spans, objects and lines' data from it; `Note`'s decoder does the same for formatVersion 1 JSON (paste fragments). Swift's conversion is gone; the way back to formatVersion 1 (`Note.version1`) is the checks' own (`GobyChecks/Version1.swift`), since nothing in the app writes formatVersion 1 now.
- **Android** keeps notes in memory in formatVersion 2's form (step 5, stage 1).
- **Every object is normalised as the Mac's decoder reads it** (`note.rs`): a table's cells rectangular, its formatting cut to its cells' text, its images, links, `:paste` widgets and stamps only in cells that exist and on a U+FFFC of their cell, one to a character, its sizes and frozen rows fitted to it; links, stamps (dates in UTC), tags and checklist marks checked. One the Mac's decoder can't read is dropped on its own, where the Mac's drops its whole list: the core is the better reader, and the Mac reads through it. `FormatConformanceTests.messyObjectsAreReadAsTheMacReadsThem` writes a messy note through Swift's decoder and through the core and gets the same bytes. Against the Mac's 111 real notes the core writes exactly what it did before (`core/tests/real_notes.rs`, opt-in, `GOBY_NOTES=<folder>`).

### Step 2: where it's got to

Branch `cross-platform/sync/changes-2`, started 2026-12-13.

**Done:**
- **`samod` checked against Goby Server** (`spikes/samod/run.sh`): it syncs both ways with JavaScript's automerge-repo through the server's sign-in and permissions, and keeps each change's commit message. `samod` has no `import`, so a document goes in under its note's ID by being put into the repo's storage first (any key under the document's ID), then found.
- **Mapping 2 written down** in `format/SyncFormat.md`, with protocol 2.
- **The mapping in the core** (`core/src/sync.rs`, `apply` and `read` on a note's JSON), with its tests in `core/tests/sync_fixtures.rs`. The core now writes the sync fixtures (`format/fixtures/sync/<name>.shared.automerge`), in place of each app's.
- **The server reads notes through the core**, built to WebAssembly (`apps/server/src/mapping.ts`), speaks only protocol 2, and its two skipped tests are back on. Its Docker image builds the core in a first stage, from the repository's root.
- **The sync engine in the core** (`core/src/engine.rs`, a port of the Mac's `SyncEngine`, and `core/src/api.rs`, the HTTP API): a `samod` repo on `/api/ws` through the core's own dialer (`tokio-tungstenite` with rustls and the standard root certificates), catching up on every connection, each save going up as one change with its message, changes from elsewhere read back and handed to the app, deletes (queued while offline), and images. The app supplies one interface, `Host`: its notes (as JSON), its images, and key-value storage, where `samod` keeps the documents under `sync/docs/` and the engine its state. A new note's shared document goes up as one change with the note in it, so no device fetches it half made. `core/tests/server_sync.rs` runs two engines, as two devices of one account, through a real server (in `scripts/check-all.sh`).
- **The rest of sync in the core** (`core/src/session.rs`, a port of the Mac's `SyncSession` without the Keychain, which stays the app's): status, `/api/live` (`core/src/live.rs`: presence, and notices, which catch up, remove a note, re-read the settings or stop the session), pausing a note (its edits go into forks of its documents, kept in storage across launches, merged back on resuming), the synced settings (format/Settings.md: changes queued until they're sent, a device's own going up only to an empty account), looking up a server, the first sync's plan, and signing out. `core/src/api.rs` has the whole HTTP API. Every connection trusts what the device trusts (`rustls-platform-verifier`). The server test now has three devices, two of one account and one of another, and checks pausing, sharing notices, presence, settings, being taken off a note and being signed out.
- **The UniFFI API** (`core/src/ffi.rs`): `Server` (the HTTP API), `startSync` and `SyncClient` (the session), `lookUp`, with `Host` as a foreign trait; async calls run on a Tokio runtime the core owns, awaited from Swift concurrency and Kotlin coroutines (each app's `CoreTests` makes one). With sync exported, the core is 4.0 MB on the Mac and 5.4 MB on Android arm64 once stripped as the apps ship it (2.5 MB compressed in the APK), from 3–4 MB unstripped before: still under automerge-java's 6.4 MB, which it replaces.
- **The apps' own mapping 1 checks** keep only their in-memory round trips, since the shared fixtures are mapping 2's. The Mac and Android can't sync with a protocol 2 server until they're on the core.

- **Android syncs on it**: `LibraryHost` (the core's `SyncHost` over the library), `Sync` (the account, the token in the Keystore, background catch-up), Settings ▸ Sync, Share…, presence and pausing in the editor; automerge-java is gone and the app is 64-bit only. Its unit tests sync two libraries through a real server. Tried on a Pixel 8 Pro (2026-12-13) against a local test server, with a second device and another account on the core: the device tests pass (the core loads, and Android checks certificates), and signing in, the first upload, notes and edits both ways, presence and cursors, pausing and resuming, Share… both ways, a viewer's read-only note with "Shared by", and signing out all work.
- **The Mac is on it**: `GobySync` is `CoreHost` (the core's `SyncHost` over the `NoteStore`), `SyncSession` on the core's `SyncClient`, and `ServerAPI` over its `Server`; `GobyKit`'s `SyncedSettings` syncs the settings. `NoteSync`, `SyncEngine`, `RepoTransport`, `LiveSocket`, automerge-swift and automerge-repo-swift are gone. `swift run GobyChecks server-sync` syncs three Macs through a real server.

**Done 2026-12-13**, merged into `main` and released in 0.6. Next is step 4; step 3 waits until after step 6.

**Not done:** testing the engine against a fake server that delays, drops and reorders messages and goes offline, as the Mac's `SyncEngineTests` did before sync moved into the core. `core/tests/server_sync.rs` runs it against a real server, with a connection cut mid-edit only in the server's own tests.

**Choices made without asking**, confirmed by Piper 2026-12-13:
- A line's anchor is a key of its block (`anchor`), beside `type`, `parents` and `attrs`, rather than an object placed by a mark.
- An empty note's document is one block, and the first block holds no character of the note, so a mark on it is ignored.
- A shared document from mapping 1 is rewritten in mapping 2 by the first protocol 2 device that has its note; a device without the note leaves it alone until then.
- `text-and-objects/merged.json` changed: text typed at the start of a run while someone else bolds that run now joins the bold. Automerge orders the two edits by operation counter, and the core's save writes its text before its marks. Writing the marks first would make the result depend on random actor IDs instead.
- The core's names that would clash with Swift's and Foundation's are `SyncHost`, `SyncEvent`, `SyncStatus` and `TextRange` (were `Host`, `Event`, `Status`, `Range`).
- The Mac keeps the core's documents in `Notes/sync/` (the old `Notes/Sync/`, the file system ignoring case). The Swift engine's `.automerge` files there are deleted at launch, and its `state.json`, which the core can't read, is started afresh: no server reads mapping 1, so nothing in them could sync again.
- The Mac sends synced settings when user defaults change, comparing with the last ones sent or taken, so a setting it doesn't understand from another device is never written back.
- On Android, text typed in an open note while a change from elsewhere is on its way is typed again into it (`retype` in `format/Changes.kt`), rather than waiting for step 8. Keys arriving in bursts of a few milliseconds can still lose one; typing at a person's pace didn't.
- The apps' hosts remove a storage key's folders once they're empty, so signing out leaves no empty folders behind.
- The server's image is built from the repository's root: `docker build -f apps/server/Dockerfile -t goby-server:dev .` (`apps/server/CLAUDE.md`).

### Taken over from Markdown characters

Decided 2026-12-12: [markdown-characters](../old/markdown-characters.md) ends with the Mac, and its remaining work comes here, so it's written once instead of in Swift, Kotlin and TypeScript first.

- **Step 2 is sync mapping 2**, Automerge's block model, as that initiative's storage spike found ([long/2026-12-05-automerge-storage-spike.md](../long/2026-12-05-automerge-storage-spike.md)): each paragraph starts with a block holding its style. With it come protocol 2 (older apps stop syncing; the promise to keep older protocols is already gone), the server reading mapping 2 (the WebAssembly build replacing `mapping.ts`, moved up from "Later"), and turning back on the two server tests skipped since then (`mapping.test.ts`, "every app's documents read as their notes", and `api.test.ts`'s export). The Mac's automerge-swift fork never gets block reading: the Mac moves to the core's mapping instead.
- **Android's editor keeps styles beside its text** once the core's model gives it formatVersion 2 notes in memory (steps 4–5). Until then Android converts at the file (`FormatV2`), as it does today. `NoteEditText` and `Styler` draw styles from spans instead of hiding marks, with the Mac's rules: typed triggers thrown away, a heading retyped whole keeps its anchor, Backspace joining lines keeps the above line's style.
- **Until step 2, unknown line styles don't sync**: mapping 1 can't carry them.

### Storage

- The core owns storage, so every app reads and writes notes through it. Markdown folders are [Goby Monitor](../apps/monitor.md)'s business (Mac, Windows, Linux). **Later, the apps watch their own notes' JSON files** (decided 2026-12-14, "Decided (2026-12-14)"): an edit made to one outside Goby goes into the note through the engine, so it reaches everyone in the note. Not built yet.
- Storage is an interface, not file access inside Rust: Android reaches folders outside the app through Kotlin, and the web has no files.

### Why the mapping comes first

- Android's sync is blocked on `automerge-java` 0.0.9, which can't give a change a commit message ([server-sync](../old/server-sync.md), step 5), and it would like `utf16-indexing`. A core that uses the `automerge` crate directly avoids both, so step 2 replaces that initiative's Android work instead of patching `automerge-java` (decided 2026-12-12).
- The mapping is self-contained, already has fixtures, and exists three times today.

### Step 1: what the spike answered

Done 2026-12-13; the details are in [long/2026-12-13-rust-core-spike.md](../long/2026-12-13-rust-core-spike.md). In short: the core is 3–4 MB on each platform (nearly all Automerge), smaller on Android than automerge-java's 6.4 MB. It builds in about a minute from cold and seconds after. It runs beside each app's own Automerge library. Its text positions are UTF-16 through Automerge's `utf16-indexing`. `samod` is the Rust automerge-repo, and sync moves onto it (decided below). Qt is still open, for step 7. Still to do before an app calls the core: Android's device tests against it, and 32-bit Android (build it, or ship 64-bit only).

The questions it set out with:

- What binary size the core adds on each platform, and how long builds take.
- Whether to keep `automerge-repo` (and its Swift and Java versions) for networking, with the core handing over documents as bytes, or to move sync into the core using a Rust `automerge-repo` implementation. Check what exists and how mature it is.
- How the Mac's checks (`GobyChecks`) and Android's device tests run against the core.
- How Rust connects to Qt: `cxx-qt` or a C interface.

## Decided (2026-12-11)

1. **Every app uses the core, the Mac and iOS included.** The point is one backend, not two. The Mac's `GobyCore` and `GobySync` are replaced step by step (each step tried on Android first). iOS doesn't start on `GobyCore`: it starts once the core covers the model and widgets (step 6), after Windows.
2. **Windows and Linux share one Qt front end.** Compose for Desktop's advantage was reusing Android's Kotlin model, which the core makes moot. Qt's text documents take inline objects (`QTextObjectInterface`) on U+FFFC, as Goby does. Still to settle in the Windows and Linux specs: Qt Widgets or QML (Widgets' text editing is more mature), and linking Qt dynamically to stay within the LGPL. Qt can't keep a window above others on Wayland: that's the compositor's call.
3. **The editing rules move into the core** (with Windows at step 7, decided 2026-12-14; first planned for step 8, with iOS), so Enter, Tab, auto-pairing, break-out and the rest behave the same everywhere. With them:
   - **Undo is the core's**, since it makes the edits. A text view's own undo (Android's snapshot stack included) goes.
   - **Text being composed stays native:** while someone composes a character (an input method, or a long-press accent), the text view handles it alone and only the finished text goes to the core. Each front end's adapter does this, and phones are where it's tested hardest.

4. **When (2026-12-12):** after Markdown characters, with the mapping first so it carries Android's sync, then the model before Windows, then iOS. P2P and Monitor are aspirational.

## Decided (2026-12-13)

1. **Protocol 2 goes ahead** with mapping 2. Nobody relies on sync yet, so older apps simply stop syncing until they're updated.
2. **Sync moves into the core, on `samod`**, so every client syncs with the same code: Android first (instead of `automerge-repo-java`), then the Mac (instead of `automerge-repo-swift` and `RepoTransport`), and later iOS, Windows and Linux. The core speaks `/api/ws` itself. The server keeps JavaScript's `automerge-repo`, which `samod` is built to be compatible with. Where something can't be the same across platforms, the reason gets written down here. Check `samod` against the real server early in step 2. If it can't do the job, come back to Piper before falling back to the platforms' repos.
3. **The core trusts what the device trusts** (`rustls-platform-verifier`): the Keychain on Apple platforms, the system and user certificates on Android. A self-hosted server with its own certificate keeps working when an app moves onto the core.
4. **Android ships 64-bit only** (arm64-v8a, and x86_64 for the emulator). Google Play requires 64-bit, and 32-bit-only phones are rare and old.

## Decided (2026-12-14)

1. **Step 3: Automerge documents are the library, with a JSON copy beside each** (option C of three: the JSON files as the library with Automerge only sync's record; Automerge only; or Automerge with a JSON copy). Each note's Automerge documents are the note, for every user, synced or not, and keep its history. After each save the core also writes the note's JSON file as today's, byte for byte, so notes stay readable and recoverable with ordinary tools; it's never read back except to recover a note or (below) to take in an edit made to it. One copy is the truth, so the two can't disagree as the JSON file and the sync documents can today. The benefit comes with step 8's edit API, when each edit becomes an Automerge change rather than a diff of the whole note, so it's **built before step 8**, not before Windows: Windows uses the core's library through its storage interface either way. Existing libraries are migrated once (synced ones already have their documents).
2. **The apps watch their notes' JSON files** (later, with or after step 3): when one changes on disk from outside Goby, the core reads it, diffs it against the note and applies the difference through the engine as an edit, so it shows up in live editing on every device. People can edit notes by editing the JSON files. With the platform's file watcher (inotify on Linux, FSEvents on the Mac, the Windows equivalent: Rust's `notify` crate, as Monitor's). The core must tell its own writes from others' so it doesn't take in what it just wrote. *To decide when built: whether the phones watch too (an Android app's files are private to it, so only on rooted or debug devices).*
3. **Step 3 includes the links table** for [Linked from](../features/linked-from.md): the core keeps which notes link to which notes and headings, updated in the background whenever a note is saved or synced, and tells the apps which chips to redraw when a note is renamed, trashed or deleted. The feature spec's "How the core keeps it" is the brief. The apps' lists come after, each in its own app spec.

## Changes

- 2026-12-11 — Proposed: a Rust core with native front ends, the engine/front-end boundary, and the steps.
- 2026-12-11 — Decided: the Mac and iOS use the core too, Windows and Linux share a Qt front end, and the editing rules and undo move into the core. Whether and when to start is still open.
- 2026-12-12 — Note storage moves into the core (step 2.5), with no file watching in the apps; P2P sync (step 10) and Stickler Monitor (step 11) added.
- 2026-12-12 — Decided when: steps reordered around the roadmap (Android sync on the core's mapping, then the model, Windows, iOS); the editing rules move in with iOS; P2P and Monitor aspirational.
- 2026-12-12 — Takes over Markdown characters' last steps: sync mapping 2 (blocks) and protocol 2 in step 2, with the server's WebAssembly reader moved up; Android's editor without markers with the core's model.
- 2026-12-13 — Step 1 done: `core/` with UniFFI bindings in the Mac's checks and Android's unit tests, a WebAssembly build for Node, and the build scripts. See [long/2026-12-13-rust-core-spike.md](../long/2026-12-13-rust-core-spike.md).
- 2026-12-13 — Decided: protocol 2 with mapping 2, and sync in the core on `samod` for every client.
- 2026-12-13 — Step 2 started: `samod` checked against the server, mapping 2 and protocol 2 written down, the mapping in the core with its fixtures, and the server reading notes through the core's WebAssembly build.
- 2026-12-13 — Step 2: the sync engine and HTTP API in the core, on `samod`, tested with two devices through a real server.
- 2026-12-13 — Decided: the core trusts the device's certificates; Android is 64-bit only.
- 2026-12-13 — Step 2: the rest of sync in the core (the session, `/api/live`, pausing, synced settings, the whole HTTP API), and its UniFFI API.
- 2026-12-13 — Step 2: the Mac moves onto the core's sync, without automerge-swift; Android was already on it.
- 2026-12-13 — Step 2: Android tried on a phone; text typed while a change arrives is kept, and signing out leaves no empty folders.
- 2026-12-13 — Step 2: images in a change from elsewhere are fetched when it arrives (they were only at catch-up), and go up before the change that uses them; checked between two accounts sharing a note, on the core, the Mac and Android.
- 2026-12-13 — Step 2 done and merged ([long/2026-12-13-sync-on-the-core.md](../long/2026-12-13-sync-on-the-core.md)).
- 2026-12-13 — A fold whose saved cursor points into another text object (an upgraded note's) is dropped instead of aborting the app: Automerge 0.12 panics on one, which the core now catches (it unwinds rather than aborts, at about 1.2 MB more on the Mac). `shortcut:` until Automerge returns an error; the server's WebAssembly build can't catch it, so `stickler-server export` can still fail on such a note.
- 2026-12-13 — Released in 0.6, with sync fixes in 0.6.1 ([long/2026-12-13-sync-fixes-after-deploying.md](../long/2026-12-13-sync-fixes-after-deploying.md)). Step 3 (storage) waits until after step 6; step 4 started.
- 2026-12-13 — Step 4: note files are read and written by the core on the Mac, Android and the server; it matched the Mac byte for byte on 212 real notes.
- 2026-12-13 — Step 5: the core holds the open notes (`NoteLibrary`) and gives titles, previews, tags and search; Android is on it.
- 2026-12-13 — Step 5: the open note in the core (`OpenNote`), mirrored from the Mac's editor; fenced code blocks come from it. The Mac goes before Android for the editors' parsers.
- 2026-12-13 — Step 5: folds come from the core's open note on the Mac.
- 2026-12-13 — Step 5: quote runs and numbering come from the core's open note on the Mac too.
- 2026-12-13 — Step 5: the Mac's Swift parsers for quotes, folds and numbering are gone; every caller asks the core.
- 2026-12-13 — Step 5: the Mac on the open note; the plan for Android written down for the next session ([long/2026-12-13-open-note.md](../long/2026-12-13-open-note.md)).
- 2026-12-13 — Step 5, Android stage 1: notes are formatVersion 2 in memory, and the editor keeps line styles beside its text, with the Mac's editing rules; tags are objects.
- 2026-12-13 — Step 5, Android stage 2: the open note mirrored in the core, which gives the editor its code blocks, folds, quote runs and numbering; sync-thread aborts fixed.
- 2026-12-13 — Step 5, Android stage 3: paste and export read and write line styles, with the export's structure from the core.
- 2026-12-13 — Step 6 started: what widgets show is worked out by the core on every platform (`core/src/widgets.rs`); the Mac's and Android's engines are gone.
- 2026-12-13 — Step 6: widgets cost a quarter of what they did in long notes (lines remembered by their text); the display model and an action for options, used by Android.
- 2026-12-14 — Android's stages 1–3 of step 5 and step 6 so far merged into `main` and released in 0.7 (with Android's bug fixes in 0.7.1).
- 2026-12-14 — Step 3 decided: Automerge documents as the library, with a JSON copy beside each, built before step 8; later, the apps watch their notes' JSON files and apply outside edits through the engine.
- 2026-12-14 — The server-sync initiative moved to `old/`: what it left open is in features/sync.md, sharing.md and paste-widget.md, and here (a fake-server test for the engine).
- 2026-12-14 — Step 4 done: the Mac's formatVersion 1 conversion is the core's, and the core normalises tables, links, stamps, tags and checklist marks as the Mac's decoder reads them.
- 2026-12-14 — Step 5 done: fenced code blocks are the core's on every platform; what's answered about one line stays native on purpose, with Windows to call the core's.
- 2026-12-14 — Step 3 includes the links table for [Linked from](../features/linked-from.md).
- 2026-12-14 — Step 6 done: tables of contents, `:paste`'s placement (in the text and in table cells), the Mac's chips on the display model, its options through `widget_with_option`, and a tap on a widget's arrow (`widget_turned`) are the core's. Windows (step 7) is next.
- 2026-12-14 — Step 7: Windows' spec written, proposing that the editing rules and undo move into the core at the start of step 7 rather than with iOS (to decide).
- 2026-12-14 — Decided: the editing rules and undo move into the core at the start of step 7, with Windows as the edit API's first user, rather than at step 8 with iOS.
- 2026-12-14 — Decided: Qt reaches the core through `cxx`.
- 2026-12-16 — Step 7: the edit API's architecture written, as an initiative of its own ([edit-api.md](../old/edit-api.md)).
- 2026-12-16 — Step 7: the edit API's phase 1 (the model, undo and the basic rules) done in the core.
- 2026-12-16 — Step 7: the edit API's phases 1–3 done (the core's editor, `core/cxx`, and Windows' first editor on it), unmerged.
- 2026-12-16 — Step 7: the edit API's phase 4 (changes from elsewhere) done, unmerged.
- 2026-12-16 — Step 7: the edit API's phase 5 begun, the Mac first: its note text is edited through the core.
- 2026-12-17 — Step 7: the edit API's phase 5 done on the Mac: tables' cells, pasting, the lists under the caret and the Markdown export are the core's too.
- 2026-12-17 — Step 7.5 added: step 3 (the core's Automerge documents as the source of truth) completed after Windows and before iOS.
- 2026-12-20 — Step 7: the edit API is done, with Android on it too (its phase 5), and ready to merge; Windows goes on with what's around the note. Steps 4–6 noted as released (the Mac's 0.7.2, Android's 0.7.3).
- 2026-12-20 — Step 7: the edit API merged into `main` (the Mac's 0.7.3, Android's 0.7.4), its initiative moved to `old/`; Windows' front end goes on.
- 2026-12-21 — Stickler is now Goby. See [long/2026-12-21-rename-to-goby.md](../long/2026-12-21-rename-to-goby.md).
