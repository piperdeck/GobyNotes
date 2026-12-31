# Goby for Android

A native Android app. On a phone, notes live in a grid and open full screen, rather than in windows. Notes **behave** exactly as the features describe (they hold the same things, compute the same answers, and round-trip byte for byte), but they **look** like native Android notes, built from Material 3, as if Goby had been designed for Android first. Wherever the Mac follows a macOS convention, Android follows Android's.

Code in `apps/android/`. Build steps and folders in `apps/android/README.md`; user-visible changes in `apps/android/CHANGELOG.md`. What isn't built yet is in each feature's section below ("Not built", "Gaps"); what comes next for Android is in the roadmap (`specs/project.md`) and [old/rust-core.md](../old/rust-core.md).

## Ground rules

1. **Never lose data.** Anything in a note the app doesn't understand or can't show (unknown keys, unknown widget kinds, image formats it can't decode, `frame`, `pinned`, `collapsedToBar`) is kept exactly and written back unchanged. This outranks everything else.
2. **Meaning comes from the specs, look from Android.** What a note means and computes follows `specs/features/` and `format/`. Interaction and appearance (gestures, menus, layout, colors, type, how chips, checkboxes and tables are drawn) follow Material 3 and this spec. Never copy a Mac look just because the Mac has it.

## Technology

- **Kotlin** 2.4, AGP 9.5, Gradle 9.9 (wrapper committed), Kotlin DSL, version catalog `gradle/libs.versions.toml`. Gradle runs on Android Studio's JBR 21 (`scripts/build.sh` sets it).
- minSdk 26; compileSdk and targetSdk 37 (current AndroidX needs it). Compose BOM 2026.09.00 (newer BOMs need compileSdk 37.1).
- **Jetpack Compose with Material 3** for every screen except the note's text.
- **The editor is a custom `EditText`** (`NoteEditText`) in a `ScrollView` (`NoteScroller`), hosted with `AndroidView`: inline objects are spans on U+FFFC, which Compose's text field can't do with IME-correct editing. No WebView editor.
- kotlinx.serialization (`JsonObject` at the edges, so unknown keys survive); coroutines and Flow; DataStore for settings; no Room (notes are files).
- **The core's editor decides what an edit does** (`NoteEditText`; [edit-api.md](../old/edit-api.md), "Android: where it's got to"). The view sends what the person did (`perform`) and makes the changes the core's `NoteEditor` gives back (`apply`, `make`). What the keyboard types goes into the text as Android puts it there, and is then sent as the input it amounts to (`typed`: the characters it actually changed, as `Type`, `Return`, `Backspace` or `Delete`); when the core does just that, the keyboard's text stays, so the word it's composing isn't disturbed, and otherwise its edit is taken back (`takeBack`) and the core's made. Edits the view makes itself (a `:paste` writing, an object changed in place) are recorded (`recordEdit`, `viewEdit`). The core keeps undo. In a debug build `verifyCore` compares the view with the core after every edit (in notes up to 4,000 characters), and the device tests fail on a mismatch. The view's text is the core's plus, at most, the `TRAILER` at its end.
- **The Rust core** (`core/`): Gradle's `buildRustCore` runs `core/scripts/build.sh android` before every build (needs the Rust toolchain and `cargo-ndk`, `core/README.md`), putting arm64-v8a and x86_64 `.so` files and the UniFFI Kotlin bindings in `app/build/rust`. The bindings use JNA (`jna` aar; the jar in unit tests, which load the host library through `jna.library.path`). Not built for 32-bit ABIs yet. The app uses it for the library and its files, sync, editing and undo (`NoteEditor`), the open note's structure (`OpenNote`), widgets, the lists above the keyboard and the Markdown export.
- `applicationId` and namespace `app.gobynotes.android`; debug builds are **Goby Testing**, `app.gobynotes.android.debug`, with a blue icon (`app/src/debug/res/`), so they install next to the Play copy, which Google signs and nothing built here can replace. The two share notes only through sync.

## Structure

- `format/`: the model. `Note` keeps the note's `JsonObject` as the file has it (formatVersion 2: the text holds only what's shown, line styles beside it in `styles`). The Rust core reads and writes its file and normalises its keys (`readNoteFile`, `writeNoteFile`, `normalizeNote`). `Parsers.kt` ports what the Mac's line, code, heading and tag parsers answer about one line, with the same names, reading lines' styles through `LineSource` (`StyledLines`, as the Mac's); code blocks, folds, quote runs and numbering come from the core's `OpenNote` (for other text, one made by `coreNote(s)`). `Markdown.kt` (the export is the core's `noteMarkdown`, given other notes' titles and stamps in the chosen format: `StampFormat.kt`), `Styled.kt` (`Obj`, an object; `Styled`, text with its formatting, objects and each line's style), `Links.kt` (links to notes, and what a link chip shows), `NumberedLists.kt`, `NoteHtml.kt` (rich copy), `Paste.kt`, `Widgets.kt` (widgets' options and line text; what they show is the core's), `Completions.kt` (`Macro`: what's in the list of widgets, for its descriptions and Settings' aliases), `TableModel.kt`, `Changes.kt` (`commonEnds`, `keptOffset`, `shiftedOffset`, `retype`), `NoteDisplay.kt` (a stamp's text, and the title set by hand).
- `editor/`: `NoteEditText` (with `editor`, the core's `NoteEditor`, and `core`, its `OpenNote`, which mirrors the text on screen, kept in step with each edit's changed range), whose parts are extensions of it in files of their own: `EditorDrawing`, `HitTesting`, `EditorClipboard`, `EditorKeys`, `EditorSpans`, `StickyHeadings`, `ImageResizer`, `CoreText` (the text in the core's terms) and `CoreCheck` (debug builds' check of the two); the text (`NoteText`), a note to text and back (`NoteContent`), the data spans (`NoteMarks`: `LineStyleMark` holding a line's `styles` entry, `BoldMark`, `ItalicMark`, `StrikeMark`, `ObjectSpan` holding an object's JSON, `PlaceMark` for anchors and folds), `NoteScroller` (the `ScrollView`), `ObjectRenderer.kt` (`ObjectSpan`; drawing chips, images and tables), `Styler.kt` (what the text looks like, derived from it and the core's answers, in the spans of `DisplaySpans.kt`).
- `sync/`: Android's side of the core's sync: `LibraryHost` (the core's `SyncHost`: images, and sync's state in `Notes/sync/` through `Library.files`), `Sync` (the account, the session's state as flows, presence, pausing, signing in and out, `SyncWorker`), `SyncedSettings` (`AppSettings` as `format/Settings.md`'s keys), `Tls` (hands the core's certificate verifier a context), `TokenStore` (the token, encrypted with a Keystore key).
- `ui/`: Compose screens: `HomeScreen`, `EditorScreen` (with `EditorTopBar`, `EditorToolbar` and `EditorDialogs`), `SyncScreen`, `SharePanel`, `ArchiveScreen`, `SettingsScreen`, `TableEditor`, `ImageSheet`, `StampSheet`, `WidgetOptions`, `Palette`, `Common`.
- `Library.kt` (notes on disk, `<filesDir>/library/Notes`, laid out as on the Mac: the Rust core's `NoteLibrary` keeps them as Automerge documents and gives titles, previews, tags and search by id; `Library.Files` is its `LibraryHost`, each key a file; `Library` keeps the notes in memory too, for the screens, updated by the host's `changed`. Sync's state moved from `library/sync/` to `Notes/sync/` once), `Prefs.kt`, `LinkFetcher.kt`, `MainActivity.kt`.

## Look

- **Colors:** the stored names map to an Android palette of its own (`Palette.kt`): Material tonal note backgrounds with light and dark values, not the Mac's RGB. Highlights stay recognisably yellow, green, blue, pink and purple. *Not done: harmonizing with dynamic color.*
- **Type:** the system sans, serif and monospace faces; the note's `fontSize` is the body size in sp (1 pt = 1 sp; sizes in points are dp at 1 pt = 1 dp). Headings H1–H3 use Material type roles (Headline Small, Title Large, Title Medium); H4–H6 are bold at 1×, 0.9× and 0.85× the body size.
- **Spacing:** 16 dp side margins, Material line heights.
- Material checkboxes (48 dp targets), quote bars in the note's accent, code on a rounded `surfaceContainer` panel, chips as Material 3 chips with Material Symbols, tables as Material data tables (hairlines, tonal frozen header), `expand_more`/`chevron_right` fold icons, bottom sheets for long-press menus, edge-to-edge with predictive back.

## Building and testing

- **The emulator.** Device tests run on the `stickler` emulator (Pixel 8, Android 16, arm64), never on Piper's phone, a Pixel 8 Pro. Start it at the start of Android work: `~/Library/Android/sdk/emulator/emulator -avd stickler -no-window -no-audio -no-snapshot-save &`, then wait until `adb -s emulator-5554 shell getprop sys.boot_completed` prints 1. Shut it down as part of the cleanup when the work is merged: `adb -s emulator-5554 emu kill`. If it's missing, recreate it: `sdkmanager "system-images;android-36;google_apis;arm64-v8a"`, then `avdmanager create avd -n stickler -k "system-images;android-36;google_apis;arm64-v8a" -d pixel_8`.
- `scripts/build.sh` builds, installs and relaunches. The updated build goes on Piper's phone, as before; only the tests run on the emulator. While the emulator runs, two devices are connected, so install on the phone with `ANDROID_SERIAL=<its serial from adb devices> scripts/build.sh`.
- `./gradlew :app:testDebugUnitTest`: every fixture loads, saves back byte for byte and exports the Mac's Markdown; that widgets reach the core (whose own tests are the Mac's widget checks); paste; completions; synced settings; `retype`; and `SyncTest`, two libraries syncing through a real server (`apps/server/scripts/test-server.sh`, which builds it with Rust).
- `CoreTest` calls the Rust core.
- Device tests (`EditorTest`: editing rules, styles, the core agreeing with the Kotlin parsers after every test, scrolling, wrapping, changes from elsewhere; `ChecklistWidgetTest`; `TypingPerf`; `CoreOnDeviceTest`: the core loads, and Android checks a server's certificate): run on the emulator with `ANDROID_SERIAL=emulator-5554 ./gradlew :app:connectedDebugAndroidTest`, which uninstalls the app and its notes there when it finishes. *Gap: on 2026-12-14 this failed twice with the `rustls-platform-verifier` aar missing from `app/build/rust/maven` (likely `buildRustCore` deleting `app/build/rust` while Gradle reads that repository; not confirmed). Running `core/scripts/build.sh android` first, then the tests with `-x buildRustCore`, got it through.* Test notes can be put in the library with `adb run-as`, then removed.
- `ANDROID_SERIAL=emulator-5554 scripts/check-sign-in.sh`: `SignInTest`, signing in and out of a test Goby Server on this computer (needs Node and the server's `npm install`). Other runs skip it.
- **The rename** (2026-12-21): the `applicationId` is `app.gobynotes.android`, so Android treats Goby as a new app next to Stickler (`app.stickler.android`), and nothing carries over on the device. People move by letting Stickler finish syncing, signing in to sync in Goby, then uninstalling Stickler; notes that never synced stay behind. Decided with Piper: two users, both on sync.
- Version: `versionName` from the newest `android/v*` branch HEAD contains. `versionCode` from the same version, each of its up to 3 parts as two digits (0–99, missing parts 00), joined: 0.9.1 is 00 09 01, so 901; 1.0 is 10000. A part above 99 stops the build. Every build of a version has the same code, so re-uploading a fix to Play needs the next third digit.
- **The Play build**: `./gradlew :app:bundleRelease` makes `app/build/outputs/bundle/release/app-release.aab`, signed with the upload key. The key is `~/.android-keys/goby-upload.jks` (back it up), and its path and passwords are `gobyUploadStore`, `gobyUploadStorePassword` and `gobyUploadKeyPassword` in `~/.gradle/gradle.properties`, never the repository. Build it on the release's commit (the `android/vX.Y` branch), so its version is the release's. Piper uploads it to Play's internal testing track by hand; Play App Signing holds the app's real key. Nothing has been uploaded yet (2026-12-25): the Play Console app was made with the package name `com.gobynotes`, which has to be `app.gobynotes.android` before the first upload, since the first upload fixes it for good.

## Features

### Notes ([features/notes.md](../features/notes.md))

**Design.** The editor fills the screen in the note's color. Top app bar: ← (saves), the title (tap to set one), the highlighter, ⋮ (Color, Font, Text size…, Star, Copy link to this note, Export…, Make or Dissolve checklist widget, Archive, Move to trash). A formatting toolbar above the keyboard. Saves 500 ms after the last change, and on leaving or going to the background.

**Implementation.** `EditorScreen`, `Library`. The text is written into the note as it's typed: `NoteEditText.library` opens the library's editor, which catches up with changes from elsewhere (`loadFromElsewhere`) and is let go on leaving (`close`); a pause in typing only sets `modifiedAt`, off the main thread (`Library.touch`, the core's `NoteLibrary.touch`), and the note it gives back is taken in as a change. Explicit saves (the menus, leaving) save the whole note, which the core writes without comparing the text again when only keys beside the content changed. The editor's change and selection counts are read only by what needs them (the toolbar, the lists above the keyboard, the save, presence), so a keystroke doesn't compose the screen again. A new note left blank is deleted on leaving.

### Note states ([features/note-states.md](../features/note-states.md))

**Design.** Archive and Trash are tabs of `ArchiveScreen`, with Restore and Delete permanently; Delete on a card moves it to the trash. *Not built: opening an archived note without unarchiving it, with the archive action shown as on while it's open (the Mac lights its archive box).*

**Implementation.** `Note.kt` (`archived()`, `trashed()`, `restored()`), 30-day purge in `Library`.

### All Notes ([features/all-notes.md](../features/all-notes.md))

**Design.** `HomeScreen`: the app bar has no title: ☰, then the search bar (with `#tag` terms; covers archived notes too), then the tag filter (#, a menu). Below it, a staggered grid of Material cards in their colors (title, start of text, first image): starred notes in their own area above the rest, ended by a full-width break so the rest start below every starred card (no headings), each group newest first. A Medium FAB (+) in the bottom right corner. Long-press selects: the FAB gives way to a floating toolbar at the bottom right (Star, Color, Archive, Delete) with Cancel (✕) as its button; tapping empty space in the grid also stops selecting; a selected card gets a 2 dp border in its own color's opposite tone (the dark value on light notes, the light value on dark ones). Swipe to archive with an Undo snackbar. Opening a note grows its card to fill the screen and closing shrinks it back (220 ms, emphasized easing), the card's contents cross-fading with the open note's rather than scaling; a new note grows out of the + button, and its card stays out of the grid until it's closed. Notes opened from search or a link just appear. No list layout, sorting choices, date filter, tag sorting, renaming or colors yet. *Gap: a card shows only a title set by hand, not a first-line heading as the title.*

*Gap: a card shows only a title set by hand, not a heading on the note's first line as [features/all-notes.md](../features/all-notes.md) says (the core's `NoteSummary.explicitTitle` has it).*

**Implementation.** `HomeScreen`, `ArchiveScreen`, with titles, previews, tags and search from `Library` (the core's; summaries kept for each version of a note, and dropped when what a note's links show changes). Cards' images are decoded off the main thread, kept (32 MB) and uploaded to the GPU before they're shown, so a card scrolling back into view doesn't change height under the finger. The open/close animation is a `SharedTransitionLayout` around an `AnimatedContent` of the screens in `App` (screens otherwise switch at once); `Modifier.noteBounds(id)` in `Common.kt` pairs a grid card (and the FAB, as `new`) with the editor through `sharedBounds`, with `scaleToBounds(ContentScale.None)` so nothing is scaled, and the incoming side fading in twice as fast as the outgoing fades out so the grid doesn't show through. `App`'s `fresh` is the note just made with +.

### Pinning ([features/pinning.md](../features/pinning.md))

**Not built.** Design: pinning gives the note its own bubble and its own window (a separate task in Recents); pins are kept in DataStore, never in the file. Bubbles need a conversation-style notification: a long-lived dynamic shortcut per pinned note, a quiet "Pinned notes" channel allowing bubbles, `BubbleMetadata` opening a note activity with `allowEmbedded`, `resizeableActivity` and `documentLaunchMode="always"`, the notification suppressed. Re-post bubbles at app start and boot; update the shortcut's label as the title changes. Without bubbles (below Android 11, or turned off) the note still opens in its own window. Dismissing a pinned note's bubble unpins it. Ask for notification permission on first pin.

### Collapsed notes ([features/collapsed-notes.md](../features/collapsed-notes.md))

Doesn't apply: notes aren't windows. `collapsedToBar` and `frame` are kept untouched.

### Reader layout ([features/reader-layout.md](../features/reader-layout.md))

Not on Android: it's a desktop feature, since a phone's note is never wider than a line should be. (A tablet in landscape might want it later.)

### Settings ([features/settings.md](../features/settings.md))

**Design.** `SettingsScreen`: New notes (color, font, text size), Editing (close brackets and quotes, check spelling, sticky headings, automatically create checklist widgets), Date stamps, Widgets (aliases). No font families (system faces), appearance (follows the system), note size, indenting or code line numbers.

**Implementation.** `Prefs.kt` on DataStore.

### Editing ([features/editing.md](../features/editing.md))

**Design.** Typed triggers as specified. Hardware keyboard: Ctrl for the Mac's ⌘ (Ctrl+Z / Ctrl+Shift+Z or Ctrl+Y, Ctrl+B, Ctrl+I, Ctrl+Shift+X, Ctrl+Shift+H, Ctrl+Alt+C, Ctrl+\\, Ctrl+K, Ctrl+Alt+0–3, Ctrl+Shift+7 bullets, Ctrl+Shift+L checklist, Ctrl+' quote, Ctrl+] / Ctrl+[ indent), Tab / Shift+Tab, Alt+↑/↓. No text style picker, drag and drop, or line breaks typed with Shift+Enter (U+2028 is read and kept).

**Implementation.** `NoteEditText` on the core's editor (see "Technology"), which keeps undo (not `EditText`'s): a run of typing is one step, ended by a pause of a second (`breakRun`). Hardware Ctrl+Backspace and Ctrl+Delete delete words. Scrolling is the `ScrollView`'s (`NoteScroller`): drags, flings, catching a fling, and the caret followed as it moves; the editor is as tall as its text, so what's on screen is `shownTop` (the `ScrollView`'s scroll). When the view shrinks (the keyboard opening), a caret it covers that was in view is scrolled back, just far enough. Room past the end is the `ScrollView`'s bottom padding. Compose doesn't clip a view, so the `AndroidView` is `clipToBounds`. List lines' `LineMarker` (their margin) is an `UpdateLayout` span, so adding it wraps its lines again.

Typing in long notes: `TypingPerf`, a device test, types into notes of 19,000 and 44,000 characters: 10.5 and 14 ms a keystroke on the emulator (2026-12-22, from 297 and 734 ms). The `Styler` styles only the paragraphs an edit touched and those whose numbered label changed (`Display.whole` spans, which depend on more, for the whole note; every paragraph when code blocks or folds change), changing only the spans that differ (`Display.key`); a debug build checks each restyle of a note up to 4,000 characters against styling it all. The layout isn't told of spans that only moved with an edit (`NoteText`'s stand-in for `DynamicLayout`'s watcher). Images are measured from their files' headers and decoded off the main thread. The debug build checks the view against the core (`verifyCore`, `checkCore`) only in notes up to 4,000 characters.

*Gaps left by the move onto the core's editor (2026-12-20):* no setting for the widget character (it's `;`); tables' empty edges aren't dropped (`prune_table`); cells' text styles can't be chosen on the table screen; `:paste`'s writes are still Kotlin (`pasteEntry`, `Paste.kt`), where the core's `imported` would replace them; the explanation of `:paste` shows only when it's chosen from the list. Not yet tried by hand with Gboard: autocorrection, swiping words, holding Backspace, dictation.

*Chosen without asking (to confirm):* a single character deleted before the caret is Backspace, after it Delete, anything else Backspace over what was deleted; a second's pause ends a run of typing for undo; undo in the table screen is the cell's own, and the note's undo takes the cell's edits back as one step.

### Formatting ([features/formatting.md](../features/formatting.md))

**Design.** Toolbar Bold, Italic; strikethrough by shortcut. Clear formatting by Ctrl+\\.

Bold, Italic and Highlight are disabled in a code block.

**Implementation.** `BoldMark`, `ItalicMark`, `StrikeMark` spans, set from the core's changes. What toggling does is the core's (`ToggleFormat`, `ClearFormatting`, `ToggleCode`, `ToggleList`, `SetHeading`), formatting toggled at a caret included (`typingKinds`). `load` takes formatting off code, as the Mac's styler does; `canFormat` is false when every selected line is in a code block.

### Highlights ([features/highlights.md](../features/highlights.md))

**Design.** Toolbar Highlight; long-press it for the color.

### Headings ([features/headings.md](../features/headings.md))

**Design.** Toolbar Heading cycles H1 to H6, then body (`HeadingParser.MAX_LEVEL`). Sticky headings are drawn on the note's paper color with their Material chevron. A tap on a stuck heading's chevron folds it in place; anywhere else on it, touches go to the text beneath, so a drag from the top still scrolls.

**Implementation.** Sticky headings: `NoteEditText.stickyHeadingsNow()` (the same stack as the Mac's: back from the top line to the enclosing headings, forward through those under the stack, pushed up by their section's last shown line) runs in `onDraw`, which fills each stuck heading's band with `stickyBackground` and draws the `Layout` again clipped to it and shifted; `toggleStuckFold` keeps a folded one in place. `stickyHeadings` follows `AppSettings.stickyHeadings` (DataStore key `stickyHeadings`). Device check: `EditorTest.stickyHeadings`.

### Lists ([features/lists.md](../features/lists.md))

**Design.** Toolbar Bullet. Return on an empty item removes the marker but keeps the tabs.

### Checklists ([features/checklists.md](../features/checklists.md))

**Design.** Toolbar Checklist; tap the Material checkbox.

### Checklist widgets ([features/checklist-widget.md](../features/checklist-widget.md))

**Design.** Edited in the note, not on a screen of its own. Each done item's ✕ and both ⋮ buttons always show, and open sheets. Make and Dissolve Checklist Widget are in the note's ⋮. The nearest box within 24 dp of a finger takes the touch.

**Implementation.** `NotePage` holds the note's `NoteEditText` and a `ChecklistView` for each widget, laid over its character (`ObjectSpan.height`). The list is a nested `NoteEditText` on the core's list editor, and Done another that can't be typed in. Device checks: `ChecklistWidgetTest`. *Not tried by hand: swiping words, holding Backspace, dictation, TalkBack.*

### Numbered lists ([features/numbered-lists.md](../features/numbered-lists.md))

**Design.** Typed labels and `:numlist` start one; numbers drawn by `ObjectRenderer.kt`. Defaults per level from `NumlistFormat.levelDefaults`. *Not built: the sequence and style options, and the per-level setting.*

### Quotes ([features/quotes.md](../features/quotes.md))

**Design.** Toolbar Quote; a rounded leading bar.

### Code ([features/code.md](../features/code.md))

**Design.** Toolbar Code. *Not built: syntax coloring and line numbers.*

### Indentation ([features/indentation.md](../features/indentation.md))

**Design.** Toolbar Outdent and Indent; Tab; Alt+↑/↓ moves lines. *Not built: the Tab-types-a-tab setting.*

### Folding ([features/folding.md](../features/folding.md))

**Design.** Material chevrons in the margin, 48 dp targets. *Not built: the ⋯ caret stop; Collapse all and Expand all.*

**Implementation.** Fold sections from the core's `OpenNote` (`foldSections`, `hiddenRange`); folds are `PlaceMark`s, set from the lines' data in the core's changes; a chevron is `ToggleFold` at its line.

### Auto-pairing ([features/auto-pairing.md](../features/auto-pairing.md))

**Design.** One setting for all pairs (not per pair).

### Several cursors ([features/multi-cursor.md](../features/multi-cursor.md))

**Not built.**

### Copy and paste ([features/copy-and-paste.md](../features/copy-and-paste.md))

**Design.** Copying gives Markdown text and HTML. Pasting Markdown converts as specified. Share to Goby: text, links and images from other apps make a new note. *Not built: Plain Copy and Plain Paste; Markdown in pasted table cells stays text.*

**Implementation.** Pasting is the core's: Goby's own copy as `PasteNote`, other apps' HTML as `PasteRich` (bold, italic and strikethrough read by `fromHtml`), plain text as `Paste`. Copying is still Android's (`NoteHtml.kt`, the fragment in the clip's extras), as the Mac's is, until Copy offers its choice of forms. `Paste.kt` is left for `:paste`'s writes.

### Break out to a new note ([features/break-out.md](../features/break-out.md))

**Not built.** To do: Break Out to New Note in the text selection's action menu (and with several cursors, once those exist).

### Tags ([features/tags.md](../features/tags.md))

**Design.** Material chips; suggestions in a popup above the keyboard from the first `#`. Tags are objects: choosing one from the list, or its `Create` row, makes one, with no space after it. *Not built: tag colors; opening the list only with whitespace after the caret.*

### Links ([features/links.md](../features/links.md))

**Design.** Pasting a URL makes a chip with the favicon as its leading icon. Tap opens the browser; long-press edits. Toolbar Link.

**Implementation.** `LinkFetcher` (title and icon, scaled as on the Mac, stored as PNG).

### Links to notes and headings ([features/heading-links.md](../features/heading-links.md))

**Design.** Copy link to this note in ⋮. Copies `goby://note/<id>`. Chips with `goby://` (or, from before the rename, `stickler://`) addresses are kept and exported. *Not built: suggestions in the link editor, following a link to a heading, Copy Link to This Heading, dead-link display.*

### Images ([features/images.md](../features/images.md))

**Design.** Toolbar Image (photo picker), paste, camera, share-to-Goby. Long-press (`ImageSheet`): Fill width, Alignment, Background, Crop, Remove crop, Share, Save to device, Delete. Drag the corner to set the width. *Gaps: animated images don't play; saving needs Android 10 or later.*

**Implementation.** `ImageDecoder`; SVG through a small pinned library; TIFF and PDF shown as labelled placeholders.

### Image cropping ([features/image-cropping.md](../features/image-cropping.md))

**Design.** A full-screen crop editor with draggable edges and corners. *Gap: the image card preview ignores the crop.*

### Date stamps ([features/date-stamps.md](../features/date-stamps.md))

**Design.** Tap a stamp for Material date and time pickers, with Now and Today (`StampSheet`).

### Tables ([features/tables.md](../features/tables.md))

**Design.** Shown inline by a `ReplacementSpan` at the note's width. Tapping a cell opens the full-screen **table editor** (`TableEditor`), confirmed as fine for now: editable cells, the formatting toolbar, add, delete, move, freeze and size rows and columns, tab-separated paste. A table wider than the note narrows its columns to fit, its cells' text wrapping. *Gaps: a table with too many columns to fit is clipped, not scrolled; frozen rows and columns are tinted but scroll with the rest.*

**Implementation.** The cell being edited has the core's editor for it (`NoteEditText.loadCell`, from `cellEditor`), and every edit to it goes back into the note (`putCell`, the core's `set_cell`), so it has a cell's rules (one line, the note's brackets and triggers) and is the note's to undo and sync as it's typed. Rows, columns, sizes and freezing are `editTable`; images in cells and pasted grids are `TableModel.kt`'s, recorded. The screen finds its table again after each change by a span on its character (`markTable`). `TableModel.kt` reads tables' JSON for drawing; `ObjectRenderer.kt` draws them in the note. *Not built: empty edges dropped (`prune_table`); several cursors.*

### Table cells ([features/table-cells.md](../features/table-cells.md))

**Design.** Formatting, link chips, images and stamps in the table editor. *Gaps: cell formatting isn't drawn in the note view; cells' text styles (headings, checklists, quotes) can't be chosen and aren't drawn outside the cell being edited; `:paste` in cells isn't built.*

### Widgets ([features/widgets.md](../features/widgets.md))

**Design.** Typed `;` (the widget character, specs/features/widgets.md) opens the list above the keyboard; widgets are Material chips; tap for options (`WidgetOptions`). Unknown widgets show as a grey chip.

**Implementation.** What widgets show is worked out by the core (`core/src/widgets.rs`, through `OpenNote.widgets`), which gives each widget's display (`WidgetDisplay`) for `ObjectRenderer.kt` to draw, and sets an option or the direction (`widgetWithOption`) for `WidgetOptions`. The list above the keyboard is the core's (`completion`, `macros`, `variables`, `mathOperations`, and `Complete` to choose a row), drawn by `Suggestions`. *Not built: a setting for the widget character, which is `;`.*

### Sum ([features/sum.md](../features/sum.md))

As specified. *Gap: numbers aren't highlighted.*

### Count ([features/count.md](../features/count.md))

As specified.

### Math ([features/math.md](../features/math.md))

As specified, with `@` operations and variable completion.

### Paste widget ([features/paste-widget.md](../features/paste-widget.md))

Works only while its note is open in the foreground (Android doesn't let apps read the clipboard in the background), and says so. Where each copy goes is the core's `OpenNote.paste_edit`, assembled in `NoteEditText.pasteEntry` (`writeCopied` is the part tests call). *Not built: in table cells (the core's `cell_paste_step` is ready for it).*

### Table of contents ([features/table-of-contents.md](../features/table-of-contents.md))

Shown as a "Contents" chip. *Not built: tapping a heading to go to it.*

### Export ([features/export.md](../features/export.md))

**Design.** Export… saves Markdown or plain text through the system's create-document picker; Share sends it as text; the archive exports several. *Not built: PDF and HTML.*

### Sync ([features/sync.md](../features/sync.md))

**Design.** Settings ▸ Sync, as on the Mac: address, sign in or invite, the first-sync question, profile, this device's name, storage, devices, Change Password, Sync Now, Sign Out. The address, username and password of the last successful sign-in fill the form in the next time, after signing out too. In a note, the toolbar's indicator (or the badges of who else is in it) pauses and resumes.

**Implementation.** Sync is the Rust core's (`core/`), through `LibraryHost` and `Sync`. Android can't hold a connection in the background: it catches up on opening (`onResume`) and with `SyncWorker` (WorkManager) at most every 15 minutes. Changes from elsewhere go into an open note through the core's editor (`loadFromElsewhere`, `receive`), which moves the selection and every undo step through them; text typed while one was on its way is typed again into it first (`retype`), so the keyboard never sees its word taken out and typed again (which made it lose letters or repeat them). `shortcut:` a style changed in that moment isn't carried over. Debug builds log each edit, change from elsewhere and save (`adb logcat -s GobyEdit`). The last sign-in's address and username are in the `sync` preferences; its password is in a second `TokenStore` (`sync-password`), encrypted with the token's Keystore key, and Change Password updates it. Look Up fills the password in, only for the server and username it was saved with (`Sync.savedPassword`). Signing in backs the library up to `Backups/Notes <date>`. The core trusts the device's certificates, user-installed ones included; `Tls` starts at launch. A certificate naming no OCSP responder (Let's Encrypt's) isn't taken as revoked (`shortcut:`, `core/src/android.rs`). Tried on a Pixel 8 Pro on 2026-12-13 ([long/2026-12-13-sync-on-the-core.md](../long/2026-12-13-sync-on-the-core.md)).

### Sharing ([features/sharing.md](../features/sharing.md))

**Design.** Share… in the note's menu (`SharePanel`, a bottom sheet). A note shared with you says "Shared by" on its card; a viewer's note opens read-only.

### Live editing ([features/live-editing.md](../features/live-editing.md))

**Design.** Others' carets and selections in their colors (`RemoteCursor`), and their badges in the toolbar.

**Implementation.** Presence is sent and read as offsets in the note's text, against the note as last saved or received: what's typed here and not yet sent is left out, and others' cursors move with each local edit (`shiftedOffset`) until they send again. Changes from elsewhere go in as the core's changes (`NoteEditText.loadFromElsewhere`), so the keyboard's composing word survives, and undo outlives them. Saves go up every 100 ms while others are in the note.

## Later

A home screen widget (Glance) showing one chosen note, read-only, tapping to open it. TalkBack labels for chips, widgets, checkboxes and cells; performance with 50,000-character notes and 30 images.

## Changes

- 2026-12-02 — Android spec written ([old/android-app.md](../old/android-app.md)): Material-native look, pins as bubbles and per platform, stars synced.
- 2026-12-03 — 0.5: phases 1 and 2 (the grid, editor, archive, full editing). The sync mapping (`NoteSync.kt`), checked against the Mac's documents and on a device.
- 2026-12-04 — This spec written in the specs reorganisation, from the old spec and the code.
- 2026-12-04 — Headings H4–H6, on `cross-platform/headings/changes`. Heading now cycles through six levels; if that proves too many taps, keeping the cycle to H1–H3 was the alternative.
- 2026-12-04 — Sticky headings, with a switch under Settings ▸ Editing (Android has no General section).
- 2026-12-04 — Reader layout noted as desktop-only.
- 2026-12-04 — The home grid's "Starred" and "Others" headings were removed, leaving a gap, on `cross-platform/various/changes`. Break out to a new note and opening archived notes in the archive noted as not built.
- 2026-12-05 — All Notes redesigned and note open/close animations, on `android/all-notes/changes`: search in the app bar, tag filter beside it, a larger + in the corner, the starred area, Cancel and tap-to-stop for selecting, a selection border in the note's color. Chosen without asking: the tag filter is hidden while selecting; the Medium FAB size (80 dp; Large is 96); the selection border uses the note color's opposite tone.
- 2026-12-05 — Formatting kept out of code (never saved there, commands disabled in code blocks, inline code taken off by turning formatting on), and text style commands leave code blocks alone (`cross-platform/formatting/audit`).
- 2026-12-05 — Notes saved as formatVersion 2 (`FormatV2`, a port of the Mac's), converted on load and save; device check `EditorTest.lineStylesSurviveEditing` (`cross-platform/formatting/changes-2`).
- 2026-12-12 — Reads and writes tags as objects in files (`FormatV2`) and reads them from the Mac's sync documents; in memory and in the editor they're still `#name` text.
- 2026-12-13 — Builds the Rust core and its Kotlin bindings before every build; unit test `CoreTest` ([long/2026-12-13-rust-core-spike.md](../long/2026-12-13-rust-core-spike.md)).
- 2026-12-13 — Syncs on the Rust core: Settings ▸ Sync, background catch-up, changes from elsewhere in the open note, presence and cursors, pausing, Share…, read-only for viewers, synced settings; automerge-java gone; 64-bit only ([long/2026-12-13-sync-on-the-core.md](../long/2026-12-13-sync-on-the-core.md)).
- 2026-12-13 — A fold whose saved cursor points into another text object (an upgraded note's) is dropped instead of aborting the app: Automerge 0.12 panics on one, which the core now catches (it unwinds rather than aborts, at about 1.2 MB more on the Mac). `shortcut:` until Automerge returns an error; the server's WebAssembly build can't catch it, so `stickler-server export` can still fail on such a note.
- 2026-12-13 — 0.6.1: signing in over HTTPS works, Let's Encrypt certificates are trusted, and storing and removing sync documents take turns ([long/2026-12-13-sync-fixes-after-deploying.md](../long/2026-12-13-sync-fixes-after-deploying.md)).
- 2026-12-13 — Fold chevrons and others' cursors clipped to the editor (Compose doesn't clip its view, so they drew over the app bar), stuck headings no longer draw the line below them, presence in formatVersion 2 offsets, and changes from elsewhere put in as edits (`android/various/bugs`). The note is styled again whenever its colors change (`renderer.colors`), since the styler puts them into its spans and a note opening was styled before they were known.
- 2026-12-13 — Note files are read and written by the Rust core; `AppleJson` and the Kotlin normalising are gone.
- 2026-12-13 — The Rust core's library holds the notes and gives titles, previews, tags and search; links to notes with no title of their own show the note's title, as on the Mac (they read "Missing Note").
- 2026-12-13 — The Android initiative moved to `old/` (`old/android-app-initiative.md`): its phases are done or tracked here. The All Notes title gap recorded under All Notes.
- 2026-12-14 — Rust-core step 5's stages 1–3 and step 6 merged (Android 0.7): notes are formatVersion 2 in memory with line styles beside the text (`LineStyleMark`), the open note is mirrored in the core (`OpenNote`), whose code blocks, folds, quotes, numbering and widgets the editor uses (`FormatV2`, `FileOffsets`, `Folding.kt` and the Kotlin widget engine are gone), tags are objects, and typed first labels start numbered lists. See [old/rust-core.md](../old/rust-core.md).
- 2026-12-14 — Android 0.7.1 (`android/various/bugs-2`): smart checklists built; scrolling is a `ScrollView`'s (`NoteScroller`) rather than the editor's own; the caret is brought above the keyboard only when it covers it; changes from elsewhere merge in what was typed meanwhile before the diff; wide tables narrow to fit; list margins re-wrap their lines (`UpdateLayout`), which had let indented items run past the right edge after an edit.
- 2026-12-14 — Tables, links, stamps, tags and checklist marks are normalised by the core as notes are read (rust-core step 4).
- 2026-12-14 — Fenced code blocks are the core's everywhere (`CodeParser.fencedBlocks` asks an `OpenNote` made for the text); the editor's debug check compares only the mirror's text now.
- 2026-12-14 — Device tests run on the `stickler` emulator instead of Piper's Pixel (`android/various/tweaks`).
- 2026-12-14 — Where `:paste` writes is the core's (`OpenNote.paste_edit`, with `EditorTest.pasteWidgetOverwritesUntilEndThenInserts`), and the options sheet sets the direction through the core; `core/scripts/build.sh android` keeps its Maven repository in place, which had failed builds at random (rust-core step 6).
- 2026-12-15 — The core no longer writes back a change from elsewhere that arrived while it was being read (it doubled the other device's typing), and places others' cursors by the version they're measured in ([long/2026-12-15-live-editing-typing-and-cursors.md](../long/2026-12-15-live-editing-typing-and-cursors.md)).
- 2026-12-16 — The Settings notice about privacy now says notes are encrypted on their way to the server and that whoever runs it can read them, marked Beta (`cross-platform/sync/tweaks-2`).
- 2026-12-16 — Settings ▸ Sync asks for a new password after a sign-in with a temporary one (`Sync.replaceTemporaryPassword`, on the server's `password_change_required`); a sign-in that fails after getting its token signs that device out again.
- 2026-12-20 — The editing rules, undo, paste, the lists above the keyboard, the Markdown export and tables' cells are the core's edit API (`cross-platform/rust-core/changes-6`, unmerged; [old/edit-api.md](../old/edit-api.md), "Android: where it's got to"). `;` starts widgets, `[x]` typed doesn't check an item, a Done section starts collapsed, undo outlives changes from elsewhere, and a cell keeps to one line. `SmartChecklists.kt` and the Kotlin completions are gone.
- 2026-12-20 — The edit API merged into `main` and released in 0.7.4; what it left open is under "Editing".
- 2026-12-21 — Stickler is now Goby (`app.gobynotes.android`), a new app on the phone: people move through sync. See [long/2026-12-21-rename-to-goby.md](../long/2026-12-21-rename-to-goby.md).
- 2026-12-22 — Notes are the core's library of Automerge documents, migrated once from the note files, which are kept in `Notes/json-backup/`; the note screen's edits go into the note as they're made. See [long/2026-12-22-automerge-library.md](../long/2026-12-22-automerge-library.md).
- 2026-12-22 — Performance and an audit (`android/various/improvements`): typing in long notes ~16× quicker, a typing pause's save ~10× (the core's save of keys beside the content), opening quicker, All Notes' cards cached, and dead code out. See [long/2026-12-22-android-performance.md](../long/2026-12-22-android-performance.md).
- 2026-12-23 — Settings ▸ Sync remembers the last sign-in's address, username and password, the password encrypted with the Keystore key (`android/sync/changes`).
- 2026-12-23 — The note screen gives its editor the note's smart checklists setting before opening it (as the Mac does since `cross-platform/rust-core/bugs-2`): opened with them off and then turned on, it took the Done sections apart and put them back, writing both (`android/smart-checklists/bugs`).
- 2026-12-25 — Checklist widgets, in place of smart checklists. See [features/checklist-widget.md](../features/checklist-widget.md).
- 2026-12-25 — The smart checklists code is gone. See [features/checklist-widget.md](../features/checklist-widget.md).
- 2026-12-25 — Keys a keyboard app sends (Return, Backspace) are done at once, like the text it commits (`NoteEditText.onCreateInputConnection`): Android queues them, so with the app busy a letter typed right after Return went in before it, anywhere in a note. `ChecklistWidgetTest.inAWindow`, which failed now and then from this, also waits for the keyboard to show, since keys sent before it has connected can be lost (`cross-platform/various/bugs`).
- 2026-12-25 — Release builds signed with the upload key for Play; `versionCode` from the version, two digits a part; debug builds are Goby Testing, beside the Play copy (`android/ota-updates/changes`).
- 2026-12-25 — Bugs fixed (late images, photos on their side, image names, signing in and out while connecting, undo in All Notes), repeated code merged, and the big files split by subject, with tests for sign-in, links, shortcuts and image resizing (`cross-platform/various/improvements`). See [long/2026-12-25-mac-android-cleanup.md](../long/2026-12-25-mac-android-cleanup.md).
- 2026-12-30 — `Sync.signIn` waits for the last sign-out (`signingOut`), which goes on after `signOut` returns and clears the sync files (`android/sync/bugs-2`).
