## Specs

`specs/` is the source of truth for what Stickler does; every app (the Mac app included) is one implementation of it. `specs/project.md` explains how the project and the specs are organised.

- Whenever you're working on something, first read `specs/project.md`, then the specs relevant to what you're working on (its feature specs in `specs/features/`, the app's spec in `specs/apps/`, and any initiative in `specs/initiatives/`), and only those.
- Whenever you finish work on a branch and it's merged back into `main`, update the specs to reflect the changes future sessions will need to know about: the feature spec when what a feature does changed, the app spec when how an app does it changed, and an entry in the changes list at the end of each spec touched.
- Updates longer than a couple of sentences go in a separate Markdown file in `specs/long/` (`YYYY-MM-DD-<subject>.md`), referenced from the changes-list entry of the spec for whatever you changed.
- If I ask for a change to how a feature behaves, ask for clarification when needed on whether I want it on every platform or on a particular one.
- Whenever I say something like "from now on, we do things this way", update your memory and `specs/project.md` (and this file, if it's a rule for every session).

## Branches

- Each session's changes go on a branch off `main`, with regular commits.
- The branch is named `<platform>/<feature>/<kind>`:
  - `<platform>` is the Stickler platform you're working on (`macos`, `android`, `ios`, `windows`, `linux`, `web`), `server` for the server, or `cross-platform` when implementing something on every platform.
  - `<feature>` is the feature you're working on (its file name in `specs/features/` where there is one), or `various` for several.
  - `<kind>` is `changes`, `tweaks`, `bugs`, `improvements`, etc., depending on the type of work.
  - If the name is taken, append a number: `macos/text-folding/improvements-2`.

## Building

Before you finish a piece of work that involved changes, build and reinstall each app you changed, as its own CLAUDE.md (or, for Android, README) describes (apps/macos/CLAUDE.md for the Mac). If it won't install because it's running, quit it cleanly and relaunch it afterwards. If you changed `format/`, run `scripts/check-all.sh`.

## Android tests run on the emulator

Android's device tests run on the `stickler` emulator, never on Piper's Pixel. Start the emulator at the start of any Android work, and shut it down as part of the cleanup once the work is merged. Only the tests move: the updated build is still installed on the Pixel when the work is done (as "Building" above says), with `ANDROID_SERIAL` set to the Pixel's serial, since both are connected while the emulator runs. The commands are in `specs/apps/android.md` ("Building and testing").

## Windows builds from the Mac's checkout

Code is written on the Mac. The Windows VM pulls it from the Mac's checkout through Parallels' shared folder (not from GitHub) and builds it. Never push from Windows unless there's no other way, and then to a branch of its own, merged on the Mac. Details in `specs/apps/windows.md` ("Building and testing").

Ignore the above if you've been asked to work in a separate worktree (always created in `.worktrees/<name>`, which Git ignores). In that case, only build and install if specifically instructed to at runtime.
