# Markdown folders

A folder of Markdown files, such as an Obsidian vault, kept in step with Goby notes in both directions by **Goby Monitor**. Monitor is an optional background app installed with Goby ([apps/monitor.md](../apps/monitor.md)). It's for people who are curious about Goby but don't want to give up their Markdown-based notes. It works while Goby itself isn't running.

**State:** aspirational (2026-12-12): set aside until there's a team to build it. This spec is a sketch, not a decision. Nothing is built. The mapping between Markdown and notes goes into `format/` when it's built.

## What it does

- The person chooses a folder in Monitor. Each `.md` file in it (subfolders included) is a note, and each note becomes a file.
- **Files are tied to notes** by a `goby-id` property in the file's front matter (Obsidian shows it as a property). A file without one becomes a new note, and gets the property. Renaming or moving a file keeps its note. Deleting a file **archives** its note ([note-states](note-states.md)), or trashes it if Monitor's settings say so. Archiving or trashing a note deletes its file, and unarchiving or putting it back writes the file again.
- **Goby → Markdown** writes what [export](export.md) writes, with these differences, so the file can come back:
  - Widgets, link chips, date stamps and other objects become placeholders with a stable ID that Obsidian doesn't show in reading view, like `<!-- goby:sum 7f3a -->`.
  - Images are written into the folder and linked, rather than left out.
  - Formatting Markdown can't show (highlight colours other than the default, text alignment, folds, image crops) is left out of the file but kept in the note.
- **Markdown → Goby:** when a file changes, Monitor compares it with the Markdown it last wrote there and applies **only the lines that changed** to the note, as one change made by Monitor. So what Markdown can't show survives an edit made elsewhere, on every line that wasn't touched. Deleting a placeholder deletes its object. Text typed to look like a placeholder, with an ID Goby doesn't know, stays text.
- **Round trips are stable:** Goby → Markdown → Goby leaves a note unchanged, and Markdown → Goby → Markdown leaves a file unchanged once Monitor has written it once. Without this, Monitor and Goby would keep rewriting each other's work. Every fixture checks it.
- Changes reach the person's other devices through whichever [sync](sync.md) they use. Monitor is a device of its own: signed in to Goby Server, or a [P2P](p2p-sync.md) peer.
- **One Monitor per folder.** A folder that's itself synced (Dropbox, iCloud Drive, Obsidian Sync) and watched by Monitor on two computers would apply every edit twice. Monitor marks the folder as its own, and refuses a folder another Monitor already has.
- On Mac, Windows and Linux. Not on Android or iOS. Goby apps never watch Markdown folders; since 2026-12-21 notes have no JSON copy to watch either (they're the core's Automerge documents), so plain-text editing of notes comes back only through Monitor.

## Questions to settle

- Which notes go to the folder: all of them, or those with a tag, or those in a Goby folder (if folders ever exist).
- Where a new note made in Goby goes in the folder, and how its file is named (from its title, kept when the title changes?).
- What happens when two Monitors' folders are both in use for one account (two vaults).

## Changes

- 2026-12-12 — Planned: Stickler Monitor keeps a Markdown folder in step with Stickler, both ways.
- 2026-12-12 — Deleting a file archives its note by default, with an option to trash it instead.
- 2026-12-12 — Set aside as aspirational, until there's a team.
- 2026-12-14 — Stickler apps will watch their own notes' JSON files (rust-core, decided 2026-12-14); Markdown folders stay Monitor's.
- 2026-12-21 — Stickler is now Goby. See [long/2026-12-21-rename-to-goby.md](../long/2026-12-21-rename-to-goby.md).
- 2026-12-23 — Corrected: the apps don't watch their notes' JSON files (that plan was dropped on 2026-12-21, with the JSON copy).
