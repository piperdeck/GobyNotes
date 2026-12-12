# Initiative: one engine in Rust, native front ends

**Goal:** a note's logic is written once, in Rust, in `core/`, and every app is a front end on top of it. That logic is loading, normalising and converting notes, the parsers, widgets, folding and numbering, the editing rules, and the note ↔ Automerge mapping. Adding a platform then means writing its front end, not porting the model again. Today Android is a line-by-line port of the Mac's model (`Parsers.kt`, `WidgetEngine.kt`, `FormatV2`, `NoteSync.kt`), and the server keeps a third copy of the mapping (`apps/server/src/mapping.ts`).

**State:** proposed 2026-12-11, not started. The shape is decided (see "Decided"); whether and when to start isn't.

## The shape

- **`core/`**, one Rust crate (or a few), with bindings:
  - **UniFFI** for Swift (Mac, iOS) and Kotlin (Android).
  - **`cxx-qt`** or a plain C interface for Qt (Windows, Linux), since UniFFI doesn't generate C++.
  - **wasm-bindgen** for the browser ([web](../apps/web.md)) and for the server, which runs on Node.
- **Native front ends** on the Mac (AppKit), iOS (UIKit) and Android (the custom `EditText`), because the editor is the product. Text input, keyboards, accessibility and the platform's look are where cross-platform toolkits fall short, and worst on phones.
- **Windows and Linux** share one Qt front end ([Windows](../apps/windows.md), [Linux](../apps/linux.md)). Qt isn't used on the Mac, phones or the web.
- **The web** is the core built to WebAssembly, with a browser editor ([web.md](../apps/web.md)).
- **The format's fixtures** (`format/fixtures`) are the core's conformance tests. The format's rules don't change: unknown data is kept and written back unchanged.

## Where the engine ends and the front end begins

The engine decides **what** the note is and what an edit does. The front end decides **how** it looks, and reports what the person did.

- **Engine:** the note model and its JSON, parsing, widget evaluation (sum, count, math, variables, the table of contents, the graph's data), tracking what each widget depends on, and the editing rules. The editing rules are "given this text, selection and key, here's the edit", covering things like Enter in a list, auto-pairing, indenting and breaking out.
- **Engine → front end:** a **display model** for each object, with no pixels in it: its kind, label, value text, state (such as an error) and colour *roles* (not colours). After each edit, the engine also says which widgets changed.
- **Front end:** the text view, fonts, input and the keyboard (IME), and the U+FFFC attachments and spans that draw the display model, measured and drawn natively. Also selection, dark mode, accessibility labels, hit-testing, popovers and sheets.
- **Front end → engine:** **actions**, such as tapping a widget, changing its options or pasting. Each returns new object JSON or an edit to apply. The front end never changes a note's data itself.
- **No images or HTML from the engine.** Images break fonts, dark mode, screen resolution and accessibility. HTML would force a web view into every editor.

### API rules

- **Positions are UTF-16 offsets**, as in the format and `/api/live`. Swift's `NSString`, Kotlin and JavaScript count in UTF-16, while Rust counts in UTF-8 bytes, so the core converts in one place.
- **Front ends send edits, not the whole note**, once per keystroke at most. UniFFI copies data across the boundary, so many small calls, or the whole note on each keystroke, would show up in typing speed.
- **Performance isn't the reason for this initiative.** Typing speed is mostly text layout and drawing, which stay native. Widget maths takes microseconds in any language. Redrawing only the widgets that changed comes from dependency tracking, which could be added to the current apps too. Measure with the Mac's `TypingPerf` before and after each step.

## Steps

Extract, don't rewrite. Each step moves one piece into `core/`, replacing Android's Kotlin port first (it's smaller), then the Mac's `SticklerCore` and `SticklerSync`. Each step's done when `scripts/check-all.sh` passes with the fixtures unchanged.

| # | Step | State |
| --- | --- | --- |
| 1 | Spike: `core/` crate, UniFFI into both apps, a WebAssembly build, and how it fits each build (an XCFramework for SwiftPM, `cargo-ndk` for Gradle) | Not started |
| 2 | The note ↔ Automerge mapping, on the `automerge` crate directly | Not started |
| 2.5 | Note storage: the core owns the library, as Automerge documents on disk, behind a storage interface each platform supplies (files on desktops and phones, the server on the web) | Not started |
| 3 | Loading, normalising and writing notes: formatVersion conversion, and JSON byte-identical to today's (`AppleJson`) | Not started |
| 4 | Parsers (line, code, quote, heading, fold, tag), titles, previews and search | Not started |
| 5 | Widgets: evaluation, dependencies, the display model, actions | Not started |
| 6 | Editing rules and undo, as an edit API | Not started |
| 7 | The server's `mapping.ts` replaced by the WebAssembly build | Not started |
| 8 | The web client ([web.md](../apps/web.md)) | Not started |
| 9 | Windows and Linux front ends | Not started |
| 10 | [P2P sync](../features/p2p-sync.md): pairing, encrypted connections, images | Not started |
| 11 | [Stickler Monitor](../apps/monitor.md): Markdown in both directions, round trips checked on every fixture, running headless | Not started |

### Storage

- The core owns storage, so every app reads and writes notes through it. **No app watches files:** a file changed by something else is [Stickler Monitor](../apps/monitor.md)'s business, and Monitor works only on Markdown folders (Mac, Windows, Linux). Android and iOS don't watch files at all.
- Storage is an interface, not file access inside Rust: Android reaches folders outside the app through Kotlin, and the web has no files.

### Why the mapping comes first

- Android's sync is blocked on `automerge-java` 0.0.9, which can't give a change a commit message ([server-sync](server-sync.md), step 5), and it would like `utf16-indexing`. A core that uses the `automerge` crate directly avoids both, so step 2 could replace that initiative's Android work instead of patching `automerge-java`.
- The mapping is self-contained, already has fixtures, and exists three times today.

### Step 1: what the spike answers

- What binary size the core adds on each platform, and how long builds take.
- Whether to keep `automerge-repo` (and its Swift and Java versions) for networking, with the core handing over documents as bytes, or to move sync into the core using a Rust `automerge-repo` implementation. Check what exists and how mature it is.
- How the Mac's checks (`SticklerChecks`) and Android's device tests run against the core.
- How Rust connects to Qt: `cxx-qt` or a C interface.

## Decided (2026-12-11)

1. **Every app uses the core, the Mac and iOS included.** The point is one backend, not two. The Mac's `SticklerCore` and `SticklerSync` are replaced step by step (each step tried on Android first). iOS doesn't start on `SticklerCore`: it starts once the core covers the model and widgets (step 5), as the core's second user on Apple platforms after the Mac.
2. **Windows and Linux share one Qt front end.** Compose for Desktop's advantage was reusing Android's Kotlin model, which the core makes moot. Qt's text documents take inline objects (`QTextObjectInterface`) on U+FFFC, as Stickler does. Still to settle in the Windows and Linux specs: Qt Widgets or QML (Widgets' text editing is more mature), and linking Qt dynamically to stay within the LGPL. Qt can't keep a window above others on Wayland: that's the compositor's call.
3. **The editing rules move into the core (step 6)**, so Enter, Tab, auto-pairing, break-out and the rest behave the same everywhere. With them:
   - **Undo is the core's**, since it makes the edits. A text view's own undo (Android's snapshot stack included) goes.
   - **Text being composed stays native:** while someone composes a character (an input method, or a long-press accent), the text view handles it alone and only the finished text goes to the core. Each front end's adapter does this, and phones are where it's tested hardest.

## Decision needed

**Whether to do this, and when**, given the open work in [markdown-characters](markdown-characters.md), [server-sync](server-sync.md) (Android, step 5) and [android-app](android-app.md).

## Changes

- 2026-12-11 — Proposed: a Rust core with native front ends, the engine/front-end boundary, and the steps.
- 2026-12-11 — Decided: the Mac and iOS use the core too, Windows and Linux share a Qt front end, and the editing rules and undo move into the core. Whether and when to start is still open.
- 2026-12-12 — Note storage moves into the core (step 2.5), with no file watching in the apps; P2P sync (step 10) and Stickler Monitor (step 11) added.
