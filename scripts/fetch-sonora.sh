#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
#
# Fill sonora-src/ with the parts of Sonora this app is built from. The build
# reads its translations and screen styles from there, and the player bundle
# takes the backend from there. Needs node, and curl for a download.
#
#   scripts/fetch-sonora.sh                         the commit named in SONORA,
#                                                   downloaded from GitHub
#   scripts/fetch-sonora.sh /path/to/Sonora         a checkout as it is now,
#                                                   uncommitted changes included
#   scripts/fetch-sonora.sh /path/to/Sonora REF     that commit or tag instead
#
# SONORA, at the top of the repository and committed, names the Sonora commit
# this app is built against. Taking a checkout's commit, or REF, moves it,
# but only to a commit that is on GitHub and only when nothing taken differs
# from it, so that anyone can download what it names. Nothing in a checkout
# is changed.
#
# sonora-src/PIN records what was taken: the commit, with "+changes" when the
# working tree differed from it.
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
repo=Bretteroo/Sonora
paths="app/backend app/themes app/pyproject.toml app/frontend/src/i18n app/frontend/src/components/Icons.jsx app/frontend/src/lib/timezones.js LICENSE"
checkout=${1:-}
ref=${2:-}
record=

rm -rf "$root/sonora-src"
mkdir "$root/sonora-src"
if [ -z "$checkout" ]; then
    commit=$(tr -d ' \n' < "$root/SONORA")
    [ -n "$commit" ] || { echo "SONORA names no commit" >&2; exit 1; }
    download=$(mktemp -d)
    trap 'rm -rf "$download"' EXIT
    curl --proto '=https' --tlsv1.2 -fsSL "https://codeload.github.com/$repo/tar.gz/$commit" \
        | tar -xz -C "$download"
    top=$(find "$download" -mindepth 1 -maxdepth 1 -type d)
    # shellcheck disable=SC2086
    (cd "$top" && tar -cf - $paths) | tar -x -C "$root/sonora-src"
    taken=$(printf %.7s "$commit")
elif [ -n "$ref" ]; then
    # shellcheck disable=SC2086
    git -C "$checkout" archive "$ref" $paths | tar -x -C "$root/sonora-src"
    record=$(git -C "$checkout" rev-parse "$ref^{commit}")
    taken=$(git -C "$checkout" rev-parse --short "$ref^{commit}")
    [ "$taken" = "$ref" ] || taken="$ref ($taken)"
else
    # The files git knows of or would add, as they are on disk; what git
    # ignores (caches, built files) stays behind.
    # shellcheck disable=SC2086
    (cd "$checkout" && git ls-files -z --cached --others --exclude-standard -- $paths | xargs -0 -r sh -c 'for f; do [ -e "$f" ] && printf "%s\0" "$f"; done' sh | tar --null -T - -cf -) \
        | tar -x -C "$root/sonora-src"
    taken=$(git -C "$checkout" rev-parse --short HEAD)
    # shellcheck disable=SC2086
    if [ -n "$(git -C "$checkout" status --porcelain -- $paths)" ]; then
        taken="$taken+changes"
        echo "Sonora's working tree has uncommitted changes: SONORA stays at $(cat "$root/SONORA")" >&2
    else
        record=$(git -C "$checkout" rev-parse HEAD)
    fi
fi
if [ -n "$record" ]; then
    if [ -n "$(git -C "$checkout" branch -r --contains "$record" 2>/dev/null)" ]; then
        echo "$record" > "$root/SONORA"
    else
        echo "Sonora $(printf %.7s "$record") is not on GitHub yet: SONORA stays at $(cat "$root/SONORA")" >&2
    fi
fi
echo "$taken" > "$root/sonora-src/PIN"
echo "sonora-src/ now holds Sonora $taken"
# The screen styles are read out of the theme, which takes Node, and the
# pictures of those that stand still are drawn once, here.
node "$root/scripts/make-styles.mjs"
cargo run --quiet --release --manifest-path "$root/Cargo.toml" -p sonora-stills
# How each locale says a day, for the clock (CR300 asks the browser).
node "$root/scripts/make-dates.mjs"
# The flags of the language page, from the theme's drawings.
node "$root/scripts/make-flags.mjs"
