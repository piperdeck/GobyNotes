# Goby for Windows

**Started 2026-12-16**, merged into `main` on 2026-12-20 (not released): one note's editor window on the core's edit API ([old/edit-api.md](../old/edit-api.md), its design and history). It was built in Qt first, then again in Win32 ("The app", below). Otherwise this spec is the design to build from: what's decided, what Piper still has to decide ("Decisions"), and a section per feature. It was [rust-core](../old/rust-core.md)'s step 7 (the initiative finished on 2026-12-23 with this still under way), and is the roadmap's step 3 (`specs/project.md`). What this spec proposes, the shortcuts included, is Claude's suggestion until Piper confirms it.

**The front end is Win32 with RichEdit, in Rust, on the core directly** (Piper, 2026-12-23), in place of Qt, over Qt's licence and upkeep. It was chosen after trials of it and of WPF: [WPF](../long/2026-12-23-wpf-trial.md), [RichEdit](../long/2026-12-23-richedit-trial.md), [All Notes in Win32](../long/2026-12-23-win32-all-notes-trial.md). Linux gets GTK, not this front end. The Qt app (`apps/desktop/`, `core/cxx/`) was deleted from the repository on 2026-12-25; Git has it, last at `f9a40d8`.

## The app (`apps/windows/`)

`CLAUDE.md` there says how to build it. It's installed in the VM as "Goby", on the notes in `%LOCALAPPDATA%\Goby\Notes`. What it has:

- **The note:** every text feature (lists, checklists, headings, folding, quotes, code, formatting, several cursors, copy and paste), tags, stamps, links, widgets with their values, math, and tables, with the shortcuts below; and input methods, screen readers, light and dark, in a frameless window that snaps. Images too, with cropping. Clicking a chip opens its form, its colors or its link, and find, HTML on the clipboard and exporting (but for PDF) work: see [long/2026-12-26-win32-chips-find-html-images.md](../long/2026-12-26-win32-chips-find-html-images.md). Code coloring, sticky headings, reader layout, break-out, spelling, dragging, and following the screen's scale, Windows' text size and contrast themes: see [long/2026-12-26-win32-page-spelling-dragging.md](../long/2026-12-26-win32-page-spelling-dragging.md).
- **All Notes:** the sidebar with tags, search, sorting, list and grid, choosing several, the right-click menu, dragging onto Archive and Trash, opening and making notes; tags sorted, dragged into an order, renamed and deleted in every note; Add Tag and Color on notes; sorting by date stamp; Empty Trash and the 30-day purge; and its place, layout and orders come back.
- **The note window's bar and menus:** formatting, text style, font, color, text size, title, star, archive and trash: see [long/2026-12-24-win32-note-bar.md](../long/2026-12-24-win32-note-bar.md).
- **Pinning, collapsing and window places**, kept on the device: see [long/2026-12-24-win32-pins-and-collapsing.md](../long/2026-12-24-win32-pins-and-collapsing.md).
- **Settings:** a window of its own; what's in it, and where they're kept, is in the same write-up.
- **The program:** one running copy, the icon, and a tray icon that keeps it running: see [long/2026-12-23-win32-app-itself.md](../long/2026-12-23-win32-app-itself.md).
- **Sync, sharing and live editing**, `:paste` writing copies down, starting with Windows, PDFs, and chips and cells for screen readers: see [long/2026-12-26-windows-sync-and-sharing.md](../long/2026-12-26-windows-sync-and-sharing.md).

**Next, in this order** (*Claude's suggestion*):

1. ~~What the Qt editor did and this didn't.~~ **Done 2026-12-23:** see [long/2026-12-23-win32-editor-matches-qt.md](../long/2026-12-23-win32-editor-matches-qt.md).
2. **The app itself:** **done:** built 2026-12-23; the real library and the name `Goby` since 2026-12-25. The notes in the VM are only scratch ones, for testing (Piper, 2026-12-25).
3. ~~The note window's bar and menus~~ (decisions 10–12), **done 2026-12-24.** Pinning, collapsing and window places (decision 15) too, and notes that were open coming back at start. The rest of All Notes too, 2026-12-25, and tag colors with the settings.
4. ~~Settings, sync~~ (**done 2026-12-26**), and what's left of the first tester build (decision 22).

**Still to check:** a real PC (typing speed, Mica, x64). **Known faults:** in a long note or a big table, some presses take over 8 ms (the median is 3–5).

**Shortcuts built:** those proposed under Formatting, Highlights (yellow), Headings, Lists, Quotes, Code (inline), Checklists, Indentation (Alt+↑/↓, Ctrl+]/[), Copy and paste, Links (Ctrl+K), Find (Ctrl+F), Export (Ctrl+E), Ctrl+Tab between windows, Editing (Ctrl+Z, Ctrl+Y, Ctrl+Shift+Z, Ctrl+Shift+K, Ctrl+Backspace/Delete for words), plus clicks on checklist circles, fold chevrons and ⋯.

Notes are windows, as on the Mac, with All Notes as the home window. Notes **behave** exactly as the features describe (they hold the same things, compute the same answers, and round-trip byte for byte), and **look and handle** like a Windows 11 app. Wherever the Mac follows a macOS convention, Windows follows Windows'.

## Ground rules

1. **Never lose data.** Anything in a note the app doesn't understand or can't show (unknown keys, unknown widget kinds, image formats it can't decode, the Mac's `frame`) is kept exactly and written back unchanged. This outranks everything else.
2. **Meaning comes from the specs and the core, look from Windows.** What a note means and computes is the core's (`core/`): the model, parsers, widgets, sync. The front end draws and reports what the person did; it never changes a note's data except through the core ([core/README.md](../../core/README.md), "Where the engine ends and the front end begins"). Never copy a Mac look just because the Mac has it.
3. **Ask the core, don't port.** The app is in Rust and calls the core directly, so it uses the core even for the one-line answers the Mac and Android keep native (a line's prefix, inline code and tag spans).

## Decisions

Grouped by when they're needed, and numbered so the sections below can refer to them. A decided one says **Decided** with its date; an open one has a recommendation. When Piper decides one, mark it here, update the sections that refer to it, and add an entry to the changes list.

### Before any code

1. **The editing rules and undo move into the core as part of the Windows work. Decided 2026-12-14.** The plan had them move at step 8, with iOS. Built in that order, the Windows editor would have ported Enter in lists, Tab, auto-pairing, break-out, the smart checklists' tidy, paste and undo to C++, only for the port to be thrown away a step later. Instead the core's edit API is built at the start of step 7, so Windows is its first user and iOS its second ([rust-core.md](../old/rust-core.md)).
2. **Win32 with RichEdit, in Rust. Decided 2026-12-23**, replacing Qt Widgets (2026-12-14). RichEdit is used windowless (`ITextServices2`, with Goby's own host), driven through its Text Object Model, and drawn with Direct2D. Goby draws the rest of the interface itself, since Win32 has no modern controls. WPF was the other candidate: it has the controls, but draws emoji in black and white and needs .NET and an older UniFFI.
3. **The core is called directly, as a Rust crate. Decided 2026-12-23**, replacing the `cxx` bridge (2026-12-14).
4. **No Qt, so no LGPL. Decided 2026-12-23**, replacing Qt linked dynamically (2026-12-14). RichEdit, Direct2D and the rest come with Windows; Microsoft's `windows` crate (MIT or Apache 2.0) is the only dependency besides the core's.
5. **The app's folder is `apps/windows/`. Decided 2026-12-23**, replacing `apps/desktop/`, which was shared with Linux.
6. **The name: Goby.** Renamed from Stickler on 2026-12-21 ([old/rename-to-goby.md](../old/rename-to-goby.md)), before any tester installed the Windows app, so testers' PCs only ever get the final values: the app ID, the install and data folders (`%LOCALAPPDATA%\app.gobynotes.windows` from the installer, `%LOCALAPPDATA%\Programs\Goby` from `install.cmd`; `%LOCALAPPDATA%\Goby`), the Velopack package ID and the Credential Manager entry use Goby (`app.gobynotes.*` where an ID is reverse-DNS). The installer registers both `goby://` and `stickler://`, since notes from before the rename hold `stickler://` links.
7. **Both ARM64 and x64. Decided 2026-12-14.** The VM runs Windows on ARM64; most testers' PCs are x64. x64 is cross-compiled in the VM and smoke-tested there under emulation, and tried once on a real x64 PC before the first tester gets it.
8. **Windows 11 only. Decided 2026-12-14.** Windows 10 left Microsoft's support in October 2025, and Windows 11's look (rounded corners, Mica, Snap Layouts) needs no workarounds there.

### How it sits in Windows

9. **Taskbar, Alt+Tab and the tray.** Either every note is a window of its own on the taskbar, grouped under one Goby icon (as Windows groups any app's windows); or only All Notes is on the taskbar, with notes as tool windows that Alt+Tab skips (bad for the keyboard); or there's only a tray icon. And separately: does Goby keep running once every window is closed, as on the Mac? *Recommended: grouped taskbar buttons, plus a tray icon* that keeps Goby running (for sync and `:paste`), opens All Notes, and has New Note and Quit in its menu; with a setting to start Goby at sign-in. (Built that way in the new app, but for the setting; still to be confirmed.)
10. **Note windows' frame.** Frameless windows with Goby's own self-hiding title bar (as on the Mac), or Windows' standard title bar. *Recommended: frameless with Goby's bar*, keeping what Windows gives every window: resize borders, the shadow, rounded corners, Aero Snap, and Snap Layouts when hovering the maximise area. That takes some native code (`WM_NCHITTEST`, DWM attributes), which the app has already (`window.rs`).
11. **Menus.** The Mac's menu bar holds every command; small note windows have no room for one. *Recommended: no menu bars.* Each note's ⋯ menu and right-click menu hold its commands, with their shortcuts shown, and All Notes has a ⋯ menu with New Note, Settings and Quit.
12. **Shortcuts.** Ctrl takes ⌘'s place. Ctrl+Alt is never used, since Windows reads Ctrl+Alt as AltGr, which European keyboards type @, € and { with; and shortcuts on shifted punctuation are avoided, since they differ between keyboard layouts. So the Mac's ⌥⌘ and ⌃⌘ shortcuts need new keys. *Proposed in each feature's section below; confirm them as a whole.*
13. **Modifier clicks.** On the Mac ⌘-click adds a cursor and ⌥-click acts on everything nested (checklists, folds). *Recommended: Alt+click adds a cursor (as in VS Code and Visual Studio), and Shift+click acts on everything nested.*
14. **The look.** *Recommended:* controls drawn by Goby to match Windows 11's, Mica behind All Notes and Settings, Segoe UI Variable for the interface, and note colours from the Mac's values (both are desktop sticky notes; Android needed a Material palette of its own). Default fonts: Segoe UI Variable (sans), Georgia (serif), Cascadia Mono (mono and code).
15. **`frame` and `pinned` across platforms**, left open on the Mac. A screen position means nothing on another computer, and the Mac's `frame` is in the Mac's coordinates. *Recommended: per device.* Windows keeps its windows' places and its pins in its own settings, by note ID, and leaves the file's `frame` and `pinned` as they are. Whether a pin should follow you to other computers is then a question for [features/pinning.md](../features/pinning.md); today it doesn't on the Mac either.

### Pieces the Mac gets from macOS

16. **PDF and HTML export.** The Mac prints HTML with its stylesheet through WebKit. The options: WebView2 (Windows' own Edge engine, next to nothing to ship), or drawing the PDF ourselves (export stylesheets wouldn't work). *Recommended: WebView2*. **Decided: WebView2** (Piper, 2026-12-27), in place of the Microsoft Edge run in the background that it was first built with.
17. **Code colouring.** The Mac runs highlight.js in JavaScriptCore. *Open again without Qt's `QJSEngine`:* highlight.js in a small JavaScript engine (its colours would match the Mac's), or a Rust highlighter (which wouldn't, unless the Mac moved to it too).
18. **Link chips' titles and icons.** The Mac uses LinkPresentation, Android its own `LinkFetcher`. *Recommended: fetch them in the core*, so Windows, Linux and iOS share it and Android can move to it.
19. **Spelling and smart quotes.** *Recommended: Windows' own spell checker (`ISpellChecker`)*, underlining as Windows' apps do, with suggestions at the top of the right-click menu. Windows has no system-wide smart quotes, so *recommended:* a Goby setting under Settings ▸ General, off to start with; auto-pairing pairs curly quotes when it's on, as on the Mac.
20. **Image formats.** *Recommended:* Windows' own decoders (WIC), which read PNG, JPEG, GIF and WebP, and HEIC (photos from iPhones and Macs) where Windows' HEIF extension is installed; and Direct2D for SVG, which draws most of it. An image that still can't be read shows a placeholder with its file name and is kept unchanged (ground rule 1). PDF images can wait.
21. **Distribution.** Velopack is decided ([initiatives/ota-updates.md](../initiatives/ota-updates.md)): a per-user install in `%LOCALAPPDATA%`, updated in the background. The Microsoft Store is an alternative that signs the app for free, which would also keep SmartScreen quiet. **Built 2026-12-27** ("Installing and updates"). *Recommended: look at the Store again when code signing comes due* (`project.md`, "Getting it to testers").

### What the first tester build includes

22. *Recommended:* everything four daily users need to read, write and sync notes without losing anything:
    - **First:** notes and their states, All Notes, pinning, collapsed notes, settings, every text feature except several cursors, tags, links (to notes and headings too), images (shown, pasted, dropped and sized), date stamps, tables, every widget, Markdown and plain-text export, sync, sharing and live editing.
    - **Afterwards:** several cursors, image cropping, reader layout, PDF and HTML export, and break-out.

    From the first build, every note opens, shows and saves byte for byte, including what the later features made: a crop made elsewhere is shown, and kept.

## Technology

*Decided.*

- **Rust**, with Microsoft's `windows` crate for Win32, on `goby-core` as a crate, for `aarch64-pc-windows-msvc` and `x86_64-pc-windows-msvc`, on Windows 11 only. Code in `apps/windows/`.
- **The editor** (`view.rs`) is a windowless RichEdit. Keys and text go to the core's editor, and its changes are put into RichEdit through the Text Object Model; nothing else changes the text, and RichEdit's own undo is off. Markers, chips, chevrons and tables are drawn over it with Direct2D. Folded text is hidden text. RichEdit has one selection, so several cursors are the editor's own to draw.
- **Everything else** (`home.rs`) is one list of parts, each with a place and a name, used for drawing, pressing, the keyboard and screen readers.
- **RichEdit lays out in the screen's pixels but draws in the target's units**, so always draw it through `host::draw`. The other surprises are in the trials' write-ups.
- **The sync token** in Windows Credential Manager (`CredWrite`, `CredRead`), per user.
- **Settings** in the registry (`HKCU\Software\Goby`), with the synced ones mapped to `format/Settings.md`'s keys as the Mac's `SyncedSettings` does.
- **The clipboard** for `:paste` is watched by event (`AddClipboardFormatListener`), not polled.
- **Accessibility** through UI Automation providers of the app's own (`elements.rs`, `access.rs`; RichEdit gives the text's), with an accessible name for every object: a chip's display text, an image's file name, a checkbox's state.

## Storage

- The library in `%LOCALAPPDATA%\Goby\Notes\`, laid out as on the Mac (`format/NoteFormat.md`, "Files"): each note's Automerge documents in `docs\`, images in `Images\`, sync's state in `sync\`. Local rather than Roaming: a roaming profile would copy the documents between PCs behind the core's back.
- The core keeps it: the app calls its `NoteLibrary` directly, with a `LibraryHost` that keeps each key as a file, written beside and moved over it (`files.rs`).
- Note files from before the library (`<id>.json`) are taken into it at first launch and backed up in `json-backup\`. *Shortcuts: `changed` does nothing until Windows syncs, and stamps are searched as ISO dates.*
- `GOBY_NOTES_DIR` points the app elsewhere, for tests, as on the Mac.
- Window places and pins are kept per device in the app's settings, by note ID (decision 15).

## Building and testing

Code is written on the Mac; Windows only pulls and builds. Never commit or push from Windows unless there's no other way, and then only to a branch of its own (`git push origin HEAD:windows/<something>`), never to the branch checked out on the Mac, then merge it on the Mac.

- **The VM:** Windows 11 on ARM64 (build 26300), in Parallels, on Shared networking, at `10.211.55.18`. Log in from the Mac with `ssh wvm`, which needs no password. OpenSSH Server runs in it, with an inbound firewall rule for port 22 on every profile. The account (`piperdeck`) is an administrator with no password, so SSH only works by key: the Mac's `~/.ssh/id_ed25519.pub` is in `C:\ProgramData\ssh\administrators_authorized_keys` (ASCII, permissions for Administrators and SYSTEM only). SSH's shell is `cmd`.
- **The code:** the VM's clone pulls from the Mac's checkout over SSH, so `origin` in the VM is `piperdeck@10.211.55.2:/Users/piperdeck/Documents/GobyNotes` (the Mac on Parallels' network), not GitHub. Parallels' shared folder works in File Explorer but can't be reached from SSH sessions, where builds run. The Mac's Remote Login is on, with "Allow full disk access for remote users" (System Settings ▸ General ▸ Sharing ▸ Remote Login ⓘ): without it macOS keeps SSH sessions out of `~/Documents`, and Git in the VM reports the checkout as "not a git repository" (a symlink from outside Documents doesn't get round it). The VM's own key (`C:\Users\piperdeck\.ssh\id_ed25519`, no passphrase, comment `wvm-git`) is in the Mac's `~/.ssh/authorized_keys`, limited to Git: `command="/usr/bin/git-shell -c \"$SSH_ORIGINAL_COMMAND\""`, with no forwarding and no terminal. So the VM can fetch (and push, if it ever must) but can't open a shell on the Mac. To build a branch: `git fetch`, then `git switch <branch>` (or `git pull`), in the VM's clone.
- **Parallels pauses the VM** when no Windows app is active ("Pause idle"), and SSH sessions don't count, so a long install or build over SSH stops halfway. Turn it off in the VM's Configure ▸ Options ▸ Optimization. `prlctl resume` needs Parallels' Pro edition, so a paused VM is resumed from its window.
- **Tools:** `apps/windows/scripts/setup-windows.ps1` installs everything and clones the Mac's checkout into `C:\src\stickler` (run it as an administrator; safe to run again, skipping what's installed): Git for Windows, LLVM (clang, which `ring` needs for ARM64), Rust (`rustup`, with the `aarch64-pc-windows-msvc` and `x86_64-pc-windows-msvc` targets), Visual Studio Build Tools 2022 (C++ for ARM64 and x64, and the Windows SDK), and the .NET 10 SDK and `vpk` (only for making the installer). On a fresh VM, copy the script across with `scp` first, since there's no Git to clone with.
- **The app:** a program started over SSH runs in a session with no desktop, so `apps\windows\scripts\build.cmd` builds and checks it over SSH (and runs the core's `cargo test`, in the environment that needs), `live.cmd` runs the checks that need the desktop (real keys, the mouse, screen readers, pictures of the screen, speed), and `try.cmd` opens it there on sample notes. `install.cmd` installs it as "Goby", and quits and starts it through scheduled tasks in the signed-in session. **Pictures made over SSH are always at 100% scale**, so how it looks is judged from `live.cmd`'s.
- **Checks:** the core's own tests, the format fixtures loaded and saved byte for byte among them; `checks.exe` (the editor), `checks_home.exe` (All Notes and the app), `checks_forms.exe` (settings and forms), `checks_chips.exe` (chips, links, find), `checks_share.exe` (the clipboard and exports) and `checks_images.exe`. Typing speed measured as on the Mac (a 44,000-character note, 8 ms a keystroke).

## Installing and updates

By [Velopack](../initiatives/ota-updates.md) (`updates.rs`), for each person, with no administrator needed. **Nothing's been published yet**, and nothing is signed, so SmartScreen warns about the installer.

- **`scripts\pack.cmd <version>`** makes an installer and an update package for ARM64 and x64 in `build\releases`. Visual C++'s runtime is built in, since a new PC may not have it. The version is also what Goby tells the server. It needs `vpk` (which needs the .NET SDK, in the VM only); `setup-windows.ps1` installs both. Keep `vpk` and the `velopack` crate on the same version.
- **The package ID is `app.gobynotes.windows`, and must never be `Goby`.** Velopack installs in `%LOCALAPPDATA%\<ID>` and deletes that whole folder on uninstalling, and the notes are in `%LOCALAPPDATA%\Goby`.
- **Updates:** Goby looks when it starts and once a day, and fetches a new version in the background. It goes in the next time Goby starts, before any note is read, or at once with Restart to Update Goby in the tray menu (Check for Updates… until there's one). Only the one running copy puts it in: Velopack's own way would let a second copy end the first. After an update that didn't go in, Goby starts anyway.
- **Releasing:** `scripts/release-windows.sh`, run on the Mac with the VM running, on a clean version branch (`windows/v0.11`) that's on GitHub and whose section is in `apps/windows/CHANGELOG.md`. It has the VM's clone (`C:\src\stickler`) make the packages from that commit, copies them back, checks them against their feeds, and publishes with `gh`: the two installers in the release `windows-v<version>`, the updates in `windows-updates`. Velopack wants three digits, so 0.11 is 0.11.0 to it. If it stops halfway, run it again.
- **The feed** is a rolling GitHub release, `windows-updates` (made by the first release), with each version's packages and the two `releases.win-*.json` that name the newest, as the Mac's `macos-updates` is. `GOBY_UPDATES` (a folder or an address) stands in for it in trials. Asking sends GitHub the app's ID and version and a random number that Velopack makes for each install.
- **Uninstalling** removes the app, its `goby:` and `stickler:` links and starting with Windows, and leaves the notes, the settings and the sign-in.
- **`scripts\check-installer.cmd`** installs, updates both ways and uninstalls on the VM's desktop, and checks the notes are untouched. It passes for ARM64, and for x64 under emulation.
- A copy that `install.cmd` installed doesn't update itself, and doesn't show the menu item.
- To do: the first release, code signing, whole packages only for now (no deltas; 11 MB each), and a try on a real x64 PC.

## Features

How Windows designs each feature, with the proposed shortcuts (decision 12), and how it implements it where that's settled. What the feature does is its feature spec's, unchanged.

### Notes ([features/notes.md](../features/notes.md))

**Design.** Each open note is a frameless window in its colour (decision 10), with Windows' shadow and rounded corners. Ctrl+N makes one, sized from settings and cascaded, never bigger than its screen. The title bar appears when the pointer reaches the top edge (unless auto-hide is off): the pin and the collapse chevron on the left; then bold, italic, strikethrough, code, highlight, the text style button, font and colour; the archive box; a ⋯ menu (Set Title…, Copy Link to This Note, Share…, Export…, Show in File Explorer, Archive, Move to Trash); and ✕ at the right, where Windows puts it. Buttons move into the ⋯ menu as the note narrows. Double-click the bar or press F2 to set the title. F10 puts the keyboard in the bar. Text size: Ctrl+= / Ctrl+− / Ctrl+0, and Ctrl+wheel. Ctrl+Tab / Ctrl+Shift+Tab go through Goby's windows in order of use.

**Implementation.** `window.rs`'s `NoteWindow` (the frame, the bar, the menus) and `bar.rs`; `home.rs` opens notes and knows which have a window; titles come from the core (`NoteSummary`).

### Note states ([features/note-states.md](../features/note-states.md))

**Design.** Ctrl+W closes a note, keeping it active. Archive: the archive box, ⋯ ▸ Archive or Ctrl+Shift+A. Trash: ⋯ ▸ Move to Trash (no shortcut in a note, where Ctrl+Delete deletes a word). Star: Ctrl+Shift+S, in a note or All Notes. An archived note opens without being unarchived, its archive box lit, as on the Mac.

### All Notes ([features/all-notes.md](../features/all-notes.md))

**Design.** An ordinary window, opened by the tray icon and the taskbar's Goby icon (decision 9), with Mica behind it. The sidebar holds Active Notes, Archive and Trash, then Tags (right-click to rename, delete or colour), and Settings at its foot. The toolbar holds grid or list, sort, search (Ctrl+F) and New Note. Click selects (Ctrl- and Shift-click for several); double-click or Enter opens; Delete moves to the trash (in the trash, deletes for good after asking). Right-click for star, archive, trash, Add Tag…, Colour, Share… and Export. Notes drag onto the sidebar.

### Pinning ([features/pinning.md](../features/pinning.md))

**Design.** The pin in the title bar, or Ctrl+Shift+P. A pinned note stays above other apps' windows and keeps a faint pin in its corner while the bar is hidden. While Goby is in use, the windows used stack with pinned notes, as the feature says.

**Implementation.** `stack.rs`: a pinned note is always `HWND_TOPMOST`. With any pinned, each other window of Goby's is too once it's used, until Goby is left; then those go behind the window that was gone to. Kept per device (decision 15; `places.rs`).

### Collapsed notes ([features/collapsed-notes.md](../features/collapsed-notes.md))

**Design.** The chevron beside the pin, ⋯ ▸ Collapse, or Ctrl+Shift+M. The strip shows the title, or the first line; resting the pointer on it, clicking it or pressing a key opens the note for now (the key does nothing else, but a letter is typed).

**Implementation.** `window.rs`, "Collapsing"; see [long/2026-12-24-win32-pins-and-collapsing.md](../long/2026-12-24-win32-pins-and-collapsing.md).

### Reader layout ([features/reader-layout.md](../features/reader-layout.md))

**Design.** As on the Mac: Settings ▸ Appearance ▸ Reader Layout, a maximum line length, and the contents list in the margin. **Built** 2026-12-26: `reader.rs` ([long/2026-12-26-win32-page-spelling-dragging.md](../long/2026-12-26-win32-page-spelling-dragging.md)).

### Settings ([features/settings.md](../features/settings.md))

**Design.** A window with its sections listed down the left, as in Windows 11's Settings: General (auto-hide title bars, auto-pairing per pair, spelling, smart quotes, automatically create checklist widgets, code line numbers, sticky headings, start at sign-in), Indenting, Appearance (theme: light, dark or the system's; fonts; new notes' font, text size, colour and size), Widgets, Export, Sync. Opened from All Notes or the tray icon's menu.

### Editing ([features/editing.md](../features/editing.md))

**Design.** Shift+Enter inserts U+2028. The text style button names the line's style and picks another. Undo Ctrl+Z, redo Ctrl+Y or Ctrl+Shift+Z. Ctrl+Shift+K deletes a line with everything nested under it (as VS Code deletes a line). Find: Ctrl+F opens a find bar at the top of the note, F3 and Shift+F3 for next and previous. Dragging a selection moves it, holding Ctrl when dropping copies, as Windows does. Notes scroll past their last line, as on the Mac.

**Implementation.** The editing rules and undo are the core's edit API (decision 1): the editor sends what was typed or pressed and applies the edit the core gives back. Text being composed in an input method stays the editor's until it's finished ([rust-core.md](../old/rust-core.md), "Decided (2026-12-11)").

### Formatting ([features/formatting.md](../features/formatting.md))

**Design.** Ctrl+B, Ctrl+I, Ctrl+Shift+X (strikethrough), Ctrl+\ (Clear Formatting); the title bar's buttons; right-click ▸ Format, each item ticked when it applies.

### Highlights ([features/highlights.md](../features/highlights.md))

**Design.** Ctrl+Shift+H or the highlighter (right-click it for its colour). Right-clicking inside a highlight recolours or removes all of it.

### Headings ([features/headings.md](../features/headings.md))

**Design.** Ctrl+1 to Ctrl+6 for H1–H6, Ctrl+Shift+N for Body (Word's shortcut for its Normal style), or the text style button. Sizes and sticky headings as on the Mac.

### Lists ([features/lists.md](../features/lists.md))

**Design.** Bullets drawn as •, thread lines joining an item to its nested lines, chevrons on them. Ctrl+Shift+L makes bullets (as in Word).

### Checklists ([features/checklists.md](../features/checklists.md))

**Design.** Circles for boxes, as on the Mac (Windows has no convention of its own). Click a circle or press Ctrl+Enter; Shift+click or Ctrl+Shift+Enter sets nested items the same way (decision 13).

### Checklist widgets ([features/checklist-widget.md](../features/checklist-widget.md))

**Design.** As on the Mac, with menus for the widget's ⋯ and Done's. The right-click menu, which the keyboard can open, has the same choices.

**Implementation.** `checklist.rs`. The list has a `View` of its own on the core's list editor, laid over the room RichEdit keeps, and what it's asked waits in `View::wanted` for the note's to do, so undo is the note's. Creating them automatically is always on, until there are settings. *Not there: selecting Done's text; images as items show as chips. Not run: the live checks' checklist part, input methods, a screen reader.*

### Numbered lists ([features/numbered-lists.md](../features/numbered-lists.md))

**Design.** Ctrl+Shift+O (for "ordered"). Click a number for a flyout with Sequence (Continue, Start Over) and Style, each choice drawn as it will look.

### Quotes ([features/quotes.md](../features/quotes.md))

**Design.** Ctrl+Shift+Q, or the text style button.

### Code ([features/code.md](../features/code.md))

**Design.** Ctrl+Shift+E. Code blocks on a rounded panel with line numbers, coloured by highlight.js (decision 17).

### Indentation ([features/indentation.md](../features/indentation.md))

**Design.** Tab and Shift+Tab, or, with the Tab setting changed, Ctrl+] and Ctrl+[. Alt+↑ and Alt+↓ move lines, as on the Mac.

### Folding ([features/folding.md](../features/folding.md))

**Design.** A chevron in the margin beside a foldable line (Shift+click for everything inside, decision 13); the ⋯ after a folded line opens it.

**Implementation.** What each fold hides is the core's (`hiddenRange`, `foldSections`); the editor makes it RichEdit's hidden text (`View::folds`, `is_hidden`).

### Auto-pairing ([features/auto-pairing.md](../features/auto-pairing.md))

**Design.** Settings ▸ General, a checkbox per pair; curly quotes when Goby's smart quotes are on (decision 19). Table cells never auto-pair.

### Several cursors ([features/multi-cursor.md](../features/multi-cursor.md))

**Design.** Alt+click adds a cursor, Alt+drag a selection (decision 13); Alt+double-click a word and Alt+triple-click a paragraph; Alt+click on a caret takes it away. Escape or a plain click goes back to one. Built 2026-12-16, ahead of the first build (decision 22), in tables too.

**Implementation.** The core acts at every cursor (`core/src/editor/cursors.rs`). RichEdit's own selection is the main one, and `View::extra` holds the others, which the editor draws; the caret's keys run RichEdit's own handling at each in turn (`pointer.rs`).

### Copy and paste ([features/copy-and-paste.md](../features/copy-and-paste.md))

**Design.** Ctrl+C and Ctrl+V; Plain Copy on Ctrl+Shift+C and Plain Paste on Ctrl+Shift+V (as browsers paste without formatting), both also in the right-click menu.

**Implementation.** Out: Markdown as plain text, HTML (Windows' `HTML Format`) and Goby's own format. In: Goby's own format, HTML, Markdown and plain text, read as the Mac's paste reads them (in the core, with decision 1).

### Break out to a new note ([features/break-out.md](../features/break-out.md))

**Design.** At the top of the right-click menu when there's a selection; no shortcut. **Built** 2026-12-26 ([long/2026-12-26-win32-page-spelling-dragging.md](../long/2026-12-26-win32-page-spelling-dragging.md)); the new note opens as any new one does.

### Tags ([features/tags.md](../features/tags.md))

**Design.** Typing `#` opens a list under the caret with `Create "name"` on top: ↑ and ↓, Enter or Tab, Escape. Click a tag to colour it.

### Links ([features/links.md](../features/links.md))

**Design.** Ctrl+K inserts or edits a link; right-click a chip to edit its title, address or icon. Hovering a chip shows its address; clicking opens it (the browser, or the note). Titles and icons come from the core (decision 18).

### Links to notes and headings ([features/heading-links.md](../features/heading-links.md))

**Design.** Suggestions under the link editor's address field; right-click a heading ▸ Copy Link to This Heading; ⋯ ▸ Copy Link to This Note. `goby://` links (and `stickler://` ones, from before the rename) from other apps open the note: the installer registers both protocols for the current user (`HKCU\Software\Classes\goby` and `…\stickler`).

### Images ([features/images.md](../features/images.md))

**Design.** Paste, or drag from File Explorer or a browser. Drag an edge or corner to set the maximum width; double-click to fill the width. Click selects (Delete removes, Ctrl+C copies). Right-click: maximum width, fill width, crop, alignment, background, Copy Image, Save Image As…. Formats: decision 20.

**Implementation.** Built 2026-12-26, but for dropping: `images.rs`, `image_view.rs`, `image_clip.rs`. See [long/2026-12-26-win32-chips-find-html-images.md](../long/2026-12-26-win32-chips-find-html-images.md), "Images". Animated GIFs play; animated PNGs and WebPs show their first picture.

### Image cropping ([features/image-cropping.md](../features/image-cropping.md))

**Design.** Right-click ▸ Crop; Enter keeps, Escape cancels; Shift keeps the shape, Alt the center. Ctrl and dragging an edge crops in one go; Ctrl and a double-click removes the crop.

**Implementation.** Built 2026-12-26: `image_view.rs`, on the core's `crop.rs`.

### Date stamps ([features/date-stamps.md](../features/date-stamps.md))

**Design.** Click a stamp for Windows' calendar flyout (with a time for `:now`), Now or Today, and its kind; right-click to switch kinds, set it to now, or copy it as text. Shown in the person's Windows regional format.

### Tables ([features/tables.md](../features/tables.md))

**Design.** Tab, Shift+Tab and Enter move between cells; Ctrl and an arrow go to the next cell. Alt+Enter adds a row and Alt+Shift+Enter a column. Ctrl+Shift+Enter leaves the table below it, and Ctrl+↑ in the top row leaves above. Escape selects the table. Alt+Shift and an arrow move rows and columns (as Alt+↑ and Alt+↓ move lines); sizes are dragged. Delete empties cells; Ctrl+Shift+Delete deletes rows, columns or the table. Handles: click to select (Shift for several), drag to move, drag an edge to size (double-click for the automatic size), right-click for the rest.

**Implementation.** Built 2026-12-16. The core changes tables (`core/src/editor/tables.rs`). In the Win32 app, `table.rs` lays a table out and draws it over the room the text keeps for it, the frozen cells last, over what scrolls under them, and `cells.rs` holds what's done to it. The note's own selection waits at the table while a cell is edited, where undo finds it. Of several cursors, the cell editor's is the main one, and `Cell::more` holds the rest, in any cell; every key goes to them all.

### Table cells ([features/table-cells.md](../features/table-cells.md))

**Design.** Formatting shortcuts as in the note; Shift+Enter breaks a line.

**Implementation.** The cell being edited has a `View` of its own on the core's editor for the cell, put back into the table after each edit; the table has the first say in keys, pastes and menus (`cell_key`). Images are their file's name until images are drawn.

### Widgets ([features/widgets.md](../features/widgets.md))

**Design.** Typing `:` opens the widget list under the caret. Widgets are chips with an arrow; clicking one opens its options in a flyout with a direction menu. `:hr` is a hairline. An unknown widget is a plain chip, "Unknown Widget: <name>", with no options.

**Implementation.** Chips draw from the core's display model (`WidgetResults.displays`, `widget_display`); options and arrows go through `widget_with_option` and `widget_turned`. The words around them are Windows' own, as the Mac's `Σ` and Android's "Sum" are theirs.

### Sum ([features/sum.md](../features/sum.md))

**Design.** A chip with the total; the numbers it adds are highlighted while the pointer is on it. Options: Everything or End of line, direction, what to ignore.

### Count ([features/count.md](../features/count.md))

**Design.** A chip "Count words N". Options: the mode, its options, what to ignore, and a regular expression field applied on Enter or on leaving it.

### Math ([features/math.md](../features/math.md))

**Design.** Answers in the accent colour; terms faintly outlined. `@` or Ctrl+. for the operation list. Variable completion under the caret. Options: Show fractions, Show as improper fraction, Ignore headings, direction.

**Implementation.** Built 2026-12-16, except the options. The core does the editing (`core/src/editor/math.rs`). `view.rs` draws the answers and outlines over the text, a line with an answer keeping room for it with a right indent; an answer isn't in the text, so a selected one is the view's own state (`View::answer_chosen`).

### Paste widget ([features/paste-widget.md](../features/paste-widget.md))

**Design.** Options: Insert Lines, Overwrite Lines, and in cells Back and Forth. While any `:paste` is watching, the tray icon shows it, as the Mac's menu bar icon does.

**Implementation.** What a copy writes, and where, is the core's (`Editor::write_copied`); `app.rs` watches the clipboard with `AddClipboardFormatListener`. *Not there: pictures.*

### Table of contents ([features/table-of-contents.md](../features/table-of-contents.md))

**Design.** A chip listing the headings, the current one faintly highlighted; clicking an entry goes to its heading. From the core's `WidgetResults.headings`.

### Export ([features/export.md](../features/export.md))

**Design.** Ctrl+E or ⋯ ▸ Export…: Windows' save dialog, with Markdown, Plain Text, PDF and HTML as its types. ⋯ ▸ Show in File Explorer selects the note's file.

**Implementation.** `export.rs`. A PDF is the HTML, loaded in a hidden WebView2 (`webview2-com`), which writes it.

### Sync ([features/sync.md](../features/sync.md))

**Design.** Settings ▸ Sync, holding what the Mac's does: address, sign in or invite code, the first-sync question, profile, this PC's name, state, storage, Devices…, Change Password…, Sync Now, Sign Out. The indicator: a faint icon at the bottom right of the front note; click pauses or resumes.

**Implementation.** `sync.rs` and `sync_form.rs`, on the core's `SyncHost` and `SyncClient`, with the device's token (never the password) in Credential Manager. Devices and Change Password open in place (Piper, 2026-12-27), and the username is remembered after signing out. See [long/2026-12-26-windows-sync-and-sharing.md](../long/2026-12-26-windows-sync-and-sharing.md).

### Sharing ([features/sharing.md](../features/sharing.md))

**Design.** Share… in the ⋯ menu and All Notes' right-click menu. A viewer's notes are read-only.

**Implementation.** `share.rs`, and `View::read_only`.

### Live editing ([features/live-editing.md](../features/live-editing.md))

**Design.** Others' carets and selections in their colours with name flags; their badges in the sync indicator; click it for who's there and Pause Syncing for This Note.

**Implementation.** `peers.rs`.

## Changes

- 2026-12-02 — Planned in [old/monorepo.md](../old/monorepo.md).
- 2026-12-04 — Placeholder spec written in the specs reorganisation.
- 2026-12-11 — Plan changed: Qt on the Rust core, shared with Linux ([old/rust-core.md](../old/rust-core.md)).
- 2026-12-14 — The Windows VM for building: SSH by key, and the code pulled from the Mac's checkout through Parallels' shared folder, never pushed from Windows unless there's no other way.
- 2026-12-14 — The spec written out: ground rules, 22 decisions for Piper (with recommendations), technology, storage, building in the VM, and a design for every feature with proposed shortcuts. Nothing decided or built yet. The VM turned out to be ARM64, and its shared folder isn't reachable over SSH yet.
- 2026-12-14 — Decided: the editing rules and undo move into the core as part of the Windows work; Qt Widgets; the LGPL with Qt linked dynamically; `apps/desktop/`; ARM64 and x64; Windows 11 only. The name waits for Piper, before any tester installs the app. The VM pulls from the Mac over SSH (Git only) rather than through the shared folder.
- 2026-12-14 — Decided: the core is called through `cxx` (`uniffi-bindgen-cpp` can't do async or UniFFI 0.33). Qt 6.12.1, moving to each new Qt release about twice a year under the LGPL; the VM's tools installed by `apps/desktop/scripts/setup-windows.ps1`.
- 2026-12-15 — The VM's clone pulls from the Mac; that needs full disk access for Remote Login, since macOS keeps SSH sessions out of `~/Documents`.
- 2026-12-16 — A first editor window on the core's edit API, through `core/cxx`, built with `apps/desktop/scripts/build.cmd`; LLVM added to the VM's tools.
- 2026-12-16 — `install.cmd` installs the app in the VM and starts it on its desktop.
- 2026-12-16 — Smart checklists, on the core's; unchecked circles no longer drawn filled.
- 2026-12-16 — Several cursors, with Alt+click and Alt+drag.
- 2026-12-16 — Math: answers, outlined numbers, Tab between them, the operation and variable lists, Ctrl+. and renaming variables.
- 2026-12-16 — Tables, with cells' text styles.
- 2026-12-16 — Several cursors in a table.
- 2026-12-16 — The editor takes changes from another device in place (`NoteEdit::receive`), keeping the cursors, scrolling and undo; nothing calls it until there's sync.
- 2026-12-20 — The editor merged into `main` (`cross-platform/rust-core/changes-6`); not yet released.
- 2026-12-21 — Stickler is now Goby (`goby.exe`, `%LOCALAPPDATA%\Goby`), before any tester installed it. See [long/2026-12-21-rename-to-goby.md](../long/2026-12-21-rename-to-goby.md).
- 2026-12-21 — The core's fixture tests pass on Windows: `.gitattributes` keeps `format/fixtures/` byte for byte, where `core.autocrlf` had given them CRLF line endings. `build.cmd` (ARM64) now runs the core's `cargo test` too, after the Qt checks, in the environment it sets up (`vcvarsall.bat` and LLVM for `ring`), which a bare SSH session lacks.
- 2026-12-21 — The VM's clone pulls from `~/Documents/GobyNotes`, where the Mac's checkout moved.
- 2026-12-22 — The note is the core's library's (Automerge documents in `%LOCALAPPDATA%\Goby\Notes`), through `core/cxx`'s `Library`, each edit written as it's made; the scratch note is migrated at first launch. See [long/2026-12-22-automerge-library.md](../long/2026-12-22-automerge-library.md).
- 2026-12-23 — `install.cmd`'s scheduled tasks start on battery too, and quitting closes only the installed copy (`quit.ps1`), not any other `goby.exe` (`windows/various/tweaks-2`).
- 2026-12-23 — The rust-core initiative finished and moved to `old/`; Windows' remaining work is tracked here.
- 2026-12-23 — A trial of WPF in Qt's place, waiting for Piper's decision; Linux no longer shares the front end (it will be GTK). See [long/2026-12-23-wpf-trial.md](../long/2026-12-23-wpf-trial.md).
- 2026-12-23 — A second trial, Win32 with RichEdit in Rust (now `apps/windows/`), against the same checks; the decision is still open. See [long/2026-12-23-richedit-trial.md](../long/2026-12-23-richedit-trial.md).
- 2026-12-23 — All Notes tried in Win32 too (`Goby samples` opens it), which also found and fixed faults in the RichEdit trial's editor; still open. See [long/2026-12-23-win32-all-notes-trial.md](../long/2026-12-23-win32-all-notes-trial.md).
- 2026-12-23 — **Decided: Win32 with RichEdit, in Rust, replaces Qt** (Piper). The trial's app is now `apps/windows/`; the WPF code is deleted. Decisions 2–5 and "Technology" changed, and code colouring (17) is open again. The Qt app stays until the new one does what it does.
- 2026-12-23 — The Win32 editor does what the Qt editor does; next is the real library and installing it. Also put right: decisions 2–4 had been written over steps 2–4 of "Next", and still said Qt in their own place. See [long/2026-12-23-win32-editor-matches-qt.md](../long/2026-12-23-win32-editor-matches-qt.md).
- 2026-12-23 — Accents on their own, and typing in Japanese and Chinese, checked with real keys and Windows' input methods; two faults fixed (an accent followed by Return, Tab, Backspace or Escape, and a click halfway through a word). See [long/2026-12-23-win32-editor-matches-qt.md](../long/2026-12-23-win32-editor-matches-qt.md), "Accents, Japanese and Chinese".
- 2026-12-23 — The Win32 app as a program: one running copy, icon, tray, install script (run in the VM, as "Goby-test"), on a copy of the notes; and a write that fails no longer loses anything, in the Qt app too once rebuilt. See [long/2026-12-23-win32-app-itself.md](../long/2026-12-23-win32-app-itself.md).
- 2026-12-24 — The Win32 note window's bar and menus, with title, text size, font, color, star, archive and trash; blank notes are discarded. See [long/2026-12-24-win32-note-bar.md](../long/2026-12-24-win32-note-bar.md).
- 2026-12-24 — Pinning, collapsing with peeking, and window places, kept in the registry by note ID. See [long/2026-12-24-win32-pins-and-collapsing.md](../long/2026-12-24-win32-pins-and-collapsing.md).
- 2026-12-24 — Notes that were open come back at start, by the note's `closed` key, with All Notes unless it was closed by hand. See [long/2026-12-24-win32-pins-and-collapsing.md](../long/2026-12-24-win32-pins-and-collapsing.md), "Coming back at start".
- 2026-12-25 — Checklist widgets in the Win32 app, in place of smart checklists. See [features/checklist-widget.md](../features/checklist-widget.md).
- 2026-12-25 — The rest of All Notes, but for tag colors. A tag is added, renamed or deleted across a note by an edit in the core (`Input::Tags`), so it's undone in one step in an open note's window, and other apps can use it. See [long/2026-12-25-win32-rest-of-all-notes.md](../long/2026-12-25-win32-rest-of-all-notes.md).
- 2026-12-25 — The smart checklists code is gone, from the Qt app too, where checking an item now just ticks it. See [features/checklist-widget.md](../features/checklist-widget.md).
- 2026-12-25 — The feature sections' implementation notes describe the Win32 app; the last ones that named Qt classes are rewritten.
- 2026-12-25 — The Qt app and its bridge (`apps/desktop/`, `core/cxx/`) deleted from the repository (Piper). `files.rs` and `setup-windows.ps1` (without Qt, CMake, Ninja and Python) moved to `apps/windows/`, whose `build.cmd` now runs the core's tests too. The installed app, its tasks and `C:\Qt` are gone from the VM.
- 2026-12-25 — The Windows app is installed as `Goby`, on the real library (Piper); "Goby-test" and its copy of the notes are gone.
- 2026-12-26 — Settings, clicking chips, links to notes and headings, tag colors, find, Ctrl+Tab, highlight colors, HTML on the clipboard, exporting, and images with cropping. See [long/2026-12-26-win32-chips-find-html-images.md](../long/2026-12-26-win32-chips-find-html-images.md).
- 2026-12-26 — Code coloring, sticky headings, reader layout, break-out, spelling, dragging, screens' scales, Windows' text size and contrast themes, with the choices made: see [long/2026-12-26-win32-page-spelling-dragging.md](../long/2026-12-26-win32-page-spelling-dragging.md).
- 2026-12-26 — Sync, sharing, live editing, `:paste` writing copies down, starting with Windows, PDF export, and chips and tables' cells for screen readers. See [long/2026-12-26-windows-sync-and-sharing.md](../long/2026-12-26-windows-sync-and-sharing.md).
- 2026-12-27 — PDFs are made by WebView2 rather than Microsoft Edge itself; the username is remembered after signing out.
- 2026-12-27 — An installer, and updates that go in by themselves (Velopack): see "Installing and updates". Nothing's published.
- 2026-12-29 — `scripts/release-windows.sh` publishes a version, and Windows has a changelog. Nothing's published yet.
- 2026-12-29 — The caret stays lit while typing or clicking, in notes and every text box, then blinks at Windows' own rate: its timer used to run on regardless, so it went out in the middle of typing (`window::rest_caret`).
- 2026-12-29 — A note's window is drawn in one pass (`at_once`), as each `EndDraw` shows what there is so far, and the bar flickered. A click on a button whose menu is open only closes the menu (`window::pick`, for every menu with something to click), as Windows passes that click on. Scrolling stops at a note's end (`View::scroll_by`): going to a heading near the end of a note that all fits left it scrolled, with no way back. The tray icon starts under the taskbar's chevron: Windows 11 leaves showing it to whoever's PC it is, with no way for an app to ask.
- 2026-12-30 — Windows joins the version line at 0.11, not published yet. Its checks pass from that commit, with syncing and sharing against the Rust server. Before the first tester gets it: a try on a real x64 PC.
