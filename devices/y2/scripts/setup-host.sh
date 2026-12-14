#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
# Fetch what a Linux x86-64 computer needs to build for the Y2, into the cache
# folder: the Arm cross toolchain, and the four graphics libraries the binary
# links against, copied from a player running Y2Linux.
#
#   SONORA_CACHE  where to keep them (default ~/.cache/sonora-pocket)
#   Y2_SSH        how to reach the player (default: ssh root@10.42.0.1)
#
# Prints the two variables devices/y2/device.env reads.
set -eu
cache=${SONORA_CACHE:-$HOME/.cache/sonora-pocket}
ssh=${Y2_SSH:-ssh root@10.42.0.1}
name=arm-gnu-toolchain-14.2.rel1-x86_64-arm-none-linux-gnueabihf
url="https://developer.arm.com/-/media/Files/downloads/gnu/14.2.rel1/binrel/$name.tar.xz"

mkdir -p "$cache/toolchain" "$cache/sysroot/lib"
if [ ! -x "$cache/toolchain/$name/bin/arm-none-linux-gnueabihf-gcc" ]; then
    echo "fetching the Arm GNU toolchain (about 140 MB)"
    curl -fL --retry 3 -o "$cache/toolchain/$name.tar.xz" "$url"
    tar -C "$cache/toolchain" -xJf "$cache/toolchain/$name.tar.xz"
    rm "$cache/toolchain/$name.tar.xz"
fi
for lib in libdrm.so.2 libgbm.so.1 libEGL.so.1 libGLESv2.so.2; do
    $ssh "cat /usr/lib/$lib" > "$cache/sysroot/lib/$lib"
    [ -s "$cache/sysroot/lib/$lib" ] || { echo "could not copy $lib from the player" >&2; exit 1; }
    ln -sf "$lib" "$cache/sysroot/lib/${lib%.so.*}.so"
done
echo "export Y2_TOOLCHAIN_BIN=$cache/toolchain/$name/bin"
echo "export Y2_SYSROOT_LIB=$cache/sysroot/lib"
