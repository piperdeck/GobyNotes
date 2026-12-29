#!/bin/bash
# Releases the Windows app to testers: run on the Mac, on a clean checkout of its version branch (windows/v0.11) that's
# on GitHub, with the version's section written in CHANGELOG.md and the Windows VM running. The VM makes the packages
# (pack.cmd); this puts the installers in the GitHub release windows-v<version>, and the updates in the rolling
# windows-updates release, which every installed copy checks (specs/apps/windows.md, "Installing and updates").
# Release the server first if this needs a newer one. If it stops halfway, run it again.
set -euo pipefail
cd "$(dirname "$0")/.."

REPO=piperdeck/GobyNotes
CLONE='C:/src/stickler'  # The VM's (setup-windows.ps1).
BRANCH="$(git rev-parse --abbrev-ref HEAD)"
VERSION="${BRANCH#windows/v}"
[[ "$BRANCH" =~ ^windows/v[0-9]+\.[0-9]+(\.[0-9]+)?$ ]] || { echo "✗ Check out the version branch (windows/v…) first, not $BRANCH" >&2; exit 1; }
# Velopack wants three digits.
FULL="$VERSION"; [[ "$VERSION" == *.*.* ]] || FULL="$VERSION.0"
[ -z "$(git status --porcelain)" ] || { echo "✗ Commit your changes first: the release is built from HEAD" >&2; exit 1; }
gh auth status >/dev/null 2>&1 || { echo "✗ gh isn't signed in to GitHub (gh auth login)" >&2; exit 1; }
HEAD="$(git rev-parse HEAD)"
gh api "repos/$REPO/commits/$HEAD" >/dev/null 2>&1 || { echo "✗ GitHub doesn't have this commit: push $BRANCH first" >&2; exit 1; }

OUT=build/release
rm -rf "$OUT" && mkdir -p "$OUT/installers"
awk -v v="$VERSION" '/^## / { on = ($2 == v); next } on' CHANGELOG.md > "$OUT/notes.md"
grep -q '[^[:space:]]' "$OUT/notes.md" || { echo "✗ CHANGELOG.md has no \"## $VERSION\" section" >&2; exit 1; }

ssh -o ConnectTimeout=10 wvm "exit 0" || { echo "✗ The Windows VM doesn't answer (ssh wvm): start it first" >&2; exit 1; }
echo "▸ Making $FULL in the VM, for ARM64 and x64"
ssh wvm "cd /d \"$CLONE\" && git fetch -q origin \"$BRANCH\" && git checkout -q --detach $HEAD && cd apps\\windows && scripts\\pack.cmd $FULL"
scp -qr "wvm:$CLONE/apps/windows/build/releases" "$OUT/"

# Each feed must name this version's package, and the package must be the one it was written for.
for arch in arm64 x64; do
    node -e '
        const fs = require("fs"), [dir, feed, version] = process.argv.slice(1)
        const [a, ...more] = JSON.parse(fs.readFileSync(`${dir}/${feed}`, "utf8").replace(/^\uFEFF/, "")).Assets
        const sum = require("crypto").createHash("sha256").update(fs.readFileSync(`${dir}/${a.FileName}`)).digest("hex")
        if (more.length || a.Version !== version || a.SHA256.toLowerCase() !== sum) throw Error(`${feed} does not match its package`)
    ' "$OUT/releases" "releases.win-$arch.json" "$FULL"
    cp "$OUT/releases/app.gobynotes.windows-win-$arch-Setup.exe" "$OUT/installers/Goby-$VERSION-$arch-Setup.exe"
done

echo "▸ Publishing windows-v$VERSION"
gh release view "windows-v$VERSION" --repo "$REPO" >/dev/null 2>&1 ||
    gh release create "windows-v$VERSION" --repo "$REPO" --target "$HEAD" --title "Goby for Windows $VERSION" --notes-file "$OUT/notes.md" --latest=false
gh release upload "windows-v$VERSION" "$OUT"/installers/*.exe --repo "$REPO" --clobber
gh release view windows-updates --repo "$REPO" >/dev/null 2>&1 ||
    gh release create windows-updates --repo "$REPO" --title "Windows update feed" --latest=false \
        --notes "What installed copies of Goby for Windows check for updates. Download Goby from its version's release."
# The packages before the feeds that name them, so no copy is offered one that isn't there yet.
# shortcut: old packages stay in windows-updates, delete them there when they're in the way (GitHub allows 1,000 files).
gh release upload windows-updates "$OUT"/releases/*.nupkg --repo "$REPO" --clobber
gh release upload windows-updates "$OUT"/releases/releases.win-*.json --repo "$REPO" --clobber
echo "✓ Released $VERSION: installed copies fetch it within a day, or now through Check for Updates… in the tray menu"
