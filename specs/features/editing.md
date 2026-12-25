# Editing

The basics of typing in a note, shared by every other text feature.

- **Paragraphs and line breaks.** Return starts a new paragraph (carrying on a list or quote: see [lists](lists.md)). A **line break** (Shift-Return on a keyboard) breaks the line without starting a new paragraph, so the text stays in the same bullet, checklist item, heading or quote. It's stored as U+2028.
- **Typing triggers.** Markdown-style text typed at the start of a line turns into structure, and the characters typed are thrown away (except code's fences: [formatting](formatting.md), "Markdown characters"): `- ` or `* ` a bullet, `-[` or `- [` a checklist item, `# `/`## `/`### ` a heading, `> ` a quote, `1. ` and the like a numbered item, ```` ``` ```` and Return a code block, `---` (or `***`, `___`) and Return a rule, and `:` on an empty line the [widget](widgets.md) list. Each feature's spec has the details.
- **Undo and redo** cover everything: text, formatting, objects, and the tidying some features do after an edit (which shares the edit's undo step). A run of typing is undone together.
- **Text style:** each paragraph has exactly one style, chosen from Body, Heading 1–6, Bullet, Numbered List, Checklist, Code Block and Quote ([formatting](formatting.md) sets out how text styles differ from formatting). The current one is shown, and picking another replaces the style of the selected paragraphs.
- **Spell checking** while typing, if turned on in [settings](settings.md), with the platform's corrections.
- **Find** within a note, with the platform's find.
- **Room past the end.** A note can always be scrolled a little past its last line, and typing near the bottom scrolls the caret into comfortable view, the same way moving the caret does.
- **Delete a line and everything nested under it** in one step.
- **Joining lines:** Backspace at the start of a line (once it has no indentation or style of its own left to take off, in that order) joins it to the line above, which keeps its own style, even when it was empty.
- **Moving text and images by dragging,** where the platform drags: within a note or into another, moving or (with a modifier) copying, keeping formatting, links and image settings. Images land between paragraphs; text lands where the caret shows. Dragged into another app it's always a copy.
- Typing stays quick in long notes: a keystroke's work mustn't grow with the length of the note.

## Changes

- Before 2026-11-19 — Typing triggers, undo, spell checking and find, from the start.
- 2026-11-28 — Notes scroll 100 points past their last line, and typing near the bottom scrolls as moving the caret does. Deleting a line with everything nested under it.
- 2026-12-04 — Line breaks within a paragraph (⇧⏎). The text style picker, naming the paragraph's style. Typing no longer slows down in long notes (see [long/2026-12-04-macos-editor-performance.md](../long/2026-12-04-macos-editor-performance.md)). Spec written, from the Mac app, in the specs reorganisation.
- 2026-12-05 — The text style list names all six heading levels, and a new style replaces a line's old one ([formatting](formatting.md), "Formatting and text styles").
- 2026-12-05 — Typing triggers throw their characters away, except code fences.
- 2026-12-06 — Joining a line to the one above with Backspace keeps the above line's style, even when it was empty.
- 2026-12-24 — Backspace at the start of a line takes off its indentation before its style, with what's nested under it (it was the style first).
