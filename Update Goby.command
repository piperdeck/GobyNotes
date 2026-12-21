#!/bin/bash
# Double-click in Finder to download the latest Goby, build it and install it.
# Works from inside a copy of the repo, or on its own: it then keeps the repo in REPO_LOCATION, below.
set -euo pipefail

# Change to SMALL_SIZE=yes to delete the build files after installing. That saves about
# 200 MB, but every update then builds from scratch, which takes a couple of minutes.
SMALL_SIZE="${SMALL_SIZE:-no}"

# The folder to keep Goby's files in: paste a folder's path between the quotes, and a
# Goby folder is made inside it. Left empty, that's your home folder.
# Changing it later downloads a fresh copy there; the old Goby folder can then be deleted.
REPO_LOCATION=""

echo "Updating Goby…"

# git and swift come with Apple's Command Line Tools; asking for them shows the install dialog.
if ! xcode-select -p >/dev/null 2>&1; then
    xcode-select --install >/dev/null 2>&1 || true
    echo
    echo "✗ Goby needs Apple's Command Line Tools to build."
    echo "  Click Install in the dialog that just opened, wait for it to finish,"
    echo "  then double-click this file again."
    exit 1
fi

REPO_LOCATION="${REPO_LOCATION:-$HOME}/Goby"
# Copies from before the rename to Goby are in a Stickler folder: keep using that one.
if [ ! -d "$REPO_LOCATION/.git" ] && [ -d "$(dirname "$REPO_LOCATION")/Stickler/.git" ]; then REPO_LOCATION="$(dirname "$REPO_LOCATION")/Stickler"; fi

HERE="$(cd "$(dirname "$0")" && pwd)"
if [ -x "$HERE/apps/macos/scripts/build.sh" ] && git -C "$HERE" rev-parse >/dev/null 2>&1; then
    REPO="$HERE"
else
    REPO="$REPO_LOCATION"
    if [ ! -d "$REPO/.git" ]; then
        echo "▸ Downloading Goby into $REPO"
        git clone https://github.com/piperdeck/GobyNotes.git "$REPO"
    fi
fi
cd "$REPO"

echo "▸ Getting the latest changes"
if ! git pull --ff-only --autostash; then
    echo
    echo "✗ Couldn't update the copy of Goby in $REPO (see above)."
    echo "  Files in it may have been changed by hand. Ask the developer for help."
    exit 1
fi

apps/macos/scripts/build.sh install
if [ "$SMALL_SIZE" = yes ]; then
    echo "▸ Deleting build files to save space"
    rm -rf apps/macos/.build apps/macos/build
fi
open -a Goby
echo
echo "✓ Goby is up to date. You can close this window."
