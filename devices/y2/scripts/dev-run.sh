#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
#
# Build for the Y2, copy the program over USB, and run it there with the
# given arguments while Reborn is stopped. Reborn is started again after.
#
#   Y2_SSH  how to reach the player, e.g. "ssh -i KEY root@10.42.0.1"
set -eu
: "${Y2_SSH:?set Y2_SSH}"
here=$(cd "$(dirname "$0")" && pwd)
top=$(cd "$here/../../.." && pwd)
"$top/scripts/build-device.sh" y2 >&2
bin="$top/target/armv7-unknown-linux-gnueabihf/release/sonora-pocket"
$Y2_SSH 'mkdir -p /data/apps/sonora && cat > /data/apps/sonora/sonora-pocket.new && chmod +x /data/apps/sonora/sonora-pocket.new && mv /data/apps/sonora/sonora-pocket.new /data/apps/sonora/sonora-pocket' < "$bin"
# Doom, a program of its own, goes beside the app.
doom="$top/target/doom/y2/sonora-doom"
[ -f "$doom" ] && $Y2_SSH 'cat > /data/apps/sonora/sonora-doom.new && chmod +x /data/apps/sonora/sonora-doom.new && mv /data/apps/sonora/sonora-doom.new /data/apps/sonora/sonora-doom' < "$doom"
$Y2_SSH 'cat > /data/apps/sonora/try-on-player.sh' < "$here/try-on-player.sh"
# Each argument quoted for the player's shell, so a row title may hold spaces.
args=""
for a in "$@"; do
    args="$args '$(printf '%s' "$a" | sed "s/'/'\\\\''/g")'"
done
$Y2_SSH "cd /data/apps/sonora && nohup sh try-on-player.sh $args > try.log 2>&1; cat try.log"
