#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
#
# Measure what styles that move take of a player's battery, for the ring on the
# page of styles (ui/src/battery_use.rs), and write it to
# devices/DEVICE/battery-use.txt.
#
#   scripts/measure-styles.sh DEVICE [STYLE...]
#   scripts/measure-styles.sh DEVICE --same [STYLE...]
#
# With no style named, all that are new or have changed since they were
# measured, as a test finds them (ui/src/tests/battery_use.rs). --same keeps the
# figures they have, after a change that can't alter what they take.
#
# The app is built as its source is now, and the player runs it with each style,
# the system's own app stopped meanwhile: about half a minute for each. Nobody
# should use the player until it is done. How busy that keeps its cores, against
# a style that stands still, is turned into battery with CORE_DRAW, from the
# player's device.env.
set -eu
NO_TOOLCHAIN=1 # (dev-run.sh asks for it.)
. "$(dirname "$0")/device-env.sh"
shift
: "${CORE_DRAW:?devices/$device/device.env has none}"
cd "$top"
same=""
[ "${1:-}" != --same ] || { same=1; shift; }
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
check() { cargo test -q -p sonora-ui every_style_that_moves > "$work/check" 2>&1; }
if [ $# = 0 ]; then
    ! check || { echo "Every style was measured on $device as it is now."; exit 0; }
    # shellcheck disable=SC2046 # (The names of styles have no spaces in them.)
    set -- $(sed -n "s/^Not measured on $device as they are now: //p" "$work/check")
    [ $# != 0 ] || { cat "$work/check" >&2; exit 1; }
fi
echo "$#: $*"
if [ -n "$same" ]; then
    printf '%s\n' "$@" > "$work/figures"
else
    still=basic-black
    RUN=measure-on-player.sh scripts/dev-run.sh "$device" "$still" "$@" | tee "$work/run"
    awk -v draw="$CORE_DRAW" -v still="$still" '
        NF != 4 || $2 !~ /^[0-9.]+$/ { next }
        $1 == still { for (i = 2; i <= 4; i++) base[i] = $i; next }
        {
            printf "%s", $1
            for (i = 2; i <= 4; i++) { more = $i > base[i] ? draw * ($i - base[i]) : 0; printf " %d", 100 * more / (1 + more) }
            print ""
        }' "$work/run" > "$work/figures"
    [ "$(wc -l < "$work/figures")" = $# ] || { echo "Not every style was measured. Nothing is written." >&2; exit 1; }
fi
SONORA_POCKET_MEASURED="$device $work/figures"
export SONORA_POCKET_MEASURED
check || tail -n 12 "$work/check"
for style in "$@"; do grep "^$style " "devices/$device/battery-use.txt"; done
