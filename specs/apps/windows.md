# Goby for Windows

**Started 2026-12-16**, merged into `main` on 2026-12-20 (not released): one note's editor window on the core's edit API ([old/edit-api.md](../old/edit-api.md), its design and history). It was built in Qt, and is being built again in Win32 ("The app", below). Otherwise this spec is the design to build from: what's decided, what Piper still has to decide ("Decisions"), and a section per feature. It was [rust-core](../old/rust-core.md)'s step 7 (the initiative finished on 2026-12-23 with this still under way), and is the roadmap's step 3 (`specs/project.md`). What this spec proposes, the shortcuts included, is Claude's suggestion until Piper confirms it.

**The front end is Win32 with RichEdit, in Rust, on the core directly** (Piper, 2026-12-23), in place of Qt, over Qt's licence and upkeep. It was chosen after trials of it and of WPF: [WPF](../long/2026-12-23-wpf-trial.md), [RichEdit](../long/2026-12-23-richedit-trial.md), [All Notes in Win32](../long/2026-12-23-win32-all-notes-trial.md). Linux gets GTK, not this front end. **The Qt app (`apps/desktop/`, `core/cxx/`) stays installed, beside this one, until the new app does all it does; then both folders are deleted.**

## The app (`apps/windows/`)

`CLAUDE.md` there says how to build it. It opens a copy of the notes, `%LOCALAPPDATA%\Goby-test\Notes`, and is installed in the VM as "Goby-test", beside the Qt app. What it has:

- **The note:** everything the Qt editor does: every text feature (lists, checklists, headings, folding, quotes, code, formatting, several cursors, copy and paste), tags, stamps, links (an address only), widgets with their values, math, and tables, with the Qt app's shortcuts (below); and input methods, screen readers, light and dark, in a frameless window that snaps. **Missing, as in Qt:** images, code colouring, clicking chips, find, HTML on the clipboard.
- **All Notes:** the sidebar with tags, search, sorting, list and grid, choosing several, the right-click menu, dragging onto Archive and Trash, opening and making notes; tags sorted, dragged into an order, renamed and deleted in every note; Add Tag and Color on notes; sorting by date stamp; Empty Trash and the 30-day purge; and its place, layout and orders come back.
- **The note window's bar and menus:** formatting, text style, font, color, text size, title, star, archive and trash: see [long/2026-12-24-win32-note-bar.md](../long/2026-12-24-win32-note-bar.md).
- **Pinning, collapsing and window places**, kept on the device: see [long/2026-12-24-win32-pins-and-collapsing.md](../long/2026-12-24-win32-pins-and-collapsing.md).
- **The program:** one running copy, the icon, and a tray icon that keeps it running: see [long/2026-12-23-win32-app-itself.md](../long/2026-12-23-win32-app-itself.md).

**Next, in this order** (*Claude's suggestion*):

1. ~~What the Qt editor does and this doesn't.~~ **Done 2026-12-23:** see [long/2026-12-23-win32-editor-matches-qt.md](../long/2026-12-23-win32-editor-matches-qt.md).
2. **The app itself:** built and installed 2026-12-23, on a copy of the notes. Left: the switch to the real library in `%LOCALAPPDATA%\Goby\Notes`. Then the Qt app can go, once Piper agrees and `core/cxx/src/files.rs` (which this app includes) has moved.
3. ~~The note window's bar and menus~~ (decisions 10–12), **done 2026-12-24.** Pinning, collapsing and window places (decision 15) too, and notes that were open coming back at start. The rest of All Notes too, 2026-12-25, but for tag colors, which wait for the settings (they're a synced one).
4. **Settings, sync**, and what's left of the first tester build (decision 22).

**Still to check:** a real PC (typing speed, Mica, x64). **Known faults:** ⭐, ✅, ⚡ and other emoji below U+3000 are black; in a long note or a big table, some presses take over 8 ms (the median is 3–5); high contrast, Windows' text size and moving between screens of different scales aren't handled.

## The Qt app (2026-12-16, being replaced)

`apps/desktop/` (`CLAUDE.md` there says how to build): `goby.exe [note id]`, one window on a note of the core's library (the one given, else the last open, else a new one), each edit written into it as it's made; no All Notes, settings, sync or note window chrome yet.

- **What works:** every text feature (lists, checklists, headings, folding, quotes, code, formatting, several cursors, copy and paste), tags, stamps, links (an address only), widgets with their values, math, and tables. **What's missing** is under each feature below: images, code colouring, clicking objects, find, and everything around the note (All Notes, settings, sync, the note window's own bar).
- **`NoteEdit`** (a `QTextEdit`) sends keys, typed text and an input method's finished text to the core's `NoteEditor` (`core/cxx`) and applies the changes it gives back, and nothing else changes its document: a stray change (a Qt default not caught) reloads it from the core. Its own undo is off. Each character's formatting kinds and each line's data are kept on the document's formats (`KindsProperty`, `StyleProperty`…), and objects' JSON on their U+FFFC (`Objects.h`).
- **Learned:** Qt restarts its caret's blink only for keys it handles itself, so the editor draws its own caret (steady while typing, blinking after a pause). Lines a change touches are laid out again (`markContentsDirty`), or an emptied line keeps a caret sized for no font. Folded lines are invisible blocks, and the caret is kept out of them by hand (`skipHidden`), stopping past a ⋯ where it's drawn. `ring` needs clang for ARM64, and with clang on the path CMake must be told to use MSVC (`build.cmd`).
- **Shortcuts built:** those proposed under Formatting, Highlights (yellow), Headings, Lists, Quotes, Code (inline), Checklists, Indentation (Alt+↑/↓, Ctrl+]/[), Copy and paste, Links (Ctrl+K, an address only), Editing (Ctrl+Z, Ctrl+Y, Ctrl+Shift+Z, Ctrl+Shift+K, Ctrl+Backspace/Delete for words), plus clicks on checklist circles, fold chevrons and ⋯.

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
3. **The core is called directly, as a Rust crate. Decided 2026-12-23**, replacing the `cxx` bridge (2026-12-14), which goes with the Qt app.
4. **No Qt, so no LGPL. Decided 2026-12-23**, replacing Qt linked dynamically (2026-12-14). RichEdit, Direct2D and the rest come with Windows; Microsoft's `windows` crate (MIT or Apache 2.0) is the only dependency besides the core's.
5. **The app's folder is `apps/windows/`. Decided 2026-12-23**, replacing `apps/desktop/`, which was shared with Linux.
6. **The name: Goby.** Renamed from Stickler on 2026-12-21 ([old/rename-to-goby.md](../old/rename-to-goby.md)), before any tester installed the Windows app, so testers' PCs only ever get the final values: the app ID, the install and data folders (`%LOCALAPPDATA%\Programs\Goby`, `%LOCALAPPDATA%\Goby`), the Velopack package ID and the Credential Manager entry use Goby (`app.gobynotes.*` where an ID is reverse-DNS). The installer registers both `goby://` and `stickler://`, since notes from before the rename hold `stickler://` links.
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

16. **PDF and HTML export.** The Mac prints HTML with its stylesheet through WebKit. The options: WebView2 (Windows' own Edge engine, next to nothing to ship), or drawing the PDF ourselves (export stylesheets wouldn't work). *Recommended: WebView2*.
17. **Code colouring.** The Mac runs highlight.js in JavaScriptCore. *Open again without Qt's `QJSEngine`:* highlight.js in a small JavaScript engine (its colours would match the Mac's), or a Rust highlighter (which wouldn't, unless the Mac moved to it too).
18. **Link chips' titles and icons.** The Mac uses LinkPresentation, Android its own `LinkFetcher`. *Recommended: fetch them in the core*, so Windows, Linux and iOS share it and Android can move to it.
19. **Spelling and smart quotes.** *Recommended: Windows' own spell checker (`ISpellChecker`)*, underlining as Windows' apps do, with suggestions at the top of the right-click menu. Windows has no system-wide smart quotes, so *recommended:* a Goby setting under Settings ▸ General, off to start with; auto-pairing pairs curly quotes when it's on, as on the Mac.
20. **Image formats.** *Recommended:* Windows' own decoders (WIC), which read PNG, JPEG, GIF and WebP, and HEIC (photos from iPhones and Macs) where Windows' HEIF extension is installed; and Direct2D for SVG, which draws most of it. An image that still can't be read shows a placeholder with its file name and is kept unchanged (ground rule 1). PDF images can wait.
21. **Distribution.** Velopack is decided ([initiatives/ota-updates.md](../initiatives/ota-updates.md)): a per-user install in `%LOCALAPPDATA%`, updated in the background. The Microsoft Store is an alternative that signs the app for free, which would also keep SmartScreen quiet. *Recommended: Velopack now; look at the Store again when code signing comes due* (`project.md`, "Getting it to testers").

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
- The core keeps it: the app calls its `NoteLibrary` directly, with a `LibraryHost` that keeps each key as a file, written beside and moved over it (`core/cxx/src/files.rs`, which moves here when the Qt app goes). Until the switch, it's on a copy in `%LOCALAPPDATA%\Goby-test\Notes`.
- *(The Qt app only.)* It goes through `core/cxx`'s `Library` (`open_library`). The `scratch.json` from before the library is moved in as a note file at first launch, which the core migrates and backs up in `json-backup\`. *Shortcuts: its `changed` and `links_changed` do nothing until Windows syncs and has note chips, and stamps are searched as ISO dates.*
- `GOBY_NOTES_DIR` points the app elsewhere, for tests, as on the Mac.
- Window places and pins are kept per device in the app's settings, by note ID (decision 15).

## Building and testing

Code is written on the Mac; Windows only pulls and builds. Never commit or push from Windows unless there's no other way, and then only to a branch of its own (`git push origin HEAD:windows/<something>`), never to the branch checked out on the Mac, then merge it on the Mac.

- **The VM:** Windows 11 on ARM64 (build 26300), in Parallels, on Shared networking, at `10.211.55.18`. Log in from the Mac with `ssh wvm`, which needs no password. OpenSSH Server runs in it, with an inbound firewall rule for port 22 on every profile. The account (`piperdeck`) is an administrator with no password, so SSH only works by key: the Mac's `~/.ssh/id_ed25519.pub` is in `C:\ProgramData\ssh\administrators_authorized_keys` (ASCII, permissions for Administrators and SYSTEM only). SSH's shell is `cmd`.
- **The code:** the VM's clone pulls from the Mac's checkout over SSH, so `origin` in the VM is `piperdeck@10.211.55.2:/Users/piperdeck/Documents/GobyNotes` (the Mac on Parallels' network), not GitHub. Parallels' shared folder works in File Explorer but can't be reached from SSH sessions, where builds run. The Mac's Remote Login is on, with "Allow full disk access for remote users" (System Settings ▸ General ▸ Sharing ▸ Remote Login ⓘ): without it macOS keeps SSH sessions out of `~/Documents`, and Git in the VM reports the checkout as "not a git repository" (a symlink from outside Documents doesn't get round it). The VM's own key (`C:\Users\piperdeck\.ssh\id_ed25519`, no passphrase, comment `wvm-git`) is in the Mac's `~/.ssh/authorized_keys`, limited to Git: `command="/usr/bin/git-shell -c \"$SSH_ORIGINAL_COMMAND\""`, with no forwarding and no terminal. So the VM can fetch (and push, if it ever must) but can't open a shell on the Mac. To build a branch: `git fetch`, then `git switch <branch>` (or `git pull`), in the VM's clone.
- **Parallels pauses the VM** when no Windows app is active ("Pause idle"), and SSH sessions don't count, so a long install or build over SSH stops halfway. Turn it off in the VM's Configure ▸ Options ▸ Optimization. `prlctl resume` needs Parallels' Pro edition, so a paused VM is resumed from its window.
- **Tools:** `apps/desktop/scripts/setup-windows.ps1` installs everything and clones the Mac's checkout into `C:\src\stickler` (run it as an administrator; safe to run again, skipping what's installed): Python 3.13, Git for Windows, CMake, Ninja, LLVM (clang, which `ring` needs for ARM64), Rust (`rustup`, with the `aarch64-pc-windows-msvc` and `x86_64-pc-windows-msvc` targets), Visual Studio Build Tools 2022 (C++ for ARM64 and x64, and the Windows SDK), and Qt 6.12.1 for both processor types in `C:\Qt\6.12.1\msvc2022_arm64` and `msvc2022_64`, with `qtimageformats` (SVG is in the base). Qt comes from `download.qt.io` through `apps/desktop/scripts/get-qt.py`, which checks each archive's SHA-1: `aqtinstall` 3.3.0 can't find x64 packages since Qt moved them into per-compiler folders, and Qt's own installer needs an account. On a fresh VM, copy the two scripts across with `scp` first, since there's no Git to clone with.
- **The Qt app on the desktop:** a program started over SSH runs in a session with no desktop, so builds and tests run over SSH (`QT_QPA_PLATFORM=offscreen` for tests and snapshots) but nothing shows on screen. To install and relaunch the app where Piper sees it, `apps\desktop\scripts\install.cmd` builds it, quits it cleanly, installs it in `%LOCALAPPDATA%\Programs\Goby` with Qt's DLLs, and starts it, quitting and starting through scheduled tasks that run in Piper's signed-in session (`schtasks /create /it`, then `schtasks /run`), set to start on battery too. Quitting closes only the copy it installed (`quit.ps1`, copied beside it), so another program called `goby.exe` is left alone.
- **The new app** needs only what `setup-windows.ps1` installs, and none of Qt: `apps\windows\scripts\build.cmd` builds and checks it over SSH, `live.cmd` runs the checks that need the desktop (real keys, the mouse, screen readers, pictures of the screen, speed), and `try.cmd` opens it there on sample notes (`try.cmd notes`: on the copy of the real ones). `install.cmd` installs it beside the Qt app. **Pictures made over SSH are always at 100% scale**, so how it looks is judged from `live.cmd`'s.
- **Checks (the Qt app):** the core's own tests (`cargo test`); the format fixtures loaded and saved byte for byte; Qt Test checks of the editor through real windows, offscreen. Typing speed measured as on the Mac (a 44,000-character note, 8 ms a keystroke).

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

**Design.** As on the Mac: Settings ▸ Appearance ▸ Reader Layout, a maximum line length, and the contents list in the margin. Not in the first build (decision 22).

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

**Implementation.** In the Win32 app only (`checklist.rs`): the Qt app shows the widget as one it doesn't know. The list has a `View` of its own on the core's list editor, laid over the room RichEdit keeps, and what it's asked waits in `View::wanted` for the note's to do, so undo is the note's. Creating them automatically is always on, until there are settings. *Not there: selecting Done's text; images as items show as chips. Not run: the live checks' checklist part, input methods, a screen reader.*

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

**Design.** At the top of the right-click menu when there's a selection; no shortcut. The new note opens beside the one it came from. Not in the first build (decision 22).

### Tags ([features/tags.md](../features/tags.md))

**Design.** Typing `#` opens a list under the caret with `Create "name"` on top: ↑ and ↓, Enter or Tab, Escape. Click a tag to colour it.

### Links ([features/links.md](../features/links.md))

**Design.** Ctrl+K inserts or edits a link; right-click a chip to edit its title, address or icon. Hovering a chip shows its address; clicking opens it (the browser, or the note). Titles and icons come from the core (decision 18).

### Links to notes and headings ([features/heading-links.md](../features/heading-links.md))

**Design.** Suggestions under the link editor's address field; right-click a heading ▸ Copy Link to This Heading; ⋯ ▸ Copy Link to This Note. `goby://` links (and `stickler://` ones, from before the rename) from other apps open the note: the installer registers both protocols for the current user (`HKCU\Software\Classes\goby` and `…\stickler`).

### Images ([features/images.md](../features/images.md))

**Design.** Paste, or drag from File Explorer or a browser. Drag an edge or corner to set the maximum width; double-click to fill the width. Click selects (Delete removes, Ctrl+C copies). Right-click: maximum width, fill width, crop, alignment, background, Copy Image, Save Image As…. Formats: decision 20.

**Implementation.** Decoded images in a size-limited cache, drawn from copies decoded at about the size they're shown, as the Mac learned to ([macos.md](macos.md), "Images"). Animated GIF and WebP frame by frame through WIC (*proposed*, in place of Qt's `QMovie`).

### Image cropping ([features/image-cropping.md](../features/image-cropping.md))

**Design.** Right-click ▸ Crop; Enter keeps, Escape cancels; Shift keeps the shape. Not in the first build, which shows crops made elsewhere and keeps them.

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

**Implementation.** Where a copy goes is the core's (`paste_edit`, `cell_paste_step`); the clipboard is watched with `AddClipboardFormatListener`.

### Table of contents ([features/table-of-contents.md](../features/table-of-contents.md))

**Design.** A chip listing the headings, the current one faintly highlighted; clicking an entry goes to its heading. From the core's `WidgetResults.headings`.

### Export ([features/export.md](../features/export.md))

**Design.** Ctrl+E or ⋯ ▸ Export…: Windows' save dialog, with Markdown and Plain Text as its types, and PDF and HTML once decision 16 is built. ⋯ ▸ Show in File Explorer selects the note's file.

### Sync ([features/sync.md](../features/sync.md))

**Design.** Settings ▸ Sync, holding what the Mac's does: address, sign in or invite code, the first-sync question, profile, this PC's name, state, storage, Devices…, Change Password…, Sync Now, Sign Out. The indicator: a faint icon at the bottom right of the front note; click pauses or resumes.

**Implementation.** The core's (`SyncHost` over the library, `SyncClient`), with the token in Credential Manager.

### Sharing ([features/sharing.md](../features/sharing.md))

**Design.** Share… in the ⋯ menu and All Notes' right-click menu. A viewer's notes are read-only.

### Live editing ([features/live-editing.md](../features/live-editing.md))

**Design.** Others' carets and selections in their colours with name flags; their badges in the sync indicator; click it for who's there and Pause Syncing for This Note.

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
