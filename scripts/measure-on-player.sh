#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
#
# Runs on the player, sent there by measure-styles.sh: how many of its cores the
# app keeps busy with each style named, at a Maximum Frame Rate of 60, 30, and
# 15, a line for each. It counts for five seconds, once the style has had three
# and a half to come up. ROOT is where the app is, as for try-on-player.sh.
unset SONORA_DEBUG
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
spent() { awk '{ print $14 + $15 }' "/proc/$app/stat"; }
now() { cut -d' ' -f1 /proc/uptime; }
for style in "$@"; do
    line=$style
    for rate in 60 30 15; do
        echo "{\"frame_rate\": $rate}" > "$work/settings.json"
        "$ROOT/sonora-pocket" --demo --no-platform --settings "$work/settings.json" --style "$style" --keys d --settle 60 --snapshot "$work/last.png" > "$work/log" 2>&1 &
        app=$!
        sleep 3.5
        from="$(spent) $(now)"
        sleep 5
        to="$(spent) $(now)"
        # (It would go on for a minute. One that is gone by now has failed.)
        kill "$app" 2> /dev/null || { echo "$style at $rate: $(tail -n 2 "$work/log")"; exit 1; }
        wait "$app" 2> /dev/null
        # The kernel counts in hundredths of a second.
        line="$line $(echo "$from $to" | awk '{ printf "%.3f", ($3 - $1) / 100 / ($4 - $2) }')"
    done
    echo "$line"
done
