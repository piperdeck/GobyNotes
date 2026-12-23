# The Win32 editor does what the Qt editor does

2026-12-23, on `windows/various/changes-2`. Step 1 of "Next" in [windows.md](../apps/windows.md).

## What was built

- **Keys:** every shortcut the Qt editor had, with the same keys.
- **The mouse:** checklist circles, fold chevrons and ⋯, a Done section's ⋯ and ✕, double- and triple-click, dragging, and Alt for more cursors.
- **Several cursors**, in the text and in tables' cells.
- **The completion list:** widgets, stamps, tags, and math's operations and variables.
- **Copy and paste** as Goby's own format and Markdown, and plain with Shift. As in the Qt app, there's no HTML and no images.
- **Smart checklists**, with their Done sections; **math**, with its answers; **links** (Ctrl+K, an address only).
- **Tables:** typing, moving, selecting, copying, dragging rows, columns and sizes, freezing, scrolling, and the right-click menu.

## How

- **RichEdit has one selection.** It's the main cursor; `View::extra` holds the others, drawn by the editor. Moving them runs RichEdit's own movement at each in turn.
- **A cell being edited has a `View` of its own**, sharing the window's coordinates, put back into the table after each edit. Undo stays the note's.
- **`table.rs` only lays out and draws; `cells.rs` holds what's done.** Cells that didn't change keep their layouts.
- **Menus run outside the window's borrow** (`NoteWindow::answer`), since Windows sends the window messages while one is open.

## Faults the pictures and the real keys found

The checks that compare text with the core passed throughout; these only showed when looked at, or used by hand.

- **A table taller than the window wasn't drawn** once its bottom was below the window: a line's place is its bottom, and drawing stopped at the first line past the end. There's now a check that counts drawn pixels.
- **A scrolled table was drawn over its row handles.**
- **A checked circle beside a cell of two lines was in the wrong place:** `GetLineMetrics` fills in nothing unless there's room for every line.
- **Insert Row from a second table's handle** went to the table being edited, not the one clicked.

## Checked

In the VM (ARM64), all passing: 31 editor checks, which include random edits, clicks and extra cursors in the text and in tables; 9 of All Notes; both sets with real keys and the mouse on the desktop; and the core's own tests.

Typing, median and 95th percentile of 100 presses, 8 ms allowed:

| Note | Median | 95% |
|---|---|---|
| Prose, 44,000 characters | 2.6–3.4 ms | 3.1–13.5 ms |
| Lists, headings and folds, 44,000 characters | 4.1–5.2 ms | 5.3–10.6 ms |
| A table of 30 rows and 9 columns | 2.7–4.7 ms | 6.2–9.1 ms |

So the usual press is within the limit, and in some runs more than one in twenty isn't.

**Not checked:** composing Japanese or Chinese, x64, a real PC, high contrast, and Narrator itself.

## Accents, Japanese and Chinese

- **Accents** (dead keys) are checked with real key presses on the US-International, Spanish, French and German keyboards: with a letter, alone, twice, before a letter that can't have one, at several cursors, in a cell, in a link's address and in All Notes' search.
- **Fixed:** an accent still waiting for its letter when Return, Tab, Backspace or Escape came was typed after what the key did (`ab`, `^`, Backspace gave `a^`; in a table it went into the next cell). Windows sends that accent as a character after the key, so `window::waiting` takes it first. `PeekMessageW` must be called without `PM_QS_` flags for this: with them it doesn't find the character.
- **Japanese and Chinese aren't checked.** The VM has neither language pack. Their input methods' programs are there, but Windows won't activate them, and a plain Windows text box gets only Latin letters too.

## Left as they are

- An image is its file's name in a cell, and can't be pasted: images are still to come, as they were in Qt.
- Stamps are copied as text in ISO format until the setting reaches Windows.
- "In a tall row, the shorter contents of its other cells slide down" ([tables.md](../features/tables.md)) isn't done, nor was it in Qt.
- To a screen reader, chips are blank and a table's cells aren't elements; the cell or selection is spoken as it changes.
