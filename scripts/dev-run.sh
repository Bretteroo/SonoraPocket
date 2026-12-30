#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
#
# Build for a player, copy the program to it, and run it there once with
# the given arguments while the system's own app is stopped. That app is
# started again after.
#
#   dev-run.sh DEVICE [ARGS]
#
# With RUN set, that script (one of those here) is sent along and run in the
# program's place, with the arguments.
#
# The player's device.env says how to reach it (PLAYER_SSH) and where the
# app goes (INSTALL_ROOT); try-on-player.sh says what else it reads.
set -eu
. "$(dirname "$0")/device-env.sh"
shift
[ -n "$ssh" ] && [ -n "$root" ] || { echo "devices/$device/device.env must give PLAYER_SSH and INSTALL_ROOT" >&2; exit 1; }
"$top/scripts/build-device.sh" "$device" >&2
put() { # put FILE NAME: the file, whole, as $root/NAME on the player
    $ssh "mkdir -p $root && cat > $root/$2.new && chmod +x $root/$2.new && mv $root/$2.new $root/$2" < "$1"
}
put "$program" sonora-pocket
# Doom, a program of its own, goes beside the app.
doom="$top/target/doom/$device/sonora-doom"
[ ! -f "$doom" ] || put "$doom" sonora-doom
put "$top/scripts/try-on-player.sh" try-on-player.sh
[ -z "${RUN:-}" ] || put "$top/scripts/$RUN" "$RUN"
# Each argument quoted for the player's shell, so a row title may hold spaces.
quoted() { printf "'%s'" "$(printf '%s' "$1" | sed "s/'/'\\\\''/g")"; }
args=""
for a in "$@"; do
    args="$args $(quoted "$a")"
done
env="ROOT=$(quoted "$root") STOP=$(quoted "${SYSTEM_APP_STOP:-}") START=$(quoted "${SYSTEM_APP_START:-}") PIDFILE=$(quoted "${SYSTEM_APP_PIDFILE:-}") BOOTS_POCKET=$(quoted "${POCKET_IN_FRONT:-false}")${RUN:+ SONORA_BIN=$(quoted "$root/$RUN")}"
$ssh "cd $root && $env nohup sh try-on-player.sh $args > try.log 2>&1; cat try.log"
