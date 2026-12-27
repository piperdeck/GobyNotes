# Checklist widgets

A checklist as one object on a line of the note: a box with a list of items to edit, and under it a Done section that holds the checked ones. It replaced smart checklists ([old/smart-checklists-done-sections.md](../old/smart-checklists-done-sections.md)), whose Done sections were lines of the note.

[Checklists](checklists.md) as ordinary lines of the note still exist. They just tick in place.

## Making and dissolving one

- `;checklist` makes an empty one ([widgets](widgets.md)).
- **Make Checklist Widget** turns the selected checklist lines, with what's nested under them, into one. Images styled as items go in too.
- **Automatically create checklist widgets**, a synced [setting](settings.md), on by default: giving lines the checklist style makes a widget of them, and so does pasting `- [ ]` Markdown. Plain Paste doesn't. When it's off, both make ordinary checklist lines.
- **Dissolve Checklist Widget** puts every item back as ordinary lines, in order, with their checks.
- Two equally indented widgets that end up next to each other become one, in the same undo step. The first keeps its options. Two brought together by a change from another device stay apart until one of their lines is edited.

## In the list

- Top-level lines are always checklist items. Body text and bullets can be nested under one. All can have formatting, links, tags and stamps, and an image can be an item. Headings, quotes, code blocks, tables and other widgets can't go in.
- Taking the checklist style off a top-level line splits the widget around it. So does outdenting a nested note or bullet to the top level, and Return on an empty item in the middle.
- **Backspace** at the start of a line takes off its indentation, a level at a time; at the top level it's an item, whatever it was. The next press joins it to the end of the line above, so an empty one is just gone. The first item goes out into the note.
- The first item can't be indented.
- Arrow keys go in and out at the edges. The caret is never beside the widget.
- A selection in one item is ordinary text. From one item to another it takes both, and all that shows between, whole. From outside the widget it takes the whole widget.

## Done

- An item is in Done when it and everything under it is checked. Checking one checks everything under it; unchecking one unchecks the items it's under.
- Done lists items in the list's order, under faded parents where the parent isn't done. It can't be edited. Each item can be unchecked, which puts it back where it was, or deleted, and the section's menu does either to them all.
- Done starts folded, and folding it is each person's own.
- The widget's ⋯ button has **Done Section**, on or off for everyone. Off, checked items stay in their places.
- Checking an item, by click or tap, never moves the caret.

## With other widgets

[Sum](sum.md) and [count](count.md) read what's in checklist widgets, unless their Ignore Checklist Widgets option is on. Search, titles, tags and [export](export.md) read them too: renaming or deleting a [tag](tags.md) reaches the items in lists.

## Data

A widget of kind `checklist` with `content` (`format/NoteFormat.md`, "Checklist widgets"), synced so that people typing in one list at once merge by character (`format/SyncFormat.md`). Only the check is stored; Done is worked out. It needs protocol 4, so the server and every device have to be updated together.

**Notes with old Done sections are converted** once each, by the library of the note's owner or an editor. So is a note with one that's pasted. Sync every device before updating: an edit made offline to an old item, on a device that hasn't converted yet, is lost if another converts first.

## Known gaps

- `:math` and find in a note don't look inside lists.
- An image item is an empty item in Markdown.
- A viewer of a shared note with an old Done section sees it as ordinary lines, under the word "Done" and always open, until its owner's or an editor's device converts it.

## Changes

- 2026-12-25 — Checklist widgets on the Mac, Android and Windows (Win32), in place of smart checklists. How they were designed and built: [old/checklist-widgets.md](../old/checklist-widgets.md).
- 2026-12-25 — The code for the old Done sections is gone, but for converting them.
- 2026-12-26 — A letter typed in a list writes only that widget, and only the lines that differ (`sync::objects`, `write_content`): it used to write every widget in the note again, 89 ms a letter in a note of 16 lists (30 now), so the library's writer fell behind the typing and opening a note waited for it, 27 s once. Still open: every widget is read on each letter, and opening a note waits for all notes' writing, not only its own.
