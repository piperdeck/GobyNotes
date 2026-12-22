# The library is Automerge documents (rust-core step 7.5)

Merged 2026-12-22 from `cross-platform/rust-core/changes-7`. The full record, with every choice and measurement, is in [initiatives/rust-core.md](../initiatives/rust-core.md) ("Step 7.5: the plan" and "Step 7.5: where it's got to").

## What changed

Before, each note's JSON file was the truth, and only synced notes also had Automerge documents (samod's, in `Notes/sync/docs/`), kept in step by diffing the whole note on every save. Two copies could disagree, unsynced notes had no history, and every save re-diffed the note.

Now **every note is its two Automerge documents**, shared and personal, synced or not. The JSON files are gone from the library.

- **On disk:** `Notes/docs/<UUID>/shared/` and `personal/`, each a `snapshot/<n>` plus `incremental/<n>` chunks, compacted into a new snapshot every 64. Beside them: `device` (window frame, pinning, collapsed-to-bar: in neither document), `read` (a cache of the note as last read, used at launch when its chunk names match, so launch doesn't load history), and `personal-id` (a synced note's personal document). A chunk that won't load is moved to `docs-unreadable/<UUID>/`, never deleted.
- **One library for every app**, the core's `NoteLibrary` (`core/src/library.rs`), over a `LibraryHost` each app supplies (key/value files, how a stamp reads, the old note files, and two notices: a note changed from elsewhere, and links to redraw). The Mac's `NoteStore`, Android's `Library` and Windows' bridge (`core/cxx`, with its file store written in Rust) are all on it.
- **Each edit is its own Automerge change.** An editor the library opens (`NoteLibrary.open`) writes what each input did into the documents as that change (`sync::apply_change`), on a writer thread of the library's, so typing doesn't wait for Automerge. Changes from elsewhere come into an open editor as patches, placed where they were made, with `receive` as the fallback. Saving an open note keeps the editor's text, so a save can't undo a change that has arrived but not yet reached the window.
- **Sync** uses the library's documents: samod's storage is an adapter over them, so there's one copy on disk. Samod is only the network layer now. A note made while signed out keeps its history when it first syncs, and its personal values are copied into the server's personal document. Signing out keeps the documents.
- **The links table** for [Linked from](../features/linked-from.md) is the core's: built in memory at load (fast enough not to store), updated on each save and change from elsewhere, with `linked_from(id)` and the `links_changed` notice. No app shows the list yet.

## Migration

Once, at the first launch of a version with it. Each `<UUID>.json` gets documents (from samod's documents where the note was synced), is checked to read back the same, and is moved, unchanged, to `Notes/json-backup/`. A note that fails the check keeps its file and is listed as unreadable. Sync's old document copies are removed once taken in. Tried on a copy of Piper's 125 notes: all migrated.

**Going back:** an older Goby sees an empty library unless the files in `json-backup/` are moved back by hand, and then sees the notes as they were at migration.

## Dropped

The JSON copy beside each note decided on 2026-12-14 (Piper, 2026-12-21: no copy, a backup instead). Watching the JSON files for outside edits goes with it, to come back later as plain-text sync with Markdown folders.
