# Linked from

**The core's half is built** (2026-12-22, with the core's note library, [rust-core](../initiatives/rust-core.md) step 7.5): the links table, `NoteLibrary.linked_from(id)` and the `links_changed` notice. **No app shows the list or acts on `links_changed` yet** (the Mac passes it on as `noteLinksDidChange`, which nothing observes; Android's and Windows' hosts ignore it).

Each note knows which notes link to it, so it can list them, and links to it stay current as the note changes.

## What it does

- **The list.** A note can show the notes that link to it, each with its title and, when the link goes to one of this note's headings, that heading. Following an entry opens the linking note and scrolls its link into view, as following a [heading link](heading-links.md) does. Where the list appears is each app's call (its app spec).
- **What counts:** links to a note or to one of its headings ([heading-links](heading-links.md)), in the text and in [table cells](table-cells.md). [Web links](links.md) don't count, and neither does a note's link to itself or its own headings. A note that links more than once is listed once, with each heading it links to.
- **Which notes:** active and archived ([note-states](note-states.md)). Trashed notes aren't listed. If a trashed note is put back, its links count again.
- **Kept up to date:** a link added, changed or deleted in any note shows in the list within moments, without reopening anything. That includes links in notes changed on this device, by [sync](sync.md) or by [live editing](live-editing.md).
- **Dead links straight away:** when a note is trashed or deleted for good, the open notes' chips that link to it grey out at once ([heading-links](heading-links.md), "The chip"), and come back if the note is put back. When a note's title or a linked heading changes, the open chips that link to it show the change at once.
- **Shared notes:** the list is worked out from the notes on the device, so a reader only ever sees notes they have. A note shared with someone doesn't show them who else links to it.
- **Nothing is stored in notes:** the list is worked out on each device. The note format and sync don't change.

## How the core keeps it

Built in `core/src/links.rs` and `core/src/library.rs`. Everything below is in the core, so every app gets it the same way.

- **A links table:** for each note, the notes and headings it links to (note ID, anchor ID or none), read from its `links` and its tables' `links` (`goby://note/<id>#<anchor>`, or `stickler://` from before the rename). Looking it up the other way round gives "linked from".
- **Updated off the editor's thread**, whenever the core saves a note or a change to one arrives from sync, never on each keystroke. The links table is not something the editor waits on.
- **Built from the whole library at every load**, in memory, and never stored: a rebuild over the notes in memory is quick enough.
- **The core tells the apps** which notes' links need redrawing when a note's title or headings change, or it's trashed, put back or deleted. Only the notes that link to it get the signal, so apps redraw those chips and nothing else.
- **Also for later:** the `:graph` widget's data ([graph](graph.md)), when it's designed.

## To decide

- Where each app shows the list (a section at the end of the note, a panel, a menu), in its app spec.
- Whether each entry shows the text around the link.

## Changes

- 2026-12-14 — Designed: the list of notes that link to a note, and dead links and renamed notes shown straight away, from a links table the core keeps. To be built with rust-core step 3.
- 2026-12-21 — Stickler is now Goby. See [long/2026-12-21-rename-to-goby.md](../long/2026-12-21-rename-to-goby.md).
- 2026-12-22 — The core's half built: the links table, `linked_from` and `links_changed`, kept in memory and rebuilt at load. No app shows the list yet. See [long/2026-12-22-automerge-library.md](../long/2026-12-22-automerge-library.md).
