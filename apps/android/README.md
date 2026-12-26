# Goby for Android

The Android app. What each feature does is in [specs/features/](../../specs/features), how this app designs and builds it in [specs/apps/android.md](../../specs/apps/android.md), and what isn't built yet in that spec's "Not built" and "Gaps" notes. Kotlin, Jetpack Compose with Material 3 for the screens, and a custom `EditText` (`NoteEditText`) for the note itself.

Run everything from this folder (`apps/android`).

- **Build, install and relaunch:** `scripts/build.sh` (needs a connected device or a running emulator). With the emulator running too, pick the phone: `ANDROID_SERIAL=<the phone's serial from adb devices> scripts/build.sh`.
- **Unit tests:** `./gradlew :app:testDebugUnitTest`. They check every note in `../../format/fixtures/notes` loads, saves back byte for byte, and exports the same Markdown as the Mac, and sync on the Rust core: `SyncTest` runs two libraries through a real Goby Server (it needs Node and `apps/server`'s `npm install`, and skips without them).
- **Editor tests, on the `stickler` emulator** (never the phone; see [specs/apps/android.md](../../specs/apps/android.md), "Building and testing"): `ANDROID_SERIAL=emulator-5554 ./gradlew :app:connectedDebugAndroidTest`. They uninstall the app from the emulator when they finish.

Gradle needs a JDK from 17 to 25. `scripts/build.sh` uses Android Studio's own when `JAVA_HOME` isn't set; otherwise run `export JAVA_HOME="/Applications/Android Studio.app/Contents/jbr/Contents/Home"` first.

## Where things are

- `format/`: the note model (`Note`, kept as its JSON object so unknown keys survive), its file read and written by the Rust core, ports of the Mac's parsers (`Parsers.kt`) and Markdown export (`Markdown.kt`).
- `editor/`: `NoteEditText`, with its drawing, touch, clipboard and keys in files beside it, the spans that hold a note's data (`NoteMarks`, read and written by `NoteContent`), the drawing of chips, images and tables (`ObjectRenderer`), and the display-only styling (`Styler`).
- `sync/`: Goby Server sync on the Rust core: `Sync` (the account, the token in the Keystore, the state the screens show, `SyncWorker`), `SyncHost` (the library as the core's `Host`), `SyncedSettings`, `Tls` (the core's certificate checks through Android's trust store).
- `ui/`: the Compose screens.
- `Library.kt`: the notes on disk, `<filesDir>/library/Notes`, as on the Mac.

## Sync

Through Goby Server, on the Rust core (`core/`), as every app will: Settings ▸ Sync. The app is 64-bit only, as the core is. `CoreOnDeviceTest` checks the core on a device. Cloud folder sync, which needed provider keys here, is on pause.
