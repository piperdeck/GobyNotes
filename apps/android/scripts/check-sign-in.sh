#!/bin/bash
# Runs SignInTest on the device ANDROID_SERIAL names (the emulator), with a test Goby Server on this computer.
# Needs Node, and `npm install` in apps/server. Extra arguments go to Gradle.
set -euo pipefail
cd "$(dirname "$0")/.."
folder=$(mktemp -d)
mkfifo "$folder/stop"
node ../../core/tests/server.mjs < "$folder/stop" > "$folder/info" &
server=$!
exec 3> "$folder/stop"   # the server stops when its stdin closes; Gradle's daemon would keep this open, so it's killed
trap 'kill $server; rm -r "$folder"' EXIT
for _ in $(seq 100); do [ -s "$folder/info" ] && break; sleep 0.1; done
read -r base username password < <(node -p 'const i = JSON.parse(require("fs").readFileSync(process.argv[1])); [i.base, i.username, i.password].join(" ")' "$folder/info")
port=${base##*:}
adb="${ANDROID_HOME:-$HOME/Library/Android/sdk}/platform-tools/adb"
"$adb" reverse "tcp:$port" "tcp:$port" > /dev/null
arg=-Pandroid.testInstrumentationRunnerArguments
./gradlew :app:connectedDebugAndroidTest "$arg.class=app.gobynotes.android.SignInTest" \
    "$arg.server=$base" "$arg.username=$username" "$arg.password=$password" "$@"
"$adb" reverse --remove "tcp:$port"
