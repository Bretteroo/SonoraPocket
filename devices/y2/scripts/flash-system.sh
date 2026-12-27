#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
# Put a Y2Linux release on a Y2 that is being worked on, with Sonora Pocket
# in front, its own start screen, and the player's data as it was.
#
#   devices/y2/scripts/flash-system.sh [--flash-tool] RELEASE.zip
#
# RELEASE is Y2Linux's first-install zip, or the package owners flash, which
# make-firmware.py makes from one. The package has a Sonora Pocket in it,
# which the player installs on its first start if its own is older.
#
# The player puts it on by itself. It gets the boot image and the system
# over USB as an update of its own (make-firmware.py --update) and restarts
# into Y2Linux's recovery system, whose installer writes them. The player's
# screen shows what is being done, how far it is, and the time left. The
# installer keeps a copy of the old system, and puts it back if the new one
# doesn't start.
#
# With --flash-tool, SP Flash Tool writes the same two images from this
# computer, which is what an owner does to upgrade a player from one. The
# player's screen is dark until it is done, because MediaTek's download
# program runs on it then and not Linux. This is for a player that can't
# start. Needs SP Flash Tool 5.2032 for Linux, with its folder in
# SP_FLASH_TOOL.
#
# Y2Linux's own update won't do for either. It has Y2Linux's boot image,
# with the start screen shown at power-on, and a running player can't write
# that partition to put Sonora Pocket's back.
#
# Needs the player on and connected over USB (Y2_SSH, as for the other
# scripts), but for --flash-tool, which also takes one that doesn't answer,
# connected by hand.
set -eu
top=$(cd "$(dirname "$0")/../../.." && pwd)
. "$top/devices/y2/device.env"
ssh=$PLAYER_SSH
stop() { echo "$1" >&2; exit 1; }

by_tool=
[ "${1:-}" != --flash-tool ] || { by_tool=1; shift; }
[ $# = 1 ] && [ -f "$1" ] || { echo "usage: flash-system.sh [--flash-tool] RELEASE.zip" >&2; exit 2; }
release=$(realpath "$1")
scatter=MT6582_preserve_data_scatter.txt

cache=${XDG_CACHE_HOME:-$HOME/.cache}/sonora-pocket
mkdir -p "$cache"
work=$(mktemp -d "$cache/flash.XXXXXX")
flashing=
trap '[ -z "$flashing" ] || kill "$flashing" 2>/dev/null || :; rm -rf "$work"' EXIT
trap 'exit 1' INT TERM HUP

# ---- by the player itself

# Field $1 of what the player's installer has written down about an update.
said() { echo "$record" | sed -n "s/.*\"$1\": *\"\([^\"]*\)\".*/\1/p"; }

by_itself() {
    timeout 15 $ssh "$PLAYER_CHECK" 2>/dev/null ||
        stop "no player answers over USB: connect one that is on, or pass --flash-tool for one that can't start"
    echo "making the update from $(basename "$release")"
    "$top/devices/y2/scripts/make-firmware.py" --untested --update "$work/update" "$release" >/dev/null
    gzip -dc "$work/update/bootimg.img.gz" > "$work/files/BOOTIMG.img"
    ours=$(sha256sum < "$work/update/manifest.json")
    ours=${ours%% *}

    echo "sending it to the player"
    there=/run/sonora-update
    tar -C "$work/update" -cf - . | $ssh "rm -rf $there && mkdir -m 700 $there && tar -C $there -xf -"
    # The running system takes in only what is signed with a key it knows, so
    # the list with this update's key lies over its own until it is done.
    # The package kept from the last update is what the installer would go
    # back to. The system may have been changed since then (by a flash, or by
    # install.sh), so without that package the installer copies it as it is.
    # The restart may cut the connection, which is no refusal.
    answer=$($ssh sh -s <<END || :
set -e
list=/etc/y2linux/update-trust.json
trap 'umount \$list 2>/dev/null; rm -rf $there' EXIT
mount --bind $there/trust.json \$list
rm -rf /data/updates/current
platform() {
    said=\$(/usr/sbin/y2-platform update "\$@") && return
    echo "\$said" | sed -n 's/.*"failure": *"\([^"]*\)".*/\1/p' >&2
    return 1
}
platform stage --package $there
echo taken
platform apply || { platform cancel || :; echo refused; }
END
    )
    [ "$answer" = taken ] || stop "the player didn't take the update: its system is as it was"

    echo "the player restarts and installs it: its screen shows how far it is"
    trap 'echo "the player goes on by itself" >&2; exit 1' INT TERM HUP
    until=$(($(date +%s) + 900))
    before=Queued
    while :; do
        [ "$(date +%s)" -lt "$until" ] || stop "the player hasn't come back: look at its screen"
        sleep 2
        record=$(timeout 10 $ssh "cat /data/updates/state.json" 2>/dev/null) || continue
        now=$(said state)
        [ -n "$now" ] && [ "$now" != "$before" ] || continue
        before=$now
        [ "$(said manifest_sha256)" = "$ours" ] || stop "the last thing the player installed isn't this"
        case $now in
            PendingHealth) echo "installed; the player checks that all is well" ;;
            Acknowledged) break ;;
            Failed) stop "nothing was installed: $(said failure)" ;;
            RolledBack) stop "the old system was put back: $(said failure)" ;;
        esac
    done
    trap 'exit 1' INT TERM HUP
}

# ---- by SP Flash Tool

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

by_flash_tool() {
    tool=${SP_FLASH_TOOL:-}
    [ -n "$tool" ] && [ -x "$tool/flash_tool" ] || stop "set SP_FLASH_TOOL to the folder of SP Flash Tool for Linux"
    log=$cache/flash.log

    # Only the package has a note on where Sonora Pocket's sources are.
    if ! unzip -Z1 "$release" | grep -q '/SOURCES\.txt$'; then
        echo "making the package owners flash from $(basename "$release")"
        "$top/devices/y2/scripts/make-firmware.py" --untested --out "$work" "$release"
        release=$(ls "$work"/sonora-pocket-y2-*.zip)
    fi
    for f in BOOTIMG.img Y2ROOT.img "$scatter" SHA256SUMS; do
        unzip -q -o -j "$release" "*/$f" -d "$work/files"
    done
    (
        cd "$work/files"
        grep -E "  (BOOTIMG\.img|Y2ROOT\.img|$scatter)\$" SHA256SUMS > sums
        [ "$(wc -l < sums)" = 3 ] && sha256sum -c --quiet sums
    ) || stop "the package is damaged"
    rows=$(awk '/partition_name:/ { name = $2 } /is_download: true/ { printf "%s ", name }' "$work/files/$scatter")
    [ "$rows" = "BOOTIMG ANDROID " ] || stop "$scatter writes $rows, and not the boot image and the system alone"

    (
        cd "$tool"
        LD_LIBRARY_PATH=$tool:$tool/lib exec ./flash_tool -c download -s "$work/files/$scatter" \
            -d "$tool/MTK_AllInOne_DA.bin" -t auto -b -r
    ) > "$log" 2>&1 &
    flashing=$!
    says "Search usb" 30 || { tail -12 "$log" >&2; stop "the flash tool never looked for a player"; }

    # At the beginning of every start the player offers itself to a flash tool
    # for a few seconds. If the tool misses it, nothing is written and the
    # player starts as before.
    if timeout 15 $ssh "$PLAYER_CHECK" 2>/dev/null; then
        echo "restarting the player"
        timeout 15 $ssh "/usr/sbin/y2-platform shutdown reboot --reason user" >/dev/null 2>&1 || :
    else
        echo "no player answers over USB: connect one that is switched off"
    fi
    # The tool gives up by itself after two minutes. One still running after
    # that has a player, whatever it said, and is left to it: stopped halfway,
    # it would leave a player that can't start.
    if ! says "$caught" 150 && ! kill -0 "$flashing" 2>/dev/null; then
        stop "the flash tool didn't catch the player, and nothing was written"
    fi
    trap '' INT TERM HUP
    echo "writing the boot image and the system, with the player's screen dark: leave the cable in"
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
}

mkdir "$work/files"
unzip -q -j "$release" "*/$scatter" -d "$work/files"
if [ -n "$by_tool" ]; then by_flash_tool; else by_itself; fi

# What is on the player now.
image=$work/files/BOOTIMG.img
at=$(awk '/partition_name:/ { name = $2 } name == "BOOTIMG" && /physical_start_addr:/ { print $2 }' "$work/files/$scatter")
blocks=$(($(wc -c < "$image") / 512))
there=$(timeout 60 $ssh "disk=\$(sed -n 's#^\(/dev/mmcblk[0-9]\)p[0-9]* /data .*#\1#p' /proc/mounts)
    dd if=\$disk bs=512 skip=$(($at / 512)) count=$blocks 2>/dev/null" | sha256sum)
[ "$there" = "$(sha256sum < "$image")" ] || stop "the player started, but its boot image isn't the one made here"
timeout 15 $ssh "$POCKET_IN_FRONT" || stop "the player started, but Sonora Pocket isn't in front"
system=$(timeout 15 $ssh "sed -n 's/.*\"release_version\": *\"\([^\"]*\)\".*/\1/p' /etc/y2linux/versions.json")
echo "the player runs Y2Linux $system, with Sonora Pocket in front and its own start screen"
