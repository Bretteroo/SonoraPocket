#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
# Put a Y2Linux release on a Y2 that is being worked on, with Sonora Pocket
# in front, its own start screen, and the player's data as it was.
#
#   devices/y2/scripts/flash-system.sh RELEASE.zip
#
# RELEASE is Y2Linux's first-install zip, from which the package owners
# flash is made first (make-firmware.py, with the Y2 release in dist/), or
# such a package. The boot image and the system are written, which is what
# the package's MT6582_preserve_data_scatter.txt names and what an owner
# does to upgrade a player from a computer.
#
# Y2Linux's own updater won't do for this. It writes Y2Linux's boot image,
# which has the start screen shown at power-on, and a running player can't
# write that partition to put Sonora Pocket's back.
#
# Needs SP Flash Tool 5.2032 for Linux, with its folder in SP_FLASH_TOOL,
# and the player on and connected over USB (Y2_SSH, as for the other
# scripts). The player is restarted: at the beginning of every start it
# offers itself to a flash tool for a few seconds. If the tool misses it,
# nothing is written and the player starts as before. A player that doesn't
# answer, after a flash that failed for one, is connected by hand.
set -eu
top=$(cd "$(dirname "$0")/../../.." && pwd)
. "$top/devices/y2/device.env"
ssh=$PLAYER_SSH
stop() { echo "$1" >&2; exit 1; }

[ $# = 1 ] && [ -f "$1" ] || { echo "usage: flash-system.sh RELEASE.zip" >&2; exit 2; }
release=$(realpath "$1")
tool=${SP_FLASH_TOOL:-}
[ -n "$tool" ] && [ -x "$tool/flash_tool" ] || stop "set SP_FLASH_TOOL to the folder of SP Flash Tool for Linux"

cache=${XDG_CACHE_HOME:-$HOME/.cache}/sonora-pocket
mkdir -p "$cache"
log=$cache/flash.log
work=$(mktemp -d "$cache/flash.XXXXXX")
flashing=
trap '[ -z "$flashing" ] || kill "$flashing" 2>/dev/null || :; rm -rf "$work"' EXIT
trap 'exit 1' INT TERM HUP

# Only the package has a note on where Sonora Pocket's sources are.
if ! unzip -Z1 "$release" | grep -q '/SOURCES\.txt$'; then
    echo "making the package owners flash from $(basename "$release")"
    "$top/devices/y2/scripts/make-firmware.py" --untested --out "$work" "$release"
    release=$(ls "$work"/sonora-pocket-y2-*.zip)
fi
scatter=MT6582_preserve_data_scatter.txt
for f in BOOTIMG.img Y2ROOT.img "$scatter" SHA256SUMS; do
    unzip -q -j "$release" "*/$f" -d "$work/files"
done
(
    cd "$work/files"
    grep -E "  (BOOTIMG\.img|Y2ROOT\.img|$scatter)\$" SHA256SUMS > sums
    [ "$(wc -l < sums)" = 3 ] && sha256sum -c --quiet sums
) || stop "the package is damaged"
rows=$(awk '/partition_name:/ { name = $2 } /is_download: true/ { printf "%s ", name }' "$work/files/$scatter")
[ "$rows" = "BOOTIMG ANDROID " ] || stop "$scatter writes $rows, and not the boot image and the system alone"

# What the flash tool says once it has a player.
caught='USB port detected\|USB port is obtained\|BROM connected\|COM port is open\|Download Succeeded'
# Wait for it to say $1, for $2 seconds at most.
says() {
    until=$(($(date +%s) + $2))
    until grep -q "$1" "$log"; do
        if ! kill -0 "$flashing" 2>/dev/null; then grep -q "$1" "$log"; return; fi
        [ "$(date +%s)" -lt "$until" ] || return 1
        sleep 0.2
    done
}

(
    cd "$tool"
    LD_LIBRARY_PATH=$tool:$tool/lib exec ./flash_tool -c download -s "$work/files/$scatter" \
        -d "$tool/MTK_AllInOne_DA.bin" -t auto -b -r
) > "$log" 2>&1 &
flashing=$!
says "Search usb" 30 || { tail -12 "$log" >&2; stop "the flash tool never looked for a player"; }

if timeout 15 $ssh "$PLAYER_CHECK" 2>/dev/null; then
    echo "restarting the player"
    timeout 15 $ssh "/usr/sbin/y2-platform shutdown reboot --reason user" >/dev/null 2>&1 || :
else
    echo "no player answers over USB: connect one that is switched off"
fi
# The tool gives up by itself after two minutes. One still running after
# that has a player, whatever it said, and is left to it: stopped halfway, it
# would leave a player that can't start.
if ! says "$caught" 150 && ! kill -0 "$flashing" 2>/dev/null; then
    stop "the flash tool didn't catch the player, and nothing was written"
fi
trap '' INT TERM HUP
echo "writing the boot image and the system: leave the cable in"
if ! says "Download Succeeded" 600; then
    tail -12 "$log" >&2
    stop "the flash failed ($log): the player may not start until this has been run again"
fi
wait "$flashing" || :
flashing=
trap 'exit 1' INT TERM HUP

echo "written; waiting for the player to start"
until=$(($(date +%s) + 150))
until timeout 10 $ssh true 2>/dev/null; do
    [ "$(date +%s)" -lt "$until" ] || stop "the player hasn't come back: if its screen is dark, press Power"
    sleep 2
done

# What is on the player now.
image=$work/files/BOOTIMG.img
at=$(awk '/partition_name:/ { name = $2 } name == "BOOTIMG" && /physical_start_addr:/ { print $2 }' "$work/files/$scatter")
blocks=$(($(wc -c < "$image") / 512))
there=$(timeout 60 $ssh "disk=\$(sed -n 's#^\(/dev/mmcblk[0-9]\)p[0-9]* /data .*#\1#p' /proc/mounts)
    dd if=\$disk bs=512 skip=$(($at / 512)) count=$blocks 2>/dev/null" | sha256sum)
[ "$there" = "$(sha256sum < "$image")" ] || stop "the player started, but its boot image isn't the package's"
timeout 15 $ssh "$POCKET_IN_FRONT" || stop "the player started, but Sonora Pocket isn't in front"
system=$(timeout 15 $ssh "sed -n 's/.*\"release_version\": *\"\([^\"]*\)\".*/\1/p' /etc/y2linux/versions.json")
echo "the player runs Y2Linux $system, with Sonora Pocket in front and its own start screen"
