# Live editing: doubled typing and cursors in the wrong place (2026-12-15)

Branch `cross-platform/live-editing/bugs`. Found with the Mac and a Pixel 8 Pro in the same note, Piper typing on the Mac.

## Typing doubled by the device watching

Piper's typing on the Mac came out with pieces doubled and lost ("characracters keepektting"). The phone's `StickEdit` log showed it saved nothing itself, but the note's change history (each change's commit message names its device) showed the phone writing copies of what the Mac had just typed.

Cause: the core's `render` (`core/src/engine.rs`) took the documents' heads, then read the note in a separate call. A change arriving between the two was in the note handed to the app but not in `seen`, so the next `write` (render writes the app's copy first, to merge waiting edits) diffed the app's copy against the older `seen` and put that change in again as this device's. Fix: the heads and the note are read under the same document locks.

## Cursors ahead of or behind the text

Presence goes on `/api/live` and changes on `/api/ws`, so a cursor could arrive before or after the text it was measured in, and showed in the wrong place while someone typed, settling when they stopped.

- The Mac now sends its cursors in the saved text (typing not yet sent left out, as Android already did), and again after each save and each change received, not after its window has closed (`NoteWindowController.reportPresence`, `keptOffset`).
- Presence carries `version`: the shared document's heads the ranges are measured in (`format/SyncFormat.md`, "`/api/live`"). The core sends the heads of `seen` (the version the app's copy was last written from or read into). A receiving core moves the ranges from that version to its own `seen` with Automerge cursors (`sync::place`: a caret is anchored to the character before it, so it stays after it), keeps a cursor where it was while it lacks that version (or the characters it follows), and places every peer's cursors again after each change from elsewhere (`Engine::rendered`, `Session::place_peers`). Presence without `version`, from older apps, is taken as it is. The server relays `version` (hex hashes only, up to 64).
- `shortcut:` the version sent is the one last written or read, so presence sent within 50 ms of a save not yet written in is measured against the version before it.

Tests: `core/tests/cursors.rs`, the server's presence test, `LiveEditTests.cursorsAreSentInTheSavedText`. Deployed to Piper's server on 2026-12-15.
