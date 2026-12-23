# Trying out an editor for Windows

What a Windows editor has to show before it's chosen. Put each candidate through the same list, on the same note (`note.json`), so they compare. Results: `specs/long/2026-12-23-wpf-trial.md` and `specs/long/2026-12-23-richedit-trial.md`, whose checks (`apps/windows-win32/src/bin/checks.rs`) have the same names, near enough.

`note.json` has headings 1–6, formatting, highlights, wrapped lists three deep, a line broken with U+2028, a quote, a fold, a tag, a stamp, a link, a sum, a table, several scripts and emoji, and a key no app knows (`keptUnknown`).

| # | Check | How WPF's is checked |
|---|---|---|
| 1 | After any edit the view's text, looks and line data equal the core's, over 3,000 random edits | `AnythingDoneAgrees` |
| 2 | An edit reaches the library and is there when it's opened again; unknown keys are kept | `ALibrarysNoteKeepsWhatsTyped` |
| 3 | Headings, bold, italic, highlights; an empty heading or item keeps its size and marker | `FormattingIsDrawn`, `EmptyItemsHaveTheirMarkerAndSize`, pictures |
| 4 | Wrapped list lines and quotes hang under their text, at every level | `WrappedLinesHangUnderTheirText` |
| 5 | A fold hides its lines, and the caret goes past its ⋯ with every arrow | `FoldingHidesAndTheCaretSkipsIt` |
| 6 | A chip is one character to the caret, the selection and Backspace | `ChipsAreOneCharacter` |
| 7 | A table sits in the text; a cell is typed in where it is; undo reaches it | `ACellIsEditedInPlace`, `LongCellsWrap` |
| 8 | Undo and redo are the core's, and put the caret back | `UndoAndRedoAreTheCores` |
| 9 | Dead keys, and real key presses through Windows | `live` |
| 10 | Composing Japanese with Microsoft's IME: the text being composed shows at the caret, and goes in once | by hand |
| 11 | A keystroke in a 44,000-character note takes 8 ms or less, laid out | `perf` |
| 12 | A frameless window in the note's colour, light and dark, that snaps | `live`, pictures |
| 13 | Colour emoji | pictures |

`scripts/build.cmd` builds and checks, `Goby.Checks perf` and `shots` measure and take pictures, `scripts/live.cmd` types on the VM's desktop for some seconds, and `scripts/try.cmd` opens the note there to try by hand.

## All Notes, in Win32

Written before the trial of it (`apps/windows-win32/src/home.rs`); results in `specs/long/2026-12-23-win32-all-notes-trial.md`. What's asked: how much of Windows 11's look and handling has to be made by hand, and is the result good enough?

It has the sidebar (Active Notes, Archive, Trash, tags), search, sorting, list and grid, choosing one note or several, a right-click menu, star, archive, trash, put back, delete, dragging onto the sidebar, and opening and making notes.

| Check | Pass |
|---|---|
| Correctness | After each of 2,000 random actions, what's shown is what the library says, and what's chosen is among it |
| Speed, 2,000 notes | On screen in 0.5 s once the library is loaded; a frame of scrolling in 8 ms; a letter of a search in 50 ms |
| Look | Mica, dark mode, the accent colour, rounded corners and Windows' own icons, beside a Windows 11 app |
| Keyboard | Everything can be done without the mouse, and the focus shows |
| Screen readers | Every note, tag and button is found by name, can be chosen, and tells of the focus moving |
| Input | The search box takes dead keys, the clipboard and undo, as Windows' own does |

Left out: renaming, colouring and adding tags, sorting by date stamps or by hand, images' thumbnails, sharing, export, emptying the trash, settings.
