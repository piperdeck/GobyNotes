> **Old spec (moved here 2026-12-04).** Superseded by [apps/android.md](../apps/android.md), and by an initiative since finished ([android-app-initiative.md](android-app-initiative.md)). Its sync section describes folder sync, which is on pause.

#spec #stickler #android

Stickler for Android is a native Android version of Stickler. It reads and writes the same note files as the Mac app, so the two can share a library through Stickler Sync. It isn't a port of the Mac's window-based design: on a phone, notes live in a grid and open full screen. The notes themselves (their text, formatting, widgets, tables, images, links, tags and stamps) must *behave* the same: they hold the same things, compute the same answers and survive a round trip between platforms byte for byte wherever neither side changed them. But they don't *look* like the Mac's notes. On Android a note should look like a native Android note, built from Material 3 parts, as if Stickler had been designed for Android first (see "Look"). Wherever the Mac follows a macOS design convention, Android follows the Android one instead, as long as the functionality stays the same.

This spec is written for the Claude Code instance that will build the app. Read it all before starting, then read the referenced Mac sources as you get to each feature. They're the source of truth for behaviour.

# Ground rules

1. **Never lose data.** Anything in a note file that the Android app doesn't understand or can't show (unknown keys, unknown widget kinds, an image format it can't decode, a highlight color it doesn't know) is kept exactly as it is and written back unchanged. See "Unknown data" below. This rule outranks every other one.
2. **The Mac app is the reference.** When this spec and the Mac's behaviour disagree about what a note *means*, the Mac wins. Tell the user about the disagreement rather than guessing. When they disagree about *interaction or appearance* (gestures, menus, layout, colors, type, how chips, checkboxes and tables are drawn), follow this spec: Android conventions win. Never copy a Mac look just because the Mac has it.
3. **Work on a branch.** Follow the repo's CLAUDE.md: work on `feature/android` (or a `feature/android-<part>` branch per phase), commit often, and mark the commit that's ready for review with 🛎️ as CLAUDE.md describes.
4. **Build and install before finishing.** The CLAUDE.md rule to build and reinstall applies here too (see "Build, install and run"). Install on the connected device, or on a running emulator if there's no device. If the app is running, stop it, install, and relaunch it.
5. **Don't change the Mac app** as part of this work, except where a phase below says so explicitly. File any Mac changes you think are needed as notes in your final report.

# Where it lives

The app goes in `apps/android/` (see the Monorepo spec). If the monorepo reorganisation hasn't happened yet, create `apps/android/` anyway. It doesn't need the Mac sources to have moved. Shared format documentation and test fixtures go in `format/` at the repo root, as the Monorepo spec describes. Create that folder if it isn't there.

# Technology

- **Kotlin**, using the latest stable Kotlin and Android Gradle Plugin versions. Use the Gradle wrapper (`./gradlew`) committed in `apps/android/`, Kotlin DSL build scripts, and a version catalog (`gradle/libs.versions.toml`).
- **minSdk 26** (Android 8.0). Set targetSdk and compileSdk to the newest stable API level installed in the local SDK (`~/Library/Android/sdk`).
- **Jetpack Compose with Material 3** for every screen *except the note editor's text surface*.
- **The editor is a custom `EditText` subclass** (`NoteEditText`), hosted in Compose with `AndroidView`. The Mac stores each inline object (link chip, image, widget, table, stamp, tag) as a U+FFFC character with an object beside it, which is exactly how Android spans work (`ReplacementSpan`, `ImageSpan`). Compose's text field can't yet do inline replacement objects, IME-correct editing and per-range styling together. Don't use a WebView editor.
- **kotlinx.serialization** for JSON, using `JsonObject` at the edges so unknown keys survive (see "Unknown data").
- **Coroutines and Flow** for all I/O. **WorkManager** for background sync. **DataStore** (Preferences) for settings.
- **No other big frameworks** (no Room: notes are files, as on the Mac). Keep dependencies few, and pin their versions.
- `applicationId` / namespace: `app.stickler.android`. App name: "Stickler".

# The note format

Notes are stored exactly as the Mac stores them. The Mac's sources are the reference: `Sources/SticklerKit/Note.swift`, `NoteImage.swift`, `LinkChip.swift`, `NoteWidget.swift`, `DateStamp.swift`, `NoteTable.swift`, `TableLinks.swift`, `LineParser.swift`, `CodeParser.swift` and `Folding.swift`. Write what you learn as `format/NoteFormat.md`, the platform-neutral description that every Stickler implementation follows. Below is a summary to start from. Check every detail against the Swift.

## Files

```
<library>/Notes/<UUID>.json      one note per file, UUID in upper case
<library>/Notes/Images/<name>    image files, shared between notes
```

On Android, `<library>` is `context.filesDir/library`. Image file names are the first 32 hex digits of the SHA-256 of the file's bytes, then `.` and the format's usual extension (`png`, `jpeg`, `gif`, `heic`, `webp`, `tiff`, `pdf`, `svg`). Android must name images the same way, so the same image pasted on two devices is one file. Write every file atomically: write a temporary file in the same folder, then rename it.

The Mac writes pretty-printed JSON with sorted keys. Android should do the same, so that diffs are small and files that haven't changed don't look changed.

## Note keys

| Key | Type | Notes |
| --- | --- | --- |
| `id` | string | UUID, upper case |
| `text` | string | The single source of truth for structure (see below) |
| `bold`, `italic` | `[[location, length], …]` | UTF-16 ranges into `text`. Always written, even when empty |
| `highlights` | `[[location, length, "color"], …]` | Colors: `yellow green blue pink purple`. Written only when not empty. An unknown color displays as yellow but is written back as it was |
| `links` | `[{location, url, title, icon?}]` | `icon` is base64 PNG data |
| `images` | `[{location, file, maxWidth?, alignment, background?, crop?}]` | `alignment`: `left center right`. `background`: `white light gray dark black`. `crop`: `{x, y, width, height}` as fractions of the image, origin at the **top left** |
| `widgets` | `[{location, kind, direction, color?, count?, math?, paste?}]` | `kind`: `sum wc math end hr paste`. `direction`: `down up`. `count`: `{characters, whitespace, widgets}`. `math`: `{fractions}`. `paste`: `{overwrite}` |
| `tables` | `[{location, cells, formatting?, images?, links?, columnWidths?, rowHeights?, frozenRows?, frozenColumns?}]` | See "Tables" |
| `stamps` | `[{location, kind, date}]` | `kind`: `now today` |
| `collapsed` | `[offset, …]` | UTF-16 start offsets of folded paragraphs |
| `fontSize` | number | Points. The default is 14 |
| `frame` | `[[x, y], [width, height]]` | The Mac's window frame. **Android never changes it but always keeps it** |
| `pinned` | bool | The Mac's pin (a floating window). **Android never reads or changes it but always keeps it**: Android's pins are its own (see "Pinned notes and bubbles") |
| `starred` | bool | Shared by every platform and synced. Written only when `true`. Only open notes are starred: archiving a note unstars it, as on the Mac |
| `collapsedToBar` | bool | Mac only. Keep it |
| `color` | string | `yellow coral peach mint sage fog storm dusk blossom clay chalk` |
| `font` | string | `sans serif mono` |
| `customTitle` | string | Written only when not empty |
| `createdAt`, `modifiedAt`, `archivedAt?` | string | ISO 8601 in UTC with no fractional seconds: `2026-11-22T16:49:16Z` |
| `floating` | bool | Old name for `pinned`. Mac only, like `pinned`: keep it |

Every `location` is a UTF-16 offset of a U+FFFC character in `text` (or in a table cell's text). Kotlin `String`s are UTF-16, so offsets map directly: never convert to code points. When loading, drop any attachment whose `location` doesn't land on a U+FFFC (as the Mac does) *in what's displayed only*. Keep it in the stored data until the note is edited.

## Text structure

`text` is plain text, with paragraphs separated by `\n`. Each paragraph can start with:

1. Any number of tabs: the indent level.
2. Then optionally one marker: `• ` (bullet), `[ ] ` (unchecked), `[x] ` (checked) or `> ` (quote).
3. A paragraph with no list marker can then have `# `, `## ` or `### `: a heading. List items are never headings.

Also:
- A paragraph that is exactly ```` ``` ```` (after its indent) opens or closes a fenced code block. Inside one, nothing is parsed.
- Inline code is a run of backticks closed by the next run of exactly the same length. A run with no partner is literal.
- Tags are `#word` in the text, with no space. Read `Tags.swift` for exactly which characters count.
- Quotes nest by indentation: a quote line indented deeper than the shallowest line of its run is quoted inside it.

Port `LineParser`, `CodeParser`, `QuoteParser`, `HeadingParser`, `Folding` and `Tags` faithfully, with the same names where Kotlin allows, so the two can be compared side by side.

## Tables

A table's `cells` is a rectangular `[[String]]`. Each cell's text can hold U+FFFC chips. `formatting` (written only when some cell has formatting) is a grid of `{"<kind>": [[location, length], …]}` objects, where the kinds include `bold`, `italic` and `highlight-<color>`. **Keep kinds you don't know.** `images` and `links` are flat lists of `{row, column, …}` objects (for an image: `file`, `background?`, `crop?`; for a link, the `NoteLink` keys). `columnWidths` and `rowHeights` are arrays of points or `null`. Read `NoteTable.swift` and `TableLinks.swift` for how these are normalised.

## Unknown data

Decode each note file into a Kotlin model **plus** the original `JsonObject`. When saving, start from the original object, overwrite only the keys the model owns, and leave every other key exactly as it was. Apply the same rule to nested objects that might grow keys: widgets, images, links, tables and table images. Widgets of an unknown `kind` show as a grey "unsupported widget" chip and are kept as they are. A U+FFFC with no attachment shows as a small placeholder box.

## Golden fixtures

Create `format/fixtures/notes/` with hand-written synthetic note files that cover every key above, including edge cases: emoji (surrogate pairs) before ranges, nested quotes, tables with images and links, unknown keys, unknown widget kinds, an unknown highlight color, and the `floating` legacy key. Each fixture is a `.json`, with `.expected.md` (its Markdown export, generated by the Mac's `NoteDocument.markdown`) beside it where that applies. **Don't copy the user's real notes into fixtures.** Android's tests must show that every fixture loads, saves back byte-identical when nothing changed, and exports the same Markdown. Add a small `SticklerChecks` test on the Mac that does the same with the same fixtures. This is the one Mac change this spec allows.

# What the app does

## Screens

**All Notes (home).** A staggered grid of the open (not archived) notes, each a Material card in its note color showing its title and the start of its text, with its first image if it has one. Starred notes come first, then the rest; each group most recently modified first, as in the Mac's All Notes. Starred cards show a filled star, and pinned notes (see "Pinned notes and bubbles") show a small pin icon. A floating action button makes a new note in the default color, which opens straight away in the editor. Long-press a card for: Star/Unstar, Pin/Unpin, Color, Archive, Delete. Swipe a card away to archive it, with an Undo snackbar. The top bar has search (as the archive's search works, including `#tag` terms), a tag filter, Archive and Settings.

**Editor.** The note fills the screen in its color, in the note's font and size. The top app bar shows ← (back, which saves), the title (tap to set a custom title), the highlighter, and ⋮ (Color, Font, Text size, Star, Pin, Collapse all and Expand all, Export as Markdown, Share, Archive, Delete). A formatting toolbar sits above the keyboard: Bold, Italic, Highlight (long-press for its color), Code, Heading (cycles H1, H2, H3, body), Bullet, Checklist, Quote, Outdent, Indent, Link, Image, and `:` (the widget list). Notes save themselves, debounced (about 500 ms after the last change), and on leaving the screen or going to the background. There's no save button.

**Archive.** Closed notes, newest first, with search and the tag filter. Tap to read one, and Restore to put it back among the open notes. Delete permanently, with a confirmation, from a long-press or the reader's menu. Multi-select to export or delete several.

**Settings.** Sections: Sync (see below); New notes (default color, font, text size); Editing (auto-pairing of brackets and quotes, spell checking); Date stamps (format, including custom formats, as on the Mac); Widgets (aliases, as on the Mac's Widgets tab). Read `Settings.swift` and `SettingsWindow.swift` for the options and their defaults. Font family choices aren't offered: Android uses its system sans, serif and monospace faces.

## Editing behaviour

Port these from the Mac, keeping the same typed triggers. The README's "Using it" table is the user-facing list, and the Mac sources are the reference. Where the Mac uses ⌘, Android uses the toolbar, and **Ctrl** with a hardware keyboard: Ctrl+B, Ctrl+I, Ctrl+Shift+H, Ctrl+K, Ctrl+Alt+1/2/3/0, Ctrl+Alt+C, Ctrl+', Ctrl+Z / Ctrl+Shift+Z, Tab / Shift+Tab.

- **Markdown-style triggers at the start of a line:** `* ` and `- ` make a bullet; `-[` and `- [` make a checklist item; `# `, `## ` and `### ` make headings; `> ` makes a quote; ```` ``` ```` and Enter makes a code block; `---` and Enter makes a rule; `:` on an empty line opens the widget list.
- **Return** continues a list or quote. Return on an empty item ends it.
- **Tab / Shift+Tab** (and the toolbar's indent buttons) indent and outdent, bringing nested lines along. Moving lines (hardware Alt+↑/↓, or the toolbar menu) hops over a neighbour's nested lines.
- **Checklists:** tapping the box toggles it.
- **Bold, italic and highlight** carry on as you type after formatted text, as on the Mac. A new line starts without them.
- **Inline code** with backticks, and wrapping a selection when you type a bracket, quote or backtick.
- **Tags:** a tag becomes a chip once it's finished. The tags used in any note are suggested from the moment you type `#`, in a popup above the keyboard.
- **Link chips:** pasting a URL makes a chip. Fetch the page's title (`og:title`, else `<title>`) and icon (`apple-touch-icon`, else `icon` links, else `/favicon.ico`), scale the icon to the size the Mac uses, and store it as PNG. Tap to open in the browser. Long-press to edit the title or address.
- **Images:** paste, the system photo picker, the camera, or sharing an image to Stickler. Show PNG, JPEG, GIF (animated), WebP (animated) and HEIC with `ImageDecoder`, and SVG with a small, pinned SVG library. Show TIFF and PDF images as a placeholder labelled with the type, keep the file, and keep its settings. Respect `maxWidth`, `alignment`, `background` and `crop` when drawing. Long-press an image for: Fill width, Alignment, Background, Crop (a full-screen crop editor with draggable edges and corners), Remove crop, Share, Save to device, Delete. Drag its corner to set `maxWidth`, in points. Convert between points and Android dp at 1 pt = 1 dp (and the note's `fontSize` to sp at 1 pt = 1 sp, so it scales with the system font size).
- **Widgets:** `:sum`, `:wc`, `:math` (including the `@` operation picker and fractions), `:end` and `:hr` behave and compute exactly as on the Mac. Port `WidgetEngine.swift` and `MathOperations.swift` line by line, and port the matching `SticklerChecks` tests (`WidgetTests`, `MathHelperTests`) as JVM unit tests with the same inputs and expected outputs. `:paste` works only while its note is open in the foreground, because Android doesn't let apps read the clipboard from the background. Say so in its popup the first time it's added.
- **Date stamps:** `:now` and `:today` anywhere a word can start. Tapping a stamp opens Material date and time pickers, with Now and Today buttons.
- **Tables:** shown inline, drawn by a `ReplacementSpan` that renders the table at the note's width, with horizontal scrolling for wide tables, and frozen rows and columns honoured. Tapping a cell opens the **table editor**: a full-screen grid where each cell is editable, with the same formatting toolbar; buttons to add or delete rows and columns, move them, freeze them, and size them; paste of tab-separated text filling cells from the current one; and images in cells. The user has confirmed the full-screen editor is fine for now; don't build in-place cell editing.
- **Folding:** a chevron in the left margin of any paragraph that has nested lines folds them, stored in `collapsed`.
- **Undo and redo**, including for attachments and formatting. Use a custom undo stack over note snapshots, not `EditText`'s default.
- **Export:** "Export as Markdown" saves the same Markdown the Mac writes (port `NoteDocument.markdown`), through the system "create document" picker. "Share" sends it as text.
- **Copy and paste:** copying gives other apps plain text with Markdown (`**bold**`, `==highlight==`, `[title](url)`, tables as Markdown tables) and HTML. Pasting Markdown converts it as the Mac's `NoteTextView+Paste.swift` does.
- **Share to Stickler:** text, URLs and images shared from other apps make a new note, or go into the open note if the user picks it from a chooser.

## Look

Notes look like native Android notes, not like the Mac's. Design every part of a note from Material 3 and Android's own conventions, and treat the Mac's drawing code as a description of *what* a thing shows, never of *how* it should look. The functionality (what's shown, what can be tapped, what it does) stays the same.

- **Colors.** The stored names don't change (`color`, highlight colors, widget colors), but each one maps to an Android palette of its own: Material tonal colors for note backgrounds, in the spirit of the note colors in Android's own notes apps, with separate light and dark values that follow the system's dark mode setting. Harmonize them with the dynamic (Material You) color scheme where Android offers it. Don't copy the Mac's RGB values. Highlights stay recognizably yellow, green, blue, pink and purple, and readable in both modes.
- **Type.** The system sans, serif and monospace faces, with the note's `fontSize` as the body size. Headings use Material 3's type roles (for example Headline Small, Title Large and Title Medium for H1–H3), scaled from the body size, rather than the Mac's sizes.
- **Spacing.** Material's spacing: 16 dp side margins in the editor, and line height and paragraph spacing from the Material type scale. Don't port the Mac's margins.
- **Checklists** use Material checkboxes (with a 48 dp touch target), and checked items use Material's disabled-text treatment rather than the Mac's.
- **Bullets, quotes and code** follow Material: a quote has a rounded leading bar in the note's accent color; a code block sits on a rounded `surfaceContainer`-style panel; inline code gets the same tint with small rounded corners.
- **Chips** (tags, link chips, date stamps, widgets) are drawn as Material 3 chips: rounded, with Material's outline or tonal fill, Material Symbols icons where the Mac uses SF Symbols, and the link's favicon as the leading icon of a link chip. A widget's answer is emphasized with Material type, not with the Mac's chip styling.
- **Tables** look like a Material data table: hairline dividers, a tonal header row where rows are frozen, and no Mac-style grid borders.
- **Folding** uses Material's expand/collapse icons (`expand_more` / `chevron_right`), with a 48 dp touch target.
- **Rules, images and the rest** follow the same idea: if Android has a standard look for it, use that.
- **The app around the note** is plain Material 3 (top app bars, bottom sheets for long-press menus, Material pickers and dialogs, snackbars, edge-to-edge with predictive back), tinted from the note's color in the editor.

The Markdown, HTML and copied text that Stickler *exports* still match the Mac exactly, since those are data.

## Pinned notes and bubbles

On the Mac, `pinned` keeps a note's window floating above other apps. On Android, it means the note has **its own bubble**, using Android's bubbles.

Pins belong to the platform. A note pinned on Android isn't pinned on the Mac, and a note pinned on the Mac isn't pinned on Android. Android keeps its pins locally (a set of note IDs in DataStore), never in the note file, so pinning doesn't change the note or mark it as modified, and never syncs. Starring is the opposite: it's part of the note and syncs everywhere.

- **Unpinned (the normal case).** If the user sends Stickler itself to a bubble (where their version of Android lets them bubble any app), the bubble shows All Notes, and opening a note replaces All Notes in that bubble, just as it does in the full app. Nothing special is needed for this beyond letting the main activity be resized and embedded.
- **Pinned.** The note gets its own window and its own bubble. Pinning (from the editor's ⋮ menu or a card's long-press menu) posts a bubble for that note, and the bubble opens straight into that note's editor; Back there doesn't lead to All Notes. Opening a pinned note from All Notes opens it in its own window, as a separate task in Recents, rather than replacing All Notes. Opening the same note again reuses its window. Unpinning removes the bubble and its notification.
- **How.** Bubbles need a notification that Android treats as a conversation: a long-lived dynamic shortcut per pinned note (ID = the note's UUID, label = its title), a quiet "Pinned notes" notification channel that allows bubbles, and `BubbleMetadata` whose intent opens a note activity declared with `allowEmbedded`, `resizeableActivity` and `documentLaunchMode="always"`. Suppress the notification itself so only the bubble shows. Check the current Android bubbles documentation before building this, as the requirements have changed between versions. Ask for the notification permission (Android 13+) the first time a note is pinned.
- **Keeping them.** Notifications don't survive a reboot or a force-stop, so re-post the bubbles of every pinned note when the app starts and after the device boots. Update the shortcut's label when a note's title changes, and remove its shortcut and bubble when the note is archived or deleted.
- **When bubbles aren't available** (below Android 11, or the user has turned bubbles off for Stickler): the note stays pinned and still opens in its own window, and the Pin menu item says that bubbles are off, with a link to the system setting.
- **Choice made without asking, to confirm with the user:** dismissing a pinned note's bubble (dragging it to ✕) unpins the note.

## Home screen widget (phase 4)

A Glance app widget that shows one chosen note, scrollable, read-only, in its color. Tapping it opens the note. It's the closest Android gets to a sticky on the desktop.

# Sync

Android syncs through Stickler Sync, as described in `specs/Stickler Sync.md`. That spec still has open questions (its "Questions and suggestions" section, Q1 to Q30). **Before starting this phase, check whether they've been answered.** Where they haven't, build to the suggestion in that section and list every assumption in your report. In particular:

- **Folder layout and manifest:** Q17. **Format version and unknown keys:** Q16, which Android follows from day one anyway.
- **Change detection:** per-note revisions, and a local record of the revision last synced (Q9). Never decide anything by comparing clocks (Q8).
- **Conflicts:** keep the local note and save the remote version as a separate "(from <device>)" note, flagged on both (Q7, option 1).
- **Deletes:** tombstones (Q11). **Per-device fields:** `frame`, `pinned` and `collapsedToBar` (Q14). Android's pins are local and never in the file (see "Pinned notes and bubbles"); it syncs the file's `pinned` untouched and never drops the Mac's values. `starred` syncs like the content.
- **Images:** content-addressed, uploaded once. On mobile data, download them only when a note that uses them is opened, unless the user turns that off (Q28).

## Providers on Android

| Option | How | Notes |
| --- | --- | --- |
| Google Drive | Sign in with Credential Manager and the Google Identity authorization API; Drive REST v3 with the `drive.file` scope | Must use the **same Google Cloud project** as the Mac app, or neither will see the other's files (Q19) |
| Dropbox | OAuth 2 with PKCE, through Custom Tabs; Dropbox HTTP API, App Folder | Same Dropbox app key as the Mac |
| Microsoft OneDrive | MSAL for Android; Microsoft Graph, `approot` | Same Azure app registration as the Mac |
| iCloud | Not available on Android | Shown greyed out: "iCloud works only between Apple devices. Choose another option to sync with Android." (Q20) |
| Local storage | The Storage Access Framework's folder picker (`ACTION_OPEN_DOCUMENT_TREE`), with a persistable URI permission | Works with any app that provides folders: Syncthing, a NAS app, or a provider's own app. Ignore "conflicted copy" files (Q19) |

**Registration:** none of these apps is registered anywhere yet (no Google Cloud project, Dropbox app or Azure app registration), and the user hasn't decided who will own them. Build the engine against the fake provider and Local storage first. Before writing a cloud provider, ask the user for its registration; don't create one yourself.

Put all of them behind one `SyncProvider` interface (list, read, write atomically, delete, and get changes since a cursor when the provider supports it), with an in-memory fake for tests. The sync engine knows nothing about any one provider. Keep OAuth client IDs out of the source: read them from `apps/android/local.properties` (git-ignored) at build time, and describe the keys needed in `apps/android/README.md`. Store tokens with Android Keystore-backed encryption.

## When it syncs

- **While the app is in the foreground:** at the interval chosen in settings (default 1 minute), and when the app comes to the front.
- **After a save:** push the changed note about 3 seconds after editing stops (Q4), as expedited one-time work.
- **In the background:** WorkManager periodic work, at the chosen interval but **never less than 15 minutes** (Android's minimum). The settings screen says so under the interval: "In the background, Android syncs at most every 15 minutes."
- **Network:** any network, unless the user picks "Wi-Fi only".

## Sync in the interface

- **Settings ▸ Sync** matches the Sync spec. Unsynced, it lists the providers. Synced, it shows the provider and account (or folder), "Last synced …", the interval and "Upload changes as I type" settings, Sync now, Change location, and Stop syncing (Q23, Q24).
- **The editor's status:** the sync status from the Sync spec, as a small icon and label at the bottom right of the note, above the keyboard toolbar. It fades out after a successful sync, and shows the error states from Q2.
- **The notes grid** shows a small icon on cards that are in conflict or waiting to upload.

# Phases

Each phase ends with a 🛎️ commit, a build installed on a device or emulator, and a short report: what works, what doesn't, and any assumptions made.

1. **Format and basics.** The project skeleton. The note model with lossless JSON round-trip and golden fixtures. The notes grid, editor and archive. Text with bold, italic, highlights, headings, lists, checklists, quotes, indentation, code, tags, and link chips. Images shown (not yet edited). Widgets, tables and stamps shown read-only. Settings for new notes and editing. Export and share.
2. **Full editing.** Widgets with their engine, date stamps, image resizing and cropping, the table editor, folding, undo and redo, Markdown paste and rich copy, share-to-Stickler, and hardware keyboard shortcuts.
3. **Sync.** The engine, the providers, background work, the settings screen and the status indicator. Include sync tests against the fake provider for every scenario in the Sync spec's Q29.
4. **Polish.** The home screen widget, performance with large notes (try 50,000 characters and 30 images) and accessibility (TalkBack labels for chips, widgets, checkboxes and table cells; touch targets of at least 48 dp; text that scales with the system font size, on top of the note's own size).

# Testing

- **JVM unit tests** (`./gradlew :app:testDebugUnitTest`): the model, round-trips of every fixture, parsers, the widget and math engines (ported from `SticklerChecks`), Markdown export and paste, and the sync engine against the fake provider.
- **Instrumented tests** (`./gradlew :app:connectedDebugAndroidTest`): editor behaviours, such as typing triggers, Return in lists, carrying formatting on, and attachments surviving edits next to them. Write these with Espresso against `NoteEditText`, and with Compose UI tests for the screens.
- **A cross-platform check**, before finishing phases 1 and 3: write a note on Android, open it on the Mac (copy the file into a scratch folder and run the Mac app with `STICKLER_NOTES_DIR` pointing at it), and check that it shows correctly and that the file doesn't change unless the note is edited. Then do the reverse. Never point either app at the user's real library for this.

# Build, install and run

Run these from `apps/android/`:

```sh
./gradlew :app:assembleDebug                                  # build
./gradlew :app:installDebug                                   # install on the connected device or emulator
adb shell am force-stop app.stickler.android                  # quit it cleanly if it's running
adb shell am start -n app.stickler.android/.MainActivity      # relaunch
```

`adb` is at `/opt/homebrew/bin/adb`, and the SDK is at `~/Library/Android/sdk`. If no device is connected and no emulator is running, start an existing AVD with `emulator -avd <name>` (list them with `emulator -list-avds`), or create one with `avdmanager` if there are none. Add `scripts/build.sh` in `apps/android/` that does the build, install and relaunch in one step, like the Mac's `scripts/build.sh install`.

# Versions

Every Stickler app, Stickler Server included, shares one version line. A version that ships on several platforms has the same number on each: Android 0.5.0 and macOS 0.5.0 are the same release. The only exception is a bug fix that applies to one platform only, which bumps the third digit on that platform alone: macOS can be on 0.5.1 while Android stays on 0.5.0. Android's first version is whichever shared version is next when it first ships, not 0.1. Version branches are `android/v0.5`, `android/v0.5.1` and so on, the third digit left off when it is 0, as on the Mac (see the Monorepo spec's "Versions"), `versionName` comes from the newest one HEAD contains, and Android keeps its own `CHANGELOG.md`.

# Answered questions

1. **Tables:** the full-screen table editor is fine for now.
2. **Pinned:** a pinned note gets its own window and its own bubble. Pins are per platform and don't sync; stars do. See "Pinned notes and bubbles".
3. **Versions:** shared across platforms, with platform-only bug fixes in the third digit. See "Versions".
4. **Cloud registration:** not decided, and nothing is registered anywhere yet. See "Providers on Android".
