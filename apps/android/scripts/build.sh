#!/bin/bash
# Builds Goby for Android, installs it on the connected device (or running emulator) and
# relaunches it, like the Mac's `scripts/build.sh install`.
set -e
cd "$(dirname "$0")/.."
# Gradle needs a JDK it supports; Android Studio's own is one.
JBR="/Applications/Android Studio.app/Contents/jbr/Contents/Home"
if [ -z "$JAVA_HOME" ] && [ -d "$JBR" ]; then export JAVA_HOME="$JBR"; fi
ADB="${ADB:-$(command -v adb || echo "$HOME/Library/Android/sdk/platform-tools/adb")}"

./gradlew :app:assembleDebug
if ! "$ADB" devices | sed 1d | grep -qw device; then
    echo "Built, but no device or emulator is connected. Start one with: emulator -avd <name> (emulator -list-avds lists them)."
    exit 1
fi
# Debug builds are Goby Testing, app.gobynotes.android.debug (its classes keep the app.gobynotes.android package).
"$ADB" shell am force-stop app.gobynotes.android.debug || true
./gradlew :app:installDebug
"$ADB" shell am start -n app.gobynotes.android.debug/app.gobynotes.android.MainActivity
