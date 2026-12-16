# Initiative: renaming Stickler to Dottts

Piper is renaming the app from Stickler to Dottts (decided 2026-12-14). This file is the plan: what the rename touches, what's stored on devices and the server and needs care, and whether the name clashes with anything that exists already.

## Where things stand

- 2026-12-14: researched and written up (this file). Nothing renamed yet.

"Stickler" appears on about 1,544 lines in the repo (`git grep -i stickler`, 2026-12-14), across every app, `core/`, `format/`, the specs and the scripts. Most of these are a find-and-replace. About a dozen are identifiers saved on devices, in note files or on the server (section A below), and each one needs either a migration or a deliberate choice to keep the old value.

## Name conflicts

Searched on 2026-12-14: the web, the App Store (iOS and Mac), Google Play, GitHub, npm, crates.io, PyPI, domain registries, and US trademark listings.

### Exact name "Dottts"

| Where | Status | Risk |
|---|---|---|
| **dottts.com** | **Taken.** "Dottts IT System", a Baltimore IT business offering computer repair, consulting and custom software development. The nameservers are Hostinger parking servers, but the site is up. | **Medium.** Same spelling, and also in software. Buying the domain is unlikely. A US trademark clash is possible if they use the name in commerce for software. |
| dottts.app, .dev, .io, .net, .org, .co | Free (no registration found) | — |
| dotttsapp.com, getdottts.com | Free | — |
| GitHub user `dottts` | Taken: an empty account from 2020 with 0 repos | Low. Keep `piperdeck/dottts` as the repo name. |
| GitHub org `dottts` | Free | — |
| npm `dottts`, crates.io `dottts`, PyPI `dottts` | Free | — |
| App Store (iOS + Mac) | No app named Dottts | — |
| Google Play | No app named Dottts. `app.dottts.android` is unused. | — |
| USPTO (via third-party listings) | No DOTTTS or DOTTS mark found | Confirm at tmsearch.uspto.gov before spending money on branding |
| "Foe Dottts" | A musician (2020 album) | None (different field) |
| DotTTS (`dots_tts`) | An open-source text-to-speech model family | Low. It's AI/TTS, but it will compete in search results. |

### Near-matches worth knowing about

- **Dottt** (dottt.app): a **free Mac menu bar app** for calendar events and joining meetings. It differs by one letter and is on the same platform, so this is the **closest conflict for a Mac app**. People who hear the name will type "dottt" and find it. There's also an unrelated iOS coworking-booking app called "Dottt" and one called "Dottt Local".
- **Dott**: a large European scooter-rental app (Dott B.V., over 100k ratings). It dominates App Store search for "dottts". There's also a pending US trademark application for **DOTT** (serial 99654762, filed 2026-02) covering downloadable business software.
- **Dots / eDots / DotNotes / Dotnote / DotNotePad / "Sticky Memo Notepad *Dots*"**: several **notes apps** use the "dot" name. eDots (iOS) even has card notes with inter-links, and "Memo Dots" (Android) is a sticky-notes widget. This is the same category, so expect crowded search results rather than a legal problem.
- dotts.app is registered by someone else.

### Verdict

No exact-name conflict in app stores, package registries or (as far as third-party listings show) trademarks. The real risks:

1. **dottts.com belongs to a software and IT business.** Plan on dottts.app as the domain. I'd check the USPTO directly before committing.
2. **Dottt, a Mac menu bar app, is one letter away.** People will mistype the name and land on it.
3. **"Dott" search dominance**: App Store and Google results for the name will be crowded by the scooter company and "dot" notes apps.

Recommended to register now: **dottts.app** (and dottts.dev if it's wanted), the GitHub org **dottts**, and the npm/crates names if you'll publish anything.


## What the rename touches

### A. Identifiers stored on devices or in data (decide before renaming)

Changing these without a migration loses data or breaks links for existing users: the Mac beta testers, and Piper and a friend on Android and sync.

| What | Where | What changing it does | Recommendation |
|---|---|---|---|
| **`stickler://note/<UUID>` link scheme** | Saved inside note files (`format/NoteFormat.md` §Link and anchors). Also `Info.plist` `CFBundleURLSchemes` and Android `Paste.kt`'s regex. | Every existing note-to-note link would stop working | Add `dottts://` and **keep reading `stickler://` forever** (per the "unknown data" rule). Write `dottts://` from now on, which needs a format changelog entry, the fixtures, and `scripts/check-all.sh`. Or keep `stickler://` as an internal, invisible scheme. |
| **Mac bundle ID** `app.stickler.Stickler` | `apps/macos/Resources/Info.plist` | macOS sees a new app: user defaults (settings) start empty, Keychain access is re-prompted, and Login Items and permissions are reset | Keep it, or migrate the defaults domain on first launch. Bundle IDs aren't shown to anyone. |
| **Mac library folder** `~/Library/Application Support/Stickler` | `SticklerCore/NoteStore.swift:19`, `format/NoteFormat.md:18` | Notes would seem to vanish | If renamed, move the folder on first launch when the new one is missing |
| **Keychain service** `"Stickler Server"` | `SticklerSync/SyncSession.swift:63` | Sync signs out | Keep it, or read the old item and re-save it once |
| **PDF CSS path** `~/.stickler/stickler-pdf.css` | `SticklerKit/ExportStyles.swift:9` (the default, and the user setting stores the path) | Custom export styles are lost | Fall back to the old path if it exists |
| **Android applicationId** `app.stickler.android` | `apps/android/app/build.gradle.kts:19` | It installs as a separate app, and the old one's notes, token and prefs stay behind. This is **permanent once on Play.** | Decide before the first Play upload. Renaming now means a one-time manual move for 2 people (export, or re-sync from the server). |
| Android Keystore alias `stickler-sync-token` | `sync/TokenStore.kt:44` | Sync signs out | Keep it |
| Android `Pictures/Stickler` | `ui/ImageSheet.kt:136` | New saves go to a new folder (harmless) | Rename |
| **Server env vars** `STICKLER_*` (DATA, ALLOW_HTTP, PUBLIC_URL, ADVERTISE, SERVER_NAME, TRUSTED_PROXIES, MAX_IMAGE_MB, USER_QUOTA_GB) | `apps/server/src`, its README, `format/SyncFormat.md` | The running deployment's config is silently ignored | Accept `DOTTTS_*` with a fallback to `STICKLER_*` |
| Server admin cookie `stickler_admin` | `apps/server/src/admin.ts:15` | The admin has to log in again (harmless) | Rename |
| **Bonjour service type `stickler`** | `apps/server/src/server.ts:70`, and the clients that browse for it | Old clients can't find a new server on the LAN, and new clients can't find an old one | Rename on server and clients in the same release (protocol is unreleased) |
| Backup and DB file names `stickler-backup-`, `stickler-v<N>-` | `apps/server/src/main.ts:35`, `db.ts:104` | New backups get new names (harmless) | Rename |
| Pasteboard / attribute keys `app.stickler.*` (~25) | macOS `LineParser.swift`, `Folding.swift`, `NoteDocument.swift` (`note-fragment`), Android `NoteEditText.kt` (`fragment`) | Copying and pasting between an old and a new build loses formatting (in-process keys are harmless) | Rename. Nobody sees them. |
| Schema `$id`s | `format/schema/*.json` (`github.com/piperdeck/stickler/...`, `stickler.app/...`) | Nothing at runtime | Rename with the repo and domain |

### B. Code and build names (mechanical; no user impact)

- **Rust core**: crate `stickler-core` / lib `stickler_core` (`core/Cargo.toml`), the FFI `SticklerCoreFFI.xcframework`, the generated `SticklerRust`, wasm output `stickler_core.js` (`apps/server/src/mapping.ts:9`), and the Android `System.loadLibrary("stickler_core")` (`sync/Tls.kt:15`). Rebuild with `core/scripts/build.sh`.
- **Mac release disk image**: `build.sh release` names the volume and image Stickler, and `apps/macos/Resources/dmg-DS_Store` places icons by file name. Rename both, then arrange the window again on a writable image and save its `.DS_Store` (specs/apps/macos.md, Signing). The Developer ID certificate and the `notary` profile don't change.
- **Mac**: SwiftPM package and targets `Stickler`, `SticklerCore/Kit/Sync/Checks/Rust` (`apps/macos/Package.swift`, directory names under `Sources/`), `Resources/Stickler.icon`, `scripts/build.sh` (`build/Stickler.app`, `/Applications/Stickler.app`, the "Stickler Dev" signing cert), `apps/macos/CLAUDE.md`, and the `STICKLER_NOTES_DIR/TRACE/SKIP/AFTER` env vars. Also the notification name `SticklerNoteStoreDidChange` and the os_log subsystem `app.stickler` (`Signposts.swift:6`).
- **Android**: the Kotlin package `app.stickler.android` (≈50 files, plus moving the `java/app/stickler/` directory tree), `namespace` in `build.gradle.kts`, `rootProject.name`, `Theme.Stickler` (`themes.xml`, `AndroidManifest.xml`), and the `stickler` emulator AVD name (CLAUDE.md, the memory, `specs/apps/android.md`).
- **Server**: npm name and bin `stickler-server` (`package.json`), the Dockerfile (`/stickler` paths, the image tag `stickler-server`, the entrypoint), and tests.
- **Spikes** (`spikes/`): leave them alone. They're history.

### C. Text people see

- App names: `Info.plist` `CFBundleName`/`CFBundleDisplayName`, Android `android:label`, the menu items ("Stickler Settings", "Add to Stickler", the `openStickler` paste menu), the About and version string (`SyncSettingsView.swift:368`), and the strings in `PasteMenuBar.swift`, `SharePanel.swift`, `SettingsWindow.swift`, `NoteWidget.swift:47`, `EditorScreen.kt`, `SyncScreen.kt`, and `core/src/session.rs:102`.
- "Stickler Server", "Stickler Monitor" and "Stickler Sync" become **Dottts Server / Monitor / Sync**.
- The link-preview user agent: `LinkFetcher.kt:52`.
- **The icon** (`Stickler.icon`, `AppIcon.icns`, Android launcher icon): does the artwork need to change for the new name?
- Test fixtures and snapshots that contain the word (`format/fixtures`, `SticklerChecks/Snapshots.swift`, `ExportTests.swift`). Update them along with the strings.

### D. Docs, specs and project rules

- `README.md`, each app's README/CLAUDE.md, `format/*.md` titles, `specs/project.md` ("The Stickler project", "Stickler Monitor", ...), `specs/features/*`, `specs/apps/*`, and the initiatives. Add a changes-list entry in each spec you touch, and write the rename up in `specs/long/2026-12-XX-rename-to-dottts.md`.
- Leave `specs/old/` and `specs/long/` as they are (they're records). Leave the CHANGELOGs' past entries too, and add an `## Unreleased` entry "Stickler is now Dottts" in each.
- Root `CLAUDE.md` and Piper's memory files (`~/.claude/projects/-Users-piperdeck-Documents-stickler/memory/`): the server host `ubuntu@stickler`, the emulator name, and the checkout path.

### E. Outside the repo

1. **GitHub repo** `piperdeck/stickler` → `piperdeck/dottts`. GitHub redirects the old URL, but update the `GitHub` remote, the URL in `Update Stickler.command` (and rename that file, since **existing testers' copies keep using the old name**, which works only thanks to the redirect), and the schema `$id`s.
2. **Checkout folder** `~/Documents/stickler`: renaming it changes Claude's project-memory path, so move the memory folder as well.
3. **The server** (`ubuntu@stickler`): the container and image `stickler-server`, the `~/stickler` folder, the `STICKLER_*` env in its run command or compose file, any Caddy hostname, and the `stickler` SSH alias or hostname. Change these in one maintenance window. The data volume needs no change.
4. **Domains**: register dottts.app, then add DNS, Caddy, and the certificate.
5. **Future accounts** (no conflicts found): Google Play package name (decide A's applicationId first), Apple bundle ID and App Store name, Sparkle feed URL ([initiatives/ota-updates.md](ota-updates.md)), and Windows signing name.
6. The Mac's local signing certificate "Stickler Dev": keep it, or make a new one. Since the Keychain trusts it by name, changing it re-prompts.
7. Tell the testers, since the app's name and icon will change under them.

## Steps

1. **Claim the name**: register dottts.app (and dottts.dev if wanted) and the GitHub org `dottts`. Check tmsearch.uspto.gov for DOTTTS and similar marks in class 9/42.
2. **Decide the stored identifiers** (section A): keep each one or migrate it. The open questions are below.
3. **One branch for the repo** (`cross-platform/various/changes` or similar): first the text people see and the docs (C, D), then the code and build names (B), then A's migrations. Each migration gets a check: `SticklerChecks` (renamed), core `cargo test`, Android unit tests, and `scripts/check-all.sh` since `format/` changes. Build and install the Mac app, and Android on the Pixel.
4. **Cut over outside the repo** (E), in one window: rename the GitHub repo and the remote, then the server's container, image, env and hostname. Then tell the testers.

### Checking it's done

- `git grep -i stickler`: the only hits left are in `specs/old`, `specs/long`, past changelog entries, `spikes/`, and the compatibility shims kept on purpose.
- On a Mac with existing data, install the new build. The notes, settings, sync sign-in, custom PDF CSS and existing `stickler://` links all still work.
- On Android: the same, on the Pixel (subject to the applicationId decision).
- Server: it restarts and runs with the old `STICKLER_*` env, and Bonjour discovery works from both clients.

## Open questions

- **Which stored identifiers to keep** (section A). The recommendation is to keep the ones nobody sees (the Mac bundle ID, the Keychain service, the Android Keystore alias) and to migrate the library folder only if the name shows. Either way, apps should keep reading `stickler://` links forever.
- **Android applicationId**: rename it before the first Play upload, or keep `app.stickler.android` for good?
- **The icon**: does it change with the name?
- **The checkout folder and the server hostname** (`~/Documents/stickler`, `ubuntu@stickler`): rename them too? Renaming the checkout moves Claude's memory folder.

## Changes

- 2026-12-14 — Initiative written: what the rename touches, and a search for name conflicts (dottts.com is an IT business, the Mac app Dottt is one letter away, and no store, package or trademark uses the exact name).
- 2026-12-16 — Added the Mac release disk image to what the rename touches.
