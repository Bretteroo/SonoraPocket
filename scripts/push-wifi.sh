#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
# Send the working tree to a Y2 over Wi-Fi instead of USB.
#
#   scripts/push-wifi.sh --setup     once, over USB: tell the player to follow
#                                    this computer for its updates
#   scripts/push-wifi.sh             build, sign and serve a new version; the
#                                    player is nudged, takes it at once and
#                                    installs it
#   scripts/push-wifi.sh --unsetup   over USB: back to the published releases
#   scripts/push-wifi.sh --start     over USB: run Sonora on the player in
#                                    place of Reborn until it is stopped,
#                                    starting it again after each update
#                                    (for a player that does not boot Sonora)
#
#   PORT     the port to serve on (default 8000)
#   HOST     this computer's address on the player's network (default: the
#            address of the interface the default route uses)
#   EVERY    seconds between the player's own looks, the fallback when a
#            nudge does not reach it (default 60)
#   PLAYER   the player's address on Wi-Fi, for the nudge (default: what
#            --setup found, kept in ~/.cache/sonora-y2/player-wifi)
#   Y2_SSH   how to reach the player over USB, for --setup, --unsetup and
#            --start
#
# Nothing here needs SSH over Wi-Fi. The player's own updater fetches the
# release over HTTP and checks it against the release key, as it does any
# release, so the key at ~/.config/sonora-y2/release-key.pem signs each
# build. A build is numbered after the version in Cargo.toml with the time it
# was made (0.1.0+20261213153000), so every one is newer than the last and
# older than the next real release.
#
# The player looks only while it is awake and on Wi-Fi. A run started by
# hand (dev-run.sh) ends when the update is installed; a player that boots
# Sonora restarts into the new version by itself.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
top=$(dirname "$here")
port=${PORT:-8000}
every=${EVERY:-60}
host=${HOST:-$(ip -4 route get 1.1.1.1 2>/dev/null | sed -n 's/.* src \([0-9.]*\).*/\1/p' | head -1)}
[ -n "$host" ] || { echo "no address for this computer; set HOST" >&2; exit 1; }
ssh_cmd=${Y2_SSH:-ssh root@10.42.0.1}
remembered="$HOME/.cache/sonora-y2/player-wifi"
# The nudge: one datagram on the player's network. It carries nothing but
# "look now"; the player still fetches from the address --setup gave it.
nudge() {
    python3 -I -c 'import socket, sys; socket.socket(socket.AF_INET, socket.SOCK_DGRAM).sendto(b"sonora-y2 look", (sys.argv[1], 50207))' "$1"
}
root=/data/apps/sonora

case "${1:-}" in
--setup)
    $ssh_cmd "[ -d $root ] || { echo 'Sonora is not installed on the player; run scripts/install.sh first' >&2; exit 1; }
        printf '%s\n' 'http://$host:$port/manifest.json' > $root/update-url
        printf '%s\n' '$every' > $root/update-every
        echo \"the player follows \$(cat $root/update-url) every \$(cat $root/update-every) s\""
    mkdir -p "$(dirname "$remembered")"
    $ssh_cmd "ip -4 -o addr show wlan0 | sed -n 's/.* inet \([0-9.]*\).*/\1/p' | head -1" > "$remembered"
    [ -s "$remembered" ] && echo "the player is at $(cat "$remembered") on Wi-Fi" || echo "the player is not on Wi-Fi now; set PLAYER when pushing"
    echo "Restart Sonora on the player (--start) for this to take effect."
    exit 0
    ;;
--unsetup)
    $ssh_cmd "rm -f $root/update-url $root/update-every; echo 'the player follows the published releases again'"
    exit 0
    ;;
--start)
    # The loop outlives the SSH session. Exit 75 is Sonora asking to be
    # started again (an update was installed); anything else ends the loop
    # and Reborn comes back.
    $ssh_cmd "setsid sh -c '
        /etc/init.d/S90reborn stop >/dev/null 2>&1
        sleep 2
        while :; do
            $root/current/sonora-y2 >>$root/logs/following.log 2>&1
            code=\$?
            [ \$code = 75 ] || break
        done
        /etc/init.d/S90reborn start >/dev/null 2>&1
    ' </dev/null >/dev/null 2>&1 &
    echo 'Sonora runs on the player in place of Reborn; it comes back after each update'"
    exit 0
    ;;
"") ;;
*)
    sed -n '3,16p' "$0" >&2
    exit 2
    ;;
esac

DEV_BUILD=1 "$here/build-release.sh"
version=$(sed -n 's/.*"version": *"\([^"]*\)".*/\1/p' "$top/dist/manifest.json" | head -1)
app="sonora-y2-app-$version.tar.gz"

log=$(mktemp)
trap 'kill "$server" 2>/dev/null || true; rm -f "$log"' EXIT INT TERM
python3 -u -m http.server "$port" --bind "$host" --directory "$top/dist" >"$log" 2>&1 &
server=$!
sleep 1
kill -0 "$server" 2>/dev/null || { cat "$log" >&2; exit 1; }
echo "== serving $version at http://$host:$port/manifest.json"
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
deadline=$(( $(date +%s) + ${WAIT:-1800} ))
taken=0
while [ "$(date +%s)" -lt "$deadline" ]; do
    sleep 5
    if [ "$taken" = 0 ] && [ -n "$player" ] && [ $(( $(date +%s) % 15 )) -lt 5 ]; then nudge "$player"; fi
    if [ "$taken" = 0 ] && grep -q "GET /$app HTTP/1.[01]\" 200" "$log"; then
        taken=$(date +%s)
        echo "== the player is fetching $app"
    fi
    if [ "$taken" != 0 ] && [ $(( $(date +%s) - $(stat -c %Y "$log") )) -ge 30 ]; then
        echo "== taken; the player installs it and restarts"
        exit 0
    fi
done
echo "the player did not take the update in time" >&2
exit 1
