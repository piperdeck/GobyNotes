# Folding

Hiding what's nested under a line, or a heading's section, and showing it again.

- Any line with something nested under it can be folded: its deeper-indented lines, or for a [heading](headings.md), everything up to the next heading of the same or a higher level. A control beside the line folds and unfolds it; a variant (with a modifier) folds or unfolds everything inside it too.
- A folded line ends in a faint **⋯** standing for what it hides, with room kept for it. Choosing the ⋯ unfolds the section.
- The caret can stop just past the ⋯ at the end of the line: typing or Backspace there unfolds the section and carries on from the end of its last line, while before the ⋯ they work on the line itself. Return there starts a line after the whole section.
- Selecting the ⋯ (with the line's text, or a selection running past it) and deleting deletes everything it hides.
- Hidden text is skipped by the caret. Following a [link to a heading](heading-links.md), or undoing an edit inside a folded section, unfolds what hides it.
- Folded sections are shown open in [PDF and HTML exports](export.md).
- [Widgets](widgets.md) can choose to ignore folded sections.

## Data

`collapsed` in the note file: the folded lines' numbers. With [sync](sync.md), folds are personal: each person folds a shared note their own way, kept as Automerge cursors in their personal document.

## Changes

- Before 2026-11-19 — Folding, from the start.
- 2026-11-20 — Fold controls stay the same size at every text size.
- 2026-11-28 — The ⋯ at the end of a folded line, with the caret stop past it.
- 2026-12-04 — Spec written, from the Mac app, in the specs reorganisation.
- 2026-12-05 — Folds are stored as line numbers (formatVersion 2).
