#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
#
# Cross-build the player binary for the Y2 (32-bit ARM, hard float).
#
#   Y2_TOOLCHAIN_BIN  directory holding arm-none-linux-gnueabihf-gcc
#   Y2_SYSROOT_LIB    directory holding the player's libdrm, libgbm, libEGL
#                     and libGLESv2 (copied from /usr/lib on the player)
set -eu
: "${Y2_TOOLCHAIN_BIN:?set Y2_TOOLCHAIN_BIN}"
: "${Y2_SYSROOT_LIB:?set Y2_SYSROOT_LIB}"
export Y2_SYSROOT_LIB
export CARGO_TARGET_ARMV7_UNKNOWN_LINUX_GNUEABIHF_LINKER="$Y2_TOOLCHAIN_BIN/arm-none-linux-gnueabihf-gcc"
# For the crates with C in them.
export CC_armv7_unknown_linux_gnueabihf="$Y2_TOOLCHAIN_BIN/arm-none-linux-gnueabihf-gcc"
export AR_armv7_unknown_linux_gnueabihf="$Y2_TOOLCHAIN_BIN/arm-none-linux-gnueabihf-ar"
cd "$(dirname "$0")/.."
exec cargo build --release -p sonora-y2 --target armv7-unknown-linux-gnueabihf "$@"
