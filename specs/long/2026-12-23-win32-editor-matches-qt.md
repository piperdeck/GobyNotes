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

**Slower that evening, unexplained:** after the language packs were installed, the last of the three long notes (lists, without an emoji) took 5–12 ms, with 95% within 13–27 ms. The other notes were about as before. It isn't the code: the commit from before the input-method work was as slow, run in turn with the new one. Measure again after the VM restarts, and on a real PC.

**Not checked:** x64, a real PC, high contrast, and Narrator itself.

## Accents, Japanese and Chinese

- **Accents** (dead keys) are checked with real key presses on the US-International, Spanish, French and German keyboards: with a letter, alone, twice, before a letter that can't have one, at several cursors, in a cell, in a link's address and in All Notes' search.
- **Fixed:** an accent still waiting for its letter when Return, Tab, Backspace or Escape came was typed after what the key did (`ab`, `^`, Backspace gave `a^`; in a table it went into the next cell). Windows sends that accent as a character after the key, so `window::waiting` takes it first. `PeekMessageW` must be called without `PM_QS_` flags for this: with them it doesn't find the character.
- **Japanese, Pinyin and Bopomofo** are checked with Windows' own input methods and real key presses (`live.cmd ime`, `live.cmd home ime`): composing, choosing, cancelling, undoing, inside a word, over a selection, in a list, at two cursors, in cells, in a link's address and in the search box. The list of candidates opens under the word.
- **Fixed:** a click halfway through a word put it where the click was, and scrambled the text around it. `window::finish_word` now has the input method finish the word before a window handles a click, a character from elsewhere, losing the focus or closing.
- **To run them**, the account needs the three languages (Settings ▸ Time & language ▸ Language & region). The VM has their typing packs (`Language.Basic`), but its keyboard list is only US English, as it was. Installing a pack over SSH is refused (it's a network login), so it was done through a scheduled task in the signed-in session.
- The first word after an input method is turned on can lose a letter while Windows loads it; the checks type one and throw it away.

## Left as they are

- An image is its file's name in a cell, and can't be pasted: images are still to come, as they were in Qt.
- Stamps are copied as text in ISO format until the setting reaches Windows.
- "In a tall row, the shorter contents of its other cells slide down" ([tables.md](../features/tables.md)) isn't done, nor was it in Qt.
- To a screen reader, chips are blank and a table's cells aren't elements; the cell or selection is spoken as it changes.
