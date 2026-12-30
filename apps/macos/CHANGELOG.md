# Changelog

All notable changes to Goby (called Stickler until 2026-12-21) are recorded here. Each release's changes are sorted into
bugs fixed, tweaks to how existing things work, and new features.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/). Versions
are numbered by their version branch (`v0.2`, `v0.2.1`, …, and from now on
`macos/v0.5`, `macos/v0.5.1`, …).

## Unreleased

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
- Quitting while Goby was still writing what you'd typed could lose the last of it.

## 0.10.1 - 2026-12-26

### Bugs

- A note deleted on another device kept its window open here, and editing it could bring it back.
- All Notes kept showing a note without its image when the image arrived after the note.
- The Share panel didn't list anyone if the note reached the server while the panel was open.
- Signing out while Goby was still connecting could leave the old account's sync status showing.
- A person's photo that failed to load wasn't tried again until Goby was reopened.

## 0.10 - 2026-12-26

### Bugs

- An edit made the moment a note first arrived from another device could wait to reach the others until the note changed again.
- Someone who'd just closed a note, or paused syncing it, could still be shown as being in it.

### Tweaks

- Backspace at the start of a line takes off its indentation first, then its style, then joins the line above.

### Features

- Checklist widgets replace smart checklists: a checklist is one box in the note, with its checked items in a Done section you can fold away or turn off. Old Done sections become widgets by themselves. **Sync every device before you update, and update them all, and the server, together.**
- Checklists you make or paste become widgets by themselves. A setting turns that off.
- Images can be checklist items, with the box level with the image's top.
- Sums and counts can ignore checklist widgets.

## 0.9 - 2026-12-23

### Bugs

- When you dictate or correct a word, another device's cursor at the end of that line no longer jumps to the start of the next line.
- A change made on one device could, rarely, fail to reach the others until the note changed again.
- Opening a note with a Done section no longer rewrites its checklists, which could double their lines when two devices opened the note at about the same time.
- Typing in a note no longer stops being saved after the note's first sync while its window is open.
- Others' carets sit on the character they're at on bullet and checklist lines, rather than an indent to the right.
- A change from another device no longer counts as an edit here: it isn't saved again and sent back, which made typing on the other device lag.
- Settings ▸ Sync no longer flips between two sizes when you click Connect.
- Saving a long note while it's open (as Goby does while you type) is much quicker, and typing in it while it changes on another device no longer stalls.

- Saving a note with link chips no longer re-encodes their icons, so it doesn't send them to the server again each time.
- A new empty list item no longer hides the bullet or checkbox of the item below it until you type.
- An empty item's bullet, checkbox or number no longer moves a point when you start typing in it, and the lines below a new empty item move down straight away.
- An empty numbered item at the end of a note shows its number straight away.
- A checklist item, bullet or numbered item made on the first line of an empty note shows its checkbox, bullet or number straight away.
- The text style button's faint badge on an untitled note is as wide as its name (Checklist, say).
- Pinned notes no longer flicker when you switch to another app.
- While someone else is in the note, they see your cursor where it is as you type, rather than jumping back and forth.
- An image someone else adds shows as soon as it has downloaded.
- Edit ▸ Indent and Outdent are no longer greyed out while Tab indents.

### Tweaks

- Syncing uses a new protocol, so this version syncs only with Goby Server 0.9 or later, and earlier versions can't sync with that server: update the server and every device together.
- Settings ▸ Sync remembers the server address, your username and your password (kept in the Keychain), so you don't have to type them again to sign back in.
- Pinned notes float above Goby's other windows too, except the ones you've used since coming back to Goby, which stack with them as usual until you leave Goby.
- Notes are now kept with their full history, synced or not, and each edit is saved the moment it's made. Your notes move over by themselves the first time you open this version; the old note files are kept, unchanged, in the Notes folder's `json-backup` folder. An older version of Goby won't see your notes after this.

## 0.8.1 - 2026-12-21

### Bugs

- The update window, the share window and About no longer open hidden behind notes. While you're using Goby, pinned notes are ordinary windows. They float above other apps only once you've left Goby.

### Tweaks

- Goby is installed from a release's disk image and updates itself; the script that built it from source for testers is gone.

## 0.8 - 2026-12-21

### Tweaks

- Stickler is now Goby, installed as /Applications/Goby.app in Stickler's place. On its first launch it brings over Stickler's notes, settings and PDF stylesheet, and the sync sign-in when it first syncs (macOS may ask once to let Goby read it from the keychain). An updater from before the rename may say it can't find Stickler at the end: open Goby instead.
- Links to notes are written as `goby://note/…`; `stickler://` links in your notes keep working.

### Features

- Goby updates itself: it checks for a new version once a day and asks before installing it. Goby ▸ Check for Updates… checks now.

## 0.7.3 - 2026-12-20

### Bugs

- Undo keeps working when a note changes on another device, and takes back only what you did here.
- A table's empty last rows and columns stay while anyone's cursor is in the table, so a row just added on one device isn't taken away by another.

### Tweaks

- Widgets, tables, numbered lists and date stamps now start with `;` (`;sum`, `;now`) instead of `:`. Settings ▸ Widgets lets you choose another character, `:` included.
- Typing `[x]` no longer makes a checked item: `-[` makes the item, and checking it is a click or ⇧⌘U.
- In a table, ↑ from a cell's first line goes straight to the cell above, and ↓ from its last to the one below.
- Pasting more lines than there are cursors in a table puts the rest in the cells below the last one, adding rows as needed.
- Bold, italic and strikethrough on inline code in a cell turn it back into text, as in a note.
- Typing `- `, `# ` and the like with several cursors starts a list or heading at each of them.

### Features

- A table's cell can be a heading, a checklist item or a quote: type `# `, `-[` or `> ` at its start, or use the Format menu. Click a checkbox in a cell to tick it.
- Brackets and quotes close themselves in tables' cells, as they do in the note.

## 0.7.2 - 2026-12-16

### Bugs

- Signing in to a Stickler Server with a temporary password from its admin now lets you choose a new one, instead of only saying you have to.

### Tweaks

- Settings ▸ Sync says plainly that notes are encrypted on their way to the server and that whoever runs it can read them.

## 0.7.1 - 2026-12-15

### Bugs

- Typing in a note open on another device no longer comes out with pieces doubled or lost.
- Others in a note see your cursor where you're typing, rather than ahead of it until you stop.

### Tweaks

- A note with a link, date stamp, tag or checklist mark that can't be read loses only that one rather than all of its kind. Old notes (from before line styles were kept beside the text) are converted by Stickler's shared core.
- Tables of contents, where `:paste` writes (in the text and in table cells), what widget chips show, and changing a widget's options or turning its arrow are worked out by Stickler's shared core, the same as on Android. Nothing should look different.

## 0.7 - 2026-12-14

### Tweaks

- Sums, counts and math are worked out by Stickler's shared core, so they give the same answers on every device, and they take about a quarter of the time they did in long notes.

## 0.6.2 - 2026-12-13

### Tweaks

- Code blocks, folding, quotes and numbered lists are worked out by Stickler's shared core, the code every Stickler app will use, so they behave the same everywhere. Nothing changes in how they look or work here.

## 0.6.1 - 2026-12-13

### Bugs

- Notes no longer stop syncing after a while. Saving a note's sync data could delete it from this Mac, and the server was emptying small notes' data, so their changes had nowhere to go. A note the server lost is now sent up again from this Mac's copy (after Stickler next opens).
- A note still in the old sync form is now rewritten by a Mac that has it even when it hasn't changed, so your other devices can read it. One note that can't be read no longer stops the rest syncing.
- Updating Stickler no longer asks for your keychain password every time, when it's built with an Apple Development certificate.

## 0.6 - 2026-12-13

### Bugs

- Stickler no longer quits as soon as it signs in to an updated server when a note has folded sections: their saved places pointed into the note's text from before the update.
- An image put in a shared note now reaches the other person straight away. It only arrived when their Mac next caught up with the server.
- Typing in a long note no longer lags, and the lag no longer grows the further down the note you type. Each keystroke used to make the whole note be laid out again.
- Typing stays quick in long notes with widgets, collapsed sections and Done sections: typing in a line's text no longer works out the whole note's structure again, sums' highlights and math answers no longer change the text's layout on every keystroke, and moving the caret no longer lays out the note to find every collapsed line's ellipsis.
- Stickler no longer slowly takes up hundreds of megabytes after browsing All Notes or opening notes with big images: images and note previews it isn't showing are let go past 64 MB each.
- Scrolling a note with many big images no longer stutters. Images shown smaller than they are draw from a copy made at the size they show, prepared in the background, with a light placeholder for a moment the first time one comes into view.
- Stickler uses far less memory with big images in notes and tables: about 120 MB instead of 400–800 MB with many large screenshots. Open notes no longer keep every image's file in memory, and tables no longer read their images' files again each time they're laid out.
- Stickler ▸ About Stickler opens in front of Stickler's other windows, not behind them.
- All Notes can be resized from its edges again on Macs where the pointer flickered back to an arrow there.
- Frozen table rows stick below any stuck headings instead of under them, and stay put when the title bar shows for a moment.
- With auto-hiding title bars off, stuck headings and frozen table rows sit below the title bar instead of partly behind it.
- A checkbox started on an empty line shows straight away, with the caret after it, and doesn't jump up once you type.

### Tweaks

- Sync now runs on Stickler's shared core, the same code as Android, and speaks sync protocol 2: update Stickler Server at the same time. The first sync after updating merges every note with the server again.
- A self-hosted server whose certificate this Mac trusts (in the Keychain) now works.
- A line has one text style: making a heading into a list item takes its `#` marks off, and turning lines into a code block takes their list markers off. List commands leave code blocks alone.
- All Notes: a tag in the sidebar is a view of its own, like Active Notes, Archive and Trash: its active notes, then its archived ones, each under a heading. Tags no longer jump to the top of the list when clicked, and the list holds the tags of active and archived notes whichever section is showing.
- All Notes: in the grid, a small gap sets starred notes apart from the rest.
- Archived notes open without leaving the archive. While one is open its archive box is lit; click it to unarchive the note, and again to archive and close it. Closing it keeps it archived. Links to an archived note open it the same way.
- Return at the end of a line with lines nested under it starts a new line at their level (with their marker), not the line's own.
- Tab no longer pushes nested lines that are already indented more than one level past their parent any further in.
- Pasted lines go in at the level of the line they're pasted on, keeping how much deeper each was than the others.
- Plain lines nested under a list item, checklist item, numbered item or quote are indented from the item's text rather than its marker, and so are their thread lines.
- Settings ▸ Sync grows to fit as its fields appear, and says what sync is for and that notes aren't encrypted on the server.
- A note's sync indicator shows only in the note in front, as a faint icon for the connection (Syncing, Connected, Disconnected or Paused) while nobody else is in the note. The pointer turns into a hand over it.
- The title bar's text style button names the line's style (also while the bar is hidden), and offers Body, H1–H6, Bullet, Numbered List, Checklist, Code Block and Quote. The font button names the note's font. Long names are shortened on the buttons (Numlist, Code, Sans, Mono).
- A code block is a text style, not code formatting: in one, Code isn't on, and Bold, Italic, Strikethrough, Highlight and Code are all unavailable, in the title bar, the menus and by shortcut. Take a block away with the text style picker.
- Return on an empty quote line under text keeps the quote going, with a blank line in it; Return on a second empty quote line ends the quote, turning both lines back into body text (a nested quote steps out a level).
- All Notes' date filter is gone, until a calendar view takes its place.
- Settings ▸ Appearance ▸ Appearance is now called Theme.
- Notes are saved in note format 2: headings, bullets, checklist items, numbered items and quotes are kept beside a line's text instead of as characters in it, so Find, selecting and copying see only the text. Each note is converted the first time it's opened, and earlier versions of Stickler can't read it properly after that.
- Tags are made only from the list of tags, which opens when you type `#` with a space or the end of the line after the caret. Its first row creates a new tag from what you've typed, and the tags that match follow, the first one picked. Escape or a click puts the list away, and typing more brings it back. A `#word` you don't choose from the list, or paste from elsewhere, stays text.
- `#`s typed at the start of a line make it a heading only when you type the space after them, and ⌘Z puts the `#`s and the space back as text.

### Features

- Settings that follow you (new notes' color, font and size, auto-pairing, spell checking, widget aliases, date stamps, numbered lists, tag colors, the highlighter color and the rest) sync between your devices.
- Break Out to New Note (right-click a selection, or File ▸ Break Out to New Note): the selected text, or each cursor's selection a line apiece, moves into a new note, and a link chip to it takes the place of the main selection.
- Hovering over a link chip shows its address in a tooltip.
- Settings ▸ Indenting: Tab can type a tab character instead, with ⌥⌘→ and ⌥⌘← to indent and outdent.
- Clicking a note's sync icon pauses syncing that note on this Mac, until it's clicked again: edits stay here, others' don't arrive, and resuming merges both.
- ⇧⏎ breaks a line without starting a new paragraph, so the text stays in the same bullet, checklist item or heading.
- Edit ▸ Plain Copy (⇧⌘C) copies the selection as plain text, and Edit ▸ Plain Paste (⇧⌘V) pastes the clipboard's plain text exactly as it is.
- Headings go down to H6: type `#### ` to `###### `, or use Format ▸ H4–H6 (⌥⌘4 to ⌥⌘6) or the text style button. They export to HTML and PDF as `<h4>`–`<h6>`.
- Sticky headings: as you scroll, the headings you're reading under stay at the top of the note, one under another, with their fold chevron. Turn them off in Settings ▸ General.
- Reader layout: in a wide note, lines stop at a comfortable length in a column down the middle, with the note's headings listed in the left margin once there's room, the one you're reading marked. Wide images and tables are centred in the note, and filling an image's width fills the column. New images start no wider than the column. Turn it off, set the line length or turn off the table of contents in Settings ▸ Appearance, or hide the table of contents in one note from its ⋯ menu.

## 0.5 - 2026-12-03

### Bugs

- Notes keep what newer versions of Stickler (or Stickler for other devices) save in them, instead of losing it when they're edited and saved here.
- A widget from a newer version of Stickler shows as "Unknown Widget: <its name>" and is kept as it is. Before, one such widget made a note lose the settings of all its widgets.
- Return at the start of a heading moves it down a line, rather than turning it into body text.
- ⌘-double-click adds a word, and ⌘-triple-click a paragraph, as another selection (dragging on adds whole words or paragraphs), in notes and table cells.
- Bold, italic, strikethrough, highlighting, Clear Formatting, lists and headings apply at every selection made with ⌘-click, not just the last one, in table cells too.
- A heading's collapse chevron no longer sits a line too high (most visibly after Return at the heading's start), and the line above a heading gets its spacing back.
- Note ▸ Star (⌃⌘S) works in a note's own window, not just in All Notes.

### Features

- Sync with Stickler Server, your own server for your notes (`apps/server`, run as a Docker image). Settings ▸ Sync signs in, shows your profile (photo, name, color), this Mac's name, storage used, your devices (signing any of them out) and Change Password…. Notes sync both ways, edits made offline go up when you're back, and an open note takes others' changes in place, keeping your caret, scroll and, for changes below your edits, Undo.
- Others in a note show as colored cursors and selections with name flags, and a dot at the note's bottom right says whether it's synced, with who's in it.
- Share… (in a note's ⋯ menu and All Notes' right-click menu) gives people a note to edit or just view. A note shared with you arrives without a window, and All Notes says who shared it.
- Sums, counts and math widgets can look up and down at once, to the nearest `:end` each way, and now do by default (`:sum ↓` or `:sum ↑` for one way). Clicking anywhere on their chip, arrow included, opens their options, where a menu picks Up & Down, Up or Down. Sums can ignore headings, code, collapsed sections, tables or quoted text, worded as a count's options are. Math ignores headings unless told otherwise, and Show fractions puts the fraction after the decimal, as a mixed number (`3.25 (3 + 1/4)`) or, with Show as improper fraction, `3.25 (13/4)`.
- `:wc` is now `:count` (old notes and pasted `:wc` lines still work). Clicking it picks from a menu what to count: words, characters (with or without spaces and punctuation), lines (with or without blank ones), sentences, or matches of a regular expression (case-insensitive if you like, with a link to a syntax cheat sheet). It reads tables' cells too, and any mode can ignore headings, code, collapsed sections or tables. Widgets, images and links never count. Its chip reads like a sum's: Count, what it counts, then the number.
- `Update Stickler.command` for beta testers: double-clicked in Finder, it downloads the latest Stickler (into a folder set at its top, the first time), builds it, installs it and reopens it, with no Gatekeeper prompts. `SMALL_SIZE=yes` at its top deletes the build files afterwards. `scripts/build.sh install` now waits for Stickler to quit before replacing it, and a fresh clone's builds get their version number.
- Date stamps in table cells: `:now` and `:today` work in a cell as in a note's text, clicked to pick another day and right-clicked for their menu.
- `:paste` in table cells: typed in an empty cell, it steps through cells in any of four directions (click its arrow to turn it), inserting a row or column for each copy or overwriting the next cell, and adding rows or columns at the table's edge. Frozen rows and columns count as the edge unless it starts in one, and a copy of several lines goes a line to a cell, across its way.
- A table's `:paste` can go back and forth: it overwrites along the row as many cells as you pick in its options, then goes back to the column it started in, a row down, adding rows and columns at the table's edge. Once it has started, Reset Position starts the count again from where it is.

### Tweaks

- Popover buttons are in title case, as elsewhere on the Mac: Insert Lines, Overwrite Lines, Back and Forth, Start Over.
- Dashes can go anywhere in a tag, the end included (`#to-do`, `#later-`), and typing one no longer finishes the tag.
- Headings no longer show their `#` marks, in notes or in All Notes' previews; the caret steps over them, and Backspace at a heading's start makes it body text. Typing `#`s and a space still makes a heading, in front of existing text too (rather than a tag), or changes a heading's level at its start. Copied whole, a heading keeps its marks, so it's still a heading when pasted.
- With several cursors: Code (⌥⌘C) makes every selection inline code (or turns it back), a typed bracket, quote or backtick surrounds every selection and pairs at every caret as it would at one (for the pairs set to close themselves in Settings), and every caret types with the main caret's bold, italic, strikethrough and highlighting.

## 0.4 - 2026-11-28

### Bugs

- Color swatches show in the note color and highlight color menus, and the image Background menus, on Macs set to leave images out of menus.
- A link pasted into a table cell with ⌘V becomes a chip, and the caret comes back to the cell, after the chip, once the link editor closes.
- Animated GIFs play in table cells.
- With macOS's Smart Quotes on, quotation marks pair as curly ones (straight in code), so the caret stays between them.
- Typing a new number over the one in a maximum width or height picker types it, rather than leaving the field empty.
- Settings tabs too tall for the screen scroll.
- Return at the end of a Done header starts a new line below the section, collapsed or not, instead of doing nothing.
- Indenting the line right after a Done section no longer pulls it into the section: an empty line goes between them.
- Clicking an item in a Done section no longer shows the caret on it for a moment.
- Shift and an arrow in a table cell carry on into the next cell, selecting cells, once the cell's text can be selected no further, wherever the selection started.
- Code never keeps bold, italic, strikethrough or highlighting, so none comes back when its backticks are taken away.
- Undoing an edit that joins two checklist groups (deleting the empty line between them) parts them again in one step, with their Done sections collapsed as they were, rather than leaving a Done section in the middle of a group and the lines after it uneditable.
- A highlight after a tag is saved where it is; it used to come back earlier in the text, by the length of the tags before it.
- In All Notes, ⌘Return and Delete with ⌥ or ⇧ no longer open or trash the selected notes as Return and Delete do.
- Images, the frames of animated images and All Notes' pictures of notes no longer pile up in memory the longer Stickler runs.

### Tweaks

- Settings has an Appearance tab: light, dark or matching the system, with Fonts and New Notes moved there, and Date Stamps moved to Widgets. The window can be made taller or shorter, and doesn't grow when switching to a longer tab.
- The pairing setting is now called "Automatically close quotation marks and brackets".
- Double-clicking the edge of a column's or row's grab handle puts it back to its automatic size.

- A collapse chevron on an indented line sits on its thread line, the tip of an open one on the line, and the thread line leaves the same room above and below it.
- The right-click menu starts with Format, which now holds Highlight, with its colors (and Remove Highlight) under Highlight Color just below it. Right-clicking a highlight without selecting it still recolors or removes all of it, from Format ▸ Highlight Color.
- Closing a note (⌘W) keeps it active, listed in All Notes, rather than archiving it. The ⋯ menu's Delete Note… is now Move to Trash, and notes have an archive button in their title bar.
- Tags sit right next to each other: `#one#two` is two tags, and a run of them can be typed without spaces. A line of nothing but tags is no longer a note's title.
- A collapsed note opens one edge at a time: its bottom edge goes down, as far as the bottom of the screen, then its top edge goes up the rest of the way. It shuts in reverse, back to where its strip was put. Dragging an open collapsed note shuts it to its strip straight away, for the rest of the drag.
- Sums are grey like word counts, and highlight the numbers they add up (in tables too) in the accent color while the pointer is on them. Click one to choose **Everything** or **End of line**, and whether to ignore numbers in tables, backticks and quotation marks. A math answer counts as a number at the end of its line.
- Collapsed lines end in a faint ⋯ standing for what they hide, with room kept for it. Click it to open the section; → stops just past it, where typing or Backspace opens the section and carries on at the end of its last line, and Return starts a line after it. Selecting the ⋯ and deleting deletes what it hides.
- Turning bold, italic, strikethrough or highlighting on turns inline code off: selected code loses its backticks, and a caret in code steps out of it.
- Formatting that's on at the caret keeps a faint badge of its button while the title bar is hidden, as the pin and collapse chevron do; on a note without a title the badges sit on small islands of the title bar's color. The highlighter, while on, sits on its highlight's color.
- Holding ⌥ over a checkbox, chevron or other clickable thing leaves the pointer a hand.
- Variables in math are set with `:=` (`price := 4`), and `=` always asks for an answer. Typing `:=` at the end of a line puts in an empty box for each name's value; a comma typed among the names adds a name and a box for its value, and deleting one takes an empty box away. Values that don't match their names one for one show `err`. The names being set are outlined and Tabbed to, with the values.
- Notes can always be scrolled 100 pt past their last line, and typing past the window's bottom edge scrolls as the arrow keys do: to the same place, eased there the same way.
- Each kind of quote and bracket can close itself or not, under "Automatically close quotation marks and brackets", and `<` now closes with `>`.
- Archived notes are put back with Unarchive everywhere in All Notes (the menus said Move to Active Notes), and the archive, pin and collapse buttons' tooltips give their shortcuts.
- Typing and saving do less work: a note is read once per save rather than once for each kind of thing in it, and other open notes redraw only the chips that link to the one saved.

### Features

- Selecting a variable's name on the line that sets it selects it everywhere in its math area, with a cursor at each, to rename it in one go.
- ⌘⌫ deletes the selected rows or columns of a table (or the table, when all of it is selected), and Backspace in a table that's down to one empty cell deletes the table.

- The All Notes window, Stickler's new home, in place of the archive (⇧⌘A, or click Stickler in the Dock):
  - Notes are in a window, active (closed, but listed in All Notes), archived, or in the trash, which deletes them after 30 days.
  - A sidebar picks Active Notes, Archive or Trash, and lists their tags: click one to show only its notes (it slides to the top). Sort tags alphabetically, by most notes, by last used, or by dragging; right-click one to rename it or delete it in every note, or give it a color.
  - A list (title with its tags beside it, as much text as fits, image thumbnails) or a grid (the top of each note as it looks, with its title and date beneath), sorted by date last modified, created or stamped, with starred notes first.
  - Star (⌃⌘S), archive (⌃⌘A) and trash (⌘⌫) the selected notes, or drag them onto the sidebar; double-click or Return opens a note in a window. Right-click for Add Tag… (new or existing, on the note's first line) and Color. In the trash, put notes back or delete them for good.
  - A settings cog in the sidebar's corner opens Settings.
- Tags can have colors: click a tag in a note to pick one.
- Highlighting, in yellow, green, blue, pink or purple, each readable on every note color in light and dark mode:
  - ⇧⌘H, Format ▸ Highlight Color, or the highlighter in the title bar (right-click it to pick a color). The last color picked is used next time.
  - Right-click anywhere in highlighted text to recolor or remove the whole highlight, without selecting it first.
  - Like bold, highlighting carries on as you type after highlighted text, and a dot of its color hangs from the caret while it does. A new line starts without it.
  - Copied into other apps, highlights are `==Markdown==` in plain text and a background color in rich text; pasting `==text==` highlights it. Export writes them as `==` too.
- The `:paste` widget writes out whatever you copy, in any app (its own note included), while its note is open:
  - Each copy goes where the widget is, and the widget moves on the way its arrow points. Text keeps its formatting, web addresses become chips and images come in as images.
  - Click it to choose between inserting new lines (the default) and overwriting the lines in its way. Overwriting keeps each line's indentation, list marker and heading marks and hops over images, tables and other widgets; at an `:end` it switches to inserting.
  - A dot in your accent color pulses on its chip while it watches, and a menu bar icon says how many are watching, brings Stickler forward, or deletes them all. "Pasted from your clipboard" shows briefly under the icon each time something is written.
- Images can be cropped, and the original is kept, so a crop can always be widened again or removed:
  - Right-click an image and choose Crop: the whole image shows faded around the part that's kept, over a faded note. Drag the crop's edges or corners, or drag inside it to move the image under it, then click Done (or press Return; Escape cancels).
  - Or hold ⌘ and drag an image's edge or corner to crop it in one go.
  - The note lays the image out as it'll be while you drag, so the edge you drag stays put and the image moves around it. An image that fills the width keeps filling it.
  - Remove Crop, or ⌘-double-clicking the image, shows the whole image again. Copying or saving a cropped image gives other apps just the part that's shown.
- Several cursors, to type in several places at once:
  - ⌘-click adds a cursor and ⌘-drag a selection; ⌘-clicking a caret again takes it away, and ⌘-clicking inside a selection puts a caret there in its place. Click without ⌘, or press Escape, to go back to one.
  - Typing, Backspace and Delete, the arrow keys (with Shift, ⌥ and ⌘), Return, Tab and Shift-Tab act at every cursor. A run of typing is undone in one go, and undo puts the cursors back.
  - Copy takes every selection, one per line; Paste shares out several lines a line per cursor, and puts a single line in at every one.
  - The extra carets are drawn in the text's color and blink along with the real one.
  - In tables too: ⌘-clicking a cell selects its text, and each cell with a cursor is outlined. Tab, Return and ⌘-arrows take every cursor to the next cell.
- Links to headings, in the same note or another one, and to other notes:
  - In the link editor (⌘K, or right-click a chip), start typing in the Link field: a list under it shows the matching notes, with matching headings nested under each. ↑, ↓ and Return, or a click, pick one.
  - Such a chip has a note icon and shows "Note # Heading" (with a faded #), following the note's title and the heading's text as they change. Clicking it brings the note forward, scrolls to the heading and expands any collapsed section hiding it.
  - Right-click a heading for Copy Link to This Heading, or use Copy Link to This Note in a note's ⋯ menu; pasted into a note, the link becomes a chip.
  - A link to a heading or note that's gone is greyed out with an ✕; right-click it to point it somewhere else.
- Numbered lists:
  - Type a list's first label and a space at the start of a line (`1. `, `a) `, `(i) `, `A. `…), or `:numlist`, or press ⇧⌘8 for the selected lines. Return adds the next number, Tab nests a new list that starts from the beginning, and ⇧Tab moves an item back out to carry on the list there.
  - Click a number to choose its sequence, continuing the numbered list above or starting over, and its style: numbers, roman numerals or letters, with a dot, `)`, both parentheses, a dash, nothing, or in a circle or a square, on a background in grey or a color. Each choice is drawn just as it will look, and the style applies to the whole list.
  - Settings ▸ Widgets sets how new lists look at each of the first three levels of indentation.
  - A list whose labels are wider than usual moves its text along to keep it lined up. Copied to other apps and exported, numbered lists become `1. ` lines, and pasting lines like those makes numbered lists again.
- Smart checklists, turned on in Settings:
  - Checking an item checks everything under it and moves it all to a Done section at the end of its checklist, collapsed to begin with. An item checked under an unchecked one leaves a faded copy of that parent in the Done section, which follows it as it changes; checking the copy checks the parent.
  - Unchecking an item in the Done section moves it back, to the end of the checklist or under its parent. The ✕ beside a checked item deletes it, and the Done section's ⋯ menu (or Delete at the end of its line) unchecks or deletes everything in it.
  - The Done section can be read, selected and copied but not edited, and stays with its checklist: a checklist split in two keeps it with the second half, two checklists that meet share one, and once everything is checked it can be moved on its own.
  - Turning the setting off puts checked items back under their parents.
- Strikethrough, in notes and table cells:
  - ⇧⌘X, Format ▸ Strikethrough, the right-click menu's Format submenu, or the Strikethrough button in the title bar, just after Italic.
  - Struck-through text is a little fainter than quoted text, and while what you type will be struck through, a small ~ crosses the middle of the caret (thicker when bold, level when italic). Like bold, it stays on its line.
  - It's saved with the note, copied and pasted with its text, and exported and copied to other apps as `~~Markdown~~` (and as strikethrough in rich text). Code is never struck through.
- Clear Formatting (⌘\\), in the Format menu and just below Format on right-clicking, takes bold, italic, strikethrough and highlighting off the selection, off what's typed next, or off all the text of selected table cells. Code, headings, lists, quotes and links stay.
- Delete Note…, in red at the bottom of a note's ⋯ menu, deletes the note for good instead of archiving it, after asking first.
- Notes export as PDF and HTML, from Export… (⌘E):
  - The note is laid out for the page, styled by Stickler's stylesheet and then yours, `~/.stickler/stickler-pdf.css`. It's made the first time you export, in nested CSS, with every part of a note documented and given a placeholder style to change.
  - Show Stylesheet in the export panel reveals it in the Finder, and Settings ▸ Export sets where it lives.
  - Links stay clickable in the PDF, and links to headings jump to them. `@page` sets the margins and `--paper-size` the paper (Letter or A4 for your region unless you pick another).
  - An HTML file holds its styles and images, so it can be opened anywhere on its own.
- `:toc` makes a table of contents: the note's headings, indented by level, in a chip that fits them. Click one to go to it, and the heading the table of contents sits under is faintly highlighted. In HTML and PDF exports it's a list of links to the headings.
- Code blocks whose opening fence names a language (```` ```swift ````, ```` ```py ````…) are colored by it, in 51 languages, with highlight.js.
- Code blocks number their lines (Settings ▸ General, on to begin with), starting again in each block.
- Several math variables can be set at once: `a, b, c := 1, 2, 3`.
- ⌥⌘⌫ deletes the line with the caret and everything nested under it.
- Cropping an image follows the Mac's window resizing: ⇧ keeps the crop's shape, ⌥ keeps its center, both do both.
- A note's ⋯ menu sets Smart Checklists for that note alone: Use Global Setting, On or Off.

## 0.3.1 - 2026-11-20

### Features

- Math helpers in `:math` areas:
  - Type `@`, or press ⌘., for a list of everything math can do. The chosen operation is pasted in with an empty box (`□`) for each number it needs, and gets parentheses when it's put in the middle of an expression that needs them.
  - The numbers and variables a math line works with are faintly outlined. Click one to select it and type over it, and Tab / ⇧Tab move between them and the empty boxes.

## 0.3 - 2026-11-20

### Bugs

- Collapse chevrons stay the same size at every text size, so they always fit in the margin.
- macOS's own Math Results are turned off while the caret is in a `:math` area, so they no longer clash with its answers.
- Inline code at the start of a line keeps the left edge of its background, and inline code on a note's last line keeps its background's full height.

### Tweaks

- ⌥↑/⌥↓ and Tab/⇧Tab always bring a line's nested lines along, and moved lines hop over a neighbour's nested lines instead of landing among them.
- The "Disable spell checking" setting is now "Allow spell checking", on by default.
- Closing a note, and ⌘\`, go to the window you used before, rather than to pinned notes first.
- Removed Discreet floating: pinned notes no longer fade while Stickler is in the background. Collapsing a note does the job instead.

### Features

- Collapse a note down to a slim strip showing just its title, with the chevron beside the close button, Note ▸ Collapse Note, or ⌃⌘C. Rest the pointer on it and it opens for as long as you're working in it. Pinned notes can be collapsed too, and a note remembers whether it's collapsed.
- Set the size new notes start at, in Settings ▸ New Notes, by typing it or by sizing a sample note.
- Horizontal rules: type `:hr`, or `---` and Return. They copy and export as Markdown rules, and pasted Markdown rules become rules.
- Quote lines: start a line with `> `, or press ⌘', to quote it, with a bar in the margin. Quotes can nest, and they copy, export and paste as Markdown quotes.
- Tags: type `#` and a word, like `#garden`.
  - Once finished, a tag is a single object, drawn in bold on the system accent color. It can't be edited or formatted, only deleted whole.
  - The tags already used in any note are offered as you type, from the moment you type the `#`.
  - The archive's Tags menu filters by tag, and `#name` in the archive's search finds tagged notes.
  - Tags are saved, copied and exported as plain `#name` text.

## 0.2.1 - 2026-11-19

### Bugs

- Shift-click selects through an image.
- Several images copied together paste whole.
- The size items in a table's menu apply to every selected row or column, not just one.

### Tweaks

- ⌘S says notes save themselves, and saves any pending edits straight away.
- Notes have a little more margin all round.
- The Settings window eases to its new size when switching sections, instead of snapping.

### Features

- Export a note as a Markdown text file with ⌘E or the ⋯ menu, and export one or many notes from the archive.
- Show a note's file in the Finder, from the ⋯ menu.
- Clicking a `:wc` opens a popover to count words or characters, with or without spaces and widgets.
- Settings is split into General and Widgets sections, and widgets can have aliases.
- Math: factorials, scientific notation for huge and tiny answers, and a popover to show answers as fractions.
- Tables: Shift-Return breaks the line within a cell, and Option-Return and Option-Tab add a row or column and move into it.
