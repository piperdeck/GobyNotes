> **Old initiative (moved here 2026-12-23).** Finished: every app (Mac, Android, Windows) and the server run on the Rust core in `core/`, with the note model, parsers, widgets, the editing rules and undo, the library of Automerge documents and sync (protocol 3) written once, released in 0.9. Piper called it done with Windows still being built and iOS not started. What it left open is in other specs: the core's design rules in [core/README.md](../../core/README.md) ("Design"); Windows' All Notes, settings, sync and note window in [apps/windows.md](../apps/windows.md); iOS (step 8) in [apps/ios.md](../apps/ios.md); the web client in [apps/web.md](../apps/web.md) and Linux in [apps/linux.md](../apps/linux.md); the stuck "Connecting…" in [apps/macos.md](../apps/macos.md). Read this for the plan, the decisions and how each step went.

# Initiative: one engine in Rust, native front ends

## Steps

Extract, don't rewrite. Each step moves one piece into `core/`, replacing Android's Kotlin port first (it's smaller), then the Mac's `GobyCore` and `GobySync`. Each step's done when `scripts/check-all.sh` passes with the fixtures unchanged.

| # | Step | State |
| --- | --- | --- |
| 1 | Spike: `core/` crate, UniFFI into both apps, a WebAssembly build, and how it fits each build (an XCFramework for SwiftPM, `cargo-ndk` for Gradle) | Done 2026-12-13 ([writeup](../long/2026-12-13-rust-core-spike.md)) |
| 2 | The note ↔ Automerge mapping as **mapping version 2 (blocks)**, on the `automerge` crate directly: **used for Android's sync** ([server-sync](../old/server-sync.md), step 5), by the Mac in place of `GobySync`'s mapping, and by the server through the WebAssembly build. Protocol 2 cuts older apps off (approved 2026-12-13). Sync moves into the core on `samod` | Done 2026-12-13 ([writeup](../long/2026-12-13-sync-on-the-core.md)) |
| 3 | Note storage: the core owns the library, as Automerge documents on disk, behind a storage interface each platform supplies (files on desktops and phones, the server on the web). Done with step 2 if Android's sync needs it | **Done 2026-12-22, as step 7.5** (below). Decided 2026-12-14 with a JSON copy beside each note, revised 2026-12-21 to none. **Includes the links table** for [Linked from](../features/linked-from.md) |
| 4 | Loading, normalising and writing notes: formatVersion conversion, and JSON byte-identical to today's (`AppleJson`) | Done 2026-12-14 ("Step 4: where it's got to") |
| 5 | Parsers (line, code, quote, heading, fold, tag), titles, previews and search | Done 2026-12-14 ("Step 5: where it's got to") |
| 6 | Widgets: evaluation, dependencies, the display model, actions | Done 2026-12-14 ("Step 6: where it's got to") |
| 7 | **Windows**: the editing rules and undo move into the core as an edit API (decided 2026-12-14, so the Windows editor doesn't port them to C++), then the Qt front end on it ([windows.md](../apps/windows.md)) | Spec written 2026-12-14. The edit API ([edit-api.md](../old/edit-api.md)) done 2026-12-20, with Windows, the Mac and Android on it, on `cross-platform/rust-core/changes-6`, ready to merge. Next for Windows: All Notes, settings, sync and the note window's bar |
| 7.5 | Complete step 3: Automerge documents owned by the core become the source of truth. | **Done 2026-12-22**, merged into `main` from `cross-platform/rust-core/changes-7`, released in 0.9: every app keeps its notes in the core's library of Automerge documents, each edit its own change. See "Step 7.5: the plan", "Step 7.5: where it's got to" and [long/2026-12-22-automerge-library.md](../long/2026-12-22-automerge-library.md) |
| 7.6 | Our own sync protocol on both ends: the `automerge` crate's sync messages, one exchange per document, over a WebSocket Goby defines, in the core for every app and for the server, replacing `samod` and the server's JavaScript automerge-repo. **Protocol 3**, which cuts older apps off. Only `engine.rs`'s samod side (`LibraryStorage`, the handles) and the server's `/api/ws` change: the library, the editor and the apps' APIs don't. Proposed 2026-12-21 | **Done 2026-12-23**, merged into `main` from `cross-platform/rust-core/changes-8` and released in 0.9: protocol 3, the core on both ends. See "Step 7.6: the plan", "Step 7.6: where it's got to" and [long/2026-12-23-protocol-3.md](../long/2026-12-23-protocol-3.md) |
| 8 | **iOS** ([ios.md](../apps/ios.md)), the edit API's second user | Not started |
| Later | The web client ([web.md](../apps/web.md)); Linux, in GTK | Not started |
| Aspirational | [P2P sync](../features/p2p-sync.md) and [Goby Monitor](../apps/monitor.md), if there's ever a team | — |

## Goal and state

**Goal:** a note's logic is written once, in Rust, in `core/`, and every app is a front end on top of it. That logic is loading, normalising and converting notes, the parsers, widgets, folding and numbering, the editing rules, and the note ↔ Automerge mapping. Adding a platform then means writing its front end, not porting the model again. Today Android is a line-by-line port of the Mac's model (`Parsers.kt`, `WidgetEngine.kt`, `FormatV2`, `NoteSync.kt`), and the server keeps a third copy of the mapping (`apps/server/src/mapping.ts`).

**State (2026-12-23):** step 7.6 is done and released in 0.9: protocol 3, Goby's own, with the core on both ends ([long/2026-12-23-protocol-3.md](../long/2026-12-23-protocol-3.md)). Step 7.5 is done and merged into `main`, released in 0.9 too: the Mac, Android and Windows keep their notes in the core's library, as Automerge documents ("Step 7.5: where it's got to"). Not yet installed anywhere: the by-hand checks under "Step 7.5: the plan", "Verification", come with installing. Step 7.6 is under way ("Step 7.6: the plan"). Below, the state before it.

**State (2026-12-20):** steps 1, 2, 4, 5 and 6 are done, in `main` and released (the last of them in the Mac's 0.7.2 and Android's 0.7.3) and pushed. **Windows (step 7) is under way:** the edit API is finished (all five phases: the rules and undo in the core, and Windows, the Mac and Android on it), merged into `main` on 2026-12-20 and released in the Mac's 0.7.3 and Android's 0.7.4 ([edit-api.md](../old/edit-api.md)). Windows' Qt app has a note's editor but nothing around it yet (All Notes, settings, sync: [windows.md](../apps/windows.md), "What's built"). Step 3 is decided (Automerge documents as the library with a JSON copy beside each, and the links table for [Linked from](../features/linked-from.md); "Decided (2026-12-14)") and is built as step 7.5, after Windows and before iOS (step 8), as the roadmap in `specs/project.md` orders them. The initiative took over [markdown-characters](../old/markdown-characters.md)'s last steps (see "Taken over from Markdown characters").

## The shape, the engine's boundary and the API rules

- **`core/`**, one Rust crate (or a few), with bindings:
  - **UniFFI** for Swift (Mac, iOS) and Kotlin (Android).
  - **`cxx`** for Qt (Windows, Linux), since UniFFI doesn't generate C++ (decided 2026-12-14, [windows.md](../apps/windows.md), decision 3).
  - **wasm-bindgen** for the browser ([web](../apps/web.md)) and for the server, which runs on Node.
- **Native front ends** on the Mac (AppKit), iOS (UIKit) and Android (the custom `EditText`), because the editor is the product. Text input, keyboards, accessibility and the platform's look are where cross-platform toolkits fall short, and worst on phones.
- **Windows** has a Qt front end ([Windows](../apps/windows.md)), with WPF being tried in its place; **Linux** will have a GTK one of its own ([Linux](../apps/linux.md); decided 2026-12-23, they were to share Qt). Qt isn't used on the Mac, phones or the web.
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

### Step 7.5: the plan

Agreed with Piper 2026-12-21. Where this disagrees with "Decided (2026-12-14)", this wins.

#### Context

Today each note's JSON file is the truth. Only synced notes have Automerge documents, which `samod` keeps in `Notes/sync/docs/`. The engine keeps them in step by diffing the whole note on each save (`core/src/engine.rs` `write`/`render`, `core/src/sync.rs` `save_at`/`read`). The result is two copies that can disagree, no history for unsynced notes, and a rediff of the whole note on every save. Step 3 was decided on 2026-12-14 and is built as 7.5: every note's documents are the note, and the links table for Linked from comes with it.

Piper decided (2026-12-21):
- **Everything at once:** the documents as the truth, migration, the links table, and **each edit as its own Automerge change** (not a whole-note diff).
- **No JSON copy** (this revises 2026-12-14's option C to option B). The documents are the only form on disk. Migration reads each JSON file once, then moves it to `Notes/json-backup/` untouched. "The apps watch their JSON files" goes; it comes back later as plain-text sync, with Markdown folders.
- **The library uses only the `automerge` crate.** `samod`, which is experimental, stays only as sync's network layer. Its storage is an adapter over the library's documents, so there's one copy on disk and replacing `samod` later touches only `engine.rs`.
- **First sync of an unsynced note:** its local personal document's values are copied into the one the server makes, and the local document is dropped. No protocol change.

**Where:** a worktree, `.worktrees/rust-core-7.5`, on branch `cross-platform/rust-core/changes-7` off `main`.
- Builds and checks only: nothing is installed from it.
- The merge is done there too, when Piper asks, and the worktree is removed afterwards.
- The apps are installed from `main` after the merge.
- It's several sessions' work, with `specs/old/rust-core.md` updated at the end of each one.

#### Design

**Storage, one copy:**
- Each note is `docs/<UUID>/shared/` and `docs/<UUID>/personal/`, held through the host's key/value storage.
- Each folder holds a snapshot (`snapshot`) plus incremental chunks (`incremental/<n>`, from `save_incremental` after each change). Every 64 chunks, the library compacts them into a new snapshot and removes them.
- Loading reads chunk by chunk. A chunk that won't load is moved to `docs-unreadable/<UUID>/`, never deleted, and the rest of the note still loads.
- `library/state.json` maps each note to its personal document's ID: a random one while it's unsynced, the server's once synced.
- A shared document's ID is the note UUID's 16 bytes, as today, so an unsynced note's document becomes its synced one with its history intact.

**`NoteLibrary`** (`core/src/library.rs`, rewritten): holds each note's two `Automerge` documents and the `Note` read from them (`sync::read`), which lists, search and the editor use.
- `load`, `ids`, `note`, `summary`, `search`: the same API as today.
- `save(json)`: `sync::save_at`, against the heads the note was last read at, for everything the editor doesn't make (window frames, pinning, states, new notes).
- `delete`
- `open`: gives an editor (see below).

**The host trait.** A single `LibraryHost` replaces `NoteFiles` and the storage half of `SyncHost`:
- `load`, `load_prefix`, `put`, `remove`
- `stamp_text`
- `note_changed(id, json)`: a note changed underneath the app
- `links_changed(ids)`
- `legacy_ids`/`read_legacy`/`backup_legacy`: the old `.json` files, for migration

`SyncHost` keeps only images, `flush_edits`, `shared_note_arrives`, events and settings. Its `note_ids`, `note`, `save_note` and `delete_note` go.

**Migration, once, at `load`:**
- `sync/docs/` (samod's) is read for synced notes' documents (its snapshot and incremental keys, merged) and written into `docs/`.
- Each JSON file with no documents gets documents made from it with `sync::save`, and is checked: `note::save(sync::read(docs))` must equal `note::save(note::load(file))`.
- **A note that fails that check keeps its JSON file and isn't migrated.** It's logged and listed as unreadable, so nothing is lost.
- Then the JSON files move to `json-backup/` and the old `sync/docs/` keys are removed.
- JSON files that aren't notes stay where they are, as today.

**Sync (`core/src/engine.rs`):**
- The engine gets the library instead of reading notes through the host.
- `samod`'s `Storage` is an adapter, `LibraryStorage`. `load`/`load_range` for a document give the library's saved bytes as one snapshot. `put` merges the bytes into the library's document (`load_incremental`), which then re-reads the note. `delete` is ignored, because the library does its own compacting.
- The library's own new changes go to the `samod` handle with `handle.with_document(|d| d.merge(...))`.
- `seen`, `write` and `render` shrink accordingly, and `render` becomes the library re-reading a note whose documents changed.
- `upload` registers the note, puts the library's shared document up as it is, copies the personal values into the server's personal document, and updates the ID map.
- **Signing out** (`forget`) keeps the library's documents. It removes the sync state, the paused forks, and the notes shared with this person (as today).
- Pausing is unchanged: the edits go into forks, which the engine owns.

**Each edit as an Automerge change:**
- `NoteLibrary::open(id, settings) -> NoteEditor`: the editor holds a link back to its note's documents.
- After each `input`, `undo`, `redo`, `settle`, `record`, cell or table edit, the editor's `Made` changes (`core/src/editor/content.rs` `Change`: `at`, `removed`, `text`, `marks`, `objects`, `lines`) are written as one transaction. That's a splice of the text (newlines as blocks, as `sync::apply` writes them), marks over the range, objects, and the touched lines' block attributes. It's a new `sync::apply_change`, beside `apply`, reusing its block and mark helpers.
- **The invariant, checked:** after each transaction, the whole-note `apply` must add no operations.
  - In debug builds and in every editor test (`core/src/editor/tests.rs`, run with documents attached), it's an assert.
  - In release, a mismatch is logged and the whole-note `save_at` writes the note, so a bug in `apply_change` never loses an edit.
- **Coming down, as patches** (Piper, 2026-12-21): the editor keeps the heads its content matches. When the documents change from elsewhere, `doc.diff(editor_heads, new_heads)` gives Automerge's patches, and a new `sync::changes_from_patches` turns them into the editor's `Change`s.
  - Text splices become text changes, block splits and joins become line breaks with their line data, block attribute puts become line data, marks become mark spans, and object puts and deletes become objects.
  - Table cells are edited as whole-object puts, so a cell's change becomes its table object's change.
  - The undo stack is moved through those changes with the code `receive` already uses (`received.rs`, via `cursors::carried`).
  - **Fallback:** a patch the converter doesn't handle sends that change through `receive` with the re-read note, so nothing is dropped.
  - **Checked:** every live-editing and editor receive test runs both ways, and the patches must leave the editor's content equal to `receive`'s.
  - The library then tells the app with `note_changed`.
- The apps stop saving the note's text on a timer. They still save their own properties through `save`.

**The links table** (`core/src/links.rs`):
- For each note, the notes and headings it links to, read from its `links` and its tables' `links` (`goby://` and `stickler://`).
- It's built at load from the notes in memory, and updated on each save and each change from elsewhere, off the editor's path.
- `linked_from(id)` gives the backlinks.
- `links_changed` names the notes whose chips need redrawing after a change of title or headings, trashing, putting back or deleting.
- A rebuild over 2,000 notes is timed. It's expected to stay in memory, with nothing stored.

**The apps:**
- **Mac:** `NoteStore` (`apps/macos/Sources/GobyCore/NoteStore.swift`) wraps the core's `NoteLibrary`, keeping its Swift API (`notes`, `save`, `delete`, `noteStoreDidChange`) so its callers don't change.
  - `fileURL(for:)` and the per-file writes go.
  - `CoreHost` (`apps/macos/Sources/GobySync/CoreHost.swift`) keeps its storage methods for the `LibraryHost`, and loses the note methods.
  - Note windows get their `NoteEditor` from `library.open`.
  - The `GobyChecks` that read fixtures as files stay, since the fixtures are still JSON.
- **Android:** `Library.kt` and `sync/LibraryHost.kt` move to the new host trait in the same way, and the editor gets its `NoteEditor` from the library. `Sync.kt`'s backup before the first sync copies the folder, and so keeps working.
- **Windows:** `apps/desktop/src/main.cpp` opens notes through the library, via a `cxx` bridge for `NoteLibrary` in `core/cxx`, under `GOBY_NOTES_DIR` or `%LOCALAPPDATA%\Goby\Notes`.
- **Server:** unchanged. The protocol is the same, and the library isn't in the WebAssembly build. Note JSON (`note::load`/`save`) stays for the fixtures, export, import and the FFI.

#### Handing over between sessions

This plan file isn't seen by later sessions, so the plan is kept in the repository.

- **First commit in the worktree:** this plan goes into `specs/old/rust-core.md` as "Step 7.5: the plan" (the decisions above, the design and the order of work). Under it goes "Step 7.5: where it's got to", which stays empty until the first handover. The step's row in the table points to both.
- **"Prepare for handover"** (Piper, at a session's end):
  - Everything is committed on the branch, with no work left uncommitted and nothing half-done that hasn't been committed or written down.
  - "Where it's got to" is updated: the worktree and branch, the date, and what's done, with the commits.
  - **"Next"**: the exact next task, its files and functions, and how far it got.
  - Which tests pass and which fail, with the command that runs them.
  - The choices made without asking, and anything learned that the next session would otherwise rediscover.
  - The initiative's changes list gets an entry. The handover's update is committed on the branch, so it's in the worktree's copy of `rust-core.md`.
- **"Continue rust-core.md":** read `specs/project.md`, then `specs/old/rust-core.md` **from the worktree** (`.worktrees/rust-core-7.5`, since `main`'s copy doesn't have the progress), then the specs it names. Check the branch and `git status` match the handover, run the tests it lists, and carry on from "Next".
- Both phrases go in Claude's memory as a feedback memory, so they're understood in any session.

#### Order of work (a commit or more each)

1. Storage, `NoteLibrary` and migration, with tests in `core/tests/library.rs`: a fresh library, a JSON-only library, a synced one with `sync/docs/`, an unreadable chunk, a migration that fails its check, and a reopen.
2. The engine on the library: `LibraryStorage`, the host split, `forget`, and the personal values copied on upload. `core/tests/server_sync.rs` passes, with a new test: a note made signed out, then synced, keeps its shared history and its personal values.
3. `sync::apply_change` and the editor bound to the library, with the invariant asserted across the editor tests.
3b. `sync::changes_from_patches` with `receive` as its fallback, checked against `receive` across the receive and live-editing tests.
4. The links table and `links_changed`.
5. The Mac, then Android, then Windows (built on `wvm`, pulled from the Mac's checkout's worktree branch).
6. Specs, at merge:
   - `format/NoteFormat.md` "Files": the library is `docs/`, and the note file is the format for fixtures, export and import
   - `format/CHANGELOG.md`
   - `features/notes.md` and `features/sync.md` (signing out keeps the documents)
   - `features/linked-from.md` (the core's half is built)
   - the app specs and the initiative (7.5 done, the choices below, and the 2026-12-14 decision revised)
   - `project.md`'s roadmap
   - a writeup in `specs/long/`

#### Choices made without asking (to record in the initiative)

- The chunk layout (a snapshot plus incrementals, compacted every 64).
- One Automerge change per input. History size is checked on a long typing run.
- An older Goby run after this one sees the notes as they were at migration only if the JSON files are moved back by hand. That goes in the changelog.

#### Verification

- `cargo test` in `core/`: migration, recovery and reopen; the per-edit invariant across every editor test; the links table; the `format/fixtures` unchanged.
- `GOBY_NOTES=<a copy of Piper's notes> cargo test --test real_notes`: every real note migrates and reads back byte-identical (`note::save`). Load time is measured too, and raised with Piper if it's slow.
- `scripts/check-all.sh`, including the server sync test through a real server.
- **Mac:**
  - `swift run GobyChecks server-sync` and the live-editing checks.
  - `TypingPerf` before and after, since per-keystroke transactions mustn't slow typing.
  - The worktree's build run against a copy of Piper's library through `GOBY_NOTES_DIR`, not installed.
- **Android:** unit tests and device tests on the `stickler` emulator. Installed on the Pixel only after the merge.
- **Windows:** built and run on `wvm`, with a note edited and reopened.
- **By hand, after the merge, from `main`:**
  - Back up `~/Library/Application Support/Goby/Notes` first.
  - Two devices editing one note live, with pausing and resuming.
  - Signing out and back in.
  - An unsynced note's first sync.

### Step 7.5: where it's got to

Filled in at each handover. Changes to the plan, as they're made, follow the progress.

**Progress (2026-12-21, worktree `.worktrees/rust-core-7.5`, branch `cross-platform/rust-core/changes-7`):**
- **Step 1 done** (`96f1d4a`, `7c5e50d`): `core/src/library.rs`, with tests in `core/tests/library.rs` (11) and `real_notes_migrate_unchanged` in `core/tests/real_notes.rs`. Piper's 125 notes, copied, migrate byte for byte in 1.4 s, and load in 5 ms after that.
- **Step 2 done in the core** (`866de7d`): `core/src/engine.rs` on the library, and `core/tests/server_sync.rs`'s three tests pass, with a new one for a note made signed out.
- **The apps don't build against the core yet:** the Mac (`GobySync`, `NoteStore`) and Android (`Library.kt`, `LibraryHost.kt`) still use `NoteFiles`, the old `SyncHost` and `start_sync`'s old signature. That's step 5. `scripts/check-all.sh` fails until then; the core's own tests pass.
- **Tests:** `cd core && cargo test -p goby-core`, then `scripts/build.sh wasm` once in a fresh worktree, then `cargo test --test server_sync -- --ignored`. Real notes: `GOBY_NOTES=<copy of Notes> cargo test --release --test real_notes -- --ignored --nocapture`.
- **Pausing split into two directions in the engine** (Piper, 2026-12-21: for a later feature, pausing each direction on its own; nothing user-facing yet). `State` has `paused_incoming` and `paused_outgoing`, and an old state file's `paused` reads as both. `Engine::set_paused(id, incoming, outgoing)` sets them, `pause`/`resume` set both, `paused()` is the notes paused both ways (what the session and the apps use today), and `paused_directions` gives a note's two. `exchange` gates each half on its own, and `seen` advances only as far as the side something was held from, so what was held back is sent once it's let through. Tested by `server_sync.rs`'s `each_direction_pauses_on_its_own`. Left for the feature: what cursors show with one direction held, and whether personal values pause too.
- **Step 3 done in the core:**
  - **Writing an edit:** `sync::splice`/`sync::save_edit` write each change's text as itself, with lines as blocks.
  - **The journal:** the editor keeps one of its own changes (`Editor::take_journal`). Changes from elsewhere aren't in it.
  - **Binding:** `NoteLibrary::open(id, settings)` gives a `NoteEditor` whose every call writes its journal into the note's documents, one Automerge change per input (`NoteLibrary::write_edit`).
    - The editor owns only `editor::content::owned_keys()` (the text, its formatting and objects, line styles, anchors, folds and `smartChecklists`). The note's other keys are the library's, so a colour changed while the note is open isn't put back by typing.
    - The read cache is written when the editor closes, not on every keystroke.
    - Sync hears of each edit from the library (`on_local_change` → `Engine::edited`), so the apps don't call `note_changed` for typing.
  - **The invariant, checked:** in every editor test, each change also goes into a pair of documents, whose text must be the editor's, and the whole-note `apply` must then find nothing left to write. It's checked for the first 10 of `steps_fit_whatever_comes_from_elsewhere`'s 500 random rounds, which keeps the suite at about 5 s.
  - **Safety:** in release, a mismatch (the documents' text length isn't the editor's) writes the whole note as a difference instead, so no edit is lost.
  - **Cost:** about 4 ms an input on Piper's longest note (18,000 characters), against 10 µs for the editor alone. It was 67 ms before `save_edit` stopped reading the text back from the document and writing every line's block. The rest is normalising the note (1 ms) and the whole-note marks and objects (2 ms). If the Mac's `TypingPerf` shows it, the next step is writing edits on a thread of their own. Measured by `real_notes.rs`'s `typing_into_the_documents`.
  - **Fixed on the way:** `exchange` could mark as shared a change an editor wrote while it ran, after which nothing more went up. What both sides have now comes from the handle's heads, or from the library's as its changes were taken. `server_sync.rs`'s `typing_goes_up_as_it_happens` covers it.
  - **Edits made from text the documents have moved on from** (a change from elsewhere in the library that the editor hasn't taken in yet) go into a fork at the editor's heads and are merged (`sync::save_edit_at`). The whole-note fallback is a difference from those heads too, so nothing from elsewhere is undone. `NoteEditor::receive` brings the editor's starting point (its text and heads) up to date. `shortcut:` it takes the library's heads at the moment of `receive`, so a change arriving between the app reading the note and calling `receive` is treated as already in it. Step 3b, where the library hands the editor patches itself, ends that. Tested by `library.rs`'s `typing_after_a_change_from_elsewhere_undoes_neither`.
- **Step 3b done in the core:** `NoteEditor::catch_up(selection, table, cells)`, for an editor the library opened, takes in what reached the note's documents since the editor's heads.
  - The note, the heads and Automerge's patches come under one lock (`NoteLibrary::since`), which also ends step 3's `receive` shortcut.
  - The text patches become exact `(at, removed, added)` edits (`sync::text_edits`). `Editor::receive_with` lines the text up with them instead of comparing texts (Myers), then brings objects, marks and line data up to date by position, as `receive` always did.
  - **Fallback:** if the patches hold something the converter can't say (the first block changing, a block replaced) or don't fit, the comparison runs on whatever's left different.
  - The undo stack moves through the changes as before (`take_change`).
  - **Tested** in `library.rs`'s unit tests. A character typed elsewhere among others like it lands where it was typed, where comparing guessed otherwise. And in 40 random rounds of changes from elsewhere (lines included) between local typing, the patches always said what happened and left what comparing leaves.
  - **For the apps (step 5):** when `LibraryHost::changed` names an open note, call its editor's `catch_up` where they call `receive` today.
  - Named `text_edits` rather than the plan's `changes_from_patches`, since only the text needs them.
- **Step 4 done in the core:** the links table (`core/src/links.rs`), the core's half of [Linked from](../features/linked-from.md).
  - **What it holds:** each note's targets (a note, or a heading by its anchor) from its `links` and its tables' `links` (`goby://` and `stickler://`, but not web links or the note itself), and the reverse, which notes link to each.
  - **Kept current** by `NoteLibrary::after_change`, called wherever a note changes: a save, a change from sync, an edit (`write_edit`), a delete. It's built again from the notes in memory at every load, never stored. That's 3.2 ms for 2,000 notes in release, which settles the spec's "keep it on disk or rebuild" question: rebuild.
  - **Asking:** `NoteLibrary::linked_from(id)` gives each note linking to it (trashed ones left out, counted again once put back), whether it links to the note itself, and which headings.
  - **Redrawing:** `LibraryHost::links_changed(ids)` names the notes to redraw when what a note's links show changes (its title, a linked heading's text, being trashed, put back, deleted, or arriving). What a link shows is only worked out when something links to the note, so typing in other notes costs nothing more.
  - Updated as part of each change rather than on a thread of its own, unlike the spec's "off the editor's thread", since it costs microseconds: typing's cost didn't change.
  - **Tested** by `tests/library.rs`'s `notes_know_what_links_to_them`, `notes_linking_to_one_are_told_when_what_it_shows_changes` and `the_links_table_is_quick_to_build`.
  - The apps' lists (where Linked from shows) are each app's work, after this initiative.
- **Step 5, the Mac, done** (in the worktree; nothing installed):
  - **`NoteStore` wraps the core's `NoteLibrary`**, through `LibraryFiles` (its storage as files under `Notes/`, the old note files for the one-time migration, and the library's callbacks). Its Swift API is the same.
    - `fileURL(for:)` is now the note's documents folder, which Show in Finder reveals.
    - `CoreHost` keeps only sync's side.
    - Changes from elsewhere reach the store through `LibraryHost.changed`, and its notifications carry `fromCore` so sync doesn't send them back.
  - **A note window's editor is the library's** (`NoteLibrary.open`), so typing goes into the documents as it's made. Changes from elsewhere come in through `catchUp`. A bound editor never loads an empty note first, which would empty the documents.
  - **The window's save timer stays**, for the window's own keys (frame, font, `modifiedAt`). Its text matches what typing wrote, so it adds nothing. (The plan had it go; it carries `modifiedAt`.)
  - **A scratch library (`GOBY_NOTES_DIR`) doesn't reconnect the real sync account.**
  - **Core fixes the Mac found:**
    - A library editor loaded with its note's own text takes the library's note, which keeps keys a front end doesn't know.
    - A recorded edit keeps a line style's keys that the format doesn't define and the front end left out (`kept_unknown`).
    - A note deleted here isn't made again from its documents before sync hears of the deletion. That was a race, seen in `server-sync`.
    - `exchange` no longer marks as sent what it didn't send (step 3's fix).
  - **Speed:**
    - **The writer thread:** each editor's edits are written on a thread of the library's own, in order (`Writer`, `enqueue`), from a mirror of the editor's content that the writer keeps by making the journal's changes. So the keystroke neither copies the note nor waits for Automerge. Everything that reads or writes notes waits for the writer first (`flush`), except a save, which joins the writer's queue when edits are pending.
    - **Less writing per edit:** `save_edit` skips objects unless an object's character came or went, and folds unless which lines are folded changed or lines came or went. `note::canonical` replaces a JSON round trip.
    - **On the writer, per edit:** about 5 ms in `TypingPerf`'s 42,000-character note (39 ms before the skips), and 2.5 ms on Piper's longest note.
    - **`TypingPerf` (now with its note in the library, as every window's is):** 7.3–8.1 ms a keystroke, against 7.0–7.7 ms on 2026-12-17, and 6.9–7.4 ms with the writer doing nothing. So the writer costs typing about 0.5 ms by a route not yet found. It isn't the keystroke's own work, the save's waiting, or competing for the processor (a utility-QoS writer made no difference). Near the note's top, the 8 ms budget is sometimes missed by up to 0.3 ms.
    - **Tried and dropped:** reading marks per character (`get_marks`), which was far slower than reading them all.
  - **Checks:** all 657 pass, and `server-sync` passes. Two checks were changed to the new behaviour: typing is saved without waiting for the timer, and the live-editing undo check now makes its change from elsewhere through the library.
  - **Seen once, not explained:** `core/tests/server_sync.rs`'s `devices_sync_through_the_server` timed out once in eight runs, after the save joined the writer's queue.
- **The Mac tried on a copy of Piper's notes (2026-12-22):** the worktree's build, copied as "Goby Scratch" with its own bundle ID (`app.gobynotes.Goby.scratch`, so its own user defaults) and Sparkle off, run with `GOBY_NOTES_DIR` at a copy of `Notes/`, while the installed Goby kept running. All 125 notes migrated, none unreadable, and its window reopened as it was. `sync/docs/` kept three documents: two notes shared with Piper by the test account `jane` (`71330613…`, `DDBF5D27…`) that have no note file, so they aren't shown today either. Migration leaves documents it has no note for alone, so nothing is lost; a later sync fetches them again.
- **Core fix (2026-12-22): saving a note open in a library editor keeps the editor's keys** (`owned_keys`, from the library's note): the editor writes them as they're typed, and the app's copy may not have caught up with a change from elsewhere yet, which the save would have undone. The library counts its open editors (`opened`/`closed`). Tested by `saving_an_open_note_keeps_its_editors_text`.
  - **It found a Mac bug:** reading a link chip back from the view encoded its icon again (`LinkChip.iconData`), so every window save changed the note's icons, and sync sent them. A chip now keeps the bytes it was made from until its icon changes. (`undoOutlivesChangesInAWindow` failed on the `objects` fixture until then: the window's note and the library's differed, so the window replaced its whole content.)
- **Step 5, Android, done (2026-12-22)** (in the worktree; tested on the `stickler` emulator, nothing on the Pixel):
  - **`Library` is the core's `LibraryHost`** (`Library.Files`): files under `Notes/`, the old note files migrated and moved to `Notes/json-backup/`, and `changed` updating `notes`. `linksChanged` does nothing yet (`shortcut:`), since Android's chips read titles as they're drawn.
  - **Sync's state moves from `library/sync/` into `Notes/sync/`** once, at load, so the core finds its old documents where the Mac keeps them. `sync/LibraryHost` only stores through `library.files` now, and `startSync` takes `library.core`.
  - **A note's screen edits through the library's editor** (`NoteEditText.library`, then `load` opens it), catches up from the documents in `loadFromElsewhere` (no retyping needed: what's typed is in the documents), and lets it go on leaving (`close`).
  - **Tests:** unit tests 25 pass, among them `SyncTest.aLibraryFromBeforeIsMigrated` (new) and two libraries syncing through a real server. Device tests 28 pass on the emulator, among them `EditorTest.aLibrarysEditorsWriteEachEditAndCatchUp` (new: two library editors of one note, with the keyboard composing). `TypingPerf` now types into a library editor: 703 ms a keystroke on the emulator's debug build against 701 ms unbound (the debug build's known slowness), with the writer finishing 0.2 ms a keystroke behind.
  - **By hand on the emulator:** six of Piper's old note files migrated at launch, and text typed into one survived a force-stop.
  - The worktree needs `apps/android/local.properties` (ignored by Git) copied from the main checkout to build.
- **Checks after both (2026-12-22):** `cargo test -p goby-core` all pass; the Mac's 657 checks and `server-sync` pass; Android as above.
- **Step 5, Windows, done (2026-12-22)** (built and checked on `wvm`, not installed):
  - **The bridge has the library** (`core/cxx`): `open_library(folder)` over `files::Files`, a `LibraryHost` written in Rust (each key a file, written beside and moved over), so C++ supplies no storage. `changed` and `links_changed` do nothing yet (`shortcut:`): Windows has no sync, one window and no note chips.
  - **The editor's tie to the library is public** (`editor::ffi::Bound`, with `open`, `write`, `catch_up`, `caught_up`), so the bridge's `NoteEditor`, which holds its own `Editor`, writes each call's edits as UniFFI's does (an `Editing` guard on every `&mut` call). `Library::open` gives one; `catch_up` is on the bridge for when Windows syncs.
  - **The app** (`apps/desktop/src/main.cpp`) opens a note of the library in `%LOCALAPPDATA%\Goby\Notes` (or `GOBY_NOTES_DIR`): the id given, else the last one open (`QSettings`), else a new one. Its timer saving the file is gone. The `scratch.json` from before is moved in as `Notes/<id>.json` at first launch, which the library migrates and backs up.
  - **Checks:** the bridge's `a_library_s_editor_writes_each_edit_into_its_note` (an old note file migrated, typed into, reopened, an unknown key kept); the Qt check `aLibrarysNoteKeepsWhatsTyped`; all of `build.cmd`'s on ARM64 (the core's tests on Windows and the Qt checks) pass. Run offscreen on a copy of the VM's scratch note, the app migrated it, its backup byte for byte the original. (Run outside `build.cmd`, `goby.exe` in the build folder needs `C:\Qt\6.12.1\msvc2022_arm64\bin` on `PATH`.)
  - **In a window on the VM's desktop (2026-12-22):** the build folder's app, run on a copy of the VM's scratch note through a scheduled task in the signed-in session: typed into (two bullets, each keystroke its own chunk), closed cleanly, reopened with the text there; the backup byte for byte the original. **Scheduled tasks don't start on battery by default**, and the VM is on battery when the Mac is: the trial's task stayed "Queued" until `-AllowStartIfOnBatteries`. `install.cmd`'s `Goby` and `Goby quit` tasks have the same defaults, so they'll stall the same way when the Mac's on battery (not changed yet).
- **Re-checked after the binding change (2026-12-22):** the Mac's 657 checks; Android's 25 unit tests and 28 device tests on the emulator.
- **Step 6, the specs, done at the merge (2026-12-22):** `format/NoteFormat.md` ("Files") and `format/CHANGELOG.md`, the notes, sync and Linked from feature specs, the three app specs, the roadmap, and [long/2026-12-22-automerge-library.md](../long/2026-12-22-automerge-library.md). Merged into `main`; the worktree is removed.
- **Next, when Piper asks:** install from `main` (back up `~/Library/Application Support/Goby/Notes` first; Android on the Pixel; Windows with `install.cmd`, which migrates the VM's real scratch note, and whose scheduled tasks stall while the Mac's on battery) and the by-hand checks under "Verification". Then step 7.6, to decide.


- **2026-12-21, the read cache** (Piper): loading every note's documents took about 6 ms a note (Piper's 125 notes in about 0.75 s, in release, one with 5,254 changes about 120 ms by itself), against tens of milliseconds for the JSON. So each note has `docs/<UUID>/read`, the note as last read from its documents with the names of the chunks it was read from. At launch it's used when the names match, and the documents are loaded when the note is saved. It's never the truth, and it's rebuilt when it doesn't match. The 125 notes now load in 4 ms.
- **Chunk names:** `snapshot/<n>` and `incremental/<n>`, with `n` only ever rising, so a name is never used twice (which the cache relies on). A document's first write is a snapshot (compressed: 502 KB for the 125 notes, against 3.7 MB as one chunk).
- **The device's own keys** (`frame`, `pinned`, `collapsedToBar`, in neither document) are kept in `docs/<UUID>/device`, as JSON.
- **No `library/state.json`:** a synced note's personal document ID is already in sync's state (`sync/state.json`), so the library keeps none of its own.
- **`LibraryHost` has `keys(prefix)`**, so listing chunks doesn't read them.
- **`sync::read` takes each line's block from `spans()`** rather than fetching it again by index, which cost as much as reading the text (291 ms to 115 ms over the 125 notes).
- **Step 2's design, as built 2026-12-21:**
  - The library's documents and `samod`'s handles are two replicas in memory, with one copy on disk (the library's). They're merged both ways by changes: `seen` is the heads both have, and each way sends `get_changes(seen)`, which avoids copying whole documents.
    - A local save (the app calls `note_changed`, as now) sends library → handle, and samod sends it up.
    - The handle changing (`watch` → `render`) sends handle → library, which stores the change, reads the note again and tells the app.
  - **`LibraryStorage`**, samod's `Storage`: for a document the engine maps to a note (shared: the note's; personal: from `state.entries`), `load_range` gives the library's `save()` as one snapshot, and `put`/`delete` do nothing, because the library stores what's merged into it. Other document IDs (ones being fetched before they're a note's) fall back to the host's storage under `sync/docs/`, as before.
  - **Pausing** is not merging, either way. The forks go: the library keeps the paused edits. `sync/paused/<id>/*` forks from before are merged into the library's documents at migration.
  - **`upload`:** the shared document goes up as the library's, with its history intact. The personal values are written into the server's personal document (on a throwaway fork of the shared one), and the library then takes that document as its own (`replace_personal`).
  - **Roles:** the engine tells the library each note's role (`set_role`). A viewer's save writes only its personal document. An editor's goes through `sync::apply` with `owner = false`.
  - **Mapping 1:** if a merged shared document doesn't read (still mapping 1), the library writes its own note into it again, which is the "a device that has it rewrites it" rule. Migration does the same (`a_mapping_1_document_is_rewritten_at_migration`). The server test for it went, since a device can no longer keep a mapping 1 document of its own.
  - **A personal document is samod's alone until the library adopts it** (`docs/<UUID>/personal-id` records which it is), so a local personal document and the server's, with separate histories, are never merged as one.
  - **`SyncHost`** loses `note_ids`, `note`, `save_note` and `delete_note`. It keeps its storage methods for `sync/` (state, settings, fallback documents), which is a smaller change than moving them, a deviation from the plan. The app hears about notes changing from elsewhere through `LibraryHost::changed(id, note or none)`.
  - `forget` (signing out) removes `sync/` only, so the library's documents stay.

### Step 7.6: the plan

Started 2026-12-22, in `.worktrees/rust-core-7.6` on `cross-platform/rust-core/changes-8`. Builds and checks only from the worktree; nothing installed or deployed until it's merged.

**Decided (Piper, 2026-12-22):**
- **The protocol is the core's, on both ends.** The apps run it natively; the server (Node) runs it through the core's WebAssembly build, and keeps its sockets, SQLite, accounts and permission checks in TypeScript. One implementation, so the two ends can't drift.
- **The server's documents get a new layout**, as the apps' library keeps them (a snapshot and later chunks, compacted), migrated once from automerge-repo's `chunks` table.
- **Cut over:** protocol 3 only. Apps on protocol 2 are told to update (426 `app_too_old` at sign-in; their `/api/ws` closes). The server and the apps are released together.

**Protocol 3** (`/api/ws`, the same URL):
- Each WebSocket binary message is one CBOR map: `{type: "sync", doc, data}` (an Automerge sync message for the document `doc`, both ways), or from the server `{type: "unavailable", doc}` (no such document, or no permission). Document IDs stay as they are: a shared document's is the note UUID's 16 bytes in automerge-repo's encoding, a personal document's the server's choice.
- The device starts: it sends a sync message for each document it wants (as `GET /api/notes` lists them). The server answers, and from then on sends that connection what changes in those documents. It announces nothing else.
- **Each connection starts fresh**, both ways (sync states aren't kept across connections), as protocol 2 already requires.
- A viewer's changes are dropped by the server; the rest of their messages are answered. Signing out closes with 4001, as now.
- No `join`, peer IDs, storage IDs, ephemeral messages or `request`: presence stays on `/api/live`.

**In the core** (`core/src/protocol.rs`, sans-IO: no sockets or threads, so it builds for WebAssembly):
- The messages, encoded and decoded (`minicbor`, already in the lock file through samod).
- `Peer`: one connection's sync states, by document. `receive(doc, message)` gives what to apply (the server strips a viewer's changes first); `outgoing(doc)` gives the next message for a document, if any.
- `Server`, for the server's WebAssembly: documents in memory, loaded from and written to storage through what the server hands in and takes out (no callbacks into JavaScript mid-call); connections, each with the documents it has asked for and its permission for each (the server says, per document, when asked); `receive(connection, bytes)` → the messages to send (to this and other connections), the documents that changed (for the server's notices), and the chunks to store. Compaction as the library's.
- **The client's engine** (`engine.rs`) keeps its shape: the samod `DocHandle`s become in-memory replicas the engine owns, `exchange` is unchanged between the library and the replicas, and a connection task of its own syncs the replicas with the server over `live::connect`'s WebSocket, reconnecting with backoff. `LibraryStorage`, `WsDialer` and the `samod` dependency go.

**The server:**
- `sync.ts` speaks protocol 3 through the core's `Server`; `automerge-repo` and its WebSocket adapter go. `PROTOCOLS = [3]`, the core's `PROTOCOL` 3.
- `storage.ts`: a `documents` table (`doc`, `kind` snapshot or incremental, `n`, `data`). A migration (`db.ts`, which backs up first) loads each document from `chunks` through the core and writes it as one snapshot; `chunks` is renamed `chunks_automerge_repo` and kept until a later release drops it.
- What used the repo: change notices (`noteChanged`, from the core's changed documents instead of `onSave`), deleting documents, making personal documents, and reading documents for export and the admin panel.

**Order of work** (a commit or more each):
1. `protocol.rs`: messages and `Peer`, with tests: two peers in memory, a viewer's changes dropped, a fresh connection after a dropped one sending everything again.
2. The core's `Server` and its WebAssembly bindings, with Rust tests: several connections, permissions, changed documents, storage chunks and reloading them.
3. The server on it: sync, storage and migration, protocol 3; its `npm test`, with a test migrating a protocol 2 server's data.
4. The client engine on it, without samod; `core/tests/server_sync.rs` passes against the new server.
5. The apps: the Mac's checks and `server-sync`, Android's unit tests (two libraries through a real server) and device tests on the emulator, Windows' build (it doesn't sync yet).
6. At merge: `format/SyncFormat.md` (protocol 3), `format/CHANGELOG.md`, the server spec, the sync feature spec, this initiative, a writeup in `specs/long/`. Deploying to `goby` waits for a release, with the apps.

### Step 7.6: where it's got to

In `.worktrees/rust-core-7.6`, branch `cross-platform/rust-core/changes-8` (2026-12-22).

- **Step 1 done** (`19aee22`): `core/src/protocol.rs`, the messages (CBOR maps through `minicbor`) and `Peer`. A viewer is Automerge's read-only sync state (`sync::State::new_read_only`), not changes stripped from messages: stripping looped, the server asking again for the change it dropped and the viewer sending it again.
- **Step 2 done** (`436e92c`): `core/src/sync_server.rs` (`SyncServer`: documents, connections, `receive`/`reset`/`remove`/`put`/`load`, chunks as the library's), and its WebAssembly bindings (`wasm.rs`: `SyncServer`, `SyncOutcome`, `protocolMessage`, `readProtocolMessage`; `js-sys` added for arrays of bytes).
- **Step 3 done** (`45b0ea4`): the server on it. `src/core.ts` loads the core once; `src/sync.ts` (`Sync`), `src/storage.ts` (the `documents` table), `src/docid.ts` (base58check IDs, checked identical to automerge-repo's on 2,000 random IDs), and `db.ts`'s second migration (`migrateChunks`, a function: migrations can now be SQL or a function), which keeps the old table as `chunks_automerge_repo` (dropped on a new server, where it's empty). `PROTOCOLS = [3]`; automerge-repo, its WebSocket adapter and `cbor-x` are gone. The tests' devices (`test/helpers.ts`, `Client`) speak protocol 3 with JavaScript Automerge's sync states and the core's messages, behind the few automerge-repo calls the tests used. The peer-ID and storage-ID tests became "a message that isn't protocol 3 closes the connection" (4400) and "an app on protocol 2 is told to update"; `test/migrate.test.ts` is new. `format/SyncFormat.md`'s protocol section is protocol 3's.
- **Step 4 done** (`9191821`): the engine on protocol 3. `core/src/connection.rs` (`Connection`, `DocHandle`): replicas in memory, each with its own lock and its own sync state, so the engine can read one while it has another (adopting a personal document does: one lock for them all deadlocked there); the connection's lock is never held while a replica's is taken. One connection at a time over `live::connect`, reconnecting with backoff (0.5 s doubling to 30 s), every document started again on each. `fetch` fails at once when the server has nothing for a document (a note registered elsewhere and not yet sent), as samod's did, rather than waiting out its 60 s. A replica made from the library's document gets a writer ID of its own. `engine.rs` keeps its shape (`exchange` unchanged); `LibraryStorage`, `WsDialer`, `doc_id` and the `samod` dependency are gone, and the old `sync/docs/` (samod's copies of documents being fetched) is removed at start. `PROTOCOL` is 3.
- **Step 5 done** (2026-12-22): nothing in the apps changed. The Mac's 658 checks and `server-sync` pass; Android's 25 unit tests (two libraries through a real server) and 28 device tests on the emulator pass; Windows builds and its checks pass on `wvm` (on this branch); `scripts/check-all.sh` passes. `core/tests/server_sync.rs` passed five runs in a row, about 4 s each.
- **Tests:** `cd core && cargo test -p goby-core` (187), `cargo test -p goby-core --test server_sync -- --ignored` (5); `cd apps/server && npm test` (37) and `npm run typecheck`; then the apps as above, or `scripts/check-all.sh`.
- **Step 6 done** (2026-12-23, at merge, with 0.9): the specs, changelogs and [long/2026-12-23-protocol-3.md](../long/2026-12-23-protocol-3.md). Was: `format/SyncFormat.md`'s protocol section is already protocol 3's (the server's rule: in the same commit as the code); still to do are `format/CHANGELOG.md`, `specs/apps/server.md` ("The API", "Implementation"), `specs/features/sync.md`, the app specs where they name samod or automerge-repo, this initiative, the server's `CHANGELOG.md` and the apps' (protocol 3: update the server and the apps together), and a writeup in `specs/long/`. Deploying to `goby` waits for a release, with the apps.
- **A real server's data migrated (2026-12-22):** a copy of a real server's database (taken with `VACUUM INTO` on a read-only connection, deleted afterwards), migrated here in 1.4 s: 334 documents, 264 with exactly the same changes and heads as before, none different; the other 70 were empty (automerge-repo's snapshots of documents with no changes), which the new layout has no chunks for and the server treats as before. 8 notes don't read, before and after alike: still in mapping 1. 715 KB of chunks became 544 KB. The server's Docker image builds (311 MB), and run on another copy it backed up, migrated, started and answered `protocols: [3]`.
- **Checked by hand (2026-12-23):** two copies of the Mac app (their own bundle IDs and notes folders) against a local protocol 3 server, one account then two. All passed: a note made before signing in uploads with its history; a second device receives it, and opening it writes nothing; typing on both at once arrives intact, with each other's carets on the right characters (checklist lines too); pausing a note keeps both sides' edits apart until it resumes, then both have both; shared as a viewer, the note and its live edits reach the other account and its view is read-only; as an editor its edits arrive; signing out removes the shared note and signing back in brings it back, syncing; edits made while the server was stopped arrive once both reconnect (within 30 s). A device that signs out of one account and into another keeps the first account's notes but doesn't sync them ("belongs to another account").
- **Found by the check and fixed:** typing after a note's first sync failed ("invalid hash"); Settings ▸ Sync flipped size on Connect; others' carets sat a list indent too far right; a change from elsewhere was stamped and saved back (typing lagged); opening a note with smart checklists off took Done sections apart and put them back (doubling lines when two devices did it) — these on `main` through `cross-platform/rust-core/bugs-2`. On this branch only: a one-way sync race in `exchange` (changes and heads read in one `with_document`, `e3e23b8`), and an edit the view made itself (accessibility, dictation) written as the rest of the line plus its line ending, which moved other devices' carets at the line's end onto the next line (`Editor::record` trims the change to what changed, `961056b`; a 7.5-era bug, not yet on `main`).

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
2. **Windows and Linux share one Qt front end.** *(Changed 2026-12-23: Linux gets GTK, and WPF is being tried for Windows.)* Compose for Desktop's advantage was reusing Android's Kotlin model, which the core makes moot. Qt's text documents take inline objects (`QTextObjectInterface`) on U+FFFC, as Goby does. Still to settle in the Windows and Linux specs: Qt Widgets or QML (Widgets' text editing is more mature), and linking Qt dynamically to stay within the LGPL. Qt can't keep a window above others on Wayland: that's the compositor's call.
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

*Items 1 and 2 revised 2026-12-21 (see "Step 7.5: the plan"): no JSON copy, so no watching JSON files; plain-text sync comes back later with Markdown folders.*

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
- 2026-12-21 — Step 7.5 planned: the documents as the only copy of each note (no JSON copy, revising 2026-12-14), the library on the `automerge` crate with `samod` only for the network, each edit as its own change, changes from elsewhere as patches, and the links table.
- 2026-12-21 — Step 7.6 proposed: Goby's own sync protocol on both ends in place of `samod` and automerge-repo (protocol 3), to decide after 7.5.
- 2026-12-21 — Step 7.5: the engine pauses each direction of a note's sync on its own (incoming, outgoing), for a later feature; today's pause is both.
- 2026-12-21 — Step 7.5, step 3: an open note's edits go into its documents as themselves, one change per input, and up to the server as they're made.
- 2026-12-21 — Step 7.5, step 3b: changes from elsewhere go into an open note's editor where they were made, from the documents' patches, with comparing the notes as the fallback.
- 2026-12-21 — Step 7.5, step 4: the links table in the core, rebuilt at each launch, with `linked_from` and `links_changed`.
- 2026-12-21 — Step 7.5, step 5: the Mac on the library, its windows' edits written as they're made on a writer thread of the library's; all its checks pass.
- 2026-12-22 — Step 7.5, step 5: Windows on the library, through the cxx bridge, with a file store in Rust; step 5 done.
- 2026-12-22 — Step 7.5, step 5: Android on the library, its note screen's edits written as they're made; saving a note open in an editor keeps the editor's text; the Mac's link icons are saved as they came.
- 2026-12-22 — Step 7.5 done and merged into `main`: the specs updated. See [long/2026-12-22-automerge-library.md](../long/2026-12-22-automerge-library.md).
- 2026-12-22 — Fix after 7.5 (`cross-platform/rust-core/bugs`): typing in a Mac window lost characters and moved the caret while signed in to sync. The window's own save moved the documents, after which every edit was merged in from the editor's old heads and told the app of a change; the window then replaced its text with that (possibly stale) note. An edit merged with changes that leave the editor's keys alone now moves the editor to the documents' heads and tells the app nothing, and a library-bound window keeps its own text on `receive`.
- 2026-12-22 — Performance (`android/various/improvements`): `write_into` writes a save of keys beside the content as `save_edit` does; `NoteLibrary.touch` sets an open note's `modifiedAt` on the writer thread; `save_edit_at` writes at an editor's version in place (`transaction_at`) rather than forking (561 → 2.3 ms on a long note's documents), while `save_at` still forks so `merges/` keeps its results. See [long/2026-12-22-android-performance.md](../long/2026-12-22-android-performance.md).
- 2026-12-23 — Fixes after 7.5, found trying 7.6 by hand (`cross-platform/rust-core/bugs-2`): an editor open on a note at its first sync went on from the personal document `adopt` replaced (`write_edit` takes that document's heads when the editor's aren't in it), where every edit had failed with "invalid hash"; and the Mac opened a note's editor with smart checklists off, so opening a note took its Done sections apart and put them back, which doubled lines when two devices did it at once (one real note gained about 80 duplicated lines). Plus the Mac fixes in `specs/apps/macos.md`.
- 2026-12-22 — Step 7.6 decided and started: the protocol in the core on both ends (the server through WebAssembly), the server's documents in a new layout, and a cut-over to protocol 3. See "Step 7.6: the plan".
- 2026-12-23 — Linux will be GTK, not Windows' Qt front end; a WPF front end is being tried for Windows.
