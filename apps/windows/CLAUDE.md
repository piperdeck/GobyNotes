Goby for Windows: Win32 with RichEdit, in Rust, on the core directly (specs/apps/windows.md). It replaces the Qt app in `apps/desktop/`, which stays until this one does all it does.

- Code is written on the Mac and built in the Windows VM (`ssh wvm`), which pulls from the Mac's checkout: never commit or push from the VM. The `windows` crate only builds there, so type-checking happens there too.
- In the VM, in `apps\windows`: `scripts\build.cmd` builds (ARM64, into `build\`, ignored by Git) and runs the checks; `build.cmd app` only builds.
- `scripts\live.cmd [perf | home [perf]]` runs the checks that need the VM's desktop, with real keys and the mouse, so not while Piper is using it. Pictures and scale can only be trusted from these: over SSH the screen is always at 100%.
- `scripts\try.cmd [home]` opens it on the desktop on sample notes, never the real ones. There's no install script yet.
- Sources: `view.rs` (the editor), `pointer.rs` (its mouse and several cursors), `list.rs` (the completion list), `cells.rs` (what's done to tables), `clip.rs`, `host.rs` (RichEdit's host; always draw through its `draw`), `window.rs` (a note's window), `table.rs` (a table laid out and drawn), `home.rs` (All Notes), `field.rs` (the search box), `elements.rs` and `access.rs` (screen readers), `draw.rs`. Checks: `src/bin/checks.rs`, `src/bin/checks_home.rs`.
