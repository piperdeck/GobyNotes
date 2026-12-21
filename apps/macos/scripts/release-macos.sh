#!/bin/bash
# Releases the Mac app to testers: run on a clean checkout of its version branch (macos/v0.8), with the
# version's section written in CHANGELOG.md. It builds the notarized DMG, puts it in the GitHub release
# macos-v<version>, and replaces the appcast in the rolling macos-updates release, which every installed
# copy checks (specs/apps/macos.md, "Releasing an update"). Release the server first if this needs a newer one.
set -euo pipefail
cd "$(dirname "$0")/.."

REPO=piperdeck/GobyNotes
BRANCH="$(git rev-parse --abbrev-ref HEAD)"
VERSION="${BRANCH#macos/v}"
[[ "$BRANCH" == macos/v* ]] || { echo "✗ Check out the version branch (macos/v…) first, not $BRANCH" >&2; exit 1; }
[ -z "$(git status --porcelain)" ] || { echo "✗ Commit or stash your changes first: the release is built from HEAD" >&2; exit 1; }
gh auth status >/dev/null 2>&1 || { echo "✗ gh isn't signed in to GitHub (gh auth login)" >&2; exit 1; }

# The version's changelog section becomes the release notes, on GitHub and in Sparkle's window.
NOTES="build/appcast/Goby-$VERSION.md"
rm -rf build/appcast && mkdir -p build/appcast
awk -v v="$VERSION" '/^## / { on = ($2 == v); next } on' CHANGELOG.md > "$NOTES"
grep -q '[^[:space:]]' "$NOTES" || { echo "✗ CHANGELOG.md has no \"## $VERSION\" section" >&2; exit 1; }

scripts/build.sh release
DMG="build/Goby-$VERSION.dmg"
[ -f "$DMG" ] || { echo "✗ $DMG wasn't built: is $BRANCH the newest version branch HEAD contains?" >&2; exit 1; }
cp "$DMG" build/appcast/

echo "▸ Writing the appcast (signed with Sparkle's key in the login keychain)"
# Only this version: the folder holds no older archives, so the feed lists just the newest.
.build/artifacts/sparkle/Sparkle/bin/generate_appcast --embed-release-notes \
    --download-url-prefix "https://github.com/$REPO/releases/download/macos-v$VERSION/" build/appcast

echo "▸ Publishing macos-v$VERSION"
gh release create "macos-v$VERSION" "$DMG" --repo "$REPO" --target "$(git rev-parse HEAD)" \
    --title "Goby for Mac $VERSION" --notes-file "$NOTES" --latest=false
gh release view macos-updates --repo "$REPO" >/dev/null 2>&1 ||
    gh release create macos-updates --repo "$REPO" --title "Mac update feed" --latest=false \
        --notes "The appcast installed copies of Goby for Mac check for updates. Download Goby from its version's release."
gh release upload macos-updates build/appcast/appcast.xml --repo "$REPO" --clobber
echo "✓ Released $VERSION: installed copies offer it within a day, or now through Goby ▸ Check for Updates…"
