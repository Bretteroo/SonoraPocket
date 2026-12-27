#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
#
# Build the Y2's boot splash: draw Sonora Pocket's load screen into
# splash-art.h (make-splash-art), then cross-compile splash.c against it,
# and update.c, the screen of a system being installed.
#
#     devices/y2/scripts/build-splash.sh [OUT_DIR]
#
# Writes OUT_DIR/reborn-splash and OUT_DIR/y2-recovery-ui (OUT_DIR is
# target/y2-splash by default), named as the system and its recovery expect
# to find them. Needs the cross toolchain (Y2_TOOLCHAIN_BIN),
# the player's libdrm (Y2_SYSROOT_LIB), as for build-device.sh, and
# libdrm's headers on this computer (libdrm-dev).
set -eu
here=$(cd "$(dirname "$0")" && pwd)
top=$(cd "$here/../../.." && pwd)
out=${1:-$top/target/y2-splash}
: "${Y2_TOOLCHAIN_BIN:?run . ~/.cache/sonora-pocket/env.sh first}"
: "${Y2_SYSROOT_LIB:?run . ~/.cache/sonora-pocket/env.sh first}"
mkdir -p "$out/include/libdrm"

# Only libdrm's own headers, so that none of this computer's C library
# comes with them.
for h in xf86drm.h xf86drmMode.h; do
    cp "/usr/include/$h" "$out/include/"
done
cp /usr/include/libdrm/*.h "$out/include/libdrm/"

cargo run -q --release -p sonora-pocket-y2-splash --manifest-path "$top/Cargo.toml" -- "$out/splash-art.h"

build() {
    source=$1 name=$2
    shift 2
    "$Y2_TOOLCHAIN_BIN/arm-none-linux-gnueabihf-gcc" -Os -Wall -Wextra -Werror "$@" \
        -I"$out" -I"$out/include" -I"$out/include/libdrm" \
        "$top/devices/y2/splash/$source" \
        -fPIE -pie -L"$Y2_SYSROOT_LIB" -Wl,-z,relro,-z,now -ldrm -lm -s -o "$out/$name"
    echo "$out/$name"
}
build splash.c reborn-splash
# It has all of splash.c in it, and uses only what draws.
build update.c y2-recovery-ui -Wno-unused-function
