The Windows app (and later Linux's): Qt 6 Widgets on the Rust core, through `core/cxx` (specs/apps/windows.md).

- Code is written on the Mac and built in the Windows VM (`ssh wvm`), which pulls from the Mac's checkout: never commit or push from the VM. In the VM: `cd /d C:\src\stickler && git fetch && git switch <branch>` (or `git pull`), then `apps\desktop\scripts\build.cmd` (ARM64, with the checks) or `build.cmd x64` (cross-compiled, no checks). Builds go in `apps\desktop\build\<arch>`, ignored by Git.
- The first build fetches corrosion from GitHub and compiles the whole core (a few minutes); later ones take seconds.
- Checks: `tests/EditorChecks.cpp`, Qt Test, offscreen (`ctest`, run by `build.cmd`). They check the adapter: keys and input methods reach the core, and the document shows exactly what the core holds. The editing rules are the core's own tests (`cargo test` in `core/`).
- The app: `build\arm64\stickler.exe [note.json]` opens a note's file (or `%LOCALAPPDATA%\Stickler\scratch.json`) and saves each edit to it. Started over SSH it has no desktop; to see it, run it in Piper's session (specs/apps/windows.md, "The app on the desktop").
- `src/NoteEdit` is the editor: it sends inputs to the core's `NoteEditor` and applies the changes it gives back, and never changes its document otherwise (a stray change reloads it from the core).
