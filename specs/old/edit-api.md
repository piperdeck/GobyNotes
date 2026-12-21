# Initiative: the edit API (the editing rules and undo in the core)

*Finished and merged into `main` on 2026-12-20 (Mac 0.7.3, Android 0.7.4). What it left open is now in the app specs: [android.md](../apps/android.md) ("Editing"), [windows.md](../apps/windows.md) (under each feature) and [macos.md](../apps/macos.md). Read this for the design and its history.*

## Phases

Each phase leaves every app building; all of them are on `cross-platform/rust-core/changes-6`, merged once phase 5 is done (decision 4). The details are under "Phases in detail" below.

| # | Phase | State |
| --- | --- | --- |
| 1 | **The model and the basics**: `NoteEditor` (content, changes, undo with grouping), the test notation, and typing, Return, line breaks, deleting, triggers, lists, indentation, moving lines and pairing; UniFFI and `edit_speed.rs` | Done 2026-12-16 ("Phase 1: where it's got to") |
| 2 | **Qt on it**: the `cxx` bridge (`core/cxx`) and `apps/desktop/`'s first editor, built on the Windows VM | Done 2026-12-16 ("Phase 2: where it's got to") |
| 3a | Deleting words, formatting, inline code, text styles, checking items, numbered labels | Done 2026-12-16 ("Step 3a: where it's got to") |
| 3b | Folding | Done 2026-12-16 ("Step 3b: where it's got to") |
| 3c | Objects: tags, stamps, links, images, widgets, the widget list | Done 2026-12-16 ("Step 3c: where it's got to") |
| 3d | Paste and copy, the Markdown export | Done 2026-12-16 ("Step 3d: where it's got to") |
| 3e | Smart checklists | Done 2026-12-16 ("Step 3e: where it's got to") |
| 3f | Several cursors | Done 2026-12-16 ("Step 3f: where it's got to") |
| 3g | Math: boxes, Tab between numbers, renaming, `@` operations | Done 2026-12-16 ("Step 3g: where it's got to") |
| 3h | Tables, each cell an editor of its own (decision 5) | Done 2026-12-16 ("Step 3h: where it's got to") |
| 3 | The widget character becomes `;`, with a setting | Done 2026-12-16 in the core and on the Mac; no setting yet on Android or Windows |
| 4 | **Changes from elsewhere** (live editing and sync) through the editor, with undo moved through them | Done 2026-12-16 ("Phase 4: where it's got to") |
| 5 | **The Mac** moves onto it: its rules and undo go | Done 2026-12-17 ("Phase 5: where it's got to") |
| 5 | **Android** moves onto it | Done 2026-12-20 ("Android: where it's got to") |
| — | **The merge** into `main` | Ready, when Piper asks ("Handover") |

## Goal and state

**Goal:** what an edit does to a note is decided once, in the core, for every app. The editing rules are the core's: Enter in a list, Tab, auto-pairing, typing triggers, joining lines and the rest. So are undo and redo. A front end draws the note, reads the keyboard and the input method, and applies the changes the core gives back. It's the first part of the [Rust core](rust-core.md)'s step 7, so the Windows editor ([windows.md](../apps/windows.md), decision 1) is built on it instead of porting the rules to C++. iOS (step 8) is its second user, and Android and the Mac move onto it after Windows.

**State (2026-12-20):** architecture decided; **phases 1–5 done**: every rule, and changes from elsewhere, in the core, and Windows, the Mac and Android on it. Branch `cross-platform/rust-core/changes-6` (worktree `.worktrees/edit-api`), **ready to merge when Piper asks** (decision 4). Start from "Handover".

The rules are the core's alone now. (They began as about 9,000 lines of Swift in the Mac's `NoteTextView`; where this spec calls the Mac's code the reference, that's the code before phase 5, in `main`.) The core's `OpenNote` still mirrors the text on screen on the Mac and Android to answer questions about structure (code blocks, folds, numbering, widgets), and decides nothing.

## Handover (for the next session)

**Where things stand (2026-12-20).** Phase 5 is done: Android moved onto the editor on 2026-12-20 ("Android: where it's got to"), after the Mac. Everything is committed on `cross-platform/rust-core/changes-6`, and nothing is half done. Windows was built, checked (29 Qt checks) and installed on the VM on 2026-12-20, with the core as it is now. The branch has all of `main` as of 2026-12-17 (`dec55e8`). Nothing has been pushed or merged into `main`.

**What's next: the merge,** when Piper asks. Merge `main` into the branch again first, run `scripts/check-all.sh` and Android's device tests, then merge with `--no-ff` as `specs/project.md` says: the changelogs (Mac, Android, Windows' isn't released), and the specs (this initiative moves to `old/` once what's left below is recorded in the app specs, or done). After the merge, Piper's Mac and Pixel get the new builds (`apps/macos/CLAUDE.md`; Android's `scripts/build.sh` with `ANDROID_SERIAL` set to the Pixel's serial), and the `stickler` emulator is shut down. Left for later, none of it blocking: under "Android: what's not done", and Windows' under "Left out of phase 3". After the merge, Windows goes on with what's around the note, which the editor's work left aside: All Notes (designed in `specs/apps/windows.md`, "All Notes", not built), settings, sync and the note window's own bar (`windows.md`, "What's built").

**Work in the worktree** `.worktrees/edit-api`, never the main checkout.

**The code:**

- `core/src/editor/`: `mod.rs` (`Editor`, `Input`, `Edit`, `Settings`, undo; `input` is the way in, `act` does one at one cursor), `content.rs` (the model and `Change`), and a module per feature: `editing.rs`, `triggers.rs`, `lists.rs`, `indentation.rs`, `pairing.rs`, `formatting.rs`, `checklists.rs`, `smart_checklists.rs`, `cursors.rs`, `math.rs`, `tables.rs`, `folding.rs`, `objects.rs`, `paste.rs`, `markdown.rs` (export, import, plain), `received.rs` (changes from elsewhere), `recorded.rs` (edits a text view made itself). `ffi.rs` is UniFFI's (Swift, Kotlin), `tests.rs` the notation and every test. `core/cxx/` is the `cxx` bridge for Qt: keep it and `ffi.rs` in step. (Windows doesn't have `pasted_cells`, `cell_completion`, `imported`, `record`, `settle` or `note_markdown`, since nothing there needs them yet; `PasteRich` is there for when it reads HTML.) `core/tests/edit_speed.rs` measures a keystroke.
- `apps/desktop/src/`: `NoteEdit` (the editor, for a note or a cell), `Text` (the core's changes put in a document, shared with cells), `TableView` (a table, its cells and its cursors), `Objects` (objects drawn), `Bridge.h`, `main.cpp`. Checks in `tests/EditorChecks.cpp`. Its `CLAUDE.md` says how to build in the VM.

- `apps/macos/Sources/SticklerKit/NoteTextView+Editor.swift` is the Mac's adapter, and `TableView+Editor.swift` its tables' cells'.
- `apps/android/app/src/main/java/app/stickler/android/editor/NoteEditText.kt` is Android's adapter (its tables' cells too); `ui/TableEditor.kt` the table screen.

**Checking it:**

| What | How | Now |
| --- | --- | --- |
| The rules | `cargo test --lib editor`, in `core/` | 99 pass (143 with the rest of the core's) |
| The bridge for Qt | `cargo test -p stickler-core-cxx` | 4 pass |
| Speed (budget: 1 ms a keystroke) | `cargo test --release --test edit_speed -- --ignored --nocapture` | 0.05 ms in a 44,000-character note; 1.1–1.3 ms with 400 Done sections; 1.5 ms in 2,400 lines of math, with 0.3 ms more for what's drawn. A change from elsewhere: 2.8 ms in the 44,000-character note with over 200 undo steps |
| Windows | commit, then `ssh wvm "cd /d C:\src\stickler && git pull -q && apps\desktop\scripts\install.cmd"` | 29 Qt checks passed on 2026-12-20 |
| The Mac | `core/scripts/build.sh mac`, then `swift run SticklerChecks` in `apps/macos`; `server-sync` for three Macs on a real server; typing speed as `macos.md` says | 655 pass; server sync passes; 7.0–7.7 ms a keystroke in a note with a table, 7.5 ms in its cells (budget 8) |
| Android | on the `stickler` emulator (`specs/apps/android.md`, "Building and testing"): `core/scripts/build.sh android`, then `./gradlew :app:connectedDebugAndroidTest -x buildRustCore` and `:app:testDebugUnitTest -x buildRustCore` in `apps/android`; typing speed is `TypingPerf` | 27 device checks pass (in a debug build every edit compares the view with the core, `verifyCore`); unit tests pass; 699 ms a keystroke in a 44,000-character note on the emulator's debug build, against 714 ms before the move (nearly all of it the `Styler`, a known gap) |
| Every app, after a change to `format/` | `scripts/check-all.sh`, with `ANDROID_HOME` set to the `sdk.dir` in the main checkout's `apps/android/local.properties` (copied into this worktree on 2026-12-20; Git ignores it) | all passed on 2026-12-20 (Android's unit tests, not its device tests; Windows isn't in it) |

`cargo` is rustup's: `export PATH="/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:$PATH"`. **Install on the VM after every change to the Windows app** (Piper, for this whole initiative). The Mac and Android aren't installed from this worktree unless Piper asks. (Piper has had the Mac's build of 2026-12-16 installed since 2026-12-17, with a backup of the notes, settings and the 0.7.2 app in `~/Documents/stickler-mac-backup-20261217-114834`. It's without that day's work.)

**How each step has gone**, as a pattern: read the feature's spec and the Mac's code for it (the reference); port the rules into a module of their own, and the Mac's checks into `tests.rs` (which also undo, redo and replay); expose it through `ffi.rs` and `core/cxx`; then the Qt side with a check or two; install; and write "Step 3x: where it's got to", with the choices made without asking and what's not done.

**Seeing it.** The Qt checks run offscreen with no fonts, and don't catch how things look: pictures found circles drawn filled, a triple-click taken wrongly, and slivers beside frozen rows. Copy the checks with a throwaway one added to the VM (`e.grab().save(…)`), run `build.cmd` with `QT_QPA_FONTDIR=C:\Windows\Fonts`, copy the picture back with `scp`, and `git checkout` the file in the VM afterwards.

**Not checked by anyone yet:**
- Android on Piper's Pixel, and by hand with Gboard for more than a few words (on the emulator on 2026-12-20: a sentence typed with Gboard's keys, a table's cell edited, undo). Above all: autocorrection replacing a word, swiping words, deleting a word by holding Backspace, and dictation.
- The app by hand on the VM's desktop, since 3e. Above all: Alt+click, let go of Alt, then type. Windows may take the released Alt as opening the window's menu and swallow the first key.
- How several cursors in a table look (their checks pass; no picture was taken).
- The x64 build, since phase 2.
- The Mac's work of 2026-12-17 by hand: tables' cells and their styles (pictures were looked at: `snapshot`'s `note-table-styles`), pasting, and the lists under the caret; and composing with a real keyboard or input method (the checks set marked text themselves).
- Changes from elsewhere against a real server: the Windows app has no sync yet, so `receive` is checked only by tests.

**Left out of phase 3**, under each "Not done" below. The larger ones are Windows', and wait for other parts of the app: images (shown as a file's name everywhere), clicking objects (a widget's options, a stamp's date, opening a link), the Settings window (so smart checklists are off, and a note that relies on the setting has its Done sections taken apart when it's opened and edited), a `:paste` collecting, and HTML in and out of the clipboard.

**Waiting for Piper.** The choices still "to confirm" under 1, 2, 3a–3e and 3h below; nothing depends on them. Confirmed so far are marked so.

## The shape

```
front end (Qt, AppKit, Android, UIKit)            core (Rust)
  keys, typing, IME, clicks, menus  ── Input ──▶  NoteEditor
                                                    content: text, formatting, objects, lines
                                                    rules (one module per feature)
                                                    undo and redo
  applies the changes, draws        ◀── Edit ───    structure (OpenNote's answers)
  selection and caret                               note JSON for saving and sync
```

- **The core owns a note's content while it's open.** `NoteEditor` holds the text, its inline formatting, its objects and each line's data. The front end's text view is a copy of the editor's content that it draws. It changes only by applying edits from the core, so the two can't drift apart. Today it's the other way round: the editor's text is the truth and `OpenNote` is its mirror.
- **One call per input.** The front end sends one `Input` (a key, typed text, a command) and the selection, and gets back one `Edit`: the changes to apply in order, and the selection afterwards. Never the whole note ([rust-core.md](rust-core.md), "API rules").
- **Positions are UTF-16 offsets**, as everywhere in Stickler.
- **Plain records across the boundary**, so the same API goes through UniFFI (Swift, Kotlin) and `cxx` (C++), with no callbacks in the hot path.

## The content

What `NoteEditor` keeps, loaded from the note's JSON (`format/NoteFormat.md`) and written back to it:

- **Text:** UTF-16, objects on U+FFFC.
- **Formatting:** ranges by *kind*, a string: `bold`, `italic`, `strikethrough`, `highlight-<color>`, as a table cell's `formatting` names them. A kind the core doesn't know is kept, and moves with the text like any other. Each kind's ranges are sorted and never overlap.
- **Objects:** each U+FFFC's object, as its JSON and the list it belongs to (`links`, `images`, `widgets`, `tables`, `stamps`, `tags`, `checklist`). The editor moves objects with their characters, and keeps their JSON whole for undo. Rules that need an object's meaning (a widget's kind, a Done header) read its JSON.
- **Lines**, split at `\n` only, as the format counts them, so a U+2028 stays inside its line. Each line has its style entry (its JSON without `line`, unknown keys and styles kept), its anchor id, and whether it's folded. Lines are data of their own, not attributes of characters, so where a line's data goes when lines are joined or split is up to the rule, never to chance.
- **Everything else in the note** (id, colour, font, dates, unknown keys) is kept untouched, and written back as it was.

Editing state that isn't content and isn't saved: the pairs' closers put in automatically (so typing the closer steps over it), where a bullet made by typing `- ` left the caret (so `[` makes it a checklist), and the undo stacks.

## The wire

**Input** (from the front end, with the selection: one or more ranges, the main one first):

- `Type(text)`: typing, an input method's finished text, an autocorrection or a dictation. Replaces the selection. It carries the formatting the typed text gets when the front end has changed it (Ctrl+B with nothing selected). Otherwise the text takes the formatting of the character before it, on the same line.
- Keys: `Return`, `LineBreak`, `Tab`, `Backtab`, `Backspace`, `Delete`, and deleting by word or to the line's start or end.
- Commands: indent and outdent, move lines up and down, delete the line with what's nested, set a text style, toggle a formatting kind, clear formatting, check or uncheck an item, fold or unfold, insert an object (a tag, a stamp, a link, an image, a widget), paste (with what was copied, in the core's own form), and replace a range (find and replace, dragging text).
- `Undo`, `Redo`.

**Edit** (back to the front end):

- **Changes**, in the order to apply them, each in the coordinates the one before left: a range replaced by text, with the inserted text's formatting and objects, and the data of every line the change touches. A change that alters only formatting or line data replaces nothing. A front end has one function that applies a change, and nothing else changes its text view.
- **The selection** afterwards.
- **Effects**: what the front end should do besides change the text, such as beep (nothing to indent), show the list of widgets (`:` typed on an empty line), unfold a section that undo changed, or scroll the caret into view.
- An input the core doesn't handle comes back empty, and the front end does nothing. Caret movement is the front end's: it's layout, and the core never sees it. Moves that depend on structure (stepping over an ellipsis, keeping the caret out of a Done section) ask the core where to go.

## Rules

One Rust module per feature, under `core/src/editor/`, each a port of the Mac's code for it, with the Mac's checks as its tests. Each rule is a function from the content, the selection and the input to changes, or nothing to let the next rule try. They're tried in the Mac's order (`insertText`, `insertNewline`, `deleteBackward` in `NoteTextView.swift`).

| Module | What it covers | The Mac's code |
| --- | --- | --- |
| `editing` | plain typing, Return, line breaks, Backspace and Delete, joining lines (the line above keeps its style), whole-line deletes | `NoteTextView.swift` |
| `triggers` | `- `, `* `, `-[`, `> `, `# `…`###### `, `1. ` and the like, ```` ``` ```` and Return, `---` and Return, Markdown habits forgiven | `applyListShortcut`, `applyNumlistShortcut` |
| `lists` | Return carrying on or ending lists and quotes, the nested line's level and marker, Backspace taking a marker off | `insertNewline` |
| `indentation` | indent and outdent with nested lines, numbered items given fresh numbering, moving lines with hopping | `shiftIndent`, `moveLines`, `indentEdit` |
| `pairing` | closing, wrapping (backticks around lines make a code block), stepping over, deleting an empty pair, smart quotes | `insertPair`, `surroundAtCursors` |
| `formatting` | toggling kinds, Clear Formatting, inline code, typing formatting, text styles | `NoteTextView` "Format menu actions", "Code", "Headings" |
| `cursors` | every input at several selections, merging cursors that meet | `NoteTextView+MultiCursor.swift` |
| `checklists` | checking, smart checklists' Done sections and copies, and the tidying after every edit, in the edit's own undo step | `NoteTextView+SmartChecklists.swift` |
| `folding` | Return and Backspace at folded lines, edits inside folded sections | `insertNewline`, `deleteBackward` |
| `objects` | inserting and deleting tags, stamps, links, images, widgets; a tag turned back into text by undo | `+Tags`, `+Stamps`, `+Images`, `+Widgets` |
| `math` | boxes, Tab between numbers, renaming variables, `@` operations | `+Widgets`, `+MathDeclarations` |
| `paste` | what's pasted, Markdown made structure, lines at the line's level, `:paste`'s writes (already `paste_edit`) | `+Paste.swift` |
| `tables` | a cell's text, edited by a `NoteEditor` of its own over the cell's one line (decision 5), with the table's cursors | `+Tables`, `TableContent` |

## Undo

- **The core keeps the stacks**, one per open editor. A step is the changes an input made and their inverses, with the selection before and after. Undo applies the inverses and puts the selection back. A front end's own undo is off.
- **Grouping is the Mac's:** a run of typing is one step, and so is a run of deleting. Any other input, a click elsewhere (the selection isn't where the last step left it) or a pause ends the run. A trigger's conversion is a step of its own after the typing, so undo gives back what was typed, as with autocorrect. The tidying that follows an edit shares the edit's step.
- **Changes from elsewhere** (live editing, sync) aren't undone: only the person's own changes are ([live-editing](../features/live-editing.md)). They go through the editor as changes, and every step on the stacks is moved through them, so its positions still fit. A step whose text was changed by someone else is dropped, along with every step under it.

## Input methods

Text being composed (an input method, a long-press accent, dictation in progress) is the front end's alone ([rust-core.md](rust-core.md), "Decided (2026-12-11)" 3). The core isn't told about it, and edits from the core wait until the composition finishes. Then the front end sends the finished text as `Type`, replacing the range the composition started from, so the core sees one keystroke. Phones are where this is tested hardest.

## Structure, saving and sync

- **`NoteEditor` answers what `OpenNote` answers** (code blocks, folds, quote runs, numbering, widgets, `paste_edit`), from its own content. For apps on the edit API, `OpenNote` is no longer a mirror. Front ends still on their own rules keep mirroring until they move.
- **Saving:** the editor gives the note's JSON for the library to save, as the front ends make it today. With [step 3](rust-core.md) (the library as Automerge documents), each undo step becomes one Automerge change with its own message, rather than a diff of the whole note.
- **Live editing:** a change from elsewhere goes into the editor as changes, not a whole note, and comes out as changes for the front end to apply. That replaces the Mac's prefix-and-suffix diff (`NoteTextView+Changes.swift`). Others' cursors are moved through it as they are now.

## Bindings

- `core/src/editor/` is plain Rust. `ffi.rs` exports it through UniFFI as a `NoteEditor` object with records for `Input`, `Edit` and `Change`.
- For Qt, a `cxx` bridge in `core/cxx/` (its own crate in the workspace, so the apps' builds don't take it), built into a static library for `apps/desktop/` with corrosion. Its types are the same records, flattened where `cxx` needs it: no enums with data, so `Input` is a kind and its fields.

## Performance

A keystroke's cost mustn't grow with the note ([editing](../features/editing.md)). Lines are an index updated by each change, not found by scanning. Formatting and objects are sorted, and found by binary search. Structure is worked out again only for what a change touched, as widgets already are. `core/tests/edit_speed.rs` (ignored, like `widget_speed.rs`) types, deletes and presses Return in a 44,000-character note. Budget: 1 ms a keystroke in the core, so a front end's 8 ms is layout and drawing.

## Testing

- **The rules' tests are the core's**, written in a small notation: a note's lines with their styles, `|` for the caret and `[` `]` for a selection, then the input, then what's expected. For example: `"- item|"`, Return, `"- item\n- |"`. Each module ports the Mac's checks for its feature, so the core starts by behaving exactly as the Mac does.
- **Undo is tested on every rule test:** undo after the input gives back the note as it was, exactly (formatting, objects and lines included), and redo gives the result again.
- **A front end tests its adapter**, not the rules: that it applies changes faithfully, and sends what was typed and composed. Qt's checks run on the Windows VM.

## Phases in detail

Each phase leaves every app building. Windows' editor waits for phase 2, and the apps on their own rules don't change until phase 5. All five happen on this initiative's branch, which is merged once phase 5 is done (decision 4).

**Install on the VM whenever the Windows app changes** (Piper, 2026-12-16, for the rest of this initiative, worktree or not): `apps\desktop\scripts\install.cmd` in the VM builds, checks, installs and starts it on the VM's desktop.

**Before any phase that builds the Mac app** (phase 5 at the latest, or any earlier one that runs the Mac's build or checks), merge `main` into this branch first: `main` has changes to the Mac's build process that this branch doesn't (Piper, 2026-12-16).

1. **The model and the basics** (done 2026-12-16): `NoteEditor` (content, changes and their inverses, undo with grouping), the notation and its tests, and the rules for typing, Return, line breaks, Backspace and Delete, triggers, lists, indentation, moving lines and pairing. Exported through UniFFI, with `edit_speed.rs`.
2. **Qt on it** (done 2026-12-16): the `cxx` bridge, and `apps/desktop/`'s first editor window: a `QTextDocument` that applies changes, sends input, and composes with the input method. Built and tried on the Windows VM.
3. **The rest of the rules:** formatting, several cursors, objects, checklists and smart checklists, folding, math, paste, and tables. Windows grows with them.
   In steps, each with Windows' editor and checks kept up with it:
   - **3a** (done 2026-12-16, "Step 3a: where it's got to"): deleting by word; formatting (toggling kinds, Clear Formatting, inline code, typing formatting, which the core keeps); text styles (headings, lists, quotes, code blocks, the text style picker); checking items (smart checklists wait for 3e); and the structure Windows draws from (numbered items' labels).
   - **3b** (done 2026-12-16, "Step 3b: where it's got to"): folding (folding and unfolding, Return and Backspace at folded lines, edits in folded sections, the caret kept out of hidden text).
   - **3c** (done 2026-12-16, "Step 3c: where it's got to"): objects (inserting and deleting tags, stamps, links, images, widgets; `:now`, `:today`, `---` and Return, the widget list and its character, below); Windows draws them.
   - **3d** (done 2026-12-16, "Step 3d: where it's got to"): paste (Markdown and rich text in, lines at the line's level, `:paste`'s writes) and copy.
   - **3e** (done 2026-12-16, "Step 3e: where it's got to"): smart checklists.
   - **3f** (done 2026-12-16, "Step 3f: where it's got to"): several cursors.
   - **3g** (done 2026-12-16, "Step 3g: where it's got to"): math (boxes, Tab between numbers, renaming, `@` operations).
   - **3h** (done 2026-12-16, "Step 3h: where it's got to"): tables, each cell an editor of its own (decision 5).
   - **The widget character becomes `;`** (Piper, 2026-12-16), in place of `:`, with a setting to choose another character ([widgets](../features/widgets.md), "Planned"). The rules that start widgets, tables, numbered lists and date stamps read it from `Settings`. Settled 2026-12-16 (widgets.md, "Planned: the widget character"): everything in the list uses it (`;now`, `;today`, `;table` too), `:=` stays; Markdown is written with the current character and read with either; the setting takes punctuation no other trigger uses; it's per device, not synced.
4. **Changes from elsewhere** (done 2026-12-16, "Phase 4: where it's got to"): live editing and sync through the editor, with undo moved through others' changes.
5. **The Mac, then Android, move onto it** (the Mac first, Piper, 2026-12-16; the Mac done 2026-12-17, "Phase 5: where it's got to"; Android done 2026-12-20, "Android: where it's got to"): their rules and undo go. (`OpenNote`'s mirroring stays: "What stays the Mac's, on purpose".) Then iOS starts on it (step 8).

### Phase 5: where it's got to

The Mac's note text moved 2026-12-16, and its tables' cells and pasting 2026-12-17. (The build installed on Piper's Mac is the one before 2026-12-17's work: "Checking it".)

- **Everything done to a note's text goes through the core:** typing, Return, Tab, deleting, lists, headings, checking, formatting, code, moving and deleting lines, several cursors, Done sections, and changes from elsewhere. `perform` sends an input with the cursors, and `apply` makes the changes that come back. About 2,200 lines of Swift went.
- **Undo is the core's.** `NoteUndoManager` stands in for the window's `UndoManager`: it asks the core, and keeps only what each step is called. Undo now outlives changes from another device, where it used to be cleared.
- **Edits AppKit or the app's own code makes to the text** (a correction, Transpose, dragging, resizing an image, a widget's options, a tag, a `:paste`'s writes) are recorded in the core as they are (`Editor::record`) and undone like the rest; `settle` then gives what follows from them. So nothing that changes the text can be missed, and code still written against the text storage works while it waits to be moved.
- **Tables' cells** (`TableView+Editor.swift`): everything typed, deleted, pasted and formatted in a cell goes through `input_at_cells`, whether there's one cursor or several, so a cell has the note's brackets, quotes and triggers. The cells with cursors in them keep one `CellCursorsEditor` until something else changes the table. Everything done at one cursor is one undo step until the cell is left; formatting, pasting and the like are steps of their own. Selected cells are formatted with `format_cells`.
- **Text styles in cells** on the Mac: typed, or from the Format menu and the title bar's picker (which offers only what a cell can have), drawn as the note's, ticked with a click without going into the cell, copied, and exported to Markdown and HTML.
- **A change to nothing but a table's contents** leaves the note's text alone (`tableChange`). Putting the table's character back in made every key in a cell lay the whole note out: 24 ms against 6.
- **Rows, columns, sizes and images** are still changed by the Mac's `TableContent` and recorded, as are highlights of a chosen colour.
- **Pasting** from other apps is `PasteRich`: the text with its bold, italic and strikethrough (from RTF), and links and stamps already made (the Mac knows other notes' titles and the format stamps are shown in), whose Markdown the core reads. `imported` gives the same for a `:paste`. The Mac's own reading of Markdown is gone.
- **Pasting into cells:** the core says which of what's pasted is cells (`pasted_cells`) and puts them in (`TableEdit::Paste`).
- **The lists under the caret** are the core's (`completion`, `macros`, `math_operations`, `variables`, and `cell_completion` in a cell), and so is what choosing a row does (`Complete`, `InsertOperation`). The app adds other notes' tags, the list's descriptions, and the keys.
- **The Markdown export** is the core's (`note_markdown`), the app giving it stamps' text (`StampWriter`) and the titles of linked notes.
- **Composing** (an input method, dead keys) stays the view's until it's finished, then is typed. In a table's cell it's recorded as it goes, as part of the cell's edit.
- **The widget character** is `;` on the Mac, with Settings ▸ Widgets to change it.

**Settled on the way, in the core** (so on Windows too, once it's built there):
- A bracket or quote that closes itself starts an undo step, so undo takes back the pair and not the typing before it. (The Mac's.)
- Lines in text typed whole (a dictation's) are body text, not more of the list they went into. (The Mac's.)
- Tags can't be bold or italic. (The Mac's.)
- Formatting put on or taken off several cells leaves one that's all code alone, unless they all are. (It used to make such a cell bold when bold came off the others.)
- Links and stamps in a pasted Markdown table's cells are kept (they were lost), and `:paste` in one is a widget. (The Mac's.)

**Decided by Piper (2026-12-16):** a table's empty edges are dropped only when no cursor is in them, anyone's. Presence doesn't say which cell a cursor is in, so a device with a cursor in a cell says it's at the table's own character, and nobody's edges are dropped from a table someone else is in. Edges are no longer dropped when a note opens either, since who's there isn't known yet. Windows and Android have this to do when they have presence.

**What stays the Mac's, on purpose:**
- **`OpenNote`**, the core's reader of a note's structure (folds, numbering, widgets, quotes), still mirrors the text on screen. It's no second set of rules, and the editor can't stand in for it: while an input method is composing, the screen has text the editor doesn't, and folds and numbers have to be placed in what's on screen.
- **Copying** (Stickler's format, RTF, and text with only highlights marked), until Copy and Paste offer a choice of plain text, Markdown or rich text ([copy-and-paste.md](../features/copy-and-paste.md), "Planned").
- **Rows, columns, sizes and images** of tables, changed by `TableContent` and recorded.

**Decided by Piper (2026-12-17):**
- Bold and the like on a selection in a cell turn its inline code back into text, as in a note.
- Lines pasted at several cursors in a table go in one to a cursor. When there are more lines than cursors, the last cursor pastes what's left as it would alone: over its own cell and the ones below, adding rows. (`Editor::lines_past`. With another cursor in the same cell, it takes one line like the rest, and what's left starts in the cell below.)

### Android: where it's got to

Done 2026-12-20, the way the Mac went: an adapter, then undo, then each command, deleting the Kotlin as its checks passed.

- **Everything done to a note's text goes through the core** (`NoteEditText`): typing, Return, Backspace and Delete, Tab, the toolbar's commands and the hardware keyboard's shortcuts, checkboxes, folds, inserting objects and tags, pasting, cutting, and changes from elsewhere (`receive`). `perform` sends an input with the selection, `apply` and `make` put the changes in, and a debug build compares the view with the core after every edit (`verifyCore`).
- **The keyboard's typing.** Android keyboards compose nearly every word, so typing is taken as the keyboard makes it: its edit goes into the text, then the characters it actually changed (keyboards send the word again with each letter) go to the core as `Type`, `Return`, or `Backspace` or `Delete` at a caret (or over what was replaced). When the core's change is exactly that, the text stays as the keyboard left it (only its formatting and lines' data come from the core), so the composing word isn't disturbed; that's nearly every keystroke. Otherwise (a trigger, a pair, a list's Return, a Done section refusing) the keyboard's edit is taken back from a copy of the lines it touched, taken before it, and the core's changes are made. So triggers and brackets happen at once, not at the end of each word, and the core sees the word's letters as they're typed.
- **Undo is the core's**, with a run of typing ended by a second's pause. Undo and redo restart the keyboard's input, since its word may have gone.
- **Edits the view makes itself are recorded:** an object changed in place (a link's fetched title as no step; an image's size, a widget's options, a stamp's date as steps), and `:paste`'s writes, which stay Kotlin (`pasteEntry`) for now.
- **Tables:** the table screen edits a cell with the core's editor for it and puts it back after every edit (`set_cell`); rows, columns, sizes and freezing are `edit_table`.
- **The lists above the keyboard** (widgets, stamps, math's operations and variables) are the core's; tags stay Android's own list. **Pasting** is the core's (`PasteNote`, `PasteRich`, `Paste`); copying stays Android's, as the Mac's does. **The Markdown export** is the core's (`noteMarkdown`), so `cell-styles.json` has its `.expected.md` now (written by the Mac).
- **Gone:** `SmartChecklists.kt`, the completions in `Completions.kt` (only `Macro` is left, for descriptions and Settings' aliases), the Kotlin export's list markers and emphasis, and `NoteEditText`'s rules and undo: about 830 lines of Kotlin in all (1,571 out, 737 in, the adapter included).
- **What changes for the person**, all decided: `;` starts widgets, `[x]` typed doesn't check an item, undo outlives changes from elsewhere, and a Done section starts collapsed (as smart-checklists.md says; Android's own code had left it open).

**Chosen without asking (to confirm):**
- What a keyboard's deletion is: one character deleted just before the caret is Backspace, just after it Delete, and anything else (a selection, a word held down) Backspace over what it deleted. So Backspace's rules (a marker taken off, an empty pair) apply to single deletes, which is what keyboards send.
- A pause of a second ends a run of typing for undo, as Android's own undo had it.
- The fixtures' expected Markdown is checked with `:` as the widget character, as the core's own fixture test does; the export writes `;` everywhere else.
- Undo in the table screen is the cell's own editor's (Ctrl+Z); the note's undo takes back the cell's edits as one step once the screen is closed.

**What's not done on Android** (none of it blocks the merge):
- A setting for the widget character (it's `;`).
- Empty edges of tables aren't dropped (`prune_table`, when nobody's cursor is in the table).
- Cells' text styles can't be chosen on the table screen, and cells outside the one being edited draw without them.
- `:paste`'s writes are still Kotlin (`pasteEntry`, `Paste.kt`), recorded; the core's `imported` would replace them, as on the Mac.
- The explanation of `:paste` shows only when it's chosen from the list, not when its name is typed with a space.

### Phase 4: where it's got to

Done 2026-12-16 on this branch; the Windows app installed on the VM with it.

- **The core** (`received.rs`): `Editor::receive` takes the note as it now is, finds what's different, makes those changes and gives them back with where the selection goes. The text is compared by grapheme (as `sync.rs` does), so changes in several places at once stay apart; then objects, formatting and lines' data. `note` has to hold what was done here too, so **the front end saves first** (as the Mac does), and waits while an input method is composing.
- **Undo:** each step keeps each change with what undoes it and the line it starts in (`Made`). A change from elsewhere isn't a step. Every step on both stacks is moved through it (`pass`: two changes to the same note, each made what it is after the other), and so are the selections undo puts back. A run of typing carries on. A step goes, with those under it, when the change is inside the text it changed, or gave the same line a different style.
- **Tables:** steps are settled cell by cell, so undoing an edit to one cell leaves what someone else did to another. A step goes when both changed the same cell, or when the table's rows or columns have changed in number since.
- **Cells being edited:** given the table and the cursors in its cells, `receive` says where those go (rows and columns put in or taken out before them, and changes to their text), or that their cells are gone. The front end opens the cell again.
- **Carets:** one stays before what someone puts in at it, and goes down with its line when lines are put in above. A caret hidden by a fold from the person's other device goes to the folded line.
- **Smart checklists aren't tidied** after a change from elsewhere: the device that made it did that, and two doing it would both move the same items. The next edit here tidies the groups it touches.
- **The bridges:** `receive`, through UniFFI and `cxx`.
- **Windows:** `NoteEdit::receive`, with the first line in view staying where it is, and the cell being edited carried on with. Nothing calls it until the app has sync. 29 Qt checks.
- Tests: 97 in all. One has two editors do anything at random, and checks that every step left fits the note exactly.

**Choices made without asking**, to confirm:
- The changes come from comparing the notes rather than from Automerge's patches. A letter typed among the same letters can be placed at another of them, which changes nothing but where a caret there ends up.
- When someone adds or removes a table's rows or columns, earlier edits to that table can't be undone, nor anything before them.

**Not done:** others' cursors, which come with sync on Windows.

### Step 3h: where it's got to

Done 2026-12-16 on this branch; the Windows app installed on the VM with it. `main` was merged in first, for the Mac's checks.

- **The format:** a table's `styles`, a grid of each cell's text style (`format/NoteFormat.md`, "Table"), with the schema, `cell-styles.json` and its sync documents. No version change: the Mac and Android keep the key, show the cells as body text, and don't write the styles in Markdown until they move onto the editor, so the fixture has no `.expected.md` yet.
- **The core** (`tables.rs`): `Table` and `Cell`, read from and written to a table's JSON, unknown keys kept. `Input::Table { at, op }` changes one (`TableOp`: rows and columns added, removed, moved, sized and frozen; cells emptied, pasted and formatted), each a step of the note's undo. `cell_editor` gives a cell an `Editor` of its own, with `is_cell` set: one line, the styles and objects a cell can have, and nothing for inputs that would make another line (`cell_input`). The front end puts it back after each edit (`SetCell`), and a run of those is one undo step, until `break_run`. `prune_table` drops empty edges as no step. `clipboard_cells` says when what's copied is cells (a table's, a Markdown table, text with tabs or lines) rather than one cell's text. Links, stamps and checkboxes in a pasted Markdown table's cells are read now.
- **Several cursors in a table** (`CellCursors`): each cell with a cursor is a line of one editor (`cell_cursors`), so what an input does at several cursors in a note is what it does here, pairs and shared-out pastes included; the lines never join (`Content::cells`, `is_cell`). `input_at_cells` puts the cells back as one change (`TableOp::SetCells`), a run of typing or of deleting being one undo step, and undo gives back where the cursors were (`Edit::cells`).
- **Widgets:** sums and counts that ignore headings skip heading cells (`TableCells.headings`), and on Windows they see tables' cells.
- **The bridges:** all of it, through UniFFI and `cxx`.
- **Windows:** `TableView` lies over the room the text keeps for a table, draws its cells from documents of their own, and puts a `NoteEdit` over the cell being edited, on the core's editor for it. So a cell has the note's typing, formatting, brackets, lists under the caret and input methods. Keys as `windows.md` designs them, cells selected by dragging or Shift, handles to select, drag and resize, a right-click menu, frozen rows and columns, and sideways scrolling. Alt+click in another cell selects its text, and in a cell that has a cursor puts a caret there; Alt+drag and Alt+double-click add a selection or a word; the arrows, Tab and Enter take every cursor along, none leaving the table. 27 Qt checks (earlier counts here included Qt Test's own start and end).
- Tests: the Mac's `TableContentTests`, and what isn't its view in `TableEditorTests` and `TableFormattingTests`, ported, with `TableMultiCursorTests` (89 in all).

**Decided by Piper (2026-12-16):**
- `↑` from a cell's first line of text (and `↓` from its last) goes to the next cell from anywhere on that line; the Mac first goes to the text's start or end.
- Text of several lines pasted in a cell becomes several rows, as on the Mac, even though a cell can hold line breaks.

**Choices made without asking**, to confirm:
- With several cursors, the lines left over for the last cell go in with line breaks between them; the Mac joins them with spaces.
- A click on a cell's checkbox ticks it without going into the cell.

**Not done:** images in cells (shown as their file's name, kept as they are) until images are drawn; a cell's `:paste` can be made but doesn't collect, like the note's; short text in a tall row doesn't slide to stay in sight; rows and columns are sized by dragging or the menu, with no keys; a drag that starts in the cell being edited selects its text only.

### Step 3g: where it's got to

Done 2026-12-16 on this branch; the Windows app installed on the VM with it.

- **The core** (`math.rs`): `:=` puts in a box for each name's value; commas typed and deleted among the names keep the values in step, and one typed before the next value goes on to it; `Input::Tab` and `Backtab` go between a math area's numbers (only its boxes, while it has any), as a selection with no change, before they indent. `Editor::completion` gives two more kinds: `operations` (`@root`) and `variables` (a name set above), chosen with `Complete`. `InsertOperation` puts one around the selection, with parentheses and ` =` where they're needed. `variable_uses` gives everywhere the variable selected where it's set is, for a cursor at each (3f renames it). `Editor::math` is what `widgets::evaluate` works out for the note's math, kept until a change.
- **The bridges:** all of it, through UniFFI and `cxx`.
- **Windows:** answers drawn after their `=` in the accent colour, the line keeping room for them (a right margin), so it wraps before one; numbers, names and boxes faintly outlined. A click on one selects it whole, a second puts the caret in it. A click on an answer selects it, for Ctrl+C. The list offers operations and variables with their values; Ctrl+. opens the operations, narrowed by typing that stays out of the note. A name selected where it's set (double-clicked or dragged over) gets a cursor at every use. 27 Qt checks.
- Moving the caret away now closes the list (it stayed, offering what no longer applied).
- Tests: the Mac's `MathHelperTests`, and the `:=` and variable checks of `Bugs7Tests` and `WidgetEditorTests`, ported (80 in all).
- **Speed:** unchanged in a note without math. In 2,400 lines of math, 1.4 ms a keystroke on average and 0.3 ms for the answers and lists, over the 1 ms budget; every answer is worked out again after each change (`shortcut:` in `math.rs`).

**Not done:** math's options (fractions, ignoring headings, the direction), with every widget's, wait for the options flyout; what's typed to narrow the Ctrl+. list isn't shown; a term that wraps onto a second line has no outline; math doesn't reach into tables' cells until 3h.

### Step 3f: where it's got to

Done 2026-12-16 on this branch; the Windows app installed on the VM with it.

- **The core** (`cursors.rs`): a selection is a list, the main cursor first. Inputs that act where the cursor is (typing, Return, deleting, pasting, Code) run the one-cursor rule (`Editor::act`) at each cursor in the text's order, moving the others through its changes (`at_each`). Those about lines or formatting (indenting, lists, headings, checking, formatting) take every selection together. Then `tidy`, and one undo step. So brackets, list continuation, folds and Done sections work at several cursors with no rules of their own. `merged` joins cursors that meet. A caret that another's deletion takes in does nothing. `Input::DeleteSelection` is Cut's (it leaves carets be), and `copy` takes every selection.
- **Typing that starts a list** does so at every caret, as a step of its own after the typing.
- **One place only:** moving lines, deleting lines, code blocks and the widget list go back to the main cursor; objects, tables and images go in at the main one, the rest staying.
- **The bridges:** `merge_cursors`, the new input and lists of selections, through UniFFI and `cxx`.
- **Windows:** Alt+click adds a cursor (on a caret, takes it away; in a selection, puts a caret there), Alt+drag a selection, Alt+double-click a word, Alt+triple-click a paragraph. The arrows, Home, End and the rest move or extend every cursor; Escape or a plain click goes back to one. The view's own cursor is the main one, and the others are `QTextCursor`s of the editor's (`m_extra`), their selections drawn by Qt's `ExtraSelection`s. 25 Qt checks.
- Tests: the Mac's `MultiCursorTests` and the several-cursor part of `Bugs8Tests`, ported (73 in all). The Mac's table cursors came with 3h.

**Decided by Piper (2026-12-16):**
- Typing `-[` makes a checklist item, and `x]` typed after it is just text: an item is never checked by typing. Pasting `- [x] ` still makes a checked item, and with smart checklists on the caret then goes after the Done section. The Mac and Android still check it, until they move onto the editor.
- An open Done section can be moved by its header.

- Typing `- `, `# ` and the like starts a list or heading at every cursor; the Mac leaves what's typed as it is there.
- Indenting at several cursors also takes the lines nested under each along, as at one; the Mac moves only the cursors' own lines.

**Choices made without asking**, to confirm:
- If one cursor is where nothing may be typed (in a Done section), the input does nothing at any of them, as on the Mac.

**Not done:** text being composed in an input method shows at the main cursor only, and goes in at every one when it's finished.

### Step 3e: where it's got to

Done 2026-12-16 on this branch; the Windows app installed on the VM with it.

- **The core** (`smart_checklists.rs`): `tidy` runs after the rules and before `commit`, so it's in the edit's own undo step. It rebuilds each group as a tree of lines, as the Mac's `Work` does, and replaces only the lines that differ. Only groups at the lines the edit touched are looked at. `Settings::smart_checklists`, with the note's own `smartChecklists` winning (`set_smart_checklists`); `conform` brings a note in line when it's opened or the setting changes, as no undo step. `ToggleChecked` takes `at`, the item clicked, so the selection stays where it is and follows its line. `DeleteDoneItem`, `UncheckDone`, `DeleteDone`; `done_sections` (with their counts) and `off_done_items` (where a caret goes instead of a checked item).
- **Edits are kept out of Done sections** in two places: `refuses`, before an input at or across one, and `guard`, which checks every change an input makes. If one cuts into a section, the whole input is taken back.
- **The bridges:** all of it, through UniFFI and `cxx`.
- **Windows:** "Done 2" faded, with its chevron and a ⋯ menu (Uncheck All Items, Delete Checked Items); copies and checked items faded; a ✕ at the right of the checked item under the pointer; the caret kept off checked items, and left alone by clicks on them; right-click ▸ Smart Checklists (Use Setting, On, Off). 24 Qt checks.
- Tests: the Mac's `SmartChecklistTests`, ported, except those about the Mac's own view (65 in all).
- **Speed:** unchanged in a note without Done sections (0.02 ms). With 400 Done sections in 44,000 characters, about 1.5 ms a keystroke, over the 1 ms budget; about 0.45 ms of it is folding's.

**Fixed on the way:** deleting a selection of whole lines leaves the line after them its own style (it took the style of the first line deleted); on Windows, unchecked circles were drawn filled, and chevrons and quote bars black rather than faint.

**Choices made without asking**, to confirm:
- ~~A Done section on its own can be moved by its header when it's open too. The Mac moves it only while it's collapsed.~~ (confirmed, under 3f)
- Typing at a Done section does nothing, with no beep (as on the Mac).
- On Windows the Done header's ⋯ always shows, rather than only under the pointer.
- The note's own choice is in the right-click menu until the note window has its ⋯ menu.

**Not done:** the setting itself (no Settings window yet, so on Windows it's off, and opening a note that doesn't choose for itself takes its Done sections apart, as the Mac does with the setting off; nothing is saved until an edit); a copy of a long item is cut short rather than wrapped, and shows no bold or italic; a date stamp in a copy is in ISO format until the stamp format setting reaches the core.

### Step 3d: where it's got to

Done 2026-12-16 on this branch; the Windows app installed on the VM with it.

- **Markdown out** (`markdown.rs`, `export`): the Mac's Markdown export, ported by way of Android's: line styles as markers (numbered items counted, nested quotes as `> > `, nothing in code), formatting as `==`, `**`, `*` and `~~` hugging words, tags, links (a lone chip as its address, links to the note's own headings as `#slug`), widgets by name with the widget character, tables as Markdown tables, stamps through the app's format (`iso_stamp_text` in UTC for the fixtures), images left out. **It matches every shared fixture's `.expected.md` byte for byte**, so it's ready to replace the apps' own exports. `plain`, for Plain Copy.
- **Markdown in** (`markdown.rs`, `import`): pasted text cleaned (line endings, U+2028, U+FFFC), with the formatting typing would have; then, outside code: `==highlights==`, a lone web address or note link as a chip, `[title](url)` chips, bracketed stamps (ISO, with a weekday, RFC 3339; local times in `Settings::utc_offset_minutes`), widget names (`:` or the widget character, aliases, arrows) and rules on lines of their own, Markdown tables, list markers, checkboxes, numbers and quotes (spaces as levels, in units of 2–4), and headings.
- **Paste** (`paste.rs`): `Input::Paste` (Markdown, or exactly as it is with `plain`) and `Input::PasteNote` (Stickler's own format, everything kept), with the Mac's rules: the first line's markers make the line's style at its start, are dropped on an item's text, and stay text mid-line; whole lines pasted after a line's tabs go above it; lines take the level of the line they're pasted on, keeping how much deeper each was; anchors already in the note aren't duplicated. **Copy** (`Editor::copy`): Stickler's own format (a note holding the selection, each line's style kept when its text is taken whole), Markdown, and plain text.
- **The bridges:** the inputs, and `copy`, through UniFFI and `cxx`.
- **Windows:** Ctrl+C and Ctrl+X give Stickler's own format (`application/x-stickler-note`) and Markdown as text (dragging out too); Ctrl+V pastes Stickler's format or Markdown; Ctrl+Shift+C and Ctrl+Shift+V are Plain Copy and Plain Paste. 22 Qt checks.
- Tests: the Mac's `PasteTests`, `pasteAsIs`, `plainCopy`, `pastedLinesGoAtTheLevelOfTheLine`, `pastedMarkdownQuotesBecomeQuoteLines` and `copyAndPasteRoundTrips`, ported, with the fixtures' export (54 in all).

**Not done:** rich text in (HTML from other apps, reduced to bold, italic and strikethrough) and out (Windows' `HTML Format`); pasting images (they need the note's `Images` folder, with All Notes); the system stamp formats (short, medium, long), which are the platform's to write and read; links in pasted Markdown tables' cells (they stay text); a numbered item copied out of a list keeps counting from 1, where the Mac keeps its number; `:paste`'s writes (`paste_edit` is the core's already; watching the clipboard is Windows' front end); pasting at several cursors (3f).

### Step 3c: where it's got to

Done 2026-12-16 on this branch; the Windows app installed on the VM with it.

- **The core** (`objects.rs`): `Settings::widget_char` (`;`) and `widget_aliases`; the list's macros in the Mac's order (widgets, `numlist`, `table`, `toc`, `now`, `today`), offered by name or alias (`Editor::macros`); `Editor::completion`, what a list could complete at a caret (the whole list on a line of nothing but the character and letters; stamps where a word starts mid-line; tags after `#`, outside code, with nothing but spaces after); `Input::Complete` (a macro, or a tag by name, with what was typed an undo step of its own first, so undo gives it back); a space after a whole name making it, not typed (`;sum ` makes a sum on its own line, the caret on the empty line below, reusing an empty next line; `;now ` a stamp followed by a space; `;numlist ` a numbered item; `;table ` a 1×1 table); `---`, `***` or `___` and Return making a rule; `Input::InsertObject`, any object in place of the selection, images, widgets and tables on lines of their own; typing just after a widget starting a new line and just before one pushing it down; Backspace at a line after a widget selecting the widget. `Editor::tag_names`, this note's tags. Tests: 49 in all.
- **The bridges:** the inputs, `completion`, `macros` and `tag_names` through UniFFI and `cxx`; and through `cxx`, `widgets`, every widget's display worked out (the core's `widget_display` with its value, from an `OpenNote` made for the note, as numbering is).
- **Windows** (`src/Objects`): every object drawn from its JSON, which the editor keeps on its character's format: tags `#name`, stamps in Windows' short date (and time) format, link chips by title, widget chips with their value and direction (`Sum  7  ↑`), rules as a hairline, and tables and images as a chip naming them until they're drawn properly. The list under the caret offers widgets (`;sum`…) or tags (`Create “name”`, then this note's tags), taking ↑, ↓, Return, Tab and Escape (which keeps it away until what's typed changes); Ctrl+K asks for an address and inserts a link chip. 20 Qt checks.

**Choices made without asking**, to confirm:
- A space after a whole name makes it without being typed, as on the Mac; undo gives back the name (`;sum`).
- On Windows the tag list offers this note's tags only, until the app has the library (All Notes).

**Not done:** clicking objects (a tag's colour, a stamp's date picker, opening and editing a link chip, a widget's options and arrow), images (with paste, 3d), drawing tables (3h), link titles and icons (decision 18), the widget character in Windows' settings (there's no Settings window yet), and the list's descriptions beside each name.

### Step 3b: where it's got to

Done 2026-12-16 on this branch; the Windows app installed on the VM with it.

- **The core** (`folding.rs`): what a folded line hides (`hidden`, `OpenNote`'s rules on lines, Done headers included), `fold_sections` and `foldable_lines`; `ToggleFold` (with `recursive`; a selection it hides moves to the folded line) and `Reveal`. The caret past a section's ⋯ is, to the core, the end of its last hidden line, so no state is kept for it: Return there, or at the end of the folded line, starts a line after the section (still folded); typing, Backspace or anything else past it unfolds it and acts there; Delete at the end of the folded line unfolds it first. After an edit, a fold with nothing left under it is dropped, and what the edit left hidden (typing into a folded heading's section) is unfolded. Moving lines takes what their folds hide along, and hops over a folded neighbour whole unless the lines would belong to it. Tests: the Mac's `FoldTests` that aren't about drawing, ported (44 in all).
- **Speed:** fold work is skipped in notes with no folds, and the fenced blocks are kept until a change could move them (a backtick, a line break or a line's data): 0.04 ms a keystroke.
- **Windows:** a chevron left of each line that can fold (Shift+click: everything inside too), the ⋯ after a folded line (a click unfolds it), folded lines hidden (invisible blocks), and the caret kept out of them, stopping past the ⋯, where it's drawn. A Qt check covers folding, the arrows, Return and typing past the ⋯ (16 in all).

**Choices made without asking**, to confirm:
- Folding and unfolding are no undo step (as on the Mac), though the note keeps them. Undo unfolds what hides the selection it puts back (where its edit was), except a caret just past a ⋯.

**Not done:** on Windows, a selection running onto a ⋯ doesn't yet take in what it hides (deleting it then deletes only what's selected), no room is kept for the ⋯ where a folded line wraps, and nothing calls `Reveal` yet (Find and links to headings will).

### Step 3a: where it's got to

Done 2026-12-16 on this branch; the Windows app installed on the VM with it.

- **The core** (`formatting.rs`, `checklists.rs`, `editing.rs`): `ToggleFormat` (a kind on the selection's text outside code, or off if it all has it; a highlight of any colour counts as on; turning on takes the backticks off inline code the selection touches; with a caret, for what's typed next, stepping out of inline code first), `ClearFormatting` (bold, italic, strikethrough and highlights; kinds the core doesn't know stay), `ToggleCode` (inline code made, unwrapped, absorbing spans it overlaps, without formatting; a pair at a caret; a code block across lines), `ToggleCodeBlock`, `SetHeading` (the same level again makes body text), `ToggleList`, `SetTextStyle` (the picker, by way of body text), `ToggleChecked` (with `nested`), and deleting by word both ways (Unicode word boundaries, with the spaces). The formatting typed text gets is the core's now (`Editor::typing_kinds`): set by toggling at a caret, kept through a trigger, never on code (text typed into inline code takes the whole span's formatting off). Tests: the Mac's `FormattingTests`, `FeatureTests`' code checks, `LineStyleTests`' heading checks and the checklist checks, ported (39 in all).
- **The bridges:** the new inputs in UniFFI's `EditInput` and `cxx`'s `InputKind`, with `typing_kinds`, `text_style`, and (`cxx` only) `numbering`, the numbered items' labels.
- **Windows:** Ctrl+B, Ctrl+I, Ctrl+Shift+X, Ctrl+Shift+H (yellow), Ctrl+\, Ctrl+Shift+E, Ctrl+1–6, Ctrl+Shift+N, Ctrl+Shift+L, Ctrl+Shift+O, Ctrl+Shift+Q, Ctrl+Enter and Ctrl+Shift+Enter, Ctrl+Backspace and Ctrl+Delete; a checklist circle clicked checks its item (Shift: with what's nested), the caret staying put; numbered items show the core's labels. 14 Qt checks pass.

**Choices made without asking**, to confirm:
- A code block made from the picker or Ctrl+Shift+E across lines takes its lines' styles off (lines in code have none, `format/NoteFormat.md`); the Mac's own Code Block command left them.
- Bold and the like already on code in a note stay until the code is edited; the Mac drops them when it loads the note.
- Numbered labels are worked out by an `OpenNote` made for the whole note after each change (`shortcut:` in `core/cxx`), rather than one kept up to date.

### Phase 2: where it's got to

Done 2026-12-16 on this branch, built and checked in the Windows VM: ARM64, and x64 cross-compiled (its checks pass under emulation).

- **`core/cxx/`** (`stickler-core-cxx`, a workspace member the apps' builds don't build): the `cxx` bridge, `NoteEditor` with the phase 1 API (`open_editor`, `input`, `undo`, `redo`, `file`, `whole`, `text`) and its records flattened for `cxx` (an empty string for none; `Input` a kind and its fields). Its `build.rs` copies the generated header and `rust/cxx.h` to `STICKLER_CXX_INCLUDE` (CMake's `build/<arch>/cxxbridge`), as `stickler/core.h`. A Rust test drives it as C++ would.
- **`apps/desktop/`:** CMake with corrosion (fetched at configure time, `v0.5.2`), the bridge's static library linked into `stickler_editor`, the editor (`src/NoteEdit`, a `QTextEdit`) and the app (`src/main.cpp`: one note's window, opening a file given or `%LOCALAPPDATA%\Stickler\scratch.json`, saving each edit with `QSaveFile`). `scripts/build.cmd [arm64|x64]` builds with MSVC in a Visual Studio environment (named explicitly, since clang is on the path for `ring`) and runs the checks on ARM64. Its own `CLAUDE.md` says how.
- **`NoteEdit`** sends keys (Return, ⇧Return, Tab, ⇧Tab, Backspace, Delete, Alt+↑/↓, Ctrl+Shift+K, Ctrl+]/[, typed text with AltGr, Ctrl+Z, Ctrl+Y and Ctrl+Shift+Z, cut, paste as plain text) to the core and applies the changes it gives back: the text in runs of the same formatting (each character's kinds kept on it, drawn: bold, italic, strikethrough, highlights), and each line's data on its block (headings sized, a margin and a drawn marker for bullets, checklist circles and quote bars). An input method's text being composed stays in the view; the finished text goes to the core as typing. Anything that changes the document otherwise (a Qt default not caught) makes it reload from the core. The document's own undo is off.
- **Checks** (`tests/EditorChecks.cpp`, 10, offscreen): typing through the core, undo and redo, pairs, Return, Tab and line breaks, moving lines, composing with an input method, formatting from the note and typed into it, stray changes taken back, pasting.
- **Found on the way:** `ring` (the core's TLS) needs clang to build for ARM64 Windows, and Visual Studio's LLVM folder held only DLLs: `setup-windows.ps1` now installs `LLVM.LLVM` (clang 23), and `build.cmd` puts it on the path.

**Choices made without asking**, to confirm:
- ~~Numbered items show `#` in place of their labels, and objects (U+FFFC) draw nothing~~ (superseded: labels in 3a, objects in 3c).
- ~~Ctrl+Backspace, Ctrl+Delete and Ctrl+Enter do nothing yet~~ (superseded: they work since 3a).
- The text is Segoe UI Variable Text at 11 points, whatever the note's font and size, until the note window is built.

**Not done:** typing speed in Qt hasn't been measured (the core's part is 0.03 ms); the app hasn't been run on the VM's desktop, only offscreen; the x64 build's checks pass in the VM under Windows' x64 emulation, but it hasn't run on a real x64 PC (decision 7: before the first tester).

### Phase 1: where it's got to

Done 2026-12-16 on this branch. Nothing in the apps uses it yet.

- **`core/src/editor/`:** `content.rs` (the content, loaded from and written back to the note's JSON; `Change`, whose `apply` gives back its inverse; fragments), `mod.rs` (`Editor`: inputs, undo and redo with runs of typing and deleting, `Settings`), and the rules: `editing.rs` (typing, Backspace, Delete, deleting lines), `triggers.rs`, `lists.rs` (Return), `indentation.rs` (indenting and moving lines) and `pairing.rs`. `ffi.rs` exports it through UniFFI as `NoteEditor` (`input`, `undo`, `redo`, `file` to save, `whole` for the front end to start from), with `EditInput`, `EditResult`, `TextChange`, `MarkRange`, `PlacedObject`, `LineInfo` and `EditSettings`. Swift and Kotlin bindings generate, with no names that clash with the apps'. The module builds for WebAssembly too (the `ffi` part isn't in that build).
- **Tests** (`core/src/editor/tests.rs`, 31, and one through the FFI): the notation, every rule above, the Mac's own checks for them ported case by case (`ListShortcutTests`, `ReturnKeyTests`, `CaretTests`, `MoveLineTests`, `IndentTests`, `DeleteAndCaretTests`, `DashBulletTests`, `PairTests`, `CodeTests`, and `IndentationTests`' Return and Tab cases), and every shared note fixture loaded and saved byte for byte. Every `check` also undoes (the note must come back exactly), redoes, and replays the changes on a copy as a front end would.
- **Speed** (`core/tests/edit_speed.rs`, release): 0.028 ms a keystroke in a 44,400-character note, 0.033 ms to indent, 0.021 ms to move a line.

**Choices made without asking**, to confirm:
- Smart quotes are the core's: a straight quote typed alone is curled outside code (opening at a line's start, after a space or an opening bracket; closing, an apostrophe, anywhere else). The Mac leaves the ones it doesn't pair to macOS.
- Every trigger is an undo step of its own after the typing, the forgiven Markdown habits (`-[ ] `) included; on the Mac those joined the typing.
- Return always ends the run of typing. Stepping over a closer carries the run on.
- Closers put in automatically aren't brought back by undo and redo (they're the editor's state, not the note's): after an undo, typing a closer types it.
- Text typed with `\n` in it (`Type`) gives the lines it makes the style of the line it went into, as `NSTextStorage` does.
- ~~Only the main selection is acted on; the others are dropped until phase 3.~~ (superseded: 3f)

**Left for phase 3**, and done in it, as the rules tables say: `---` and Return making a rule, `:` on an empty line, Return and Backspace at Done headers and folded lines, deleting by word and to a line's start or end, and several cursors. The fenced blocks are worked out from the top of the note each time they're asked (`shortcut:` in `content.rs`), which `edit_speed.rs` says costs nothing yet.

## Decided (2026-12-16)

1. **The core owns the content** while a note is open, and the text view is its copy, rather than the editor's text staying the truth with the core mirroring it.
2. **The front end owns the selection** and sends it with every input. Caret movement is layout (lines, wrapping, bidirectional text), which only the front end knows.
3. **Unknown formatting kinds are kept** and move with the text, as unknown line styles and objects already are (`format/NoteFormat.md`, "Unknown data").
4. **Android and the Mac move onto the editor at the end** (phase 5), Android first, and **this branch isn't merged into `main` until they have.** Every phase is committed on `cross-platform/rust-core/changes-6`, and each session carries on there; until the merge, `main`'s apps keep their own rules.
5. **A table cell is edited by a `NoteEditor` of its own** over the cell's text, with the table's own rules (moving between cells, cursors across cells) on top. A cell's text is **exactly one line** (line breaks are U+2028, and a cell never holds `\n`), and that line can have a style: body, heading 1–6, checklist or quote ([table-cells](../features/table-cells.md), "Text styles"). A heading in a cell is in no table of contents and has nothing under it; the table is in the section of the nearest heading above it. The rules for the other styles (bullets, numbered items, code blocks, indenting) don't apply in a cell. The format holds it in the table's `styles`, a grid like `formatting` (since 3h).

## Changes

- 2026-12-16 — Architecture written: the core owns an open note's content, takes inputs and gives back changes, keeps undo, and is built in five phases, with Windows first.
- 2026-12-16 — Decided: the core owns the content, the front end the selection, unknown formatting is kept, and Android and the Mac move at the end, with the branch merged only then.
- 2026-12-16 — Decided: each table cell has an editor of its own over exactly one line, which can be body, a heading, a checklist item or a quote.
- 2026-12-16 — Phase 1 done: `NoteEditor` in the core, with its content, undo, the basic rules ported from the Mac with its checks, and a UniFFI API; 0.03 ms a keystroke.
- 2026-12-16 — Planned for phase 3: the widget character becomes `;`, with a setting to choose another.
- 2026-12-16 — Phase 2 done: the `cxx` bridge (`core/cxx`) and Qt's first editor on it (`apps/desktop`), built and checked in the Windows VM.
- 2026-12-16 — `main` is merged into this branch before any phase that builds the Mac app, for the Mac's new build process.
- 2026-12-16 — The Windows app is installed on the VM whenever it changes, for the rest of this initiative (`install.cmd`).
- 2026-12-16 — Step 3a done: formatting, inline code and code blocks, headings, lists, the text style picker, checking items and deleting words in the core, and on Windows with numbered labels.
- 2026-12-16 — Step 3b done: folding in the core (what folds hide, folding, the ⋯'s caret stop, unfolding what edits and undo reveal, moving folded lines), and on Windows.
- 2026-12-16 — The widget character's details settled with Piper: it starts everything in the list, Markdown reads `:` too, punctuation only, per device.
- 2026-12-16 — Step 3c done: objects in the core (typed names, stamps, rules, the list's completions, tags, inserting objects), and on Windows drawn, with the widget and tag list and Ctrl+K.
- 2026-12-16 — Step 3d done: Markdown export (matching every fixture), paste and copy in the core, and on Windows.
- 2026-12-16 — A handover for the next session: where everything is, how to check it, how each step goes, and step 3e's starting points.
- 2026-12-16 — Step 3e done: smart checklists in the core (Done sections, copies, tidying in the edit's undo step, edits kept out of Done sections), and on Windows.
- 2026-12-16 — Decided: `x]` typed in a new checklist item is just text; pasted checked items leave the caret after the Done section.
- 2026-12-16 — Step 3f done: several cursors in the core (every rule at each, in one undo step), and on Windows with Alt+click.
- 2026-12-16 — Step 3g done: editing math in the core (boxes, commas, Tab, operations, variables offered and renamed), and on Windows with answers and outlines drawn.
- 2026-12-16 — `main` merged in, for the Mac's new build process, before 3h's format change ran the Mac's checks.
- 2026-12-16 — Step 3h done except several cursors in a table: tables in the core and on Windows, each cell an editor of its own, and cells' text styles in the format.
- 2026-12-16 — Several cursors in a table done, which finishes phase 3. Confirmed by Piper: lists started and nested lines indented at every cursor, `↑` and `↓` leaving a cell from its first or last line, and pasted lines becoming rows.
- 2026-12-16 — The handover rewritten: what's checked and what isn't, and phase 4's open questions.
- 2026-12-16 — Phase 4 done: changes from elsewhere go into the open editor in place (`receive`), with every undo step moved through them, tables' cell by cell, and on Windows ready for sync.
- 2026-12-16 — Phase 5 begun, with the Mac first: its note text, undo and changes from elsewhere are the core's, and its widget character is `;`. Tables' cells, pasting and Android are left.
- 2026-12-16 — Decided: a table's empty edges are dropped only when nobody's cursor is in the table.
- 2026-12-17 — Phase 5 on the Mac: tables' cells (with text styles) and pasting are the core's; `PasteRich` for text with formatting. Copying, the Markdown export and some of `OpenNote` are left there, then Android. Windows' build waits for its VM.
- 2026-12-17 — Phase 5 done on the Mac: pasting into cells, the lists under the caret and the Markdown export are the core's, and `OpenNote` stays, with why. Lines left over from a paste at several cells go into the cells below.
- 2026-12-20 — Windows built, checked and installed on the VM with the core of 2026-12-17.
- 2026-12-20 — Phase 5 done on Android: typing (through the keyboard's composing), undo, commands, paste, the lists above the keyboard, the Markdown export, changes from elsewhere and tables' cells are the core's. The branch is ready to merge.
- 2026-12-20 — Merged into `main` and moved to `old/`.
