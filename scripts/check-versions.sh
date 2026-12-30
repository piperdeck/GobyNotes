#!/bin/bash
# Every platform, the server included, is on the same release (specs/project.md, "Versions"):
# the newest macos/v*, android/v*, windows/v* and server/v* branches HEAD contains share their first two
# digits, and the server's Cargo.toml and package.json say the server's version. Only the third digit, a
# one-platform bug fix, may differ.
cd "$(dirname "$0")/.."

newest() {  # newest <app> [<old pattern>]: the newest version branch of <app> that HEAD contains
    git for-each-ref --merged HEAD --format='%(refname:short)' "refs/heads/$1/v[0-9]*" "refs/remotes/*/$1/v[0-9]*" ${2:+"refs/heads/$2"} \
        | sed 's#^.*/v##; s#^v##' | sort -t. -k1,1n -k2,2n -k3,3n | tail -1
}

macos="$(newest macos 'v[0-9]*')" android="$(newest android)" windows="$(newest windows)" server="$(newest server)"
echo "macOS ${macos:-none}, Android ${android:-none}, Windows ${windows:-none}, server ${server:-none}"
failed=0

for file in Cargo.toml package.json; do
    says="$(grep -m1 -E '^ *"?version"?[ :=]' "apps/server/$file" | grep -oE '[0-9]+(\.[0-9]+)+' | sed 's/\.0$//')"
    if [ -n "$server" ] && [ "$says" != "$server" ]; then
        echo "✗ apps/server/$file says $says, but the newest server branch is server/v$server"
        failed=1
    fi
done

lines="$(for v in "$macos" "$android" "$windows" "$server"; do [ -n "$v" ] && echo "$v" | cut -d. -f1-2; done | sort -u)"
if [ "$(echo "$lines" | grep -c .)" -gt 1 ]; then
    echo "✗ The platforms are on different releases ($(echo $lines)): cut the newest one for every platform"
    failed=1
fi
exit $failed
