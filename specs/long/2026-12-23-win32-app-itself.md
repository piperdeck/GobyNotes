# The Win32 app as a program (2026-12-23)

Step 2 of "Next" in [apps/windows.md](../apps/windows.md): the library, one running copy, the icon, the tray and the install script. It runs beside the Qt app until Piper agrees to the switch.

## The notes

- Until the switch it opens **a copy** of the VM's notes, `%LOCALAPPDATA%\Goby-test\Notes` (copied 2026-12-23, checked file by file), so the Qt app's are never touched. `GOBY_NOTES_DIR` still points it elsewhere. Two apps on one library would each write over the other's changes.
- **A write that fails is kept** (`core/cxx/src/files.rs`, which the Qt app shares). Before, a failed write was only logged, and the older chunks a snapshot replaces were then removed, which could lose a note. Now writes and removals wait in order until the disk takes them, and reading gives what's waiting. Each is tried for about 0.3 seconds first, since virus scanners hold files. The app tries again every 2 seconds, says so once, and asks before quitting with anything unsaved.
- **A file that's there but can't be read** stops the app from starting, with a message, as saving over notes read without it could lose what it held.

## The program (`src/app.rs`)

- **One copy for each notes folder**, held by a named lock. A second hands its request to the first and ends.
- `Goby [new | quit | note id | note file | samples]`: nothing opens All Notes.
- **The tray icon**, as decision 9 recommends (not confirmed): a click opens All Notes; its menu has All Notes, New Note and Quit Goby. Closing All Notes hides it, and Goby goes on. Windows 11 puts a new icon behind the taskbar's `^`, and only the user can move it out. Starting at sign-in waits for Settings.
- When Windows shuts down, open notes are closed and written.
- **The icon** (`goby.ico`) is made from the Mac's `AppIcon.icns`, trimmed, at eight sizes. `build.rs` puts it in with the Windows SDK's `rc`.

## Installing

`apps\windows\scripts\install.cmd` puts it in `%LOCALAPPDATA%\Programs\Goby-test`, as "Goby-test" in the Start menu, beside the Qt app. Run in the VM on 2026-12-23, first with nothing there and then over the running copy, which it quit and replaced.

## Checked

Two new checks: storage that refuses a file for a while; and `Goby.exe` itself (a second copy hands over, what's typed is there after a kill and after Quit). On the desktop it opened the copied note, with its icon in the tray's overflow. The tray's menu, the shutdown message and the "can't save" messages haven't been tried by hand.

## At the switch

Only once Piper agrees: `notes_folder` in `app.rs` and `NAME` in `install.cmd` become `Goby`; the notes are backed up first; `files.rs` moves here; `apps/desktop/` and `core/cxx/` are deleted.
