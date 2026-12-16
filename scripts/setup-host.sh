#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
# Fetch what a Linux x86-64 computer needs to build for a player, into the
# cache folder: its cross toolchain, and the four graphics libraries the
# program links against, copied from a player.
#
#   setup-host.sh DEVICE
#
#   SONORA_CACHE  where to keep them (default ~/.cache/sonora-pocket)
#
# The player's device.env names the toolchain (TOOLCHAIN_URL, an archive
# that unpacks to one folder with bin/ in it), how to reach the player
# (PLAYER_SSH) and where its libraries are (PLAYER_LIB, /usr/lib unless
# told). Prints the two variables that device.env reads back.
set -eu
NO_TOOLCHAIN=1
. "$(dirname "$0")/device-env.sh"
cache=${SONORA_CACHE:-$HOME/.cache/sonora-pocket}
: "${TOOLCHAIN_URL:?devices/$device/device.env names no toolchain (TOOLCHAIN_URL)}"
[ -n "$ssh" ] || { echo "devices/$device/device.env does not say how to reach the player (PLAYER_SSH)" >&2; exit 1; }
archive=${TOOLCHAIN_URL##*/}
name=${archive%.tar.*}
libs="$cache/sysroot/$device/lib"

mkdir -p "$cache/toolchain" "$libs"
if [ ! -x "$cache/toolchain/$name/bin/${CROSS_PREFIX}gcc" ]; then
    echo "fetching the toolchain $name"
    curl -fL --retry 3 -o "$cache/toolchain/$archive" "$TOOLCHAIN_URL"
    tar -C "$cache/toolchain" -xf "$cache/toolchain/$archive"
    rm "$cache/toolchain/$archive"
fi
for lib in libdrm.so.2 libgbm.so.1 libEGL.so.1 libGLESv2.so.2; do
    $ssh "cat ${PLAYER_LIB:-/usr/lib}/$lib" > "$libs/$lib"
    [ -s "$libs/$lib" ] || { echo "could not copy $lib from the player" >&2; exit 1; }
    ln -sf "$lib" "$libs/${lib%.so.*}.so"
done
upper=$(printf %s "$device" | tr 'a-z-' 'A-Z_')
echo "export ${upper}_TOOLCHAIN_BIN=$cache/toolchain/$name/bin"
echo "export ${upper}_SYSROOT_LIB=$libs"
