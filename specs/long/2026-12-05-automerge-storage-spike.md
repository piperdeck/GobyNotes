# Automerge as the only stored form of a note: spike

2026-12-05, branch `cross-platform/formatting/spike`. Part of [initiatives/markdown-characters.md](../initiatives/markdown-characters.md).

**The question.** Markdown characters are leaving the note's text, which forces a format migration. Piper asked whether, while migrating anyway, notes should be stored differently. A database came up first. The stronger candidate was making the Automerge document the only stored form, since Automerge's rich-text model (marks for formatting, blocks for paragraph styles) matches the formatting/text-style split one for one, and would remove the JSON ↔ Automerge mapping that runs on every save.

**The code.** `spikes/automerge/`: `jvm/src/Mapping2.kt` (the block model), `Merges.kt`, `Costs.kt`, `Blocks.kt`, and `server/blocks.mjs` (JS Automerge 3.5.0 as the reference). Run with `jvm/build/install/spike/bin/spike roundtrip2|merges|costs|blocks` after `gradlew -p jvm installDist` (see `run.sh`).

## Recommendation

- **Yes to blocks, no to Automerge as the only stored form, for now.**
- **The block model is clearly better,** and it fits the taxonomy exactly. Make it the sync mapping's shape (mapping version 2).
- **Line styles in the JSON format follow the same shape:** text without markers, and each paragraph's style beside it.
- **Keep JSON files as what each app stores.**
  - The merge benefits come from blocks in the shared document, and the mapping gives us those either way.
  - What dropping JSON would add (no mapping step on save) isn't worth its costs: loading is about 30× slower before rendering and 80× with it, so All Notes would need an index; files become binary; and the Mac would need our own Automerge build.
- **Revisit** if live editing makes the mapping step a bottleneck.

## 1. Blocks in the bindings

Both apps sit on Automerge's Rust core 0.7.2, which has the whole block API (`split_block`, `join_block`, `replace_block`, `update_spans`, `spans`). Underneath, a block is a map inserted into the text, shown as U+FFFC in it, with `type`, `parents` and `attrs`.

- **Android (automerge-java 0.0.9):** no block API, but none is needed.
  - Writing: the plain `insert(text, i, ObjectType.MAP)` makes the same operation `split_block` does, and JS's `spans()` reads the result as blocks.
  - Reading: `get(text, i)` returns the map.
  - So Android can do blocks today without changing the library.
- **Mac (automerge-swift 0.7.2, our fork):**
  - Writing is easy: the generated UniFFI layer has `splitBlock`/`joinBlock` and the prebuilt binary includes them, so the fork only needs a public wrapper in `Document.swift`.
  - Reading isn't: `get(obj:index:)` and `insertObject` refuse text objects (`assert_list` in `rust/src/doc.rs`), and there's no `spans`.
  - Fix: allow text in `get_in_list`, or expose `spans`. Either is a Rust change, so the fork has to build and host its own `automergeFFI.xcframework` instead of upstream's prebuilt one.
- **Readers must accept two encodings of a block's strings:** JS writes `type` as an Automerge text, Java writes a plain string.
- **Found along the way:** automerge-java stores `NewValue.integer` values as floats (`F64`). The JSON writer prints `14.0` as `14`, which hid it. Readers must treat numbers as doubles.

## 2. The model

- **The text holds only what's shown.** Every paragraph starts with a block, which replaces its `\n` and its marker or heading marks. Tabs stay in the text.
- **Block types and attrs:**
  - `type`: `paragraph`, `heading`, `bullet`, `checklist`, `quote` or `numbered`.
  - `attrs`: `level` and `checked`, plus the paragraph's own data, which no longer needs a mark on its first character: the numbered item's `numlist` options, its heading `anchor`, `collapsed`, and the smart-checklist `checklistItem`.
- **Code blocks:** lines in a code block are `paragraph` blocks with their text untouched, so fences and backticks stay text.
- **Formatting and objects** work as in mapping version 1.
- **The result:** all 12 fixtures go into the model and come back as their formatVersion 1 note byte for byte, both in memory and after save and load. Their Markdown export is therefore unchanged too. JS reads every block with its type and attrs.
- **One catch, for the editors:**
  - Marks expand after, so a block inserted where a formatting run ends takes the run's mark.
  - Converting a note: insert the block after the `\n`, then delete the `\n`.
  - Pressing Return: an editor must make sure the new block and the text after it don't inherit the mark.

## 3. Merging

Two devices fork one note ("Shopping / • milk / • eggs"), edit at once and merge. The marker model's edits are as small as a text diff makes them, as the Mac's `updateText` would.

| Scenario | Markers in text (mapping 1) | Blocks |
| --- | --- | --- |
| A makes milk a checklist, B a quote | `[ ] > milk` (the quote mark left as literal text) | `[ ] milk` (one style wins) |
| A types "oat " before milk, B makes it a heading | `# oat milk` | `# oat milk` |
| A makes the H1 an H2, B an H3 | `#### Shopping` (an H4 nobody chose) | `### Shopping` (one choice wins) |
| A presses Return in mi\|lk, B checks milk | `[x] mi` / `• lk` | `[x] mi` / `• lk` |
| A joins eggs onto milk, B checks eggs | `• milk[x] eggs` (box characters left in the text) | `• milkeggs` (the check goes with the line) |

Both devices agree in every case. Markers in text turn concurrent style changes into stray characters; blocks never do, because a style is one value that the last writer sets.

## 4. Cost

JVM (automerge-java 0.0.9) on an Apple M1. The Mac's Swift binding would differ in speed, not size. The note is `text.json` (1,002 bytes as JSON; 1,774 bytes as a fresh document).

| Keystrokes (9 in 10 add a letter) | Keystrokes per change | Saved document | As JSON | One change | Full save |
| --- | --- | --- | --- | --- | --- |
| 1,000 | 1 | 5,891 bytes | 1,761 bytes | 0.12 ms | 0.34 ms |
| 1,000 | 50 | 5,953 bytes | 1,839 bytes | 2.44 ms | 0.31 ms |
| 10,000 | 1 | 44,070 bytes | 9,138 bytes | 0.14 ms | 1.83 ms |
| 10,000 | 50 | 44,107 bytes | 9,038 bytes | 4.71 ms | 1.68 ms |

- **Size:** documents run about 3–5× the JSON, growing with history, whether changes are per keystroke or batched. Small in absolute terms.
- **Edits and saves** are well inside the Mac's 8 ms typing budget.
- **Loading a library** (each note with 1,000 keystrokes of history):

| Notes | Load and render each document | Load alone | Parse JSON |
| --- | --- | --- | --- |
| 70 | 173 ms | 68 ms | 6 ms |
| 1,000 | 2,314 ms | 946 ms | 29 ms |

  Rendering is slow because every block is a separate call into the native library; `spans` would batch that. Even so, All Notes over Automerge-only storage would need an index of titles and previews kept beside the documents, which is a second stored form again.

## 5. What Automerge-only storage would lose

- **Readable files:** debugging a note means a tool, not a text editor.
- **The fixtures as the contract:** they'd have to stay JSON anyway, as an interchange form every app converts to and from, so the mapping wouldn't disappear, only move.
- **Cheap local-only notes:** every note, synced or not, would carry its CRDT history.
- **Unknown-data rules:** they would need restating for Automerge maps. That's easy (maps keep unknown keys naturally), but it's another rewrite of `format/NoteFormat.md`.

## What formatVersion 2 should be, then

- **JSON files stay what apps store:** text without markers, plus `styles` per paragraph, as the initiative proposes.
  - Store the numbered item's options in its `styles` entry.
  - Consider moving `anchors`, `collapsed` and smart-checklist items there too, so the JSON matches the blocks one for one.
- **Sync mapping version 2 is the block model above.**
- **Android can write and read blocks now; the Mac's fork needs reading added** (`get_in_list` allowing text, or `spans`), with our own xcframework build. Do that first, since it's the one external dependency.
