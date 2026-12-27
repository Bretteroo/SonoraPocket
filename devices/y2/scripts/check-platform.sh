#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
# Shows what changed in Y2Linux, between the commit Sonora Pocket was
# written against (devices/y2/PLATFORM) and another, in the files it
# depends on. Run it before telling anyone a new Y2Linux release is safe.
#
#   devices/y2/scripts/check-platform.sh Y2LINUX_CHECKOUT [NEW_REF]
#
# NEW_REF defaults to origin's main branch as last fetched. Exits 0 when
# nothing Sonora Pocket depends on changed, 1 when something did.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
repo=${1:?usage: check-platform.sh Y2LINUX_CHECKOUT [NEW_REF]}
new=${2:-origin/main}
old=$(sed -n 's/^source //p' "$here/../PLATFORM")
api=$(sed -n 's/^api //p' "$here/../PLATFORM")

git -C "$repo" cat-file -e "$old^{commit}" 2>/dev/null || { echo "the checkout lacks $old; fetch more history" >&2; exit 2; }
git -C "$repo" cat-file -e "$new^{commit}" 2>/dev/null || { echo "the checkout lacks $new" >&2; exit 2; }

# What the player binary relies on: the contract types and their record,
# how the app is started and supervised, sleep, the radio daemon, the
# record of the clock, the script that stamps the version numbers, and the
# start screen, whose program and milestones devices/y2/splash follows.
paths="
platform/CONTRACT.md
platform/contract.json
platform/crates/y2p-contract
platform/crates/y2-platform/src/commands/time.rs
buildroot/package/reborn/S90reborn
buildroot/package/reborn/reborn-supervise
buildroot/board/y2/production-overlay/usr/sbin/y2-suspend
buildroot/board/y2/production-overlay/usr/sbin/y2-radio
buildroot/board/y2/production-overlay/etc/init.d
buildroot/board/y2/post-build-production.sh
initramfs/production/init
tools/graphics/reborn-splash.c
tools/graphics/reborn-splash-mark.h
"

new_api=$(git -C "$repo" show "$new:platform/crates/y2p-contract/tests/golden/boot-record-file.json" 2>/dev/null | sed -n 's/.*"platform_api_version": *\([0-9]*\).*/\1/p' | head -1)
echo "from $(git -C "$repo" describe --always "$old") to $(git -C "$repo" describe --always "$new")"
if [ -n "$new_api" ] && [ "$new_api" != "$api" ]; then
    echo "THE APP CONTRACT NUMBER CHANGED: $api to $new_api. Sonora Pocket will not go in front of this Y2Linux."
fi

# shellcheck disable=SC2086
if git -C "$repo" diff --quiet "$old" "$new" -- $paths; then
    echo "nothing Sonora Pocket depends on changed"
    exit 0
fi
# shellcheck disable=SC2086
git -C "$repo" --no-pager diff --stat "$old" "$new" -- $paths
echo
echo "Read these changes against the contract note, test on a player, then move 'release' and 'source' in PLATFORM."
exit 1
