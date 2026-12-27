# The Windows note's page: code, sticky headings, reader layout, break-out, spelling, dragging, screens

2026-12-26, on `windows/various/changes-2`. What was built, and the choices made without asking. Checks are in `checks_page.rs`.

## Code

- **highlight.js runs in Chakra**, the script engine that comes with Windows (`chakra.dll`, from System32), on a thread of its own (`syntax.rs`). It's the same file the Mac runs, so both find the same things. Decision 17 is still formally open; this is what's built. Microsoft no longer develops Chakra but still ships it; if it goes, code loses its colors and nothing else.
- Chakra doesn't know `\p{…}` in regular expressions, so those classes are written out as ranges before the file is read.
- Blocks over 100,000 characters aren't colored.
- Line numbers follow the synced `codeLineNumbers` setting.

## Sticky headings

- `sticky.rs` works the stack out from RichEdit's own positions each time the note's drawn. A stuck heading is laid out again with DirectWrite, by what lays out tables' cells.
- The caret, a found word and a heading gone to are scrolled out from under the stack. Tables' frozen rows go below it.
- A click on a stuck heading does nothing, except on its chevron, as on the Mac.

## Reader layout

- `reader.rs` gives RichEdit only the column. Tables and images wider than it are drawn over the margins, centered; RichEdit keeps room for them only as wide as the column.
- **Fill Width** takes an image's maximum width away, as before, so it fills the column. The Mac writes the line length there instead.
- "Contents in the Margin", in the note's ⋯ menu, hides the list in one note, on this device.
- Limit: the list in the margin has no screen-reader elements or keyboard focus of its own.

## Break-out

- The core has it (`Input::BreakOut`). "Break Out to New Note" is at the top of the right-click menu when text is selected. The new note is saved before anything's taken from the first.
- Limit: not for selected cells, or with cursors in several cells.

## Spelling

- Windows' spell checker (`ISpellChecker`), on a thread of its own (`spell.rs`), in the account's language, or English if it hasn't got that one.
- Code, addresses, and the word being typed aren't marked. The right-click menu has suggestions, Add to Dictionary (Windows' own dictionary) and Ignore (until Goby quits).
- Limits: one language at a time; a table's cell shows its misspelled words only while it's edited.

## Dragging

- The core moves or copies within a note as one step to undo (`Input::Drag`); `drag.rs` is the rest, by OLE. Ctrl copies. To another app it's always a copy.
- Images go between lines, where a line shows; an image that's moved takes its line with it.
- Limits: out of a checklist widget or a table's cell it's only copied; nothing can be dropped inside one, only beside it.

## Screens

- A window moved to a screen of another scale is laid out again there. Windows' text size scales everything in Goby, not only text.
- With a contrast theme on, notes and Goby's windows use its colors in place of their own. Chips and highlights keep a tint.
- Emoji below U+3000 (⭐, ✅, ⚡) are drawn in color over RichEdit's black ones; a highlight behind one isn't seen.

## Not built: installing and updates

Velopack (decision 21) needs a new crate and its packing tool downloaded, which Piper hasn't been asked about yet.
