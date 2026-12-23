# Trying Win32 with RichEdit for Windows (2026-12-23)

The second candidate to replace Qt, after [WPF](2026-12-23-wpf-trial.md): Windows' own text control, RichEdit, with its Text Object Model, and everything in Rust. Same note, same checks. The code is `apps/windows-win32/`, on `windows/various/changes-2`; the Qt app wasn't touched.

> **Corrected the same day**, by the [All Notes trial](2026-12-23-win32-all-notes-trial.md): as first reported, the editor was broken on a scaled screen (now fixed), and only joined emoji had colours (now most do). The table is corrected; typing speed has a caveat there.

**Result: it passes everything that could be tested, with most emoji in colour, which WPF can't do. What it lacks is everything around the text: Win32 has no modern buttons, lists or settings pages.** Composing Japanese and using the mouse are still to be tried by hand. *Piper decides.*

## What was built

About 1,550 lines of Rust, and 570 of checks. It has what the WPF trial had, and a screen reader can find the text. It calls the core directly: no bridge, no UniFFI and no .NET. Microsoft's `windows` crate is the only new dependency.

RichEdit runs without a window of its own (`ITextServices2`) and draws with Direct2D. Goby draws the markers, chips, tables, chevrons and caret into the same picture.

## Results, beside WPF's

| Check | RichEdit | WPF |
|---|---|---|
| Matches the core after each of 3,000 random edits | **Pass**, checked against RichEdit's own text and formatting | **Pass** |
| Typing, 44,000 characters (8 ms or less) | **Mostly**: 2.3–5.8 ms at the median, worst 102 ms; 7–11 ms late in some runs | **Pass**: 2–4.5 ms, up to 7.2 ms, worst 87 ms |
| Opening that note | 0.07–0.13 s | up to 0.4 s |
| Layout | **Pass**: [light](../../apps/windows/trial/richedit-light.png), [dark](../../apps/windows/trial/richedit-dark-end.png) | **Pass**, but for emoji |
| Colour emoji | **Most**; ⭐, ✅, ⚡ and other older ones are black | No |
| Dead keys, clipboard, snapping, with real key presses | **Pass** | **Pass** |
| Composing Japanese | Simulated only | Simulated only |
| A screen reader finds the text | **Yes** (chips are blank, cells aren't there) | Not checked |
| Memory in use, trial note open | 37 MB | 83–117 MB |
| The program | One 6.3 MB file | 10 MB, and needs .NET installed or shipped |

The typing times don't compare exactly: RichEdit's go up to the picture being handed to the screen, WPF's stop before its render thread. Both are from the ARM64 VM. Nothing ran on x64, a real PC, or a Windows other than the VM's (msftedit 10.0.26100).

## Drawbacks

- **No interface to build on.** All Notes, Settings, menus, search and the lists while typing would be drawn by Goby, each with its own keyboard use, dark mode and screen-reader support. WPF gives most of that, if unfinished. The trial doesn't say what this costs.
- **RichEdit is closed.** Its oddities can only be worked around; the trial met five (below). Against that, it ships with Windows and Microsoft keeps it working.
- **Input methods change RichEdit's text directly.** When one finishes, Goby compares the text with the core's, takes the change out and types it through the core. That works in simulation.
- **The ⋯ after a folded line takes up no room**, so it can cover the end of a line that just fits.
- Several cursors would be Goby's to draw, as with WPF.

## Learned

- **Colour emoji** need `EM_SETTYPOGRAPHYOPTIONS` with `TO_DISPLAYFONTCOLOR` (0x2000), Direct2D, and the font named on them (`style_emoji`).
- **Positions match the core's** one for one: `\r` for `\n`, `\v` for U+2028, and `InsertImage` for an object, whose picture has U+FFFC as its character. A clear picture of the right size keeps the room that Goby draws in.
- **Tabs are hidden text**, with the indent on the paragraph. **A fold is hidden text** too, from the end of its line to the end of the last line in it. RichEdit then takes the paragraph's looks from that last line, so it's given the folded line's.
- **Oddities:** it crashes if asked for its selection before it's activated, or if let go of before its own objects are. `SetFont2` and `SetPara2` aren't implemented (`SetFont` and `SetPara` are). `EM_SETZOOM` scales text and the space above a paragraph, but not indents. It doesn't tell of every change it makes.
- **The `windows` crate** leaves out the IDs of `ITextHost2` and `ITextServices2`, and all of `IRicheditWindowlessAccessibility`; `host.rs` and `access.rs` supply them.
- **A bug in both trials:** an empty line that has a fold of its own, inside another fold, counted as a second one. It's fixed here (`put_in`); WPF's `RefreshStructure` still has it.

## Recommended

**RichEdit for the text.** It's the better editor of the two, it answers the reason for leaving Qt (no licence terms, and no framework to keep up with), and Linux on `gtk4-rs` could share its Rust.

Before committing to it:

1. **Try Japanese and the mouse by hand** (`scripts/try.cmd` opens the note on the VM's desktop).
2. **Build All Notes as a small trial**, since that's where WPF is ahead. *Done: [it went well](2026-12-23-win32-all-notes-trial.md).*

If it's chosen, UniFFI goes back to 0.33, `core/cxx`'s file storage (`files.rs`, which this borrows) moves in, and `apps/desktop/`, `core/cxx/` and the WPF trial go once it does what the Qt app does.
