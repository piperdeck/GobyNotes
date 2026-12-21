#!/bin/bash
# Builds build/Goby.app.  Usage: scripts/build.sh [install|release]
#   install  also copies the app to /Applications
#   release  signs with Developer ID and makes a notarized, stapled disk image to share (specs/apps/macos.md)
set -euo pipefail
cd "$(dirname "$0")/.."

APP="build/Goby.app"

echo "▸ Building the Rust core"
../../core/scripts/build.sh mac

echo "▸ Compiling"
swift build -c release --product Goby
BIN_DIR="$(swift build -c release --show-bin-path)"
BIN="$BIN_DIR/Goby"

# The icon is designed in Resources/Goby.icon (Icon Composer). Compiling it the usual way
# needs Xcode's actool, so instead Icon Composer's ictool renders it, and the result is
# committed as Resources/AppIcon.icns. It's regenerated whenever the .icon changes.
ICTOOL="/Applications/Icon Composer.app/Contents/Executables/ictool"
ICON_SRC="Resources/Goby.icon"
if [ ! -f Resources/AppIcon.icns ] || [ -n "$(find "$ICON_SRC" -newer Resources/AppIcon.icns -print -quit)" ]; then
    if [ -x "$ICTOOL" ]; then
        echo "▸ Rendering icon from $ICON_SRC"
        rm -rf build/AppIcon.iconset && mkdir -p build
        "$ICTOOL" "$ICON_SRC" --export-image --output-file build/AppIcon-render.png \
            --platform macOS --rendition Default --width 1024 --height 1024 --scale 1 >/dev/null
        swift scripts/make-icon.swift build/AppIcon-render.png build/AppIcon.iconset
        iconutil -c icns build/AppIcon.iconset -o Resources/AppIcon.icns
    elif [ ! -f Resources/AppIcon.icns ]; then
        echo "✗ Resources/AppIcon.icns is missing and Icon Composer isn't installed to render it" >&2
        exit 1
    else
        echo "▸ Icon Composer not found; using the existing Resources/AppIcon.icns"
    fi
fi

echo "▸ Assembling $APP"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources" "$APP/Contents/Frameworks"
cp "$BIN" "$APP/Contents/MacOS/Goby"
# Sparkle, the updater (specs/apps/macos.md, "Releasing an update"). SwiftPM leaves it beside the binary.
ditto "$BIN_DIR/Sparkle.framework" "$APP/Contents/Frameworks/Sparkle.framework"
install_name_tool -add_rpath @executable_path/../Frameworks "$APP/Contents/MacOS/Goby"
cp Resources/Info.plist "$APP/Contents/Info.plist"

# The version comes from the newest version branch (macos/v0.5, or before the monorepo v0.4,
# v0.3, …) that HEAD contains, so main and feature branches show the version they were based
# on. Other apps' version branches (android/v0.1) don't count. The build number is the commit
# count. Without git or a version branch, Info.plist's own values stand.
# Remote ones (origin/macos/v0.5) count too, since a fresh clone has only those.
VERSION_BRANCH="$(git for-each-ref --merged HEAD --format='%(refname:short)' 'refs/heads/v[0-9]*' 'refs/heads/macos/v[0-9]*' \
    'refs/remotes/*/v[0-9]*' 'refs/remotes/*/macos/v[0-9]*' 2>/dev/null \
    | sed 's#^.*/##; s/^v//' | sort -t. -k1,1n -k2,2n -k3,3n | tail -1 || true)"
if [ -n "$VERSION_BRANCH" ]; then
    plutil -replace CFBundleShortVersionString -string "$VERSION_BRANCH" "$APP/Contents/Info.plist"
    plutil -replace CFBundleVersion -string "$(git rev-list --count HEAD)" "$APP/Contents/Info.plist"
    echo "▸ Version $VERSION_BRANCH ($(git rev-list --count HEAD))"
fi
cp Resources/AppIcon.icns "$APP/Contents/Resources/AppIcon.icns"
# highlight.js, which colors code blocks that name their language (BSD-3-Clause).
cp Resources/highlight/highlight.js Resources/highlight/LICENSE "$APP/Contents/Resources/"
mv "$APP/Contents/Resources/LICENSE" "$APP/Contents/Resources/highlight.js-LICENSE"

# SwiftPM records the deployment target as the SDK version, and AppKit uses that version to
# decide which look to give the app: anything before 26 gets the old, pre-Liquid Glass look,
# with an awkward toolbar and sidebar. Record the SDK it was really built with.
SDK_VERSION="$(xcrun --sdk macosx --show-sdk-version)"
BIN_OUT="$APP/Contents/MacOS/Goby"
vtool -set-build-version macos 14.0 "$SDK_VERSION" -replace -output "$BIN_OUT" "$BIN_OUT"
# The Keychain lets a build read the sync token without asking only if it's signed by the same team:
# an "Apple Development" certificate (a free Apple ID's, made in Xcode) has a team ID, so "Always
# Allow" lasts. A certificate without one ("Stickler Dev", self-signed) keeps the app's identity, but
# the Keychain's partition list still sees each build as new (its code hash) and asks again; ad hoc,
# the last resort, changes everything every build (specs/apps/macos.md).
# Sparkle's helpers are signed from the inside out, then the framework, then the app (codesign has no
# reliable --deep). Usage: sign <identity> [codesign options…]
sign() {
    local id="$1"; shift
    local fw="$APP/Contents/Frameworks/Sparkle.framework"
    for code in "$fw"/Versions/B/XPCServices/*.xpc "$fw/Versions/B/Autoupdate" "$fw/Versions/B/Updater.app" "$fw" "$APP"; do
        codesign --force "$@" --preserve-metadata=entitlements --sign "$id" "$code"
    done
}
CERTS="$(security find-identity -v -p codesigning)"
IDENTITY="$(echo "$CERTS" | sed -n 's/.*"\(Apple Development: [^"]*\)".*/\1/p' | head -1)"
if [ -z "$IDENTITY" ]; then
    IDENTITY="Stickler Dev"
    security find-identity -p codesigning | grep -q "\"$IDENTITY\"" || IDENTITY=-
fi
sign "$IDENTITY"

if [ "${1:-}" = "release" ]; then
    # Other Macs open only a Developer ID build that Apple has notarized. Notarizing needs the
    # hardened runtime and a secure timestamp, and the credentials stored once as the "notary"
    # profile (xcrun notarytool store-credentials notary --apple-id … --team-id G54YJVMJZ9).
    IDENTITY="$(echo "$CERTS" | sed -n 's/.*"\(Developer ID Application: [^"]*\)".*/\1/p' | head -1)"
    if [ -z "$IDENTITY" ]; then
        echo "✗ No Developer ID Application certificate in the keychain (specs/apps/macos.md, Signing)" >&2
        exit 1
    fi
    echo "▸ Signing with $IDENTITY"
    sign "$IDENTITY" --options runtime --timestamp
    # The disk image opens on the app beside a link to Applications. Their window layout is a
    # .DS_Store arranged once in Finder and kept as Resources/dmg-DS_Store (specs/apps/macos.md).
    VERSION="$(/usr/libexec/PlistBuddy -c 'Print CFBundleShortVersionString' "$APP/Contents/Info.plist")"
    DMG="build/Goby-$VERSION.dmg"
    echo "▸ Making $DMG"
    rm -rf build/dmg "$DMG" && mkdir build/dmg
    ditto "$APP" build/dmg/Goby.app
    ln -s /Applications build/dmg/Applications
    [ -f Resources/dmg-DS_Store ] && cp Resources/dmg-DS_Store build/dmg/.DS_Store
    hdiutil create -quiet -volname Goby -srcfolder build/dmg -format UDZO "$DMG"
    rm -rf build/dmg
    codesign --sign "$IDENTITY" --timestamp "$DMG"
    # Notarizing the image covers the app inside it too.
    echo "▸ Notarizing (this takes a few minutes)"
    RESULT="$(xcrun notarytool submit "$DMG" --keychain-profile notary --wait 2>&1)" || true
    echo "$RESULT"
    if ! echo "$RESULT" | grep -q "status: Accepted"; then
        ID="$(echo "$RESULT" | sed -n 's/^ *id: //p' | head -1)"
        [ -n "$ID" ] && xcrun notarytool log "$ID" --keychain-profile notary >&2
        echo "✗ Notarization failed" >&2
        exit 1
    fi
    xcrun stapler staple "$DMG"
    echo "✓ Built $DMG, signed, notarized and stapled: share that"
    exit 0
fi

if [ "${1:-}" = "install" ]; then
    echo "▸ Installing to /Applications"
    osascript -e 'tell application id "app.gobynotes.Goby" to quit' >/dev/null 2>&1 || true
    # The app from before the rename to Goby: quit it and remove it. Its data moves on Goby's first launch.
    if pgrep -qx Stickler; then osascript -e 'tell application id "app.stickler.Stickler" to quit' >/dev/null 2>&1 || true; fi
    # Quitting finishes a moment later; replacing or reopening it before then fails.
    for _ in $(seq 50); do pgrep -qx Goby || pgrep -qx Stickler || break; sleep 0.2; done
    rm -rf /Applications/Goby.app /Applications/Stickler.app
    ditto "$APP" /Applications/Goby.app
    # Register the app with Launch Services right away.
    /System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f /Applications/Goby.app
    echo "✓ Installed. Open it with: open -a Goby"
else
    echo "✓ Built $APP"
fi
