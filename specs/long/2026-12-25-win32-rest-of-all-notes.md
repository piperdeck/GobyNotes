# The rest of All Notes in Win32

2026-12-25, on `windows/various/changes-2`. What [the trial](2026-12-23-win32-all-notes-trial.md) left out, following the Mac.

## Tags, in the core

`core/src/editor/tags.rs`: `Input::Tags(TagOp)`, with `Add`, `Rename` and `Delete`, acts on the whole note and leaves the selection where it was. `tag_name` says whether a text can be a tag's name. The rules are the Mac's:

- **Add:** after the tags on the first line, or on a new first line of its own. Nothing, if the note has the tag, its checklist widgets included.
- **Rename:** every one, whatever its case. Where the note already has the new name, the old tag is only taken out.
- **Delete:** with a space beside it, and with its line if that's left empty. In a checklist widget the item stays, as others may be nested under it.

It's one undo step. All Notes sends it to a note's window if it has one, so it can be undone there; otherwise it opens the note, edits it and dates it. Only notes that changed get a new `modifiedAt`. The Mac still has its own version, and `ffi.rs` doesn't offer this one yet.

## In the window

- **Tag order:** most used (the default, as on the Mac), name, last used, or by hand. Dragging a tag makes the order by hand, starting from the one shown. The sidebar's tags scroll under the wheel, and to the focus.
- **A tag's menu** (right-click, Shift+F10): Rename, in a box over the window, and Delete, after asking. **A note's menu** has Add Tag and Color as well.
- **Sort by date stamp:** the latest stamp, those in tables and checklist widgets included; notes without one last, by when they changed.
- **Trash:** Empty Trash in the menu, on a note or on the empty list, after asking. Notes 30 days in the trash go at start and every hour.
- **What's kept** is on this device, in the registry (`AllNotes`, JSON): its place, whether it filled the screen, list or grid, both orders, and the tags' order by hand.

## Not here

Tag colors, until the app has settings. Thumbnails, export, sharing.
