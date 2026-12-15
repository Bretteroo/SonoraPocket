#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
#
# Copy Sonora into sonora-src/ from a checkout on this machine. The build
# reads its translations and screen styles from there, and the player
# bundle takes the backend from there. Needs node. Nothing in the checkout
# is changed.
#
#   scripts/fetch-sonora.sh /path/to/Sonora         the checkout as it is now,
#                                                   uncommitted changes included
#   scripts/fetch-sonora.sh /path/to/Sonora REF     that commit or tag instead
#
# sonora-src/PIN records what was taken: the commit, with "+changes" when the
# working tree differed from it.
set -eu
checkout=${1:?usage: fetch-sonora.sh /path/to/Sonora [REF]}
ref=${2:-}
root=$(cd "$(dirname "$0")/.." && pwd)
paths="app/backend app/themes app/pyproject.toml app/frontend/src/i18n app/frontend/src/lib/timezones.js LICENSE"
rm -rf "$root/sonora-src"
mkdir "$root/sonora-src"
if [ -n "$ref" ]; then
    # shellcheck disable=SC2086
    git -C "$checkout" archive "$ref" $paths | tar -x -C "$root/sonora-src"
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
    fi
fi
echo "$taken" > "$root/sonora-src/PIN"
echo "sonora-src/ now holds Sonora $taken"
# The screen styles are read out of the theme, which takes Node.
node "$root/scripts/make-styles.mjs"
# How each locale says a day, for the clock (CR300 asks the browser).
node "$root/scripts/make-dates.mjs"
# The flags of the language page, from the theme's drawings.
node "$root/scripts/make-flags.mjs"
