# Initiative: renaming Stickler to Goby

*Finished on 2026-12-21: the app, the repo, the GitHub repository (`piperdeck/GobyNotes`), the checkout and the server's deployment and host are Goby ([long/2026-12-21-rename-to-goby.md](../long/2026-12-21-rename-to-goby.md)). What it left open is now in [project.md](../project.md) ("Getting it to testers": the trademark check, the domains and the GitHub org) and [apps/server.md](../apps/server.md) ("Running it": the `STICKLER_*` fallback, the public address, the old deployment kept). Kept on purpose: `stickler://` links are read forever. Left with the old name, since nothing depends on it: the `stickler` emulator, the "Stickler Dev" signing certificate and the VM's `C:\src\stickler` clone. Read the rest for history only.*

Piper is renaming the app from Stickler to Goby (name decided 2026-12-17). This file is the plan: what the rename touches, what's stored on devices and the server and needs care, and what else uses the name.

## Where things stand

- 2026-12-14: what the rename touches researched and written up (this file). Nothing renamed yet.
- 2026-12-17: the name is Goby. Conflicts searched the same day: usable with a qualifier, pending a trademark check (below).
- 2026-12-21: the five US GOBY marks checked at TSDR (all live; two cover software); Canada not settled (below).
- 2026-12-21: the server's deployment and its host renamed Goby (step 4, item 3); its public address unchanged.
- 2026-12-21: step 4 begun: the GitHub repo is `piperdeck/GobyNotes` and the checkout `~/Documents/GobyNotes`.
- 2026-12-21: **steps 2 and 3 done** on `cross-platform/various/changes-4` ([long/2026-12-21-rename-to-goby.md](../long/2026-12-21-rename-to-goby.md)). Piper decided: the app is shown as "Goby"; IDs are `app.gobynotes.*`; links are written `goby://` and `stickler://` is read forever; **nothing keeps the old name**, with a migration wherever there's data; the branch changes only the repo. **Next: step 4**, the cutover outside the repo. The Windows build was checked in the VM the same day: it builds, passes its checks and the core's tests, and installs, with the old install removed and the scratch note moved.

"Stickler" appears on about 1,544 lines in the repo (`git grep -i stickler`, 2026-12-14), across every app, `core/`, `format/`, the specs and the scripts. Most of these are a find-and-replace. About a dozen are identifiers saved on devices, in note files or on the server (section A below), and each one needs either a migration or a deliberate choice to keep the old value.

## Name conflicts

Searched on 2026-12-17: the web, the App Store (iOS and Mac), Google Play, GitHub, npm, crates.io, PyPI, Homebrew, domain registries, and third-party listings of US trademarks. The USPTO's own database wasn't checked.

**Verdict:** no notes or sticky-notes app called Goby turned up, but the bare name is crowded. goby.app and most other short domains are taken, several apps use the name, and there's a US trademark on GOBY for (ride-sharing) software. The name is usable with a qualifier, such as "Goby Notes" with gobynotes.app, once the trademark has been checked properly.

### Trademarks

**US, checked at the USPTO's TSDR on 2026-12-21.** All five are live and registered. These are only the five serials found earlier: the USPTO's full search, for any other mark containing GOBY, wasn't run.

| Mark | Owner | Covers | Status (TSDR, 2026-12-21) |
|---|---|---|---|
| **GOBY**, serial 87265185, reg. 5607641 | RideShark Corporation (Ottawa, Canada) | **Class 9 software**: "computer software to assist individuals in the field of ride sharing and travel management" | Live, registered 2018-11-13; §8 and §15 declarations accepted 2024-08-30, so it's incontestable. **The closest one: same word, also class 9 software.** |
| **GOBY**, serial 79396733, reg. 8090410 | GOBY AS (Norway) | Wave-power plants (class 7), their construction (37), and in **class 42 "design and development of software for management, regulation and monitoring of energy systems" and SaaS** | Live, registered 2026-01-06. **The second closest: software, though for energy systems.** |
| GOBY, serial 77634706, reg. 3832622 | Conservice, LLC (Utah) (was Goby Inc.) | Sustainability and energy-efficiency consulting (35, 37, 45) | Live, renewed 2020 |
| GOBY, serial 87207764, reg. 5209284 | Timur Sagir (New York) | Shoes (class 25) | Live |
| GOBY, serial 86938084, reg. 5111305 | BGLG, Inc. | Toothpaste and toothbrushes (classes 3 and 21) | Live |

**Canada, CIPO, 2026-12-21: not settled.** The Canadian Trademarks Database's search needs JavaScript, so it couldn't be queried from a session. Web searches of its indexed records found no GOBY record, only similar marks: GOBI (Qualcomm, TMA818935, chips and software), GEOBY (TMA493048, strollers), GOOBY (TMA1254137, dog apparel). That doesn't rule one out, especially for RideShark, a Canadian company. Search https://ised-isde.canada.ca/cipo/trademark-search/srch in a browser for "GOBY" and for owner "RideShark".

**Before spending money on the name**, ask a trademark lawyer about RideShark's class 9 registration and GOBY AS's class 42 one. A qualifier ("Goby Notes") may be what makes the name registrable.

### Apps and software

- **App Store**: no live app found called exactly "Goby". An old marketplace app had the name (id1440576478, no longer listed) and may still hold it; only App Store Connect can say. Similar names: Goby Live (translating messenger, Productivity), GOby: Fish ID, Goby AI (food scanner), Goby Homes and Goby Ministries. All have few ratings.
- **Mac App Store**: Goby Studio, a developer-storage cleaner. The only Mac app found.
- **Google Play**: GoBy, Goby (travel), Goby Cleaner, Gobycar, GOby: Fish ID and others, all small. `app.goby.android` has no listing.
- **Goby wallet** (goby.app): a crypto wallet browser extension. It's the reason goby.app isn't available.
- **Goby** (gobysec): a security scanner, about 1,500 GitHub stars. **Goby** (goby-lang): a programming language, about 3,500 stars, quiet since 2023. Along with "Go by Example", these will crowd search results.

### Domains and package names

| Where | Taken | Free on 2026-12-17 |
|---|---|---|
| Domains | goby.app, .dev, .com, .net, .org, .io, .co, .me; gobyapp.com, getgoby.com, getgoby.app (registered 2026-12-01) | **gobynotes.app, gobynotes.com**, goby-notes.com, goby-app.com, usegoby.com, goby.page, gobyapp.dev |
| GitHub | `goby` (a user) | `gobynotes`, `gobyapp`, `goby-app`, `getgoby`. `piperdeck/goby` works as the repo name whatever is chosen. |
| Packages | npm `goby`, PyPI `goby` | crates.io `goby`, Homebrew `goby` |

## What the rename touches

### A. Identifiers stored on devices or in data (decide before renaming)

Changing these without a migration loses data or breaks links for existing users: the Mac beta testers, and Piper and a friend on Android and sync.

| What | Where | What changing it does | Recommendation |
|---|---|---|---|
| **`stickler://note/<UUID>` link scheme** | Saved inside note files (`format/NoteFormat.md` §Link and anchors). Also `Info.plist` `CFBundleURLSchemes` and Android `Paste.kt`'s regex. | Every existing note-to-note link would stop working | Add `goby://` and **keep reading `stickler://` forever** (per the "unknown data" rule). Write `goby://` from now on, which needs a format changelog entry, the fixtures, and `scripts/check-all.sh`. Or keep `stickler://` as an internal, invisible scheme. |
| **Mac bundle ID** `app.stickler.Stickler` | `apps/macos/Resources/Info.plist` | macOS sees a new app: user defaults (settings) start empty, Keychain access is re-prompted, and Login Items and permissions are reset | Keep it, or migrate the defaults domain on first launch. Bundle IDs aren't shown to anyone. |
| **Mac library folder** `~/Library/Application Support/Stickler` | `SticklerCore/NoteStore.swift:19`, `format/NoteFormat.md:18` | Notes would seem to vanish | If renamed, move the folder on first launch when the new one is missing |
| **Keychain service** `"Stickler Server"` | `SticklerSync/SyncSession.swift:63` | Sync signs out | Keep it, or read the old item and re-save it once |
| **PDF CSS path** `~/.stickler/stickler-pdf.css` | `SticklerKit/ExportStyles.swift:9` (the default, and the user setting stores the path) | Custom export styles are lost | Fall back to the old path if it exists |
| **Android applicationId** `app.stickler.android` | `apps/android/app/build.gradle.kts:19` | It installs as a separate app, and the old one's notes, token and prefs stay behind. This is **permanent once on Play.** | Decide before the first Play upload. Renaming now means a one-time manual move for 2 people (export, or re-sync from the server). |
| Android Keystore alias `stickler-sync-token` | `sync/TokenStore.kt:44` | Sync signs out | Keep it |
| Android `Pictures/Stickler` | `ui/ImageSheet.kt:136` | New saves go to a new folder (harmless) | Rename |
| **Server env vars** `STICKLER_*` (DATA, ALLOW_HTTP, PUBLIC_URL, ADVERTISE, SERVER_NAME, TRUSTED_PROXIES, MAX_IMAGE_MB, USER_QUOTA_GB) | `apps/server/src`, its README, `format/SyncFormat.md` | The running deployment's config is silently ignored | Accept `GOBY_*` with a fallback to `STICKLER_*` |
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
- "Stickler Server", "Stickler Monitor" and "Stickler Sync" become **Goby Server / Monitor / Sync**.
- The link-preview user agent: `LinkFetcher.kt:52`.
- **The icon** (`Stickler.icon`, `AppIcon.icns`, Android launcher icon): does the artwork need to change for the new name?
- Test fixtures and snapshots that contain the word (`format/fixtures`, `SticklerChecks/Snapshots.swift`, `ExportTests.swift`). Update them along with the strings.

### D. Docs, specs and project rules

- `README.md`, each app's README/CLAUDE.md, `format/*.md` titles, `specs/project.md` ("The Stickler project", "Stickler Monitor", ...), `specs/features/*`, `specs/apps/*`, and the initiatives. Add a changes-list entry in each spec you touch, and write the rename up in `specs/long/2026-12-XX-rename-to-goby.md`.
- Leave `specs/old/` and `specs/long/` as they are (they're records). Leave the CHANGELOGs' past entries too, and add an `## Unreleased` entry "Stickler is now Goby" in each.
- Root `CLAUDE.md` and Piper's memory files (`~/.claude/projects/-Users-piperdeck-Documents-stickler/memory/`): the server's host name, the emulator name, and the checkout path.

### E. Outside the repo

1. ~~**GitHub repo**~~ Done 2026-12-21 (Piper): `piperdeck/stickler` is now **`piperdeck/GobyNotes`**. The `GitHub` remote, the clone URL in `Update Goby.command` and the note schema's `$id` point at it. Testers' updaters from before the rename keep working through GitHub's redirect.
2. ~~**Checkout folder**~~ Done 2026-12-21: `~/Documents/stickler` is now **`~/Documents/GobyNotes`**. Claude's project folder was copied to `~/.claude/projects/-Users-piperdeck-Documents-GobyNotes` (the old one is kept until Piper deletes it), and the VM's clone pulls from the new path (it stays at `C:\src\stickler` in the VM).
3. ~~**The server's deployment**~~ Done 2026-12-21: it runs Goby Server as `goby-server`, from the `goby-server` image, with `GOBY_*` env, on a new `goby-data` volume copied from the old one, built from a checkout that pulls from `piperdeck/GobyNotes`. The old container, images and volume are kept, stopped, as a fallback until Piper says they can go. Its host was renamed Goby too (its Tailscale and Linux names). Its public address is unchanged, so every device's sign-in keeps working; changing that means changing the proxy in front of it, and every device signing in again.
4. **Domains**: register gobynotes.app (goby.app is taken), then add DNS, Caddy, and the certificate.
5. **Future accounts** (see "Name conflicts"): Google Play package name (decide A's applicationId first), Apple bundle ID and App Store name, Sparkle feed URL ([initiatives/ota-updates.md](../initiatives/ota-updates.md)), and Windows signing name.
6. The Mac's local signing certificate "Stickler Dev": keep it, or make a new one. Since the Keychain trusts it by name, changing it re-prompts.
7. Tell the testers, since the app's name and icon will change under them.

## Steps

1. ~~**Check the name**~~ Done 2026-12-21, as far as needed while nothing is spent on the name (Piper): the US marks checked at TSDR ("Trademarks", above). Put off until money is spent on the name: the trademark lawyer, the Canadian database search, and claiming gobynotes.app, gobynotes.com and the GitHub org `gobynotes`.
2. **Decide the stored identifiers** (section A): keep each one or migrate it. The open questions are below.
3. **One branch for the repo** (`cross-platform/various/changes` or similar): first the text people see and the docs (C, D), then the code and build names (B), then A's migrations. Each migration gets a check: `SticklerChecks` (renamed), core `cargo test`, Android unit tests, and `scripts/check-all.sh` since `format/` changes. Build and install the Mac app, and Android on the Pixel.
4. **Cut over outside the repo** (E), in one window: rename the GitHub repo and the remote, then the server's container, image, env and hostname. Then tell the testers.

### Checking it's done

- `git grep -i stickler`: the only hits left are in `specs/old`, `specs/long`, past changelog entries, `spikes/`, and the compatibility shims kept on purpose.
- On a Mac with existing data, install the new build. The notes, settings, sync sign-in, custom PDF CSS and existing `stickler://` links all still work.
- On Android: the same, on the Pixel (subject to the applicationId decision).
- Server: it restarts and runs with the old `STICKLER_*` env, and Bonjour discovery works from both clients.

## Open questions

Answered on 2026-12-21: the name shown is "Goby"; IDs are `app.gobynotes.*`; every stored identifier is renamed (the Android `applicationId` too, so its two users move through sync); the icon artwork is unchanged for now; the checkout folder and the server hostname wait for step 4. Kept below for the record.


- **The public name and domain**: goby.app is taken and the bare name may still be reserved on the App Store. "Goby Notes" with gobynotes.app is the recommendation; the app can still be called Goby once installed.
- **The app IDs**: `app.goby.*` follows a domain someone else owns. If gobynotes.app is the domain, `app.gobynotes.*` matches it.
- **Which stored identifiers to keep** (section A). The recommendation is to keep the ones nobody sees (the Mac bundle ID, the Keychain service, the Android Keystore alias) and to migrate the library folder only if the name shows. Either way, apps should keep reading `stickler://` links forever.
- **Android applicationId**: rename it before the first Play upload, or keep `app.stickler.android` for good?
- **The icon**: does it change with the name?
- **The checkout folder and the server hostname** (`~/Documents/stickler`, the server's host name): rename them too? Renaming the checkout moves Claude's memory folder.

## Changes

- 2026-12-14 — Initiative written: what the rename touches.
- 2026-12-16 — Added the Mac release disk image to what the rename touches.
- 2026-12-17 — The new name is Goby. Name conflicts searched: no notes app uses it, but goby.app is taken and RideShark has a US trademark on GOBY for ride-sharing software.
- 2026-12-21 — Steps 2 and 3 done: the decisions made, and the repo renamed, with migrations (see [long/2026-12-21-rename-to-goby.md](../long/2026-12-21-rename-to-goby.md)). Step 4, the cutover, is next.
- 2026-12-21 — US trademarks checked at TSDR: RideShark (class 9 software) and GOBY AS (class 42 software and SaaS) are live; the Canadian database couldn't be searched from a session.
- 2026-12-21 — Step 1 done for now (Piper): no money is spent on the name yet, so the lawyer, the Canadian search and claiming the domains and GitHub org wait until then.
- 2026-12-21 — Step 4 begun: the GitHub repo renamed `piperdeck/GobyNotes`, and the checkout moved to `~/Documents/GobyNotes`.
- 2026-12-21 — The server's deployment renamed Goby, keeping its host name and address; the host's name taken out of the specs.
- 2026-12-21 — The server's host renamed Goby (its Tailscale and Linux names); its public address unchanged.
