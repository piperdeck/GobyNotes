# Pinning, collapsing and window places in the Win32 app (2026-12-24)

Built to decision 15 as recommended (per device), and to [features/pinning.md](../features/pinning.md) and [features/collapsed-notes.md](../features/collapsed-notes.md), with the Mac's timings. Piper hasn't confirmed the shortcuts: Ctrl+Shift+P pins, Ctrl+Shift+M collapses.

## What's kept, and where

`places.rs`: `HKCU\Software\<app>\Notes`, a value for each note ID, with its place, its open size, `pinned` and `collapsed`, as JSON. `<app>` is `Goby-test` until the switch; the checks, and an app given `GOBY_NOTES_DIR`, use `Goby-checks`. The note's own `frame`, `pinned` and `collapsedToBar` are the Mac's: neither followed nor changed. It's written when a window is moved, sized, pinned, collapsed or closed, and removed when the note is deleted here. A place that's no longer on a screen isn't used.

## How a note collapses

- The window is really made smaller, a few pixels at a time (`Glide`), from a timer handled outside the window's own borrow: sizing sends the window messages it must be free to answer.
- **Windows' limits on small windows:** a window with a title bar can't go below 51 pixels, whatever `WM_GETMINMAXINFO` says, so a collapsed note keeps `WM_WINDOWPOSCHANGING` from Windows; and `WM_NCCALCSIZE` leaves room for a title bar, so the bottom edge is worked out here.
- **Dragging:** Windows runs a loop of its own inside `WM_NCLBUTTONDOWN`. If the window hasn't moved when it returns, it was a click. An open one is shut in `WM_MOVING`.
- A strip that Windows makes bigger (Win+Left, say) is open for good.
- Coming to a strip without a click (Alt+Tab, the taskbar, All Notes) opens it. *To watch:* whether Windows gives a pinned strip the focus when another program's window closes, which would open it too.

## Coming back at start

- **What's open** is the note's own `closed` key, as on the Mac (`format/NoteFormat.md`), not something kept per device: it will sync, so a note open on the Mac opens here too. Opening a note removes it, closing sets it, and a note put back or unarchived from All Notes gets it, since it has no window. Neither changes `modifiedAt`.
- **Goby ending isn't closing** (`Home::leaving`): Quit and Windows shutting down close the windows but leave the notes open, blank ones too. After a crash they're still open as well.
- They open without being activated (`home::reopen`), so a strip stays a strip; then the last changed that isn't one goes in front.
- **All Notes** follows the Mac's rule: it shows at start unless it was closed by hand (`AllNotesOpen` in `HKCU\Software\<app>`), and always when no note was open. Its own place isn't kept yet.
- An archived note that was open doesn't come back, as on the Mac.
- `Goby samples` opens none of its notes at start.
- *At the switch to the real library:* a note without `closed` counts as open. The Qt app never wrote the key, so count them first.

## Not yet

Moving between screens of different scales; Ctrl+Tab.
