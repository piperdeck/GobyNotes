# Goby for macOS

The Mac app: notes as small floating windows, like Stickies, with All Notes as the home window. It has every feature in `specs/features/`. Until 2026-12-04 it was the reference for how features behave; now it's one implementation of the specs.

Code in `apps/macos/`. User docs (the "Using it" table) in `apps/macos/README.md`; build steps for sessions in `apps/macos/CLAUDE.md`; user-visible changes in `apps/macos/CHANGELOG.md`.

## Technology

- Swift 6 toolchain in Swift 5 language mode, a Swift package (`Package.swift`), macOS 14 or later. Builds with the Command Line Tools; Xcode isn't needed (it's installed and active on Piper's Mac).
- **AppKit and TextKit 1**: `NSTextView` with a custom `NSLayoutManager`. No SwiftUI except a few settings views.
- Dependencies: none from Swift packages (sync is the Rust core's, below). highlight.js 11.9.0 (in `Resources/highlight`), run in JavaScriptCore, for code coloring.

## Targets

| Target | What's in it |
| --- | --- |
| `GobyCore` | Foundation and the Rust core (`GobyRust`), to share with a future iOS app: the model (`Note`, `NoteImage`, `NoteLink`, `NoteWidget`, `NoteStamp`, `NoteTable`, `NoteAnchor`, `ChecklistMark`, `NumberedList`, `TableObjects`, `UnknownKeys`), parsers (`LineParser`, `CodeParser`, `Tags`), `WidgetEngine`, `MathOperation`, and `NoteStore` (files on disk) |
| `GobySync` | Goby Server sync, on the Rust core: `CoreHost` (the core's `SyncHost` over the `NoteStore`), `SyncSession` (the account, the Keychain token, the core's `SyncClient`), `ServerAPI` (the core's `Server`) |
| `GobyCoreFFI`, `GobyRust` | The Rust core (`core/`): its XCFramework, and the Swift bindings `core/scripts/build.sh mac` generates (ignored by Git). `GobySync` syncs through them |
| `GobyKit` | Everything that draws or handles events: windows, the editor, tables, All Notes, settings, export |
| `Goby` | `main.swift`, which starts `GobyApp` |
| `GobyChecks` | The checks: `swift run GobyChecks [name]`, plus `snapshot`, `fixtures`, `sync-fixtures`, `typing-perf` and `server-sync` modes |

Public access in `GobyCore` was added by a compiler-error-driven script, so some members are public that needn't be.

## Main types

- **`GobyApp`**: the app delegate and main menu.
- **`NotesController`**: owns every note and its window controller; opening, closing, archiving, trashing, the hourly trash purge, editing closed notes (an offscreen `NoteTextView`, for renaming tags across notes).
- **`NoteWindowController`**: one note's window: the auto-hiding title bar and its buttons, collapse to a strip, pinning, sizing, the ⋯ menu, export, title. `+Collapsing`, `+Menus` and `+Sync` (the sync indicator and presence) are its extensions; its views are `NoteChromeView`, `NoteTitleBar` and `NoteWindow`.
- **`NoteTextView`**: the editor, an `NSTextView` subclass, split across `NoteTextView+*.swift` files by feature (Paste, Images, Tables, Widgets, Tags, Stamps, Numlists, DoneItems, MultiCursor, Highlights, TextEdits, Changes, Animation, Headings, Links, Code, Pasteboard), with `NoteTextView+Editor.swift` its link to the core's editor and `NoteTextView+Core.swift` its mirror for structure.
- **`NoteLayoutManager`**: custom drawing: hidden heading marks and folded text (null or zero-advance glyphs), quote bars, thread lines, chevrons, the ⋯ of folded lines, code backgrounds and line numbers, number highlights, math answers and terms.
- **`NoteStyler`** (in `NoteStyle.swift`): derives every display attribute from the text after each edit.
- **`NoteDocument`**: converts between a `Note` and the text storage (attachments, ranges), and to and from the clipboard.
- **`TableView`**: a table, drawn and edited as its own view inside the note, split across `TableView+*.swift`.
- **`AllNotesWindowController`**: All Notes, with `+Sidebar` and `+Toolbar`; its views are `NoteGridItem`, `NoteListItem`, `NoteItemButtons`, `AllNotesCollectionView` and `NotePreviewRenderer`.

## How the editor works

- **What's shown is derived.** A note's content is the core's editor's (next point), and the text storage is its copy on screen. Structure is the plain text (`format/NoteFormat.md`, "Text"); every display attribute (fonts, indents, quote bars, code, tags, heading marks hidden) is derived from it by `NoteStyler` after each edit. Objects are `NSTextAttachment`s on U+FFFC; `BlockAttachment` is the protocol for line objects (images, widgets, tables).
- **The core's editor decides what an edit does** (`NoteTextView+Editor.swift`; [edit-api.md](../old/edit-api.md), "Phase 5"). The view sends what the person did (`perform`) and makes the changes it gives back (`apply`). What AppKit or the app's own code changes in the text storage (inside `shouldChangeText` … `didChangeText`) is recorded in the core as it is. The core keeps undo; `NoteUndoManager` is the window's undo manager, and `beginUndoGrouping`, `asSeparateUndoStep` and the end of the event part the steps of edits the view made. Changes to a line's data or an object that aren't text edits call `recordLine` or `recordObject`. In a debug build `verifyCore` compares the two after every edit, and the checks fail on a mismatch.
- **After an edit** (`flushRestyle`): restyle, then folds, numbered lists, anchors, widgets and tables.
- **Text edits** (`NoteTextView+TextEdits.swift`): an edit inside one line's text that leaves the line's shape alone (indent, marker, heading marks, fence, empty or not) restyles only that line and skips the whole-note passes. Anything else is structural and recomputes everything. Headings are cached between edits.
- **Derived values outside the text storage:** number highlights, math answers and terms live in `NoteLayoutManager`, drawn from the widget engine's results, so they don't edit the text and throw away layout. Room for an answer or a ⋯ is kerning, changed only where it changes.
- **Each edit goes into the library as it's made:** a window's core editor is the library's (`NoteStore.library.open`), which writes each input into the note's documents on its writer thread (those made while it's busy together, as one change). Changes from elsewhere come in through `catchUp` (`NoteTextView+Changes`). The window's own save, debounced, still writes the rest (its frame, color, pinning…); `savedContent` reads the note once per save.

## Storage

`~/Library/Application Support/Goby/Notes/`: each note as its Automerge documents in `docs/<UUID>/` (`format/NoteFormat.md`, "Files"), images in `Images/`, sync's state in `sync/`, and the note files from before in `json-backup/`. `NoteStore` wraps the core's `NoteLibrary` and keeps its Swift API (`notes`, `save`, `delete`, `noteStoreDidChange`); `LibraryFiles` (in `NoteStore.swift`) is the core's `LibraryHost`, each key a file, written atomically. The core migrates a library of note files once, at load. Note JSON (formatVersion 2) is still what passes between the app and the core, and what the fixtures, export and import use (`readNoteFile`, `writeNoteFile`). In memory a `Note` is formatVersion 2's, with folds, anchors and smart-checklist items at character offsets, converted by `FormatV2` in `Note`'s `Codable`, which still reads formatVersion 1 JSON (paste fragments from older versions, and `Note(version1:)`, which builds notes from text with markers). What a line's `styles` entry holds beyond that form is `Note.lineData`, kept while the note is open as `.stLineData` over its paragraph (`NoteDocument`; in `NoteStyler.preservedKeys`, cleared from typing attributes). Shortcut: an empty last line can't carry it. Before the rename to Goby (2026-12-21) the folder was `…/Stickler`: `LegacyMigration`, run first thing in `GobyApp.run()`, moves it if `…/Goby` doesn't exist, copies the old bundle ID's (`app.stickler.Stickler`) user defaults once, and moves `~/.stickler/stickler-pdf.css` to `~/.goby/goby-pdf.css` unless a stylesheet path was chosen; `SyncSession.token(for:)` moves the token from the `Stickler Server` keychain item to `Goby Server` the first time it's read. The bundle ID is `app.gobynotes.Goby`; the dev signing certificate is still "Stickler Dev". `GOBY_NOTES_DIR` points the app elsewhere (for testing; never at Piper's library). Unknown keys are kept everywhere (`UnknownKeys`, `extras`). `NoteStore` writes atomically.

## Building, checks and distribution

- `scripts/build.sh` builds the Rust core first (`core/scripts/build.sh mac`), since SwiftPM won't load the package without its XCFramework; that needs the Rust toolchain (`core/README.md`). A bare `swift build` or `swift run GobyChecks` on a fresh checkout needs that step run once by hand.
- `scripts/build.sh install` builds, quits Goby (waiting up to 10 s), installs to `/Applications` and is followed by `open /Applications/Goby.app`. The version is the newest `macos/v*` (or old `v*`) branch HEAD contains, the build number the commit count. The app icon is `Resources/Goby.icon`, rendered to `AppIcon.icns` by Icon Composer's `ictool` when it changes.
- Signing: with an "Apple Development" certificate when the login keychain has one (a free Apple ID's, made in Xcode ▸ Settings ▸ Accounts ▸ Manage Certificates), else the "Stickler Dev" self-signed one, else ad hoc. Only a certificate with a team ID stops the Keychain asking for the password after each install: the sync token's partition list names the team, where for an app without one it names each build's code hash. "Stickler Dev" keeps the app's identity but not that.
- Sharing with other Macs: `scripts/build.sh release` signs with the "Developer ID Application: Piper Deck (G54YJVMJZ9)" certificate (hardened runtime, secure timestamp, no entitlements needed), notarizes with `notarytool` using the Keychain profile `notary`, and writes `build/Goby-<version>.dmg`: the app beside a link to Applications, the window laid out by `Resources/dmg-DS_Store` (a `.DS_Store` arranged once in Finder on a writable image; positions are kept by file name, so renaming the app means arranging it again). The image is signed, notarized (which covers the app inside) and stapled. It doesn't install. Same team as the Apple Development certificate, so the sync token stays readable. One-time setup on a new Mac: import the Developer ID certificate with its private key (Piper keeps a backup), and run `xcrun notarytool store-credentials notary --apple-id … --team-id G54YJVMJZ9` with an app-specific password. The profile name is deliberately not the app's, so the rename to Goby leaves it alone.
- **Releasing an update:** testers' copies update themselves through [Sparkle](https://sparkle-project.org) (the Swift package, `Sparkle.framework` copied into `Contents/Frameworks` and its helpers signed inside out by `build.sh`). `AppDelegate`'s `SPUStandardUpdaterController` checks the feed once a day (`SUEnableAutomaticChecks`) and asks before installing; Goby ▸ Check for Updates… checks now. It doesn't start outside an app bundle, so GobyChecks never checks. The feed (`SUFeedURL`) is `appcast.xml` in the rolling GitHub release `macos-updates`, not `releases/latest`, which other platforms' releases would take over. Each version's DMG is in its own release, `macos-v<version>` (a dash, since a tag `macos/v0.8` would clash with the branch). `scripts/release-macos.sh`, run on a clean version branch whose section is in CHANGELOG.md, builds the release DMG, writes an appcast listing only that version with the changelog section as its notes, signs it with Sparkle's EdDSA key, and publishes both with `gh`. Sparkle compares the build number (the commit count), so each release has to contain the previous one. The private key is in Piper's login keychain (created 2026-12-21, public key `SUPublicEDKey` in Info.plist); on a new Mac, import Piper's backup with `generate_keys -f <file>`. Without it no installed copy accepts another update.
- `swift run GobyChecks` runs about 650 checks (editor behaviour through real `NoteTextView`s and windows, storage, export, the format fixtures, the Rust core, synced settings, the core's storage). `swift run GobyChecks snapshot out/` renders windows to PNGs.

## Performance

Typing costs about 7.0–7.7 ms per keystroke in a 42,000-character note with a table in it, and about the same in the table's cells (release build, 2026-12-17), checked by `swift run -c release -Xswiftc -enable-testing GobyChecks typing-perf` (an 8 ms budget, and no keystroke may edit more than 2,000 characters of text storage). Signposts (`Signposts.swift`, subsystem `app.gobynotes`) time every step after an edit in Instruments. Still to do: a cache of fold sections, and widgets that keep their value when an edit didn't touch their part of the note. Full story: [long/2026-12-04-macos-editor-performance.md](../long/2026-12-04-macos-editor-performance.md).

## Features

### Notes ([features/notes.md](../features/notes.md))

**Design.** Each open note is a borderless window in its color. ⌘N makes one, sized from settings, cascaded, never bigger than its screen. The title bar appears when the pointer reaches the top edge (unless auto-hide is off): close button and collapse chevron on the left, then bold, italic, strikethrough, code, highlight, text style, font and color buttons, the archive box, a ⋯ menu (Set Title…, Copy Link to This Note, Smart Checklists, Share…, Export…, Show in Finder, Archive, Move to Trash), and the pin. As a note narrows, buttons move into the ⋯ menu so there's always bar to drag by. Formatting that's on at the caret keeps a faint badge of its button while the bar is hidden (on untitled notes, on small islands of the bar's color). Title: double-click the bar or ⌥⌘T. Text size: ⌘+ / ⌘− / ⌘0. ⌘S saves and says notes save themselves. ⌘\` / ⇧⌘\` cycle through windows in order of use, and closing a note goes back to the one used before.

**Implementation.** `NoteWindowController` (bar, `NoteSizeWindow` for sizing by dragging), `NotesController`, `NoteStore`. Titles: `Note.explicitTitle` and `Note+Display.swift` (title from growing slices of the top 2,000 characters, not the whole note).

### Note states ([features/note-states.md](../features/note-states.md))

**Design.** ⌘W closes a note, keeping it active. Archive: the archive box, Note ▸ Archive or ⌃⌘A. Trash: ⋯ ▸ Move to Trash. Star: ⌃⌘S (Note ▸ Star), in a note or All Notes. Double-clicking a trashed note restores it into a window. Double-clicking an archived note (or following a link to it) opens it in the archive: its archive box is lit (`BarButton.isActive`, with a badge while the bar is hidden, like formatting), and the box, Note ▸ Unarchive or ⌃⌘A unarchives it, leaving it open; unarchiving it from All Notes also keeps its window.

**Implementation.** `Note.State` (windowed, active, archived, trashed) from `closed`, `archivedAt`, `trashedAt`. `NoteStore.purgeTrash` runs at launch and hourly. `NotesController.deletePermanently` cancels any pending autosave itself. An open archived note is a window whose `note` still has `archivedAt` (its `closed` stays true): `NotesController.restore` shows archived notes without moving them, `close` saves them unmoved, `NoteWindowController.archiveNote` unarchives in place when the note is archived, and `noteDidArrive` keeps the window while the arriving note is still archived. Choice made without asking: an archived note open at quit doesn't reopen at launch (only `windowed` notes do).

### All Notes ([features/all-notes.md](../features/all-notes.md))

**Design.** ⇧⌘A or clicking the Dock icon; opens at launch unless closed by hand before quitting. Sidebar: Active Notes, Archive, Trash, then Tags (↑↓ button sorts them; right-click to rename, delete or color), and a settings cog. Tags are views of their own, distinct from the sections (a Mac design; the feature spec only filters): the tag list holds the tags of active and archived notes, whichever section is showing, and choosing a tag deselects the section and shows every active note with it, then every archived one, with "Active Notes" and "Archive" headings over its parts; its toolbar buttons are Active Notes' (star, archive, trash), and archive or unarchive goes by whether the selected notes are all archived. In the grid, starred notes are a run of their own, followed by a 14-point gap (`starredGap`); the list has no gap. Toolbar: list/grid, sort, search (⌘F), the pencil (new note). Hovering a note shows its star and archive buttons; open notes show a window badge. Click selects (⌘/⇧-click for several); double-click, Return or ⌘O opens; ⌃⌘S stars; ⌃⌘A archives or unarchives; ⌘⌫ or Delete trashes (in the trash, deletes for good after asking). Right-click for these, Add Tag…, Color, Share… and Export (⌘E). Notes drag onto the sidebar. No preview pane.

**Implementation.** `AllNotesWindowController`, `AllNotesSection`. `results` is the flat list of notes shown; `groups` (`NoteGroup`: a range of `results`, a heading title, or `followsOn` for the gap) are the collection view's sections, with `NoteGroupHeader` as their header view and `index(of:)`/`indexPath(of:)` converting between the two. `actionSection` is the section whose actions apply (Active Notes in a tag's view). Grid pictures and image thumbnails are cached in `NSCache`. Tag colors in `TagColors`. Notes keep the arrow pointer over their text (`HoverView.resetCursorRects`), except within 6 points of the window's edges, where a cursor rect would fight the resize pointer.

### Pinning ([features/pinning.md](../features/pinning.md))

**Design.** The pin at the right of the title bar, or ⌥⌘P (Note ▸ Pin on Top). A pinned note floats above other apps and keeps a faint pin in its corner while the bar is hidden. Pinned notes always float, so leaving Goby changes nothing about them. Every window used since Goby was last made active floats too, whether Goby manages it or not (notes, All Notes, Settings, Sparkle's update window, the share panel, About), until Goby is left: they stack with pinned notes as in any app, so nothing opened or used in Goby is behind a pinned note, and a window not used since coming back (All Notes behind another app's window) doesn't jump forward. (2026-12-21 to 2026-12-22, pinned notes floated only while Goby was in the background, which showed the window clicked in another app over them for a frame first: a flicker. Before that only the window in use floated, and windows Goby doesn't manage opened behind it.)

**Implementation.** `WindowLevels.swift` (`level(pinned:inUse:)`, applied to every window on every focus and activation change; `used`, the windows key or main since activation, emptied on leaving; `raised`, the windows other than notes it floated, to put back; child windows and sheets go with their parents; `WindowCycle` still steps past a pinned note that's frontmost on coming back to Goby); `pinned` in the note. Choice made without asking: a window used since coming back stays above unused ones until Goby is left, rather than only while it's in use (then Settings dropped behind a pinned note as soon as a note was clicked). Whether two Macs share `pinned` is open: today it's in no synced document, so they don't.

### Collapsed notes ([features/collapsed-notes.md](../features/collapsed-notes.md))

**Design.** The chevron beside the close button (down while open, right while collapsed), Note ▸ Collapse Note, or ⌃⌘C. The strip shows the title (its own, or the first line). ⌘\` to it opens it.

**Implementation.** `NoteWindowController`: opening animates one edge at a time; dragging an open collapsed note shuts it once the pointer moves 3 points and the window then follows the pointer in its own loop (not `performDrag`, since the size changes mid-drag).

### Reader layout ([features/reader-layout.md](../features/reader-layout.md))

**Design.** Settings ▸ Appearance ▸ Reader Layout: a checkbox, the maximum line length on a slider (400 to 1,200 points in steps of 20, 680 to start with), and Show table of contents. ⋯ ▸ Hide (or Show) Table of Contents hides it in one note; the item is there only while Reader Layout and Show table of contents are on. The contents list in the margin is 12-point secondary-colour text, 22 points a row, 120 to 240 points wide, 16 points from the note's edge, and shows once the left margin has room for 120 points of it; it lines up with the top of the text and scrolling over it scrolls the note unless it's too tall to fit. The pointer is a hand over its rows; the current heading's row gets the same faint rounded fill as the `:toc` chip's, reaching 8 points before its text (`ContentsRow.textPad`, by a cell whose `titleRect` is inset), and the list scrolls to keep it in sight.

**Implementation.** `ReaderLayout.swift`. `ReaderTextContainer` (the note's `NSTextContainer`) narrows each line fragment to the centred column in `lineFragmentRect(forProposedRect:at:…)`, so everything drawn relative to line fragments (chevrons, bullets, quote bars, code panels) follows the column with no changes of its own. An image line wider than the column gets a fragment exactly as wide as its cell, centred, so `ImageCell` and `imageRect(inCell:)` are unchanged. Tables keep column-wide cells; `positionTables` centres a wider table's `contentX`. `fillWidth` is the column's content width (`ImageBlock.contentWidth(inCellWidth:)` of the line length), and dragging an image's edge can go up to the note's width. New images (pasted, dropped, or from the `:paste` clipboard) get `ImageBlock.setStartingWidth(lineLength:)`: their own width, at most the column's. Notes hiding their table of contents are `Settings.contentsHiddenNotes` (note IDs in user defaults, not the note file, so the sync mapping is unchanged); `applySettings` sets `readerContentsHidden`. `ReaderContentsView` (an `NSScrollView` of borderless `NSButton`s, added to the note's scroll view so it stays put) updates on width changes, scroll view frame changes, `refreshAnchors` and `restyleAll`, and works out the current heading (`updateCurrent`) on each scroll of the clip view. `NoteTextView`'s `mouseMoved` and `cursorUpdate` ask it `isOverRow` first, since the text view's own tracking would otherwise set the I-beam under it; choosing a row calls `revealHeading(at:)`. `NoteTextView.readerLineLength` follows `Settings.readerLineLengthIfOn` in `applySettings`; All Notes' preview leaves it nil. Checks: `ReaderLayoutTests`; snapshot `note-reader-*.png`.

Choices made without asking: the line length is in points, not characters; a small new image keeps its own width rather than being enlarged to the line length; the setting is per device (not synced) and lives under Appearance; an image narrower than the column but indented keeps its indent.

### Settings ([features/settings.md](../features/settings.md))

**Design.** Goby ▸ Settings… (⌘,), a resizable window with sections that scroll when taller than it: **General** (auto-hide title bars, auto-pairing per pair, spell checking, automatically create checklist widgets, code line numbers, sticky headings), all under Behavior, **Indenting** (Tab indents, or Tab types a tab with ⌥⌘→/⌥⌘← to indent), **Appearance** (Theme: light/dark/system, font families for sans, serif, mono and code, new notes' font, text size, color and size, with Size by Dragging…, and Reader Layout), **Widgets** (aliases, numbered list looks, date stamp formats), **Export** (the stylesheet path, Choose…, Show in Finder), **Sync**.

**Implementation.** `Settings` (user defaults; keys in `Settings.Keys`, and `format/Settings.md` names the synced ones), `SettingsWindow`, `NoteSizeWindow`, `SyncSettingsView`. `SyncedSettings` maps `format/Settings.md`'s keys to and from user defaults (`disableSpellcheck` the opposite way round, `numlistLevels` as JSON data, tag colors under `TagColors`); a change here sends only the keys that changed, and taking the account's re-reads `Settings` and tag colors.

### Editing ([features/editing.md](../features/editing.md))

**Design.** ⇧⏎ inserts U+2028. The title bar's text style button names the line's style (Body, H1–H6, Bullet, Numlist, Checklist, Code, Quote) and picks another. Undo: ⌘Z, or the undo arrow in the title bar. ⌥⌘⌫ deletes a line with everything nested under it. Find: ⌘F, with Use Selection for Find on ⌥⌘E (⌘E exports). Spelling is the system's, under Edit ▸ Spelling and Grammar. Dragging a selection moves it, ⌥ copies; images show a drop line between paragraphs. Notes scroll 100 points past their last line, and typing near the bottom scrolls as arrow keys do (centering the caret, eased over 0.18 s).

**Implementation.** `NoteTextView`, `NoteTextView+TextEdits`, `DropTarget`, `NoteTextView+Animation`. Typing, text styles and commands are the core's ("How the editor works").

### Formatting ([features/formatting.md](../features/formatting.md))

**Design.** ⌘B, ⌘I, ⇧⌘X, ⌘\\ (Clear Formatting); buttons in the title bar; Format menu; right-click ▸ Format at the top of the menu, each item ticked when it applies and showing its shortcut, with Clear Formatting just below. The caret is thicker for bold, leans for italic, and has a ~ for strikethrough (thicker when bold, level when italic).

**Implementation.** Data attributes on the text storage; `typingAttributes(at:)` gives each caret its formatting. `CodeParser.outside` keeps formatting out of code.

### Highlights ([features/highlights.md](../features/highlights.md))

**Design.** ⇧⌘H or the highlighter in the title bar (right-click it for its color), Format ▸ Highlight Color (and Remove Highlight). Right-clicking inside a highlight recolors or removes all of it. The highlighter and its badge sit on the active color. Menu swatches are drawn into item titles, since some Macs hide images in menus.

**Implementation.** `NoteTextView+Highlights`, `HighlightColor`, `HighlightChoice`, `MenuSwatches`, `NSAttributedString.highlightRun/uniformHighlightColor`.

### Headings ([features/headings.md](../features/headings.md))

**Design.** Format ▸ H1–H6 (⌥⌘1 to ⌥⌘6), Body (⌥⌘0), or the text style button. Sizes are 1.5×, 1.25× and 1.1× the body for H1–H3, then body size, 0.9× and 0.85× for H4–H6, all bold; export styles `<h4>`–`<h6>` to match.

**Implementation.** `HeadingParser.maxLevel` (6) sets how many levels there are; `NoteStyle.headingScale` and `headingSpacing` size them. Marks get the display-only `.stHeadingMarks` attribute; `NoteLayoutManager` makes them control characters with zero advancement (not `.null`, which TextKit lays out at the end of the previous line fragment). The caret is clamped past them; Left, Backspace, forward delete and copy (`takingHeadingMarks`) handle them.

**Sticky headings.** `StickyHeadings.swift`: `NoteTextView.stickyHeadings()` works out the stack from the top of `visibleRect` plus `stickyInset` (the bar's height when auto-hide is off, otherwise 0, so a bar coming down for a moment covers the headings rather than moving them): it walks back from the top line to the headings enclosing it, then forward through headings that have scrolled up under the stack, and pushes each up by the bottom of the last line showing in its section (`hiddenRange(ofParagraph:)`, the core's). A heading's height is its line fragments less the paragraph spacing above and below. `StickyHeadingView`, the text view's topmost subview, redraws them on scroll (the clip view's bounds notification) and after layout (`refreshSoon`), on the window's background color, by calling the layout manager's `drawBackground`/`drawGlyphs` for the heading's glyphs, shifted, and draws its chevron when it shows (on hover, as elsewhere). It ignores clicks; `mouseDown` swallows any click on a stuck heading, except on its chevron, which folds it with `toggleStickyFold` (scrolling to keep it in place). `stickyHeadingsEnabled` follows `Settings.stickyHeadings`. Checks: `StickyHeadingTests`.

### Lists ([features/lists.md](../features/lists.md))

**Design.** Bullets drawn as •; thread lines join an item to its nested lines, with chevrons sitting on them.

**Implementation.** `LineParser` and `NoteStyler`; Return handling in `NoteTextView`. Markers kept beside the text are drawn from `.stLineMarker` on the line's first character, or on an empty line's newline, which can make one run with the next item's: `NoteLayoutManager.lineMarkers` takes each character of a run as its own line. An empty line's marker sits on `NoteStyle.textBaseline` (TextKit's rounded `defaultBaselineOffset`, where typed text goes), not the font's ascender; an empty last line's look is its typing attributes, a numbered one's with its label's room (`numlistParagraphStyle`). In an empty note TextKit draws no glyphs, so `NoteTextView.draw` draws the first line's marker (`drawTrailingMarker`). After a structural edit `flushPendingRestyle` lays out the lines it redraws first, so lines it moved are redrawn where they went. `EmptyLineTests.emptyLinesOfEveryStyleKeepTheirLayout` checks every style, empty mid-note and at the end, keeps its lines and marker once typed into.

### Checklists ([features/checklists.md](../features/checklists.md))

**Design.** Circles for boxes. Click a circle, or ⇧⌘U (Mark as Checked); ⌥-click or ⌥⇧⌘U sets nested items the same way. The pointer stays a hand over a checkbox with ⌥ held.

**Implementation.** `NoteTextView`, `NoteStyler`.

### Checklist widgets ([features/checklist-widget.md](../features/checklist-widget.md))

**Design.** A bordered box in the text, with a ⋯ at its top right. Done has a chevron, its count and a ⋯, shown on hover; ✕ beside each done item. Escape in a list selects the whole widget.

**Implementation.** `ChecklistView`, laid over the widget's character: its list is a `NoteTextView` on the core's list editor, and Done another that can't be edited. What's done in the list goes through the note's core (`inputAtChecklist`), so undo is the note's. `ChecklistMarks.swift` shows an old Done section's marks in a note that can only be read, as their text. Checks: `ChecklistWidgetTests`.

### Numbered lists ([features/numbered-lists.md](../features/numbered-lists.md))

**Design.** ⇧⌘8 for the selected lines. Click a number for a popover with Sequence (Continue, Start Over) and Style, each choice drawn as it will look.

**Implementation.** `NumberedList` (`GobyCore`: formats), the counting in the Rust core (`OpenNote.numbering`, through `NoteTextView.numberedItems`), `NumberedLists.swift`, `NoteTextView+Numlists`, `NumlistOptionsEditor`. Defaults per level from `NumlistFormat.levelDefaults` and the `numlistLevels` setting.

### Quotes ([features/quotes.md](../features/quotes.md))

**Design.** ⌘' (Format ▸ Quote) or the text style button.

**Implementation.** `LineParser` (quote runs), `NoteStyler`, bars drawn by `NoteLayoutManager`.

### Code ([features/code.md](../features/code.md))

**Design.** ⌥⌘C (Format ▸ Code). Code blocks on a rounded panel, line numbers in a gutter.

**Implementation.** `CodeParser` (fences, inline runs), `SyntaxHighlighter` (highlight.js in JavaScriptCore; not used by PDF or HTML export yet). Line numbers and tab stops in `NoteLayoutManager` and `NoteStyler`.

### Indentation ([features/indentation.md](../features/indentation.md))

**Design.** Tab / ⇧Tab, or with the Tab setting changed, ⌥⌘→ / ⌥⌘←. ⌥↑ / ⌥↓ move lines (Edit ▸ Move Line Up/Down).

**Implementation.** `NoteTextView`; `NSString.paragraphs(in:)`.

### Folding ([features/folding.md](../features/folding.md))

**Design.** A chevron in the margin beside a foldable line (⌥-click for everything inside); the ⋯ is clickable.

**Implementation.** `Folding.swift`, with what each fold hides from the Rust core (`hiddenRange(ofParagraph:)`, `foldSections`). Folded text is `.null` glyphs at zero height; the ⋯ room is kerning on the line's last character (`stEllipsisRoom`), and the ⋯ is kept inside its line fragment's right edge. Fold sections are worked out from the whole note on every edit (not cached yet).

### Auto-pairing ([features/auto-pairing.md](../features/auto-pairing.md))

**Design.** Settings ▸ General ▸ "Automatically close quotation marks and brackets", with a checkbox per pair. Pairs curly with Edit ▸ Substitutions ▸ Smart Quotes on.

**Implementation.** The core's (`pairing.rs`), in the note and in tables' cells; `coreSettings` gives it the pairs chosen in Settings (`AutoPair`) and the language's curly quotes.

### Several cursors ([features/multi-cursor.md](../features/multi-cursor.md))

**Design.** ⌘-click adds a cursor, ⌘-drag a selection, ⌘-double/triple-click a word/paragraph. Extra carets are drawn in the text's color and blink with the real one. Escape or a plain click goes back to one.

**Implementation.** What's done at the cursors is the core's (`cursors.rs`; in tables, `input_at_cells`). `NoteTextView+MultiCursor` (`TextCursor`, `allSelectedRanges`) and `TableView+MultiCursor` (`CellCursor`) keep the cursors, move them and draw them. Code can't remove fences at several cursors.

### Copy and paste ([features/copy-and-paste.md](../features/copy-and-paste.md))

**Design.** Edit ▸ Plain Copy (⇧⌘C) and Plain Paste (⇧⌘V); Paste and Match Style as usual.

**Implementation.** In: `NoteDocument.read` takes the clipboard down to text, bold, italic and strikethrough, `insertPasted` makes chips and stamps of what only the app can read (`makeChips`, `makeStamps`), and the core reads the rest as Markdown (`PasteRich`; Goby's own format is `PasteNote`). In tables, `TableView.paste`. Out: `writeSelection`, with `NoteDocument.markdownExport` for other apps (highlights as `==`, and bold and italic only in the RTF beside it). `NoteTextView+Paste` is the `:paste` widget's.

### Break out to a new note ([features/break-out.md](../features/break-out.md))

**Design.** Break Out to New Note: at the top of the right-click menu when there's a selection, and in the File menu. No shortcut. The new note opens in front, beside the one it came from.

**Implementation.** `NoteTextView.breakOutToNewNote` (in `NoteTextView+MultiCursor`): builds the new note with `NoteDocument.content(of:)` from the selections joined by `\n`, then one `performMultiEdit` (kind `.breakOut`) that puts a `goby://note/<id>` chip at the primary cursor and removes the rest; `NoteLinkProvider.makeNote(from:)` (`NotesController.newNote(content:)`) saves and opens it.

### Tags ([features/tags.md](../features/tags.md))

**Design.** The list is a popover under the `#` (`CompletionMenu`), with `Create “name”` on top: ↑/↓, Return or Tab, Escape. Clicking in the note, or in another window or app, puts it away. Click a tag in a note to color it.

**Implementation.** A tag is a `TagAttachment` (`TagChip.swift`) in the editor and a `NoteTag` in `Note.tagObjects` (key `tags`), so what's saved is what's shown: no conversion between saved and shown offsets. `NoteTextView+Tags`: `tagCompletionCandidate` (the core says when there's a `#tag` to complete; the app adds every note's tags), `nextTagCompletion` (typing reopens it; caret moves don't), `insertTag`. `mouseDown` and `NoteWindowController.windowDidResignKey` put the list away. `Note.makeTagsFromText` (core `Tags.swift`) reads a file without `tags` (`TagParser` is only for that now, and All Notes' tag names). `NoteDocument.expandingTags` spells tags out for other apps, Markdown and Plain Copy. HTML export draws a `TagAttachment` as `<span class="tag">`. Sync: `tags` is a placed list, and `NoteSync` writes and reads the `tagsAreObjects` prop. `TagColors` is stored under `TagColors` in user defaults. Renaming and deleting across notes go through `NotesController.editText`.

### Links ([features/links.md](../features/links.md))

**Design.** ⌘K inserts or edits; right-click a chip to edit its title, address or icon (Return keeps, Escape discards). Works in table cells.

Hovering a chip shows its address as a tooltip, in tables' cells too.

**Implementation.** `LinkChip` (drawing, fetching with `LinkPresentation`, icon kept as PNG while unchanged), `LinkChipEditor`. The tooltip is the text view's (or `TableView`'s, or the cell editor's) `toolTip`, set as the hovered chip changes. After a save, only notes with chips linking to the saved note redraw them.

### Links to notes and headings ([features/heading-links.md](../features/heading-links.md))

**Design.** The suggestion panel under the link editor's Link field. Right-click a heading ▸ Copy Link to This Heading; ⋯ ▸ Copy Link to This Note.

**Implementation.** `HeadingLinks`, `LinkSuggestions` (`LinkSuggestionPanel`), `NoteAnchor`. `revealHeading(at:)` unfolds and scrolls.

### Images ([features/images.md](../features/images.md))

**Design.** Paste, or drag from the Finder, a browser or Photos. Drag an edge or corner to set the maximum width; double-click to fill the width. Click selects (Delete removes, ⌘C copies). Right-click: maximum width, fill width, crop, alignment, background, Copy Image, Save Image….

**Implementation.** `NoteImage` (`ImageStore` with an `NSCache` of up to 64 MB of decoded pixels, reading files memory-mapped so their bytes aren't the app's memory; it keeps every image's size and pixel count (`ImageStore.info`) for good, so layout never reads a file again). An `ImageBlock` keeps only that size, never the image: it asks the store for it when it draws it full size, and cropped copies aren't kept (a cropped `CGImage` holds the whole decoded image). Tables make a block each time they lay out an image (`TableImage.block`), so this matters. A still bitmap shown on screen smaller than its pixels is drawn from a copy decoded about that small (`ImageBlock.drawable(in:view:)`, `ImageStore.scaled`, up to 128 MB, sizes in steps of 256 pixels); in a visible window the copy is made in the background and the image shows as a light placeholder until it's ready, while All Notes' previews wait for it. Printing, PDF export, animations and vectors draw the image itself. An image whose file sync hasn't brought yet is a stand-in until `CoreHost.writeImage` posts `.noteImageDidArrive`; open notes then `load()` the blocks waiting for it and lay out tables holding it (`imageArrived`). `NoteTextView+Images`, `NoteTextView+Animation` (`ImageAnimator`: GIF, APNG, WebP frames, cached). SVG and PDF draw through AppKit.

### Image cropping ([features/image-cropping.md](../features/image-cropping.md))

**Design.** Right-click ▸ Crop; Done or Return keeps, Escape cancels; ⇧ keeps the shape, ⌥ the center. ⌘-drag an edge crops in one go; ⌘-double-click or Remove Crop shows it all.

**Implementation.** `ImageCrop` (core crop maths with CoreGraphics; crops already in the unit square load exactly). Unknown keys in a crop are kept (`cropExtras`).

### Date stamps ([features/date-stamps.md](../features/date-stamps.md))

**Design.** Click a stamp for a date picker (with time for `:now`), Now/Today, and a menu at its top to switch kinds; right-click to switch kinds, set it to now, or copy it as text.

**Implementation.** `NoteStamp` (core), `DateStamp`, `StampFormat`, `NoteTextView+Stamps`.

### Tables ([features/tables.md](../features/tables.md))

**Design.** Tab, ⇧Tab, Return; ⌘ and an arrow to the next cell; ⌥Return and ⌥Tab add a row or column; ⌘Return leaves below, ⌘↑ from the top row above, Escape selects the table. ⌃⌥⌘-arrows move rows and columns; ⌃⌘-arrows size them by 10 points. Grab handles stick with frozen rows, below any stuck headings, and below the title bar when auto-hide is off; a bar showing for a moment covers them, as it does stuck headings. Delete empties cells; ⌘⌫ deletes rows, columns or the table.

**Implementation.** `NoteTable` (core `TableContent` and its normalising), `NoteTable.swift` in Kit, `TableView` (2,300 lines) and `TableView+Formatting`, `+Images`, `+MultiCursor`, `+Widgets`; `NoteTextView+Tables` hosts them. What sticks is placed from `visibleTop`: the top of the visible text plus `NoteTextView.stickyInset`, or the bottom of `StickyHeadingView.area` if lower; the heading view tells tables to update when its area changes. Table positioning lays out the whole note, which is one thing blocking non-contiguous layout.

### Table cells ([features/table-cells.md](../features/table-cells.md))

**Design.** Formatting shortcuts as in the note; ⇧Return breaks a line; ⌘-drag an image's edge crops it.

**Implementation.** `TableView+Editor` (what's done in cells, sent to the core; text styles, their markers and clicks), `CellFonts.styled` (a style's faces, color and room for its marker), `TableView+Formatting` (what formatting applies to, and highlights), `TableView+Images`, `TableLinks` (`CellObject<Value: CellPlaced>`; `CellLink` is a typealias), `TableObjects`, `TableView+Widgets`, `TablePaste`.

### Widgets ([features/widgets.md](../features/widgets.md))

**Design.** The `:` list is a completion menu under the caret (↑/↓ and Return, or click). Widgets are chips with an arrow (↕, ↑, ↓); clicking anywhere on one opens its options popover, which has a direction menu. `:hr` is a hairline rule. Unknown widgets: a plain chip "Unknown Widget: <name>", no arrow, no popover.

**Implementation.** `NoteWidget` (core model, `Kind` including `.unknown`, `Direction` with `.both`, `.left`, `.right`), `NoteWidget.swift` in Kit (`WidgetCell` drawing, from the core's display model: `WidgetBlock.display` from `WidgetResults.displays`, or `widget_display` for one not worked out; a debug build asserts it agrees with the typed options), options and direction set through the core's `widget_with_option` and `widget_turned` (`NoteWidget.setting(_:to:)`, `pointing`, `turned` in `WidgetEngine+Core`), `NoteTextView+Widgets` (`refreshWidgets`), `WidgetEngine` (Kit's `WidgetEngine+Core`: what widgets show is worked out by the Rust core, through the editor's `OpenNote` or one made for other text; `GobyCore` keeps the result types, `Numbers.format`, `MathLine` and math's term and name helpers for editing math), `Popovers` (`showInPopover`), `CompletionMenu`. Aliases cleaned up in `Settings`.

### Sum ([features/sum.md](../features/sum.md))

**Design.** A grey chip with the total; numbers highlighted in the accent color while the pointer is on it. Popover: Everything / End of line, direction, ignore checkboxes.

**Implementation.** `WidgetEngine` (sums, `tableHighlights` keyed by `TableSpot`); highlights drawn by `NoteLayoutManager`.

### Count ([features/count.md](../features/count.md))

**Design.** Chip "Count  words  N". Popover: a mode pop-up, the mode's options, the ignore checkboxes; a regex field applying on Return or leaving it, with a link to MDN's cheat sheet.

**Implementation.** `WidgetEngine.count` over `countedLines`; `CountOptions`.

### Math ([features/math.md](../features/math.md))

**Design.** Answers in the accent color; terms faintly outlined. `@` or ⌘. (Format ▸ Insert Math Operation…) for the operation list; with ⌘., typing narrows the list without typing into the note. Variable completion under the caret. Popover: Show fractions, Show as improper fraction, Ignore headings, direction. macOS's Math Results are turned off while the caret is in a math area.

**Implementation.** `MathOperations` (terms clicked, and the list opened with ⌘.); the operations, variables, `:=` boxes, Tab and renaming are the core's (`math.rs`), as is the arithmetic (`WidgetEngine`).

### Paste widget ([features/paste-widget.md](../features/paste-widget.md))

**Design.** Popover: Insert Lines, Overwrite Lines (and in cells, Back and Forth with "Cells in a row" or Reset Position). A menu bar icon while any is watching.

**Implementation.** `ClipboardWatch` (polls the pasteboard; retries images written late, as Chrome writes big PNGs after announcing them), `PasteMenuBar`, `TablePaste` (`pasteStep` carries out the core's `cell_paste_step`). Where a copy goes in the text is the core's `OpenNote.paste_edit`, whose pieces `pasteEdit` (`NoteTextView+Paste`) assembles. The `device`/`user` keys for sync aren't built.

### Table of contents ([features/table-of-contents.md](../features/table-of-contents.md))

**Implementation.** `WidgetCell` draws a multi-row chip sized to the headings (`WidgetBlock.toc`, `tocCurrent`, filled in `refreshWidgets` from the core's `WidgetResults.headings` and each display's `current`, given the text of tags, date stamps and link chips through `HeadingLinks.objectText`; a debug build asserts they match `HeadingLinks.headings`); the current heading's row gets a faint highlight. `:t` offers table first. Laid out again only when a heading's text or level changes.

### Export ([features/export.md](../features/export.md))

**Design.** ⌘E or ⋯ ▸ Export…: a save panel with a Format menu (Markdown, Plain Text, PDF, HTML, Other…) and, for PDF and HTML, Show Stylesheet. ⋯ ▸ Show in Finder shows the note's file.

**Implementation.** `NoteDocument.markdown` (the core's `note_markdown`), `NoteExport`, `NoteHTML` (semantic HTML), `ExportStyles` (the base and default stylesheets; `stylesheetOverride` for checks), `NotePDF` (a `WKWebView` print operation). WebKit ignores `@page { size }`, hence `--paper-size`; headings use a `::after` spacer since `break-after: avoid` is unreliable.

### Sync ([features/sync.md](../features/sync.md))

**Design.** Settings ▸ Sync: address, sign in or invite code (address, username and password are filled in from last time, also after signing out), plain HTTP only to private addresses with a warning, the first-sync question (backup first, or Replace), profile (photo, name, color from eight that read on every note color), this Mac's name, state, storage, Devices…, Change Password…, Sync Now, Sign Out. The indicator: a faint icon at the bottom right of the front note (arrows in a circle, cloud with ✓, cloud with ✕, cloud with pause), a hand pointer over it; click pauses or resumes.

**Implementation.** Sync is the Rust core's (`core/`: the mapping, the engine on protocol 3 over `/api/ws`, `/api/live`, presence, pausing, synced settings, images), as on Android. `GobySync` is the Mac's side: `CoreHost` (images, and sync's state in `Notes/sync/` through the library's storage; the notes themselves are the library's, whose documents sync uses directly), `SyncSession` (the account, the Keychain token, the core's `SyncClient`, the published state the views show) and `ServerAPI` (the core's `Server`, failures in words). Kit: `NoteTextView+Changes` (others' changes found by diffing the text and put in place; undo kept when the change is after everything your own edits reached, else cleared; both marked `shortcut:`), `NoteWindowController+Sync`, `SyncSettingsView`, `SyncedSettings`. The form's address and username are user defaults (`syncFormAddress`, `syncFormUsername`); a password that signed in is a Keychain item of its own per server and username (`SyncSession.savePassword`), read when Connect finds the server, and kept in step by Change Password. The core trusts what the Mac trusts (the Keychain), so a server whose certificate is trusted there works. *Gap (seen once, 2026-12-23): right after the server was replaced by 0.9, Settings ▸ Sync stayed on "Connecting…" while each sync succeeded ("Last synced" kept updating), until Goby was relaunched. Not reproduced.* `swift run GobyChecks server-sync` starts a test server and syncs three Macs through it. Not built: finding servers with Bonjour and trusting a self-signed certificate in the app ([features/sync.md](../features/sync.md)), the shared-with-you notification ([features/sharing.md](../features/sharing.md)), `:paste` device keys ([features/paste-widget.md](../features/paste-widget.md)).

### Sharing ([features/sharing.md](../features/sharing.md))

**Design.** Share… in the ⋯ menu and All Notes' right-click menu opens `SharePanel`. Viewers' notes are read-only in the editor and title.

**Implementation.** `SharePanel`, `ServerAPI` shares; the core never writes a viewer's note. A shared note takes your default color and size only while its personal document is empty.

### Live editing ([features/live-editing.md](../features/live-editing.md))

**Design.** Others' carets and selections in their colors with name flags; badges (`PersonBadge`) in the indicator; click lists who's there with Pause Syncing for This Note.

**Implementation.** `RemoteCursors`, `NoteWindowController+Sync`; presence offsets are UTF-16, in the note's documents as they are now, which a window bound to the library has every key in (`presenceRanges`; an unbound one maps them into its last save with `keptOffset`, as Android does). Saves go up every 100 ms while anyone else is in the note.

## Changes

- 2026-11-19 to 2026-11-28 — Versions 0.2.1 to 0.4: see `apps/macos/CHANGELOG.md`.
- 2026-12-02 — Moved into `apps/macos/`; `SticklerCore` split out of `SticklerKit`; unknown keys and unknown widgets kept.
- 2026-12-03 — 0.5: Stickler Server sync (`SticklerSync`), sharing and live editing.
- 2026-12-04 — Typing fast in long notes (text edits fast path, derived state out of the text storage, `typing-perf`); see [long/2026-12-04-macos-editor-performance.md](../long/2026-12-04-macos-editor-performance.md). Indenting setting, ⇧⏎, pausing a note, Plain Copy and Paste, the title bar's text style and font pickers, code blocks as a text style, quote Return. This spec written in the specs reorganisation; the Mac is no longer the reference for features.
- 2026-12-04 — Headings H4–H6 (⌥⌘4 to ⌥⌘6), on `cross-platform/headings/changes`.
- 2026-12-04 — Sticky headings, with their setting under Settings ▸ General ▸ Behavior. Clicking a stuck heading's text does nothing (its chevron works).
- 2026-12-04 — Reader layout (`macos/reader-layout/changes`): `ReaderTextContainer` and `ReaderContentsView`, Settings ▸ Appearance ▸ Reader Layout.
- 2026-12-04 — Reader layout: the line length on a slider, Show table of contents in Settings and per note in the ⋯ menu, new images no wider than the column, a wider mark on the current heading.
- 2026-12-04 — Memory: the image cache and All Notes' card previews hold at most 64 MB each (they had no limit, so every image All Notes or a note ever drew stayed decoded, about 580 MB with Piper's notes), on `macos/images/bugs`.
- 2026-12-04 — Images shown smaller than their pixels draw from copies decoded at about the size they show, made in the background: scrolling a note with 52 big images went from 385 ms at worst to 31 ms, on `macos/images/bugs`.
- 2026-12-04 — On `macos/various/bugs`: All Notes' date filter removed (`StampFilter` went with it); the About window opens in front of the floating window in use; All Notes' arrow-pointer cursor rects keep 6 points clear of the window's edges, so the window can be resized (a guess at a bug seen on another Mac, not reproduced here); stuck headings and frozen table rows sit below the title bar when auto-hide is off and are covered by it otherwise (Piper confirmed: neither moves when the bar shows for a moment), which replaced tables' held bar cover; frozen rows stick below stuck headings; Settings ▸ Appearance ▸ Appearance is now Theme.
- 2026-12-04 — On `cross-platform/various/changes`: Break Out to New Note; link chip tooltips; All Notes' tag views (`NoteGroup` sections with headings) with tags kept in place, and the grid's gap after starred notes; archived notes open without being unarchived, with the archive box lit.
- 2026-12-05 — On `macos/various/tweaks`: builds are signed with the "Stickler Dev" self-signed certificate when it's in the keychain, so the keychain stops asking for the password after every install.
- 2026-12-05 — On `macos/various/bugs-2`: image blocks keep only their image's size (they held every open note's image files, 176 MB with Piper's notes), tables no longer read their images' files again on every layout, and image files are read memory-mapped; at rest with Piper's notes, 424 MB went to about 110 MB.
- 2026-12-05 — One text style per line: list commands replace heading marks and leave code blocks alone, and lines made into a code block by ⌥⌘C or a typed backtick lose their markers (`cross-platform/formatting/audit`).
- 2026-12-05 — Notes saved as formatVersion 2 (`FormatV2`), converted on reading and writing; checks `lineStylesSurviveEditing` and the `v1-*` and `styles` fixtures (`cross-platform/formatting/changes-2`).
- 2026-12-12 — Tags are objects (`NoteTag`, `tags` in a file), made only from the list, which opens only with whitespace after the caret and offers `Create`. Automatic tag-making from typed and pasted text is gone, and so is the saved/shown offset conversion ([long/2026-12-12-tags-as-objects.md](../long/2026-12-12-tags-as-objects.md)).
- 2026-12-13 — Links the Rust core into `SticklerChecks` (`CoreTests`), through an XCFramework built by `core/scripts/build.sh mac`; the app's build runs it first ([long/2026-12-13-rust-core-spike.md](../long/2026-12-13-rust-core-spike.md)).
- 2026-12-13 — Syncs on the Rust core (`CoreHost`, `SyncSession` on its `SyncClient`), speaking protocol 2; synced settings sync; `NoteSync`, `SyncEngine`, `RepoTransport`, `LiveSocket`, automerge-swift and automerge-repo-swift gone ([long/2026-12-13-sync-on-the-core.md](../long/2026-12-13-sync-on-the-core.md)).
- 2026-12-13 — A fold whose saved cursor points into another text object (an upgraded note's) is dropped instead of aborting the app: Automerge 0.12 panics on one, which the core now catches (it unwinds rather than aborts, at about 1.2 MB more on the Mac). `shortcut:` until Automerge returns an error; the server's WebAssembly build can't catch it, so `stickler-server export` can still fail on such a note.
- 2026-12-13 — 0.6.1: storing and removing sync documents take turns, so compacting one no longer loses it; builds are signed with an Apple Development certificate when there is one ([long/2026-12-13-sync-fixes-after-deploying.md](../long/2026-12-13-sync-fixes-after-deploying.md)).
- 2026-12-13 — Note files are read and written by the Rust core (`NoteStore`); `SticklerCore` depends on `SticklerRust`.
- 2026-12-13 — A note's structure (code blocks, folds, quote runs, numbering) comes from the Rust core's `OpenNote`: the editor mirrors every edit to it (`NoteTextView+Core`), and other text gets one made for it. `QuoteParser`, `FoldParser`'s folds and `NumberedLists.evaluate` are gone.
- 2026-12-14 — 0.7: what widgets show is worked out by the Rust core (rust-core step 6); Swift's widget evaluation is gone, and the checks that tested its internals are the core's tests.
- 2026-12-14 — formatVersion 1 notes (the welcome note, paste fragments, the checks' notes written with markers) are converted by the Rust core (`Note(version1:)` through `readNoteFile`); Swift's conversion is gone, and `Note.version1` is the checks' own.
- 2026-12-14 — Fenced code blocks are the core's everywhere: `CodeParser.fencedBlocks` asks an `OpenNote` made for the text's lines (`coreNote(lines:)`, SticklerCore); the debug check of it against Swift's scan is gone.
- 2026-12-14 — Tables of contents, where `:paste` writes (text and cells), what widget chips show, and setting a widget's options or turning its arrow are the core's (rust-core step 6); `WidgetBlock.value`, `pasteStatus`, `PasteTarget` and `Direction.flipped`/`clockwise`/`vertical` are gone. A debug build asserts the chips' display agrees with the typed options.
- 2026-12-15 — Presence is sent in the saved text (`reportPresence` maps the selection with `keptOffset`), and again after each save and each change received ([long/2026-12-15-live-editing-typing-and-cursors.md](../long/2026-12-15-live-editing-typing-and-cursors.md)).
- 2026-12-16 — `scripts/build.sh release`: Developer ID signing, notarization and stapling, for builds other Macs can open.
- 2026-12-16 — `build.sh release` makes a laid-out disk image instead of a zip.
- 2026-12-16 — The Settings notice about privacy now says notes are encrypted on their way to the server and that whoever runs it can read them, marked Beta (`cross-platform/sync/tweaks-2`).
- 2026-12-16 — A note's text is edited through the core's editor, which keeps undo; changes from another device no longer clear it. Widgets start with `;`, or another character chosen in Settings. A table's empty edges stay while anyone's cursor is in the table.
- 2026-12-16 — Settings ▸ Sync asks for a new password after a sign-in with a temporary one (`SyncSession.replaceTemporaryPassword`, on the server's `password_change_required`); a sign-in that fails after getting its token signs that device out again.
- 2026-12-17 — Tables' cells are edited through the core (`TableView+Editor`), with text styles (headings, checklist items, quotes); pasting reads Markdown through it too. A change to a table's contents no longer lays the note out again; `typing-perf` times a cell.
- 2026-12-17 — The lists under the caret, what's pasted into which cells, and the Markdown export are the core's.
- 2026-12-20 — The edit API (the core's editor, undo, tables' cells, paste, Markdown export) merged into `main` and released in 0.7.3.
- 2026-12-21 — Stickler is now Goby (`app.gobynotes.Goby`, `/Applications/Goby.app`); `LegacyMigration` and the keychain move carry a Mac's data over. See [long/2026-12-21-rename-to-goby.md](../long/2026-12-21-rename-to-goby.md).
- 2026-12-21 — Goby updates itself through Sparkle, from GitHub Releases: a daily check, Goby ▸ Check for Updates…, and `scripts/release-macos.sh` to publish a version (see "Releasing an update").
- 2026-12-21 — Pinned notes float only while Goby is in the background; while it's active nothing floats, so the update window and the share panel no longer open behind notes.
- 2026-12-21 — The beta testers' script that built Goby from `main` is gone: testers install a release's DMG, and Sparkle updates it.
- 2026-12-22 — Notes are the core's library of Automerge documents (`NoteStore` over `NoteLibrary`), migrated once from the note files, which are kept in `Notes/json-backup/`; a window's edits go into its note as they're made. Link chips keep their icon's bytes as they came, so saves no longer change them. See [long/2026-12-22-automerge-library.md](../long/2026-12-22-automerge-library.md).
- 2026-12-22 — A window whose editor is the library's takes changes from elsewhere only by catching up (`NoteWindowController.receive` no longer replaces its text with the note it's given, which could be behind what was typed): typing while signed in to sync no longer loses characters or moves the caret.
- 2026-12-22 — Empty lines: an empty item no longer hides the next item's marker, empty lines' markers sit on TextKit's baseline, an empty last numbered item is numbered, and lines moved by a structural edit are redrawn where they went. The text style badge is placed after the bar lays out its new name.
- 2026-12-22 — Pinned notes always float, and so does every window used since Goby was made active, until it's left: pinned notes no longer flicker on leaving Goby.
- 2026-12-22 — Presence is sent in the documents' text, which has every key: others no longer see the caret jump back and forth while it types. Images whose file arrives after the note show once it does.
- 2026-12-22 — Audit: dead code removed (an unreachable image move among it), Edit ▸ Indent and Outdent enabled while Tab indents.
- 2026-12-22 — The core writes a save that changes only keys beside a note's content without reading its text back, and an editor's edit to documents that moved on in place rather than in a fork: the window's save and typing while a change comes in are quick in long notes (`android/various/improvements`; [long/2026-12-22-android-performance.md](../long/2026-12-22-android-performance.md)). The checks wait for their libraries' writers before removing their folders (`noteStore`, `removeLibrary`).
- 2026-12-23 — Fixes (`cross-platform/rust-core/bugs-2`): a note window's text view gets the note's smart checklists setting before its text, and its editor is opened with it, so opening a note no longer takes its Done sections apart and puts them back (two devices doing that at once doubled the lines); a change from elsewhere going into a window (`NoteTextView.isReceiving`) isn't stamped or saved; others' carets are placed from the line fragment's start, not its used rect's (one indent too far right on list lines); Settings refits a tab once it's done easing, so Connect no longer flips its size.
- 2026-12-23 — Settings ▸ Sync remembers the server address, username and password, the password in the Keychain (`macos/sync/improvements`). Signing out keeps them.
- 2026-12-23 — Syncs over protocol 3 (rust-core step 7.6); an edit the text view makes itself (dictation, corrections) goes into the note as only what changed. See [long/2026-12-23-protocol-3.md](../long/2026-12-23-protocol-3.md).
- 2026-12-23 — A gap noted: Settings ▸ Sync stuck on "Connecting…" once, after the server was replaced by 0.9, while syncs went through.
- 2026-12-25 — Checklist widgets, in place of smart checklists. See [features/checklist-widget.md](../features/checklist-widget.md).
- 2026-12-25 — The smart checklists code is gone. See [features/checklist-widget.md](../features/checklist-widget.md).
- 2026-12-25 — Bugs fixed (a note deleted elsewhere closes its window, late images in All Notes, signing out while connecting), the biggest files split by subject, and `Bugs7Tests`–`Bugs9Tests` named for what they check: `CodeAndTypingTests`, `SeveralCursorsTests`, `EmptyLineTests` (`cross-platform/various/improvements`). See [long/2026-12-25-mac-android-cleanup.md](../long/2026-12-25-mac-android-cleanup.md).
- 2026-12-26 — Quitting waits for the library's writer (`NotesController.finishSaving`): edits still queued there were lost.
