# Checklists

Items with a box to check off.

- `-[` or `- [` at the start of a line makes a checklist item (and is thrown away: [formatting](formatting.md), "Markdown characters"), as does the [text style](editing.md). Return and indentation work as in other [lists](lists.md).
- An item is never checked by typing: `x]` typed after `-[` is just text. (Android still takes `-[x]` as a checked item, until it moves onto the core's editor.)
- **Checking:** clicking (or tapping) the box checks or unchecks the item, as does a command for the item at the caret. A variant (with a modifier) sets the items nested under it the same way.
- Checked items are drawn faded.
- Unless it's turned off, giving lines this style makes a [checklist widget](checklist-widget.md) of them, where checked items move out of the way.
- Copied and [exported](export.md) as `- [ ] ` and `- [x] `; pasting those makes items again.

## Data

The line's `styles` entry: `{line, style: "checklist", checked}`, beside the text, which holds no box characters. See `format/NoteFormat.md`, "Lines".

## Changes

- Before 2026-11-19 — Checklists, from the start, with checking nested items too.
- 2026-12-04 — Spec written, from the Mac app, in the specs reorganisation.
- 2026-12-05 — A checklist item is a line style, with no box characters kept in the text.
- 2026-12-05 — Stored as a line style (formatVersion 2).
- 2026-12-16 — Typing `x]` in a new item doesn't check it; only pasting `- [x] ` makes a checked item.
- 2026-12-25 — Checklist lines become [checklist widgets](checklist-widget.md) by default.
