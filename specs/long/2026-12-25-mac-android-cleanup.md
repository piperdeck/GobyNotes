# Cleaning up the Mac and Android apps (2026-12-25)

Branch `cross-platform/various/improvements`, local only: not pushed, merged, released or installed. Behavior is the same except for the bugs below. Table storage, the server, Windows and `core/` weren't touched.

## To look at first

- **Two typing checks sit at their limit, and did before this work.** `typing-perf` allows 8 ms a keystroke. Averages of five runs each, old and new code taking turns on a busy Mac:

  | typing in | before | after |
  |---|---|---|
  | a long note, near its start | 7.64 ms | 7.62 ms |
  | its middle | 7.23 ms | 7.15 ms |
  | its end | 6.82 ms | 6.73 ms |
  | a table's cell | 8.13 ms | 8.12 ms |
  | a checklist widget of 200 items | 8.14 ms | 8.32 ms |

  The differences are smaller than those between runs. Typing wasn't made faster.
- **The bug fixes in signing in and out** (`Sync.kt`, `SyncSession.swift`) change the order things happen in, so they deserve the closest read.
- **Not tried by hand.** The apps were tested by their checks and tests only, and nothing was installed in `/Applications` or on the Pixel.

## Bugs fixed

Mac (`8e67b3d`):

- A note deleted on another device kept its window open, and its next save brought it back. The window now closes without saving.
- All Notes kept showing a note without its image when the image came after the note.
- The Share panel stayed empty if the note reached the server while the panel was open.
- Signing out while connecting could leave the old account's status showing: what an old connection says is now ignored.
- A profile photo that failed to load was never asked for again.

Android (`c2b607e`, `1b26731`):

- An image that came after its note didn't show until Goby was reopened.
- Photos taken on their side showed sideways on cards, in tables and in the crop editor, and were cropped in the wrong place. (Android 8 still doesn't turn them; marked `shortcut:` in `Images.kt`.)
- **Security:** a shared note could name an image so that Goby read or wrote outside its images folder. Such names are refused now.
- Undo after archiving, deleting or recoloring notes in the list also undid changes that had arrived since.
- Tables kept their old size when the note's font or text size changed.
- Signing in crashed if the backup made first failed, and two backups in the same second collided (found by the new sign-in test).
- Signing out while connecting could leave Goby syncing, and settings changed while connecting never reached the account.
- Sharing an image whose file is missing, and exporting to a folder that can't be written to, crashed.
- A widget's other names could show as empty in Settings.

## Structure

Code was moved, not rewritten. A script compared the lines removed with those added in each split: only the intended renames differ.

| file | lines before | after |
|---|---|---|
| Mac `NoteTextView.swift` | 2,531 | 1,708 |
| Mac `AllNotesWindowController.swift` | 2,211 | 777 |
| Mac `NoteWindowController.swift` | 2,046 | 639 |
| Android `NoteEditText.kt` | 1,929 | 1,156 |
| Android `EditorScreen.kt` | 639 | 437 |

- What moved where is under "Main types" in [apps/macos.md](../apps/macos.md) and "Structure" in [apps/android.md](../apps/android.md). Some Mac members that were `private` are now internal, since other files use them.
- **Repeated code** merged on Android: four versions of "what changed between two texts" are one (`commonEnds`, which never splits an emoji), and so are the readers of formatting runs, table cells and web addresses.
- **Names:** `Chips.kt` is `ObjectRenderer.kt`; Android's log tag `StickEdit` is `GobyEdit`; the Mac's `Bugs7Tests`, `Bugs8Tests` and `Bugs9Tests` are `CodeAndTypingTests`, `SeveralCursorsTests` and `EmptyLineTests`.
- **Dead code:** unused functions, wrappers and one-use helpers are gone from both apps.

## Tests

- New: the Mac fixes above; Android's late and turned images, image names, sign-in and sign-out with a real test server (`scripts/check-sign-in.sh`), links, Ctrl shortcuts, and resizing an image.
- Mac: all 662 checks passed, and `server-sync`. `typingAutosavesWithoutAnyAction`, which failed now and then, no longer depends on timing.
- Android: all unit and device tests passed on the emulator, and the sign-in test separately. `ChecklistWidgetTest.inAWindow` still fails now and then (it did on the unchanged code too): a doubled space, mostly just after the emulator starts. Not solved.

## Left alone

- `TableView.swift` (2,304 lines) and Android's `TableModel.kt` and `TableEditor.kt` are still big: splitting them would collide with the table storage work.
- The core doesn't say a note was uploaded when it was first saved after connecting. Possibly a small gap in sync; it's in `core/`, so it wasn't changed.
