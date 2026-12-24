# Trying All Notes in Win32 (2026-12-23)

The question the [RichEdit trial](2026-12-23-richedit-trial.md) left open: Win32 has no modern controls, so can Goby draw the rest of the app itself, and is it good enough? The code is `apps/windows/src/home.rs`, on `windows/various/changes-2`. What counted as a pass was written first (`apps/windows/trial/README.md`).

**Result: yes, it can. It looks and handles like a Windows 11 app, and it's fast.** It took about 1,250 lines of Rust and no new dependency. It also turned up three faults in the RichEdit trial's editor, two of them fixed (below).

Pictures, all of the screen: [list](../../apps/windows/trial/home-list-light.png), [dark, with the menu](../../apps/windows/trial/home-menu-dark.png), [grid](../../apps/windows/trial/home-grid-light.png), [dark grid](../../apps/windows/trial/home-grid-dark.png).

## Results

| Check | Result |
|---|---|
| Correct after each of 2,000 random actions | **Pass** |
| 2,000 notes on screen, once loaded (500 ms) | **Pass**: 126–257 ms |
| A frame of scrolling (8 ms, median) | **Pass**: list 2.9 ms, grid 1.6–6.2 ms; the worst frames, 14–53 ms, would show |
| A letter of a search (50 ms, median) | **Pass**: 16–21 ms |
| Dark mode, accent colour, icons, rounded corners | **Pass** |
| Mica | **Not seen**: Windows shows its plain colour instead in the VM, though transparency is on. To check on a real PC |
| Everything by keyboard, with the focus showing | **Pass** |
| Screen readers: names, choosing, focus | **Pass** through UI Automation; not tried with Narrator |
| Search box: dead keys, clipboard, undo | **Pass**, with real key presses |

Real key presses and mouse movements also opened the menu, dragged a note onto Archive, and opened a note, typed in it and closed it.

**The core takes 2.5–4.4 s to load 2,000 notes** in the VM, before any of this. That's the same whatever the app is built with, and needs looking at.

## What it takes

- **Everything is one list of parts**, each with a place and a name: what's drawn, pressed, focused and read out. That's what keeps it small.
- **Windows still gives** the frame, snapping, the right-click menu, the message box, Mica, the accent colour and the icon font. The search box is RichEdit again, doing its own editing (`field.rs`, 51 lines).
- **Screen readers cost 207 lines** (`elements.rs`), and more for each new kind of control.
- **A card in the grid is the editor itself**, drawn into a small picture: about 3 ms each.

## Drawbacks

- **Settings needs controls that aren't here yet**: switches, drop-downs, sliders, a shortcut recorder. Each has to be drawn, given the keyboard and described to screen readers. WPF has most of them.
- **Dark menus need an undocumented call** (`SetPreferredAppMode`), which many apps use. Without it they're light.
- **Not done:** high contrast, Windows' text-size setting, a window moved between screens of different scales, animation, a sidebar that scrolls, tooltips. WPF gives several of these.

## Faults found in the RichEdit trial

Its checks compared RichEdit's data, and its pictures were made over SSH, where the screen's scale is always 100%. The VM's screen is at 200%.

1. **The editor was unusable on a scaled screen**: text at half size, markers at full size. The copy left open for Piper had this. RichEdit lays out in the screen's pixels but draws in the target's units, so the target's DPI has to be set around `TxDrawD2D` (`host::draw`). **Fixed.**
2. **Markers were out of place after a resize**, until the next redraw. `TXTBIT_EXTENTCHANGE` is needed too. **Fixed.**
3. **Plain emoji (👍) were black.** Only joined ones (👩‍👩‍👧) had colours, and the check used one of those. Naming the font fixes most. **⭐, ✅, ⚡ and other emoji below U+3000 are still black** unless U+FE0F follows: RichEdit won't use the font with colours for them. Goby could draw them over it, as it does chips.

A check now photographs a real note window and looks for each line's text where RichEdit says it is.

**Typing speed is less even than first reported.** Medians in a 44,000-character note were 2.3–5.8 ms in most runs, but 7–11 ms for a list-heavy note measured late in a run, over the 8 ms limit. After 22 s idle the same note stayed at 4–5.5 ms, so it doesn't build up with typing. The cause wasn't found, and the VM's own speed varies. To measure on a real PC.

## Recommended

*Piper chose RichEdit and Win32 the same day; the two checks below are still to do.*

**Still RichEdit and Win32**, with less of a lead than before. All Notes was the main doubt, and it went well. Against it, RichEdit has now surprised us eight times, and it will again.

Before committing: compose Japanese by hand, and run both trials on a real PC, for typing speed and Mica. If either goes badly, WPF is still there, with no colour emoji at all.
