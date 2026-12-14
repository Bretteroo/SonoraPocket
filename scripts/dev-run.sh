#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
#
# Build for the player, copy the binary over USB, and run it there with the
# given arguments while Reborn is stopped. Reborn is started again after.
#
#   Y2_SSH  how to reach the player, e.g. "ssh -i KEY root@10.42.0.1"
set -eu
: "${Y2_SSH:?set Y2_SSH}"
here=$(dirname "$0")
"$here/build-device.sh" >&2
bin="$here/../target/armv7-unknown-linux-gnueabihf/release/sonora-y2"
$Y2_SSH 'mkdir -p /data/apps/sonora && cat > /data/apps/sonora/sonora-y2.new && chmod +x /data/apps/sonora/sonora-y2.new && mv /data/apps/sonora/sonora-y2.new /data/apps/sonora/sonora-y2' < "$bin"
$Y2_SSH 'cat > /data/apps/sonora/try-on-player.sh' < "$here/try-on-player.sh"
# Each argument quoted for the player's shell, so a row title may hold spaces.
args=""
for a in "$@"; do
    args="$args '$(printf '%s' "$a" | sed "s/'/'\\\\''/g")'"
done
$Y2_SSH "cd /data/apps/sonora && nohup sh try-on-player.sh $args > try.log 2>&1; cat try.log"
