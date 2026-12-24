#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
# Send the working tree to a player over Wi-Fi.
#
#   push-wifi.sh DEVICE --setup     once, over the player's own link: tell
#                                   the player to follow this computer for
#                                   its updates
#   push-wifi.sh DEVICE             build, sign and serve a new version; the
#                                   player is nudged, takes it at once and
#                                   installs it
#   push-wifi.sh DEVICE --unsetup   back to the published releases
#   push-wifi.sh DEVICE --start     run Sonora Pocket on the player in place
#                                   of the system's own app until it is
#                                   stopped, starting it again after each
#                                   update (for a player that does not boot
#                                   Sonora Pocket)
#
#   PORT     the port to serve on (default 8000)
#   HOST     this computer's address on the player's network (default: the
#            address of the interface the default route uses)
#   EVERY    seconds between the player's own looks, the fallback when a
#            nudge does not reach it (default 60)
#   PLAYER   the player's address on Wi-Fi, for the nudge (default: what
#            --setup found, kept in ~/.cache/sonora-pocket/player-wifi-DEVICE)
#
# The player's device.env says how to reach it for --setup, --unsetup and
# --start (PLAYER_SSH), where the app is on it (INSTALL_ROOT), its Wi-Fi
# interface (WIFI_INTERFACE), and how to stop and start its system's own
# app (SYSTEM_APP_STOP, SYSTEM_APP_START).
#
# Pushing itself needs no way in to the player. The player's own updater
# fetches the release over HTTP and checks it against the release key, as
# it does any release, so the key at ~/.config/sonora-pocket/release-key.pem
# signs each build. A build is numbered after the version in Cargo.toml with
# the time it was made (0.1.0+20261213153000), so every one is newer than
# the last and older than the next real release.
#
# The player looks only while it is awake and on Wi-Fi. A run started by
# hand (dev-run.sh) ends when the update is installed; a player that boots
# Sonora Pocket restarts into the new version by itself.
set -eu
NO_TOOLCHAIN=1
. "$(dirname "$0")/device-env.sh"
shift
port=${PORT:-8000}
every=${EVERY:-60}
host=${HOST:-$(ip -4 route get 1.1.1.1 2>/dev/null | sed -n 's/.* src \([0-9.]*\).*/\1/p' | head -1)}
[ -n "$host" ] || { echo "no address for this computer; set HOST" >&2; exit 1; }
remembered="$HOME/.cache/sonora-pocket/player-wifi-$device"
# The nudge: one datagram on the player's network. It carries nothing but
# "look now"; the player still fetches from the address --setup gave it.
nudge() {
    python3 -I -c 'import socket, sys; socket.socket(socket.AF_INET, socket.SOCK_DGRAM).sendto(b"sonora-pocket look", (sys.argv[1], 50207))' "$1"
}
manifest="manifest-$device.json"
reach() { # reach COMMAND: run it on the player
    [ -n "$ssh" ] || { echo "devices/$device/device.env does not say how to reach the player (PLAYER_SSH)" >&2; exit 1; }
    $ssh "$1"
}

case "${1:-}" in
--setup)
    reach "[ -d $root ] || { echo 'Sonora Pocket is not installed on the player; run scripts/install.sh first' >&2; exit 1; }
        printf '%s\n' 'http://$host:$port/$manifest' > $root/update-url
        printf '%s\n' '$every' > $root/update-every
        echo \"the player follows \$(cat $root/update-url) every \$(cat $root/update-every) s\""
    mkdir -p "$(dirname "$remembered")"
    reach "ip -4 -o addr show ${WIFI_INTERFACE:-wlan0} | sed -n 's/.* inet \([0-9.]*\).*/\1/p' | head -1" > "$remembered"
    [ -s "$remembered" ] && echo "the player is at $(cat "$remembered") on Wi-Fi" || echo "the player is not on Wi-Fi now; set PLAYER when pushing"
    echo "Restart Sonora Pocket on the player (--start) for this to take effect."
    exit 0
    ;;
--unsetup)
    reach "rm -f $root/update-url $root/update-every; echo 'the player follows the published releases again'"
    exit 0
    ;;
--start)
    # The loop outlives the SSH session. Exit 75 is the app asking to be
    # started again (an update was installed); anything else ends the loop
    # and the system's own app comes back.
    reach "setsid sh -c '
        ${SYSTEM_APP_STOP:-true} >/dev/null 2>&1
        sleep 2
        while :; do
            $root/current/sonora-pocket >>$root/logs/following.log 2>&1
            code=\$?
            [ \$code = 75 ] || break
        done
        ${SYSTEM_APP_START:-true} >/dev/null 2>&1
    ' </dev/null >/dev/null 2>&1 &
    echo 'Sonora Pocket runs on the player in place of its own app; it comes back after each update'"
    exit 0
    ;;
"") ;;
*)
    sed -n '3,17p' "$0" >&2
    exit 2
    ;;
esac

DEV_BUILD=1 "$top/scripts/build-release.sh" "$device"
version=$(sed -n 's/.*"version": *"\([^"]*\)".*/\1/p' "$top/dist/$manifest" | head -1)
app="sonora-pocket-$device-app-$version.tar.gz"

log=$(mktemp)
trap 'kill "$server" 2>/dev/null || true; rm -f "$log"' EXIT INT TERM
python3 -u -m http.server "$port" --bind "$host" --directory "$top/dist" >"$log" 2>&1 &
server=$!
sleep 1
kill -0 "$server" 2>/dev/null || { cat "$log" >&2; exit 1; }
echo "== serving $version at http://$host:$port/$manifest"
player=${PLAYER:-$(cat "$remembered" 2>/dev/null || true)}
if [ -n "$player" ]; then
    nudge "$player"
    echo "   nudged the player at $player"
else
    echo "   no address for the player; it finds the update on its next look"
fi
echo "   waiting for the player (awake, on Wi-Fi, set up with --setup) to take it; ^C to stop"

# Done once the app archive has been fetched in full and nothing more has
# been asked for in a while (the runtime archive comes after it when new).
# The log has a line as a download starts, not as it ends, so on slow Wi-Fi
# one is still going for as long as its connection is open.
sending() { ss -Htn state established "sport = :$port" 2>/dev/null | grep -q .; }
deadline=$(( $(date +%s) + ${WAIT:-1800} ))
taken=0
while [ "$(date +%s)" -lt "$deadline" ]; do
    sleep 5
    if [ "$taken" = 0 ] && [ -n "$player" ] && [ $(( $(date +%s) % 15 )) -lt 5 ]; then nudge "$player"; fi
    if [ "$taken" = 0 ] && grep -q "GET /$app HTTP/1.[01]\" 200" "$log"; then
        taken=$(date +%s)
        echo "== the player is fetching $app"
    fi
    if [ "$taken" != 0 ] && [ $(( $(date +%s) - $(stat -c %Y "$log") )) -ge 30 ] && ! sending; then
        echo "== taken; the player installs it and restarts"
        exit 0
    fi
done
echo "the player did not take the update in time" >&2
exit 1
