# The Goby project

Goby is sticky notes that do more: lists and checklists, headings that fold, tables, images, link chips, tags, date stamps, and small widgets that add up, count and work out sums. It's one product with several apps, a shared note format, and a self-hosted sync server. Designed by Piper Deck and built with Claude Code. It was called Stickler until 2026-12-21 ([old/rename-to-goby.md](old/rename-to-goby.md)); a few things outside the repository still carry the old name until the cutover: the server's host name and public address, the `stickler` emulator and the "Stickler Dev" signing certificate.

This file says how the project is organised, how the specs are organised, and the working rules that go with them. Read it first.

## The specs are the source of truth

`specs/` describes what Goby is and does. When an app and the specs disagree, the specs win: the app has a bug, or the spec is out of date and gets fixed in the same branch. No app (the Mac app included) is the reference for how a feature behaves. The Mac app has every feature so far, and was the reference until 2026-12-04, but from then on it's one implementation among several.

The note file format and the sync protocol are the exception: they're data contracts, kept in `format/` next to the fixtures that test them (see "The repository"). Feature specs link to them rather than repeating them.

## How the specs are organised

```
specs/
  project.md        this file
  features/         one file per feature, platform-neutral
  apps/             one file per app: how it's built, and how it designs and implements each feature
  initiatives/      long-running work handed from one session to the next
  long/             longer writeups of changes, referenced from the changes lists
  old/              specs that were abandoned, superseded or made irrelevant
```

### `features/`

One short file per feature, describing what it does for the person using Goby, on any platform: what it holds, how it behaves, what it computes, what's stored and where. Not how it looks on a particular platform, and not keyboard shortcuts, menus or gestures, which belong to the app specs. Where an interaction matters to the feature ("typing `- ` at the start of a line starts a bullet"), it's described in a way every platform with a keyboard can follow; a platform without one finds its own way in its app spec.

Feature files are atomic: one feature each, with links to the features they touch. Every feature Goby has is in one. A new feature gets a new file.

The feature files, grouped:

- **Notes and where they live:** [notes](features/notes.md), [note-states](features/note-states.md), [all-notes](features/all-notes.md), [pinning](features/pinning.md), [collapsed-notes](features/collapsed-notes.md), [reader-layout](features/reader-layout.md) (desktop), [settings](features/settings.md)
- **Text:** [editing](features/editing.md), [formatting](features/formatting.md), [highlights](features/highlights.md), [headings](features/headings.md), [lists](features/lists.md), [checklists](features/checklists.md), [checklist-widget](features/checklist-widget.md), [numbered-lists](features/numbered-lists.md), [quotes](features/quotes.md), [code](features/code.md), [indentation](features/indentation.md), [folding](features/folding.md), [auto-pairing](features/auto-pairing.md), [multi-cursor](features/multi-cursor.md), [copy-and-paste](features/copy-and-paste.md), [break-out](features/break-out.md)
- **Objects in the text:** [tags](features/tags.md), [links](features/links.md), [heading-links](features/heading-links.md), [linked-from](features/linked-from.md) (planned), [images](features/images.md), [image-cropping](features/image-cropping.md), [date-stamps](features/date-stamps.md), [tables](features/tables.md), [table-cells](features/table-cells.md)
- **Widgets:** [widgets](features/widgets.md), [sum](features/sum.md), [count](features/count.md), [math](features/math.md), [paste-widget](features/paste-widget.md), [table-of-contents](features/table-of-contents.md), [graph](features/graph.md) (planned)
- **Out of a note:** [export](features/export.md)
- **Together:** [sync](features/sync.md), [p2p-sync](features/p2p-sync.md) (planned), [sharing](features/sharing.md), [live-editing](features/live-editing.md), [markdown-folders](features/markdown-folders.md) (planned)

### `apps/`

One file per app: [macos](apps/macos.md), [android](apps/android.md), [ios](apps/ios.md), [windows](apps/windows.md), [linux](apps/linux.md), [web](apps/web.md), [server](apps/server.md) and [monitor](apps/monitor.md) (Goby Monitor, a background app that keeps a Markdown folder in step). Each client app spec has two parts:

1. **How the app is built**, first: its technology, folders and main types, how it stores notes, how to build, install and test it, its versions, and anything else that's about the app as a whole. Structured however suits the app.
2. **Features**: a section for every file in `features/`, in the same order as the list above, saying how this app *designs* the feature (its look, shortcuts, menus, gestures, and anything it does differently) and how it *implements* it (the files and types, and the decisions a future session needs to know). A feature the app doesn't have yet says so, and lists what's missing.

**`server.md` is different.** The server isn't a client and doesn't implement features one by one: it stores and relays notes, and never edits them. So it describes everything the server is designed to do (accounts, devices, the API, sync, sharing, storage, the admin panel, deployment) and how it's implemented, without a section per feature. Features that need the server ([sync](features/sync.md), [sharing](features/sharing.md), [live-editing](features/live-editing.md)) link to it.

### `initiatives/`

A long-running piece of work, done across several sessions, gets a file here: its goal, the plan in steps, what's done (with dates and branches), what's next, and what the next session needs to know. Update it at the end of every session that works on it. When it's finished, the feature and app specs say what was built, and the initiative moves to `old/`.

### `long/`

A changes-list entry that takes more than a couple of sentences gets a writeup here, named `YYYY-MM-DD-<subject>.md`, and the entry links to it. Writeups are records of what changed and why; they aren't updated later.

### `old/`

Specs for things that were abandoned, superseded by another spec, or made irrelevant by a change of direction. Each old file gets a line at its top saying why it's there and what replaced it. Nothing in `old/` is current: read it for history only.

### The changes list

Every spec file ends with a `## Changes` section: a list, newest last, of what changed in the thing the spec describes, one entry per change, each starting with its date (`2026-12-04`). An entry says what changed in a sentence or two. A longer one links to its writeup in `long/`. Entries describe the feature or app, not the edits to the spec's wording: fixing a typo needs no entry.

## Roadmap

Decided 2026-12-12. The goal is **four people using Goby every day**, who between them need sync (on a self-hosted server), Android, Windows and iOS. Their use will show which way to go next, so nothing beyond this is planned.

1. ~~**Finish [Markdown characters](old/markdown-characters.md) on the Mac**, and merge it.~~ Done 2026-12-13. Android's editor and sync mapping 2 wait for the Rust core (decided 2026-12-12: Android isn't usable yet, and the core's mapping replaces the Swift and Kotlin ones).
2. ~~**Android with sync**~~ Done 2026-12-13, on the Rust core (with the Mac moved onto it too). For Piper and their best friend: the [Rust core](old/rust-core.md)'s spike, mapping version 2 and storage (steps 1–3), then Android's sync on them ([server-sync](old/server-sync.md), step 5).
3. **Windows**: the core's model (steps 4–6, done 2026-12-14), tried on Android first, then the editing rules and undo in the core (step 7). The edit API is done and merged (2026-12-20): every editing rule and undo are in the core, the Mac and Android edit through it, and Windows had a first editor window on it, in Qt ([old/edit-api.md](old/edit-api.md)). Then (2026-12-22) every app's notes became the core's library of Automerge documents, and (2026-12-23, in 0.9) sync became Goby's own protocol 3 with the core on both ends; that finished the [Rust core](old/rust-core.md) initiative. The Windows app is being built again in Win32, without Qt (2026-12-23): it does what the other apps do, sync and updating itself included, and is checked in the VM but not released or tried by anyone yet ([apps/windows.md](apps/windows.md)).
4. **iOS**: on the core, using the editing rules and undo Windows moved into it ([apps/ios.md](apps/ios.md)).

Each step leaves every app building and shippable. Not on the roadmap: the web app, hosted Goby Sync, the Rust server and end-to-end encryption ([initiatives/encrypted-sync.md](initiatives/encrypted-sync.md); encryption is needed before hosting), Linux. **Aspirational, if there's ever a team:** [P2P sync](features/p2p-sync.md) and [Markdown folders](features/markdown-folders.md) through [Goby Monitor](apps/monitor.md).

### Getting it to testers

Started early, since they take calendar time rather than coding time:

- [ ] **Updates that arrive by themselves**, before the first tester: Sparkle on the Mac, Play's internal testing track on Android, then TestFlight and Velopack. See [initiatives/ota-updates.md](initiatives/ota-updates.md).

- [ ] **Server:** hosted with a real certificate (Caddy gets one by itself), so devices never need to trust a self-signed one.
- [ ] **Android:** an APK to sideload, or Google Play's internal testing track for automatic updates.
- [ ] **Windows:** code signing (Azure Trusted Signing, or a certificate), or SmartScreen warns people away from the installer, Smart App Control blocks it outright, and antivirus is quicker to flag a self-updating app. Verification can take days to weeks. *Put off (Piper, 2026-12-14) until paying customers are near: testers can click through SmartScreen once, and an updater of Goby's own doesn't trigger it.*
- [ ] **The name:** before spending money on Goby (put off by Piper, 2026-12-21): ask a trademark lawyer about the two US GOBY registrations that cover software (RideShark's in class 9, GOBY AS's in class 42), search the Canadian Trademarks Database for GOBY, and register gobynotes.app, gobynotes.com and the GitHub org `gobynotes`. What was found is in [old/rename-to-goby.md](old/rename-to-goby.md) ("Name conflicts").
- [ ] **iOS:** the Apple Developer Program ($99 a year) and TestFlight. Inviting testers by email needs Apple's review of the first build.

## Working rules

These are also in the root `CLAUDE.md`, which every session reads.

- **Read only the relevant specs.** Before working on something, read this file, then the feature specs and app specs for what you're working on, and nothing else in `specs/`.
- **One branch per session**, off `main`, named `<platform>/<feature>/<kind>`:
  - `<platform>` is the app (`macos`, `android`, `ios`, `windows`, `linux`, `web`), `server`, or `cross-platform` for work on every platform at once.
  - `<feature>` is the feature you're working on, in kebab-case (its file name in `features/` where there is one), or `various` for several.
  - `<kind>` is what sort of work it is: `changes`, `tweaks`, `bugs`, `improvements`, and so on.
  - If the name is taken, add a number: `macos/text-folding/improvements-2`.
  - Commit regularly on it.
- **Update the specs when a branch is merged.** When a branch is merged into `main`, update the specs for everything future sessions need to know: the feature spec when what a feature does changed, the app spec when how an app does it changed, and a changes-list entry in each file touched. Anything longer than a couple of sentences goes in a writeup in `long/`, linked from the entry.
- **Ask which platforms.** When asked to change how a feature behaves, ask, where it isn't clear, whether the change is for every platform (the feature spec changes) or for one (only that app's spec changes).
- **Work in Piper's checkout** (`~/Documents/GobyNotes`), on a new branch. Use a separate worktree only when Piper asks for one, in the checkout's untracked `.worktrees/` folder (`.worktrees/<name>`, ignored by Git): then don't install from it, since Piper judges other branches with the installed app; build and run checks only, do the merge there too, and remove the worktree afterwards.
- **Never reword commits that have been pushed.**
- **Push only when asked.** The GitHub remote is named `GitHub`, not `origin`. Pushing ships nothing: testers get releases ([initiatives/ota-updates.md](initiatives/ota-updates.md)).
- **Say what's ready.** At the end of a session, tell Piper what's ready to review, what wasn't checked, and any choices made without asking. Record those choices in the app spec (or the initiative), so they can be confirmed later.
- **Android tests run on the emulator.** Android's device tests run on the `stickler` emulator, not on Piper's Pixel: start it at the start of Android work, and shut it down as part of the cleanup when the work is merged. The updated build is still installed on the Pixel ([apps/android.md](apps/android.md), "Building and testing").
- **Windows builds from the Mac's checkout.** Code is written on the Mac, in Piper's checkout. The Windows VM pulls it straight from that checkout over SSH (not from GitHub), and builds it. Nothing is pushed from Windows unless there's no other way: fixes found on Windows are made on the Mac and pulled again ([apps/windows.md](apps/windows.md), "Building and testing").
- **"From now on" means here too.** When Piper says something like "from now on, we do things this way", record it in this file's working rules (as well as in Claude's memory, and in `CLAUDE.md` where it's a rule for every session).

## The repository

```
README.md             what Goby is, and a table of the apps
CLAUDE.md             rules for every session
specs/                this library
format/               the data contracts every app and the server follow, with their fixtures
  NoteFormat.md       the note file format (formatVersion)
  SyncFormat.md       notes as Automerge documents, and the server's protocol (mapping and protocol versions)
  Settings.md         the settings that sync (settings version)
  CHANGELOG.md        one entry per format version
  schema/, fixtures/  JSON schemas, and the fixtures each app's conformance tests run
apps/
  macos/              the Mac app (Swift, AppKit)
  android/            the Android app (Kotlin, Compose, a custom EditText)
  server/             Goby Server (Rust, on the core, in Docker)
  windows/            the Windows app (Rust, Win32 with RichEdit)
  ios/, linux/, web/, monitor/   later
core/                 the Rust core every app is built on (core/README.md)
spikes/automerge/     the Automerge spike and the multi-client sync simulation
scripts/
  check-all.sh        every app's tests and the format checks
  check-versions.sh   every platform on the same release
```

Each app folder has its own `README.md` (for people), `CHANGELOG.md` (user-visible changes, under `## Unreleased` until a release), and `CLAUDE.md` where it has build steps a session needs (Mac and server so far; Android's are in its README).

### The format

Changing the note format, the sync mapping, the protocol or the synced settings means changing the document in `format/`, its fixtures and schema, and `format/CHANGELOG.md`, in the same commit as the code. Every app keeps data it doesn't understand and writes it back unchanged (`format/NoteFormat.md`, "Unknown data"): that rule outranks every other.

### Shared code

One Rust core in `core/` for every app, holding a note's logic: loading and writing notes, the parsers, widgets, the editing rules and undo, the library of Automerge documents, the sync mapping and sync itself (protocol 3, on both ends: the server runs it through WebAssembly). Front ends are native on the Mac, iOS and Android, Win32 with RichEdit in Rust on Windows ([apps/windows.md](apps/windows.md)), GTK on Linux, and the browser on the web; they draw and report what the person did, and never change a note except through the core. Its design rules and how to build it are in `core/README.md`; how it came about in [old/rust-core.md](old/rust-core.md) (finished 2026-12-23, released in 0.9). Building any app needs the Rust toolchain.

## Versions

- **One version line for every platform, the server included.** A release (any version that changes the first or second digit) is cut for every platform at once, even one it didn't change, on the same commit: branches `macos/vX.Y`, `android/vX.Y`, `server/vX.Y`, and `windows/vX.Y` from Windows' first release on. So Goby 0.5 and Goby Server 0.5 are the same release.
- A bug fix for one platform only bumps the third digit on that platform alone (`macos/v0.5.1` while Android stays on 0.5).
- Cutting a release: on `main`, move each changelog's `## Unreleased` entries under `## X.Y - <date>`, leaving an empty `## Unreleased`, bump the server's `Cargo.toml` (and `package.json`, while the Node server is there) to `X.Y.0`, commit "Changelog: X.Y", and make the version branches there. `scripts/check-versions.sh` (run by `check-all.sh`) fails when the platforms disagree.
- Each app reads its version from the newest of its version branches that HEAD contains (`v*` branches from before the monorepo count as the Mac's).
- Whether a device and a server can sync is decided by the **protocol version** in `format/SyncFormat.md`, not by app versions.

## Merging

Merge only when Piper asks. Always `git merge --no-ff` (even when asked to fast-forward, check first: Piper once had one undone), message "Merge <branch>: <one-line summary>", after adding the change to the changelog of each app it touched (and `format/CHANGELOG.md` if the format changed). Then update the specs, as above. Before finishing work that changed an app, build and install it, as its `CLAUDE.md` or README says.

## Changes

- 2026-12-02 — The repository became a monorepo, with the Mac app in `apps/macos`, `format/`, and one version line for every platform. See [old/monorepo.md](old/monorepo.md).
- 2026-12-04 — The specs library: `specs/` reorganised into features, apps, initiatives, long and old, with the specs as the source of truth instead of the Mac app, and branches named `<platform>/<feature>/<kind>`. See [long/2026-12-04-specs-reorg.md](long/2026-12-04-specs-reorg.md).
- 2026-12-04 — Working rules moved here from Claude's memory: worktrees, not rewording pushed commits, pushing, merging only when asked, and saying what's ready.
- 2026-12-04 — Linux added as a future platform ([apps/linux.md](apps/linux.md)).
- 2026-12-11 — A Rust core for every app proposed ([old/rust-core.md](old/rust-core.md)); not decided.
- 2026-12-11 — Shared code: the Rust core with native front ends is the plan for every app ([old/rust-core.md](old/rust-core.md)).
- 2026-12-12 — Planned: P2P sync, Markdown folders, and Stickler Monitor as an app of its own.
- 2026-12-12 — A roadmap: Markdown characters, Android with sync, Windows, iOS, for four daily users; P2P and Stickler Monitor aspirational; a checklist for getting builds to testers.
- 2026-12-12 — Roadmap: Markdown characters ends with the Mac; Android's editor without markers and sync mapping 2 move into the Rust core.
- 2026-12-12 — Worktrees go in the checkout's untracked `.worktrees/` folder, not in sibling folders.
- 2026-12-13 — The Rust core started: `core/` in the repository, built by the Mac's and Android's builds and by `scripts/check-all.sh`.
- 2026-12-13 — Roadmap step 1 done: Markdown characters finished, its initiative moved to `old/`.
- 2026-12-14 — Windows code signing put off until paying customers are near.
- 2026-12-14 — The server-sync initiative finished and moved to `old/` (Android with sync and the server deployed); what it left open is in features/sync.md, sharing.md, paste-widget.md and old/rust-core.md.
- 2026-12-14 — Planned: updates that reach testers by themselves, before the first beta tester ([initiatives/ota-updates.md](initiatives/ota-updates.md)).
- 2026-12-14 — Android's device tests run on the `stickler` emulator instead of Piper's Pixel, started at the start of Android work and shut down when it's merged; the updated build is still installed on the Pixel.
- 2026-12-14 — Roadmap step 3: the core's model for Windows (rust-core steps 4–6) done; the Qt front end (step 7) is next.
- 2026-12-14 — Windows builds pull from the Mac's checkout through Parallels' shared folder rather than GitHub, and code is written on the Mac, never pushed from Windows unless there's no other way.
- 2026-12-14 — The editing rules and undo move into the core with Windows (step 7) rather than with iOS; the Windows VM pulls from the Mac's checkout over SSH.
- 2026-12-16 — Roadmap step 3 under way: the edit API, on its own branch until Android and the Mac move onto it.
- 2026-12-20 — Roadmap step 3: the edit API merged; the Mac and Android edit through the core, and Windows goes on with what's around the note.
- 2026-12-21 — Stickler is now Goby, in the repository; the GitHub repo, the checkout folder, the server deployment, the emulator and the signing certificate keep the old name until the cutover. See [long/2026-12-21-rename-to-goby.md](long/2026-12-21-rename-to-goby.md).
- 2026-12-21 — The GitHub repository is `piperdeck/GobyNotes`, and the checkout is `~/Documents/GobyNotes`.
- 2026-12-21 — The host of the server's deployment is no longer named in the specs.
- 2026-12-21 — The rename to Goby finished; its initiative moved to `old/`, with the name check that's left in "Getting it to testers".
- 2026-12-21 — Testers get releases, not `main`: the Mac testers' script that built `main` is gone, and pushing ships nothing.
- 2026-12-23 — Qt is dropped: Windows is built in Rust on Win32 and RichEdit (chosen after trials of it and WPF), and Linux with GTK.
- 2026-12-23 — The Rust core initiative finished and moved to `old/` (every app and the server on the core, released in 0.9), with Windows still under way and iOS not started; the core's design rules moved to `core/README.md`.
- 2026-12-25 — The checklist widgets initiative finished and moved to `old/` ([old/checklist-widgets.md](old/checklist-widgets.md)).
- 2026-12-25 — Planned, not on the roadmap: the server as one Rust program, then end-to-end encryption ([initiatives/encrypted-sync.md](initiatives/encrypted-sync.md)).
- 2026-12-25 — The Qt app (`apps/desktop/`) and its bridge (`core/cxx/`) deleted; Windows is only `apps/windows/` now ([apps/windows.md](apps/windows.md)).
- 2026-12-27 — The Windows app has the other apps' features, an installer and updates; nothing's released ([apps/windows.md](apps/windows.md)).
