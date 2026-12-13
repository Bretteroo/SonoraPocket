#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
#
# Unpack the pinned Sonora release into sonora-src/, from a local checkout.
# The build reads its translations and screen styles from there, and the
# player bundle takes the backend from there. Needs node. Nothing in the checkout is changed.
#
#   scripts/fetch-sonora.sh /path/to/Sonora
set -eu
checkout=${1:?usage: fetch-sonora.sh /path/to/Sonora}
root=$(cd "$(dirname "$0")/.." && pwd)
pin=$(cat "$root/SONORA_PIN")
rm -rf "$root/sonora-src"
mkdir "$root/sonora-src"
git -C "$checkout" archive "$pin" app/backend app/themes app/pyproject.toml app/frontend/src/i18n app/frontend/src/lib/timezones.js LICENSE \
    | tar -x -C "$root/sonora-src"
echo "$pin" > "$root/sonora-src/PIN"
echo "sonora-src/ now holds Sonora $pin"
# The screen styles are read out of the theme, which takes Node.
node "$root/scripts/make-styles.mjs"
