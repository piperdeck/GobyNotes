# Changelog

Goby for Android (called Stickler until 2026-12-21) shares its version line with the other Goby apps (see "Versions" in specs/project.md).

## Unreleased

## 0.11.1 - 2026-12-30

### Bugs

- Signing in again straight after signing out could fail with an error, or lose track of what was already synced. Signing in now waits until signing out has finished.

## 0.11 - 2026-12-30

### Bugs

- When a server was restored from a backup, notes shared with you since the backup were removed from this device, and images added since never went up again. Notes now stay, and images are sent again (the server has to be updated too).
- Pasted `**bold**`, `*italic*` and `~~strikethrough~~` stayed as they were typed. Now they become formatting.
- Typing quickly in a big note could leave a long queue of it still to be saved, lost if Goby was force-quit or crashed. What's waiting is now saved in one go.
- A device removed from Settings ▸ Sync ▸ Devices on another device, while Goby wasn't running, stayed on "Connecting…" once it was started again. It now says it's signed out.
- An image put in a note straight after making it could reach your other devices late, on a slow connection: only when something else changed, or Goby reconnected. It now goes with the note.

### Tweaks

- Undo after a paste that was formatted first leaves the plain text you copied, then a second undo takes the paste back.

## 0.10.2 - 2026-12-27

### Bugs

- Typing in a checklist widget could fall behind in a note with many or long lists, and then opening another note froze Goby, for as long as half a minute.

## 0.10.1 - 2026-12-26

### Bugs

- An image that arrived after its note didn't show, in the note or on its card, until Goby was reopened.
- Photos taken on their side showed sideways on cards, in tables and in the crop editor, where a crop then cut the wrong part.
- A note shared by someone else could name an image so that Goby read or wrote a file outside its images.
- Undo after archiving, deleting or recoloring notes in the list also undid changes that had arrived in them since.
- Tables kept the size they had before the note's font or text size changed.
- Signing in crashed Goby if the backup made first failed. Now it says so, and nothing changes.
- Signing in twice within a second crashed Goby, because both backups wanted the same folder.
- Signing out while Goby was still connecting could leave it syncing.
- Settings changed while Goby was still connecting didn't reach the account.
- Sharing an image whose file is missing, and exporting to a folder that can't be written to, crashed Goby.
- A widget's other names in Settings could show as empty.

## 0.10 - 2026-12-26

### Changes

- Goby can be released through Google Play. Builds installed from a computer are now a separate app, Goby Testing, with a blue icon, so they sit next to the Play copy and share its notes through sync.

### Bugs

- An edit made the moment a note first arrived from another device could wait to reach the others until the note changed again.
- Someone who'd just closed a note, or paused syncing it, could still be shown as being in it.
- A letter typed right after Return could end up before the new line.
- Opening a note with a Done section no longer rewrites its checklists, which could double their lines when two devices opened the note at about the same time.

### Tweaks

- Backspace at the start of a line takes off its indentation first, then its style, then joins the line above.
- Checkboxes are easier to hit, and ticking one leaves the cursor where it is.

### Features

- Checklist widgets replace smart checklists: a checklist is one box in the note, with its checked items in a Done section you can fold away or turn off. Old Done sections become widgets by themselves. **Sync every device before you update, and update them all, and the server, together.**
- Checklists you make or paste become widgets by themselves. A setting turns that off.
- Images can be checklist items, with the box level with the image's top.
- Sums and counts can ignore checklist widgets.

## 0.9 - 2026-12-23

### Bugs

- A change made on one device could, rarely, fail to reach the others until the note changed again.
- Typing in a note no longer stops being saved after the note's first sync while it's open.
- Typing in a long note is fast again: each key used to take a noticeable moment in a note of a few thousand words, and now doesn't.
- Typing no longer freezes for a second or two when the note changes on another device at the same time.
- Pausing while you type no longer makes the note stall for a moment as it's saved.
- All Notes scrolls smoothly: cards' images no longer load again, or make the cards jump, as they come back into view.
- Opening a long note is quicker, and its images load without holding it up.
- Images in a note are no longer drawn a little too large when it opens.

### Tweaks

- Syncing uses a new protocol, so this version syncs only with Goby Server 0.9 or later, and earlier versions can't sync with that server: update the server and every device together.
- Settings ▸ Sync remembers the server address, username and password you last signed in with, so signing in again needs no typing. The password is kept encrypted on the device.
- Notes are now kept with their full history, synced or not, and each edit is saved the moment it's made. Your notes move over by themselves the first time you open this version; the old note files are kept, unchanged, in the Notes folder's `json-backup` folder. An older version of Goby won't see your notes after this.

## 0.8 - 2026-12-21

### Tweaks

- Stickler is now Goby. Android sees it as a new app (`app.gobynotes.android`), installed next to Stickler: let Stickler finish syncing first, then sign in to sync in Goby to bring your notes over, and uninstall Stickler. Notes that never synced stay in Stickler.
- Links to notes are copied as `goby://note/…`; `stickler://` links in your notes keep working.
- Saved images go to Pictures/Goby.

## 0.7.4 - 2026-12-20

### Bugs

- Undo keeps working when a note changes on another device, and takes back only what you did here.
- A table's cell stays one line: Return no longer puts a line break in it.
- A table edited on its own screen is part of the note's undo, and reaches your other devices as you type rather than when you close it.
- A new Done section starts closed, as on the Mac.

### Tweaks

- Widgets, tables, numbered lists and date stamps now start with `;` (`;sum`, `;now`) instead of `:`.
- Typing `[x]` no longer makes a checked item: `-[` makes the item, and checking it is a tap on its box.
- Typing, lists, brackets, pasting and Markdown export now work exactly as on the Mac, since every app shares the same editing rules.
- In a table's cell, brackets and quotes close themselves, as they do in the note.

## 0.7.3 - 2026-12-16

### Bugs

- Signing in to a Stickler Server with a temporary password from its admin now lets you choose a new one, instead of only saying you have to.

### Tweaks

- Settings ▸ Sync says plainly that notes are encrypted on their way to the server and that whoever runs it can read them.

## 0.7.2 - 2026-12-15

### Bugs

- Typing on another device in a note open here no longer comes out with pieces doubled.
- Others' cursors stay where they're typing, rather than jumping ahead or behind until they stop.

### Tweaks

- A note whose tables, links or date stamps aren't quite as Stickler writes them is tidied as it's read, as on the Mac: a table's missing cells are filled in, and only the link, stamp or tag that can't be read is dropped rather than its whole list.
- Where `:paste` writes, and a widget's direction in its options, are worked out by Stickler's shared core, the same as on the Mac. Nothing should look different.

## 0.7.1 - 2026-12-14

### Features

- Smart checklists, as on the Mac: checking an item moves it to a Done section at the end of its list, a checked nested item leaves a faded copy of its parent there, and unchecking brings it back. Turn them on in Settings ▸ Editing, or for one note in its ⋮ menu. Tapping Done opens or closes the section.

### Bugs

- Typing while the note is open on another device no longer loses letters or types them twice.
- Scrolling is Android's own: a drag never drops the caret, a swipe keeps the note moving, and a touch that stops it can drag on from there.
- When the keyboard opens over the caret, the note scrolls just far enough to show it, and otherwise stays where it is.
- Indented list items no longer run past the right edge of the screen, and the note never slides sideways.
- Tables wider than the screen narrow their columns to fit.
- Typing a new checklist item no longer moves the caret to the list's first item.

## 0.7 - 2026-12-14

### Features

- Typing a list's first label and a space (`1. `, `a) `, `(i) `, `I–`) starts a numbered list of that kind.

### Tweaks

- Line styles (headings, lists, checklists, quotes, code) are kept beside the text, as on the Mac, rather than as markers in it, with the Mac's editing rules: typing `- ` or `[] ` sets the style (Undo brings the typed characters back), Backspace at the start of a styled line takes the style off, and joining two lines keeps the upper one's style.
- Code blocks, folding, quotes and numbered lists are worked out by Stickler's shared core, the code every Stickler app will use, so they behave the same everywhere.
- Pasting and exporting keep line styles: pasted Markdown lists, quotes and headings become styled lines, and exports write their markers back.
- Choosing a tag from the list no longer leaves a space after it.
- Sums, counts and math are worked out by Stickler's shared core, so they give the same answers on every device, and they take about a quarter of the time they did in long notes.

### Bugs

- The app no longer closes while saving a note that's syncing.

- Fold arrows no longer show over the bar at the top of a note or over stuck headings.
- A stuck heading no longer carries a sliver of the chip or widget below it.
- Another device's cursor in the same note shows in the right place, and stays put while you type.
- Typing while another device is in the note no longer loses what you typed or adds stray characters.
- Checkboxes, tags, quotes and code show in the note's colors as soon as it opens, not only once you type.
- A link to a note with no title of its own shows that note's title in previews and search, rather than "Missing Note".

## 0.6.1 - 2026-12-13

### Bugs

- Signing in to a server over HTTPS no longer stops with "a sync task panicked".
- A server with a Let's Encrypt certificate is no longer called untrusted.
- Syncing no longer stops at a note still in the old sync form: the rest come down, and a device that has it rewrites it. A note the server lost is sent up again from this device's copy.

## 0.6 - 2026-12-13

### Tweaks

- Stickler for Android is 64-bit only.
- A line has one text style, and code has no formatting: bold, italic and the rest are taken off code, can't be applied in a code block, and step out of inline code; list and heading commands leave code blocks alone; turning lines into a code block takes their list markers off.
- The home grid no longer has "Starred" and "Others" headings: a gap sets starred notes apart instead.
- Reads and writes note format 2 and tags saved as objects, so notes saved by the Mac open and save correctly.

### Features

- Sync with Stickler Server: Settings ▸ Sync to sign in, notes and images syncing both ways, catching up when Stickler opens and every 15 minutes in the background, and synced settings.
- Sharing: Share… in a note's menu, "Shared by" on notes shared with you, and notes you can only view open read-only.
- Live editing: others' edits appear in the open note, with their cursors and badges; tap the toolbar's indicator to pause syncing a note.
- Headings go down to H6: type `#### ` to `###### `, or keep tapping Heading, which now cycles H1 to H6 and back to body.
- Sticky headings: as you scroll, the headings you're reading under stay at the top of the note, one under another, with their fold chevron. Turn them off in Settings ▸ Editing.
- All Notes redesigned: search sits in the app bar beside the menu, with the tag filter after it, and a larger + button in the bottom right corner.
- Selecting notes: Cancel is at the bottom right with the selection's actions, tapping empty space stops selecting, and a selected note gets a thin border in its own color.
- Notes grow out of their card when opened and shrink back into it when closed; a new note grows out of the + button.

## 0.5 - 2026-12-03

### Features
- Phase 1 of the Android app: All Notes as a grid of cards (starred first), search with `#tag` terms, a tag filter, swipe to archive with Undo, and long-press for Star, Color, Archive and Delete.
- The editor: bold, italic, highlights in five colors, headings, bullets, checklists with tappable boxes, quotes (nested by indent), indenting, inline code and code blocks, tags as chips with suggestions, and link chips that fetch the page's title and icon. Markdown-style typing (`- `, `* `, `-[`, `# `, `> `, ```` ``` ````, `---`), Return continuing lists, and bracket and quote pairing.
- Images, widgets, tables, date stamps and numbered lists from the Mac are shown (not yet edited). Images can be added from the photo picker.
- Archive and Trash, with Restore, permanent delete, and multi-select export.
- Settings for new notes, editing and date stamp formats. Export as Markdown, and Share.
- Phase 2, full editing: widgets (sums, counts, math with answers, `:paste`) computed as on the Mac, with the `:` list, `@` operations, variable completion, options and aliases. Date stamps edited with Material date and time pickers.
- Folding, undo and redo, and hardware keyboard shortcuts (the Mac's, with Ctrl for ⌘; Alt+↑/↓ moves lines).
- Images: resize by dragging, crop, fill width, alignment, background, share and save. A full-screen table editor for cells, rows, columns, freezing, sizes and images in cells.
- Rich copy (Markdown and HTML for other apps) and Markdown paste, converted as on the Mac. Share text, links and images to Stickler from other apps.
- Notes are read and written exactly as the Mac writes them, byte for byte, keeping everything a newer app added.
