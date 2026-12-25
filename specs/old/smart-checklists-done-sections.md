> **Old spec (moved here 2026-12-25).** Superseded by [features/checklist-widget.md](../features/checklist-widget.md).

# Smart checklists

With smart checklists on, checked items move out of the way into a Done section at the end of their checklist.

## Turning it on

A [setting](../features/settings.md), off by default. A note can override it for itself (use the setting, on, or off). Turning it off puts checked items back under their parents.

## Checklist groups and Done sections

- A run of consecutive checklist lines is a **checklist group**. Items indented under non-checklist text make a group of their own, whose Done section is indented like the group's top level.
- **Checking an item** checks everything under it too (this can't be turned off) and moves it all to the group's **Done section**, at the end of the group. The Done section is made when the first item is checked, collapsed to begin with, and says how many items it holds.
- An item checked under an unchecked parent leaves a faded **copy of the parent** in the Done section, shown unchecked. The copy follows the parent as it changes. Checking the copy checks the parent, which then lives only in the Done section.
- **Unchecking** an item in the Done section moves it back: to the end of the group, or under its parent.
- Each item in the Done section has a control to delete it. The section's menu unchecks or deletes everything in it; deleting at the end of its header line does the same.
- The Done section can be read, selected and copied, but not edited or reordered, and it can't be moved away from its group.
- **Splitting and joining:** a group interrupted by other lines splits in two, and the second half keeps the Done section. Two groups that meet merge, and so do their Done sections. Moving a whole group brings its Done section along. Once every item is checked, the Done section can be moved on its own.
- Clicking an item in the Done section leaves the caret where it is. Return at the end of the Done header starts a line below the section. Indenting the line just after a Done section puts an empty line between them rather than pulling it into the section.
- Pasted items that are checked go to the Done section, and the caret goes after it.
- The tidying that follows an edit (moving items into or out of the Done section) is part of the edit's own undo step.

## Data

`checklist` marks in the note file (Done headers and copies), the `id` on the `styles` entry of each item with a copy, and the note's `smartChecklists`. See `format/NoteFormat.md`, "ChecklistMark" and "Lines".

## Changes

- 2026-11-28 — Smart checklists, from [smart-checklists.md](smart-checklists.md). A per-note setting. Tidying shares the edit's undo step; undoing a join parts the groups again; Return at a Done header and indenting after a Done section fixed.
- 2026-12-04 — Spec written, from the Mac app, in the specs reorganisation.
- 2026-12-05 — An item with a copy is marked by its line's style entry (formatVersion 2).
- 2026-12-16 — After pasting checked items, the caret goes after the Done section.
- 2026-12-23 — Opening a note doesn't change its checklists: on the Mac, opening one used to take its Done sections apart and put them back, which doubled lines when two devices opened it at once. (A device whose setting differs from the note's still rearranges it on opening; checklists become each note's own choice next.)
