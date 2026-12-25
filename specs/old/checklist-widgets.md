# Checklist widgets, in place of smart checklists

*Finished 2026-12-25: what the feature does is in [features/checklist-widget.md](../features/checklist-widget.md), and how each app does it in its spec. What's left before a release is at the end of "Changes".*

## Context

Smart checklists keep Done sections as ordinary lines in the note. After every edit the core works out the checklist groups, moves checked lines, and maintains stored copies of unchecked parents (`core/src/editor/smart_checklists.rs`, 843 lines, plus guards in the input loop). It's slow, and because checking *moves text*, two devices tidying at once have duplicated lines (fixed for opening a note on 2026-12-23, still possible when both check the same item).

A checklist becomes a **widget**: one object on one line of the note, with an editable container of items and a foldable, read-only Done container under it. Checking only sets a flag; Done is worked out from the list.

**Decided by Piper:** one stored list with Done derived; items plus plain notes inside; existing groups with a Done section are converted; core and Mac first, then Android and Windows, with nothing merged until all three can edit the widget.

## What it does

**Making one**
- `;checklist` on an empty line makes an empty widget with one item to type in.
- A new command, Make Checklist Widget, turns the selected checklist lines, and what's nested under them, into one.
- The setting is now **Automatically create checklist widgets** (per user, synced, **on by default**). When on:
  - Giving lines the checklist style (`-[`, the style picker, the list command) makes a widget with those lines as its items. An empty line gives an empty widget.
  - **Pasting checklist Markdown** makes widgets too: each run of `- [ ]` / `- [x]` lines, with what's nested under it, becomes one. Pasted inside a widget, they're items of that widget. Plain Paste leaves the text as it is.
- When off, both make ordinary checklist lines, which just tick in place. The per-note choice goes.
- A whole widget copied from Goby pastes as a widget, whatever the setting. Items copied out of one paste as checklist Markdown does.

**Inside**
- **Top-level lines are always checklist items.** Body text and bullets can only be nested under an item. All can have formatting, links, tags and stamps. No headings, quotes, code blocks, tables or widgets: those inputs do nothing, and pasted ones become plain nested lines.
- **An image can be an item**, or nested under one, on a line of its own (Piper, 2026-12-24). Images styled as checklist items go in with the lines around them, and one can be pasted or dropped into a list. Typing beside one starts a new item.
- **Taking the checklist style off a top-level line splits the widget** into one above and one below, with that line between them as an ordinary line of the note. What's nested under the line goes out with it. No empty widget is left when it was the first or last line.
- Everything else that would leave a top-level line without the style follows that rule:
  - Return on an empty top-level item leaves the widget at the end, or splits it in the middle.
  - Backspace at the start of a line first takes off its indentation, a level at a time, and at the top level it's an item, whatever it was. Then it joins the line above, so an empty one is just gone. It never splits the widget. The first item, with nothing above it, goes out into the note; in a widget of one empty item, that removes the widget.
  - Outdenting a nested body or bullet line to the top level splits the widget there.
- The first item can't be indented.
- **Two widgets that end up next to each other become one** (Piper, 2026-12-23), in the undo step of the edit that brought them together: the line between them deleted, one moved or pasted beside the other, or an item made next to a widget. The first keeps its options and fold, and takes the second's items after its own. An empty one adds nothing. Two that aren't equally indented stay apart, and so do two left next to each other by a change from another device, until one of their lines is edited in the note (if every device merged them, the items would be there twice).
- Arrow keys go in and out at the edges, as with tables.
- Deleting the line above a widget (with ⌦, say) puts the caret at the start of its first item, and deleting an empty line below it with ⌫ at the end of its last. The caret is never beside the widget.

**Selecting**
- Within one item, a selection is ordinary text.
- **A selection from one item to another takes both items whole, and every visible line between.** It's highlighted that way, and copying, cutting, deleting and typing over it act on exactly those lines. Checked items hidden in Done aren't included.
- A selection from outside the widget into it takes the whole widget, Done included.

**Done**
- A line is in Done when it, or an item it's nested under, has every checkbox in its subtree checked. Otherwise it's in the editable list.
- Checking an item checks everything under it. Unchecking one unchecks its checked parents too.
- Done shows items in list order, under faded parents where a parent isn't done. Those parents are drawn, never stored. Checking one checks the real item.
- Unchecking puts an item back where it was. ✕, Uncheck All and Delete All stay.
- Done starts folded. Folding stays personal, as the widget line's own entry in `collapsed`.

**Border and options** (Piper, 2026-12-23)
- The whole widget is in a border with an inner margin, drawn as other widgets' boxes are.
- A ⋯ button at its top right has **Done Section** (on or off) and **Dissolve Checklist Widget**. Someone who can only view the note doesn't have it.
- With its Done section off, checked items stay in their places in the list. It's the widget's own choice, for everyone with the note, and can be undone (`doneSection`, beside `content`; `true` when missing).

**Dissolving** puts every item back as ordinary lines, in order, at the widget's indentation, with their checks.

**Lost compared with today**
- Done isn't in the order things were checked.
- Items inside a widget can't be folded in this version. A fold inside a shared object would fold for everyone.
- Part of one item and part of another can't be selected together (see Selecting).

**Sum and count**
- Both get **Ignore checklist widgets** beside Ignore tables, the only two widgets that have that option. It skips checklist widgets only, never checklist-styled lines in the note.
- Off by default for both, so the checklists they count today still count. (Sum ignores tables by default; this one differs.)
- Ignore Folded also skips a widget's Done items while its Done is folded.

## Data and sync

- A widget with `kind: "checklist"` and `content`, itself in the note format's shape: `{text, styles, bold, …, links, tags, stamps}`. No `formatVersion` change: older apps keep it as an unknown widget.
- In Automerge, `content` holds its own `text` (with blocks and marks) and `objects`, so two people typing in one checklist merge by character, and a check is one block's attribute. `update_text`, `ranges` and `objects` in `core/src/sync.rs` already take the text they work on. Split the line-block writing out of `apply_lines`, and the text/lines/marks reading out of `read`, so both levels use the same code.
- **Protocol 4.** An older app would go on making Done sections in shared notes, so it has to update to sync. Bump `core/src/api.rs` and the server's protocol list; the mapping number stays 2 with an addition.
- Two people editing at once can leave a top-level line without the checklist style. It's shown as it is, and splits the widget the next time that line is edited. Repairing it on arrival would have every device moving text at once, which is what duplicated lines before.
- `sum` and `count` gain `ignoreChecklistWidgets` (`false` when missing).
- A new synced setting, `autoChecklistWidgets` (bool, `true`), as `format/Settings.md` requires a new name when a key's meaning changes. The old `smartChecklists` is ignored, so someone who had smart checklists off gets the new default. A note's own `smartChecklists`, `checklist` marks and item `id`s are read only to convert, then dropped.

**Converting old notes.** In the library, once per note, at load and when an old document arrives; never on opening an editor, and never by a viewer.
- Two devices will convert the same note independently, so this must not duplicate. The widget **reuses the Done header's existing U+FFFC and its object's hex key** (`checklist/<key>` → `widgets/<key>`), and the group's other lines are deleted. Both devices then make the same marks and deletions, and Automerge keeps one `content`.
- Stored copies are resolved with the existing `Work::dissolve` logic, moved into the converter; it's the one piece of `smart_checklists.rs` that survives.
- Known limit: an edit made offline to an old item, on a device that hasn't converted yet, is lost if another device converts first. Release note: sync every device before updating.

## Core (`core/src/editor/`)

New `checklist_widget.rs`, following `CellCursors` and `input_at_cells` in `tables.rs`:
- `checklist_editor(at)` gives an `Editor` holding only the lines not in Done, and remembers where the hidden blocks go.
- `input_at_checklist` runs an input in it, weaves the hidden lines back, and changes the widget as one change to the note, so undo and the journal are the outer editor's. Runs of typing join as they do in the note.
- **Weaving rule**, for typing, deleting and moving lines: a hidden block belongs to the visible line above it. If that line is deleted, the block goes to the one before; if the line is moved, hidden lines nested under it follow.
- **Indenting runs on the whole list, hidden lines included**, through the note's own `shift_indent` (`indentation.rs`), so the rule is the same one and not a copy. Indenting takes a child only when it's exactly one level under a parent that moves, so over-indented children stay put; outdenting takes every nested line.
- After each input, a top-level line without the checklist style splits the widget, in the same undo step. One check covers every way it can happen.
- `selection_in_checklist` widens a selection across items to whole lines, so all three apps agree.
- `done_rows(at)` gives the rows to draw: text, formatting, indent, and whether it's a context parent.
- Inputs: `MakeChecklist`, `DissolveChecklist { at }`; `ToggleChecked`, `DeleteDoneItem`, `UncheckDone` and `DeleteDone` act on the widget's lines.
- `received.rs`: a counterpart of `settle_table`, so a change from elsewhere to a widget being edited merges and undo survives.

**Deleted:** `smart_checklists.rs`, and `guard`, `refuses`, `guarded`, `refused`, `tidy`, `conform`, `off_done_items` and their calls in `mod.rs`, `recorded.rs`, `paste.rs`, `checklists.rs`, `ffi.rs` and `core/cxx/src/lib.rs`.

**Everything that reads a note's text must see inside:** sum and count (`widgets.rs`, with the new option, also in the Mac's options popovers in `NoteTextView+Widgets.swift` and `NoteWidget.swift`, and Android's `Widgets.kt` and `WidgetOptions.kt`), math, search, titles, previews and tags (`display.rs`), links and image collection (`links.rs`, `engine.rs`), Markdown (`markdown.rs`: all items in order, `- [ ]` and `- [x]`), and the Mac's HTML/PDF export.

## Steps

Branch `cross-platform/smart-checklists/changes` in this worktree. Regular commits; built and tested here, not installed, since it's a worktree.

1. **Record it:** `specs/initiatives/checklist-widgets.md` with this design.
2. **Mac spike, thrown away if it fails.** Put a second `NoteTextView` over an attachment, backed by a core editor and sending its edits to the parent. `TableView` shows the overlay pattern, and `NoteTextView` is already made without a window in several places. Check typing, input methods, arrow keys in and out, height changes, undo and first responder. **This is the biggest risk.** If `NoteTextView` can't nest, stop and come back to Piper before building a separate editor.
3. **Format and sync:** documents in `format/`, schema, fixtures, nested read and write, protocol 4 on core and server.
4. **Core editor:** the widget, weaving, readers and the setting.
5. **Conversion**, with the two-device test, tried on a copy of the real library (`core/tests/real_notes.rs`).
6. **Mac:** `ChecklistView` (nested editor and Done container), menus, setting, export. Delete `SmartChecklists.swift`, `NoteTextView+SmartChecklists.swift` and `ChecklistMark.swift`. **Piper tries it here, before the other apps start.**
7. **Android:** tables there open a full-screen editor, which is wrong for a checklist, so it needs its own spike: a nested `NoteEditText` over the line.
8. **Windows:** in the Win32 app, not the Qt one it replaces: a nested `View`, as a table's cell has.
9. **Finish:** old core code and app remnants gone, specs (new `checklist-widget.md`; `smart-checklists.md` to `old/`), changelogs. Merge only when Piper asks.

## Verification

- **Core tests:**
  - Weaving: delete, join and move around hidden lines.
  - Indenting: a child one level under moves, an over-indented one stays, both outdent, each with the child visible and hidden.
  - Splitting: at the first, middle and last line, with nested and checked lines, by each way in, and undone in one step.
  - Selections across items: copy, cut, delete and type over.
  - Pasted Markdown with the setting on and off, mixed with other text, and inside a widget.
  - Ignore checklist widgets on and off, beside checklist-styled lines that still count.
  - Derived Done with nested notes, undo of each command, dissolve then make gives the same list.
- **Documents:** `check_documents` already compares every edit with the Automerge documents.
- **Sync tests:** two devices check the same item, check different items, type in one item, and convert the same old note while apart. No line is ever duplicated or lost.
- **Conversion:** old fixtures, and a copy of the real library: every item's text and checked state before equals after.
- **Speed:** `core/tests/edit_speed.rs` and the Mac's `TypingPerf`, before and after, for a long note with a 200-item checklist. The widget is rewritten as JSON on each keystroke, as a table cell is, so this needs measuring.
- **Apps:** `scripts/check-all.sh`; `swift run GobyChecks`, with `SmartChecklistTests` replaced; Android on the `stickler` emulator; Windows in the VM. Then by hand on the Mac: make, type, check, fold Done, uncheck, dissolve, undo, and two synced windows.

## Where it's got to

- 2026-12-23 — Design approved by Piper. The Mac spike (step 2) worked: a `NoteTextView` nests in another (typing, Return, input methods, clicks, checkboxes, arrow keys and the note's own undo), given a `host`, whose undo it uses, and no sticky headings, Reader Layout or room past the end of its own. `NestedSpike.swift` is its checks, until `ChecklistView` has its own. Not tried yet: a window on screen, dragging text between the two, VoiceOver.
- 2026-12-23 — Steps 3 to 5 are done: the format and protocol 4; the core's editor for a list (`core/src/editor/checklist_widget.rs`, with its bridge in `ffi.rs`); and the conversion (`converted` in `smart_checklists.rs`, `sync::convert`, `NoteLibrary::convert_held`). On a copy of Piper's library, 13 notes' Done sections became 25 widgets with every item's text and check kept, in 5 s, once (3.4 s of it one note with a long history). A keystroke in a list costs about 7 µs an item, so 1.4 ms in a list of 200, over the 1 ms budget. Not done: `:math` doesn't look inside a list, as it doesn't in a table.
- 2026-12-23 — Step 6, the Mac, is written and waits for Piper to try it: `ChecklistView` (its list a nested `NoteTextView`, Done another that can't be edited), making and dissolving, the setting (`autoChecklistWidgets`), Ignore Checklist Widgets, and export. `ChecklistWidgetTests` replaces `SmartChecklistTests` and the spike's checks. `SmartChecklists.swift`, `ChecklistMark.swift` and the display of old Done headers stay until step 9, for viewers of notes nobody has converted.
  - **Speed** (`typing-perf`, release, budget 8 ms a keystroke): 6.2 to 7.9 ms in a long note with 60 checklist widgets (about 1 ms less without them), and 7.0 to 8.0 ms in a widget of 200 items or a table's cell. On a busy Mac each is 1 to 1.5 ms more, which is over. What made the difference: the core reads a widget again only when its JSON has changed, and `:count` keeps its compiled regexes; the title no longer reads a whole list. Keeping the folds between edits was tried, and was slower.
  - **Known limits:** ⌘F in the note doesn't look inside lists; arrowing out of a widget goes to the start or end of the next line, not the same column (as with tables); a viewer sees an old Done section until an editor's or the owner's device converts it; when two devices convert a note that differs between them, one's list wins, so every device should sync before updating.
- 2026-12-23 — Border, ⋯ button, the Done section option and merging, in the core and on the Mac. `swift run GobyChecks fixtures` writes the Markdown fixtures with this Mac's own widget character, so restore those when it isn't `:`.
- 2026-12-24 — Images in lists, in the core, on the Mac, and wherever a note's image files are listed (the Mac's cleanup of unused ones, sync, the server's sharing and export, Android's downloads). On the Mac, an image's marker is level with its top; the other apps are to do the same. Android and Windows don't show lists yet. An image item is an empty item in Markdown, which leaves images out. Speed: a widget of 200 items was at the 8 ms budget; it's now about 6 ms a keystroke, as are tables' cells and ordinary text. A keystroke that wraps a line near the top of a very long note still takes about 40 ms, in a list or not: TextKit lays out everything below it again.

## Changes

- 2026-12-23 — Started: checklist widgets are to replace [smart checklists](../old/smart-checklists-done-sections.md).
- 2026-12-24 — Step 7, Android, is written: the widget is edited in the note, not on a screen of its own. `NotePage` holds the note's `NoteEditText` and each widget's `ChecklistView`, laid over its character, whose line is as tall as the view (`ObjectSpan.height`). The list is a nested `NoteEditText` on the core's list editor (`checklist`), Done another that can't be typed in (`doneOf`). A change only to what a widget holds changes its object in place (`takeChecklist`), so the note isn't laid out again.
  - **What differs from the Mac:** no hovering, so each done item's ✕ and both ⋮ buttons always show; they open sheets. Make and Dissolve Checklist Widget are in the note's ⋮ menu. An arrow key into a list goes to its start or end, not the column the caret was in. Sums' numbers aren't highlighted (Android has no highlighting).
  - The setting `autoChecklistWidgets` replaces the smart checklists switch and the note's own choice. Images as items have their box level with their top, in ordinary checklist lines too.
  - **Checks:** `ChecklistWidgetTest` (13 device tests, one in a real window) replaces `EditorTest.smartChecklists`; tried in the app on the emulator with Gboard (autocorrection, ticking, both sheets, undo, a list longer than the screen, dark mode). Not tried: a phone, swiping words, holding Backspace, dictation, TalkBack.
  - **Speed** (`TypingPerf`, debug build on the emulator): 10 to 15 ms a key in a 200-item list in a note of 37,000 characters; 8.7 and 12.5 ms in ordinary text of 19,000 and 44,000.
- 2026-12-24 — Android, after Piper tried it on the Pixel: the nearest box within 24 dp of a finger takes the whole touch (`NoteEditText.boxAt`, `pressBox`), from outside the list too, however long it's held, and the text never sees it, so ticking leaves the caret, selection, focus and keyboard alone. The same goes for ordinary checklist lines and Done's ✕. A dragged selection handle pulses only when the selection has changed, not for every character passed.
- 2026-12-24 — Android: the widget's ⋮ sheet has a Done section switch and a Dissolve button, in place of a list of actions.
- 2026-12-24 — Step 8, Windows, is written, on `windows/various/changes-2`, which this branch now sits on: in the Win32 app (`apps/windows/`) only. The Qt app shows the widget as one it doesn't know. `checklist.rs` holds it: the list has a `View` of its own on the core's list editor, laid over the room RichEdit keeps for the widget, and Done another that's only looked at. The list's view never acts by itself: what it's asked waits in `View::wanted` for the note's to do through `input_at_checklist`, so undo is the note's.
  - **How it's used:** the widget's ⋯ and Done's are menus. The right-click menu, which the keyboard can open, has the same choices in a list, and Make Checklist Widget outside one; it lost its Smart Checklists menu. Escape selects the whole widget. ↑ and ↓ keep the column going in and out. `autoChecklistWidgets` is always on, until the Win32 app has settings.
  - **Not there:** Done's text can't be selected; images as items show as images do elsewhere in the app, as a chip.
  - **RichEdit:** it draws the picture it keeps the room with very slowly when that's tall (17 ms for 200 items), so it's only asked to draw what's above and below checklists.
  - **Checks:** seven in `checks.rs`, one of them 1,200 random steps compared with the core. The live run has a checklist part (a real drag, a tick, the ⋯ menu) that **hasn't been run yet**, as Piper was using the VM. Nobody has tried it by hand, or with an input method or a screen reader.
  - **Speed** (`checks.exe lists`, 200 items with 60 paragraphs below, drawn into a picture): 4 to 5 ms a letter, 8 to 9 ms for Return or undo.
- 2026-12-24 — After Piper tried Windows: ⌫ at the start of a line takes off its indentation, then its style, then joins the line above, in every note; in a widget, its indentation, then the line (above, under Inside). It's in the core, so on every platform. On Windows, the caret is no longer left behind after deletes and outdents: RichEdit doesn't always say where it went, so `View::caret` works it out when what RichEdit last said doesn't fit, in ordinary text and tables too.
- 2026-12-24 — Since the rebase onto the Windows branch, the Mac (659 checks) and Android (46 device tests, on the emulator) have been built and pass again. Android hadn't compiled: a line of `main`'s in `EditorScreen` set the smart checklists setting, which is gone.
- 2026-12-25 — Merged into `main`, and into `windows/various/changes-2`. The feature spec is [features/checklist-widget.md](../features/checklist-widget.md). Renaming and deleting a tag everywhere reaches lists on the Mac, the only app that has either.
  - **Before releasing:** the server has to be updated with the apps (protocol 4), after every device has synced.
  - **Not run:** the Windows live checks.
- 2026-12-25 — The old code is gone, which finishes step 9. Of `smart_checklists.rs`, the conversion is left, as `convert.rs`; a pasted note with a Done section is converted too. The setting, the note's own choice, the inputs and the Done sections' queries are gone from the core's bindings, and `done` from a paragraph's style. The Qt app lost its smart checklists with them (changed, but not built since: Piper skipped it). In a note that isn't converted (someone else's, shared to be read), the header is the word "Done", a copy its text, and the rest ordinary lines, always unfolded. The Mac's `ChecklistMark.swift` stays for that and for reading the format.
