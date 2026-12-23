# Android performance and audit (2026-12-22)

Branch `android/various/improvements`. Typing in "Goby TODO" (18,400 characters, 325 lines, 311 line styles, 5 folds) on the phone was unusable, and All Notes dropped frames. Measured with `TypingPerf` on the `stickler` emulator (debug build, as on Piper's phone), which now has a note of that shape as well as the 44,000-character one, reports the time to open, and checks the layout after typing matches a fresh one.

| | before | after |
|---|---|---|
| keystroke, 19,000 characters | 297 ms | 13–16 ms |
| keystroke, 44,000 characters | 734 ms | 21 ms |
| typing pause's save, main thread (19,000) | ~330 ms | ~30 ms |
| core's save of `modifiedAt` alone (host, release) | ~240 ms | a few ms |
| opening (19,000, warm) | ~140 ms | ~100 ms |

## What was slow, and what changed

- **The Styler set every display span again after each keystroke** (100 ms just removing them), and Android lays out the text under each span set or removed. It now works out the spans it wants and changes only those that differ, by a `key` each display span gives for how it looks. A folded line's `Hidden` is set again after any replacement set inside it, so it stays the one Android uses.
- **The layout laid out again every span after the caret on each keystroke.** `SpannableStringBuilder` reports every span an edit moves, and `DynamicLayout` lays out the text under each one that can change the layout (sizes, typefaces, replacements, `LineMarker`) twice. Those moves change nothing the layout doesn't already shift itself, so `NoteText` gives `DynamicLayout`'s watcher a stand-in that passes on everything but pure moves of spans wholly after the edit (matched by the class name `android.text.DynamicLayout$ChangeWatcher`; if it ever changes, nothing is filtered and it's only slower). The stand-in's own watcher is what the layout is given back when it asks for its watchers.
- **Fold chevrons** were 325 calls into the core a keystroke; now `foldSections` given every paragraph, once.
- **The debug build's checks** (`verifyCore` serialises the whole note) ran up to 20,000 characters; now 4,000, since the debug build is the one used every day.
- **The core's full save** read the note's whole text back out of its document twice, diffed it and rewrote every line's block, then read the note again, even when only `modifiedAt` changed (the app's save of the open note after each pause, and the Mac's window save). `write_into` now writes a save whose content keys are the note's already as an editor's edit is (`save_edit` with no splices), and doesn't write the cache while an editor has the note open (it's written when the editor closes; a stale one is noticed by its chunks). A debug assertion checks the documents read as the note saved, and `saving_only_other_keys_keeps_the_content` reloads them.
- **The app's save** built the saved note again through an editable just to compare it, and normalised the note again to set `modifiedAt`. The note the editor last wrote is known to be what writing it again gives, and `Note.modified` sets the date alone.
- **EditorScreen recomposed on every keystroke**, since it read the change and selection counters itself.
- **Each frame** walked back through every paragraph for sticky headings and drew every chevron in the note; now a heading list made once per restyle, and only the chevrons on screen.
- **All Notes** decoded each card's image again whenever it scrolled back into view, and asked the core for each card's summary on the main thread; both are cached now, and lists are sorted by keys read once.
- **Opening** built a styled copy of every character to place the objects (`Styled.objectsOf` now), normalised the whole note to hand it to the core, and looked up three spans for each paragraph.

## Dead code removed

What the core took over and nothing called any more: the Kotlin Markdown paste (`Paste.convert`, highlights, stamps, widget lines, `parseStamp`), `WidgetText`, `Headings` and `NoteHeading`, `NumberedLists.typedStart`, `TableModel`'s row and column edits, `TagParser`'s span finding, `Styler.numberLabel`, and smaller helpers, with the tests that only covered them.

## Then, the same day

- **A typing pause sets `modifiedAt` off the main thread.** The core's `NoteLibrary.touch` sets it on the note open in a library editor, on the writer thread after the edits waiting there, when the content changed since the last touch (or the opening), and writes nothing else, so it can't undo a change that came in meanwhile and nothing has to be paused for it. The app hears of it as of a change and takes it in as one (a catch-up that finds nothing new); sync is told as of an edit. Explicit saves (menus, leaving) are as before.
- **The Styler styles only what changed.** Spans that depend on more than their paragraph (code blocks, quotes, math's answers, folds; `Display.whole`) are worked out for the whole note; the rest for the paragraphs the edit touched (`NoteText.restyled`) and those whose numbered label changed, and for every paragraph when the code blocks or folds changed. A debug build checks every restyle of a note up to 4,000 characters against styling every paragraph; `EditorTest.stylingOnlyWhatChangedMatchesStylingItAll` aims at the edits that change other paragraphs. 10.5 ms a keystroke at 19,000 characters, 14 ms at 44,000 (emulator).
- **Images are decoded off the main thread.** A line is measured from the image file's header (turned upright by its EXIF orientation), the picture decoded on a thread of its own, and its span set again when it's ready. Before its first layout, the editor measures blocks at the screen's width less its padding (it had used the whole screen's, drawing images too large until something measured them again).
- **The Mac checks' "couldn't save"** was checks removing their library folders while the core's writer was still writing (on `main` too); they now wait (`removeLibrary`).

## The freezes left (same day)

Typing in Goby TODO on the Pixel still froze for 1.2–2.3 s at a time while the Mac had the note open. An editor's edit to documents that had moved on since its text (a change from elsewhere, or the pause's touch) was written into a fork of them at the editor's version and merged back, and a fork copies the documents' history: 561 ms on a Mac for Goby TODO's 7,300 changes. The note's screen waited for it as it caught up with the change. `save_edit_at` now makes the edit in place at the editor's version (`transaction_at`), which merges the same way (2.3 ms). `save_at`, the rare full save from an older copy, still forks: in place, a mark's edge could settle differently from the two-fork merge `merges/` holds. Sync's `flush_edits` no longer saves the whole note on Android's main thread for the library's editor. Left: catching up still asks the core for the text's edits since the editor's version (`text_edits`, an Automerge diff, 33 ms on a Mac for that note).

## Left

- What's left of a keystroke is Android's own layout of the edited line and a few whole-note calls into the core (numbering, folds, quotes, widgets), each well under a millisecond at 44,000 characters on the emulator.
- Deprecated Material calls (`ListItem`, `Slider`, `LocalLifecycleOwner`) are left as they are.
