# Initiative: updates that reach testers by themselves

**Goal:** a release reaches every tester without them having to do anything. Each app updates through its platform's own channel, and an app the server has left behind says so and offers the update. This has to be done **before the first beta tester**: an updater only reaches people whose installed build already has one, so anyone who installs earlier has to reinstall by hand.

**State (2026-12-23):** the Mac's part (steps 2–3 and 6) is done; 0.8, 0.8.1, 0.9, 0.10.1, 0.10.2 and 0.11 were released through it. What's left there is the end-to-end test: watch a copy installed from a release update itself to the next (0.9 is the first a 0.8.x tester can be offered). On Android (2026-12-26), 0.10.1 is the first build meant for Play and its bundle is built, but nothing is uploaded yet. Step 5 isn't started. Step 5 matters now: 0.9 is protocol 3, so a device still on 0.8 just shows a sync error until it's updated.

## Where things stand

- **Mac:** testers install a release's DMG from GitHub, and Sparkle updates it (steps 2–3). Before that they built `main` themselves, so a downloaded copy would have been stopped by Gatekeeper.
- **Android:** `bundleRelease` makes a bundle signed with the upload key, and debug builds are Goby Testing, installed beside the Play copy ([android.md](../apps/android.md), "The Play build"). The Play Console app exists but has nothing uploaded, and its package name must be changed to `app.gobynotes.android` first.
- **Windows:** built and checked in the VM, with a script that releases it (`scripts/release-windows.sh`); nothing's published ([windows.md](../apps/windows.md), "Installing and updates").
- **iOS:** not started ([ios.md](../apps/ios.md)).
- **Server:** Docker images for amd64 and arm64, tagged with the version, the release and `latest` ([server.md](../apps/server.md)). Piper updates it.
- **Compatibility:** the core already notices when a device and server speak no protocol version in common, and returns `app_too_old` or `server_too_old` with a message (`core/src/api.rs`, `format/SyncFormat.md`, "Protocol"). The admin panel lists each device's app and protocol version and warns about devices that are too old. It hasn't been checked whether the apps show the person anything more than a sync error.

## The shape

One channel per platform, chosen because the platform already trusts it, instead of one updater of Goby's own:

| App | Channel | How an update arrives |
| --- | --- | --- |
| Mac | **Sparkle**, with Developer ID signing and notarisation | The app checks an appcast once a day, then downloads, installs and relaunches when the person agrees. There's also "Check for Updates…" in the Goby menu. |
| Android | Google Play's **internal testing** track | Play installs it, the same way as any other app update. |
| iOS | **TestFlight** (later, with [rust-core](rust-core.md) step 8) | TestFlight installs it. Builds expire after 90 days. |
| Windows | **Velopack** | The app downloads it in the background and applies it on the next launch. It ships in the first build a tester gets. |
| Server | The Docker images as they are | `docker compose pull && docker compose up -d`. |

- **Files live on GitHub Releases** (the repository is public): the Mac's notarised zip and its appcast, and later Velopack's feed. A release is named after the version, as the `*/v*` branches already name them.
- **Testers get releases, not `main`**, so pushing to `main` ships nothing (see `project.md`, "Working rules").
- **No downgrades.** An update may convert notes to a newer formatVersion or mapping version, so going back to an older build isn't supported.

### Keeping apps and server compatible

The apps won't update at the same time: a TestFlight build can wait for review while Play's arrives overnight, and testers ignore update prompts. So:

1. **The server is released first**, then the apps. A new mapping version needs a server that reads it (server.md).
2. **Once there are testers, the server speaks the previous protocol version as well as the new one**, and stops speaking the old one only when the admin panel shows no device still using it. This changes the "no promise while unreleased" rule in `format/SyncFormat.md` and server.md.
3. **An app the server has left behind says "Goby needs updating to sync", with an Update button**: Sparkle's update check on the Mac, the Play listing on Android, TestFlight on iOS. It doesn't just show a sync error. Its notes stay editable offline and sync once it's updated.

## Steps

| # | Step | State |
| --- | --- | --- |
| 1 | Accounts (these take calendar time): the **Apple Developer Program** ($99 a year, which TestFlight needs too) and a **Google Play Console** developer account ($25 once, with identity verification that can take days). Make the Developer ID Application certificate, an App Store Connect API key for notarisation, and Sparkle's EdDSA key pair. Keep the keys out of the repository | Apple's side done (Developer ID certificate, the `notary` profile); Sparkle's key made 2026-12-21, in Piper's login keychain (back it up: `generate_keys -x <file>`). Play account made, with its Goby Notes app (2026-12-25) |
| 2 | **Mac, signed for distribution:** a `release` mode in `scripts/build.sh` that signs with Developer ID and a hardened runtime, notarises (`notarytool submit --wait`), staples, and zips the app. Check that the Keychain stops asking for the sync token's password between versions (it names the team now) | Done: it makes a DMG, not a zip, and Sparkle installs from that too |
| 3 | **Mac, Sparkle:** the Swift package added to `Package.swift`, `Sparkle.framework` copied into the bundle by `build.sh`, `SUFeedURL` and `SUPublicEDKey` in `Info.plist`, "Check for Updates…" in the Goby menu, and automatic daily checks. A `scripts/release-macos.sh` runs `generate_appcast` and uploads the zip and appcast to a GitHub release. To test it: install version N, release N+1, and watch N update itself | Built 2026-12-21; the end-to-end test is still to do. The feed is the rolling `macos-updates` release and each DMG is in `macos-v<version>` ([macos.md](../apps/macos.md), "Releasing an update") |
| 4 | **Android, on Play:** an upload key and a `release` `signingConfig` (read from a file outside the repository), `bundleRelease`, the app's Play listing (the minimum that internal testing needs), and the internal testing track with the testers' Google accounts. A `scripts/release-android.sh` builds the bundle, and Piper uploads it (or it goes up through the Play Developer API later; the first upload has to be by hand). Production isn't needed: new personal accounts need 12 testers for 14 days on closed testing before production, but internal testing is exempt | Signing, `versionCode` and the bundle done 2026-12-25 (`./gradlew :app:bundleRelease`; no script, it's one command). To do: fix the Play app's package name, the first upload, the listing's minimum, the testers |
| 5 | **Compatibility:** each app's "needs updating" message and Update button, built from the core's `app_too_old`. The server speaks two protocol versions when it moves to a new one (how a server handles an older protocol is designed when the first one comes up, since protocol 3 doesn't exist yet). Update the rules in `format/SyncFormat.md` and server.md. Write the release order (server, then apps) into the release scripts' output | Not started |
| 6 | **Retire the testers' build-from-`main` script**: the README points them to the latest release instead. Piper still installs from the checkout with `build.sh install` | Done 2026-12-21: the script is removed and the Mac README says where to download Goby |
| Later | TestFlight with iOS (rust-core step 8). Code signing for Windows when paying customers are near (`project.md`, "Getting it to testers"). A GitHub Actions job per platform that builds on a version tag, if releasing by hand gets tedious | — |

Steps 2–3 and 4 don't depend on each other. Once step 1's accounts exist, either can go first.

## Open questions

- **Who are the first testers on?** If nobody's on Android yet, steps 2–3 come first.
- **Does Sparkle install updates without asking?** It can install silently in the background. The plan is to ask, which is Sparkle's default.
- ~~**Is a debug-signed Android build still needed for Piper's own phone** alongside the Play one?~~ Yes: debug builds are Goby Testing (`app.gobynotes.android.debug`), sharing notes with the Play copy through sync (2026-12-25).

## Changes

- 2026-12-14 — Initiative written: Sparkle on the Mac, Play internal testing on Android, TestFlight and Velopack later, releases on GitHub, and the server speaking the previous protocol version once there are testers.
- 2026-12-21 — Stickler is now Goby. See [long/2026-12-21-rename-to-goby.md](../long/2026-12-21-rename-to-goby.md).
- 2026-12-21 — Mac steps 2–3 built: Sparkle, with the feed in the rolling `macos-updates` release and each version's DMG in `macos-v<version>`, published by `scripts/release-macos.sh`.
- 2026-12-21 — Step 6 done on the Mac: testers' build-from-`main` script removed; they install a release.
- 2026-12-23 — State: the Mac has released 0.8, 0.8.1 and 0.9 through Sparkle; the end-to-end test can be done with 0.8.x testers, and step 5 matters now that 0.9 cuts 0.8 off.
- 2026-12-25 — Step 4's build: release signing with the upload key, `versionCode` from the version (two digits a part), debug builds as Goby Testing beside the Play copy. Nothing uploaded yet.
- 2026-12-26 — 0.10 cut, the first release for Play. Its bundle (`versionCode` 1000) is built and its release build tried on the emulator; not uploaded yet. 0.10 is protocol 4, so the server and every device move to it together.
- 2026-12-26 — 0.10.1 for the Mac (released through Sparkle) and Android (its bundle, `versionCode` 1001, replaces 0.10's for the first upload), with the fixes of `cross-platform/various/improvements`. The server is on 0.10.
- 2026-12-27 — Windows: Velopack built into the app, with a script that makes the packages and a check that installs, updates and uninstalls them. Not published.
- 2026-12-29 — Windows: `scripts/release-windows.sh` publishes a version's installers and its feed. Not used yet.
- 2026-12-30 — 0.11 for the Mac (released through Sparkle) and Android (its bundle, `versionCode` 1100, is built for Piper to upload). Windows is in 0.11's version line, not published until it's been tried on a real x64 PC.
- 2026-12-30 — 0.11.1 for Android: its bundle (`versionCode` 1101) replaces 0.11's for the first upload.
