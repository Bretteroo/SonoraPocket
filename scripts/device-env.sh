# SPDX-License-Identifier: AGPL-3.0-only
#
# Sourced by the shared scripts with the player's id in $1: sets $top and
# $device, reads devices/<id>/device.env, and exports what Cargo and the C
# compilers need to build for that player. A script that only talks to a
# player sets NO_TOOLCHAIN=1 first and gets $top, $device and the player's
# facts alone.
top=$(cd "$(dirname "$0")/.." && pwd)
device=${1:?name a player: $(ls "$top/devices" | tr '\n' ' ')}
[ -f "$top/devices/$device/device.env" ] || { echo "no player $device in devices/" >&2; exit 2; }
. "$top/devices/$device/device.env"
# How to reach a player being worked on, and where the app is on it.
ssh=${PLAYER_SSH:-}
root=${INSTALL_ROOT:-}
[ -z "${NO_TOOLCHAIN:-}" ] || return 0
: "${TOOLCHAIN_BIN:?no toolchain for $device: see devices/$device/device.env}"
: "${SYSROOT_LIB:?no player libraries for $device: see devices/$device/device.env}"
export SONORA_SYSROOT_LIB="$SYSROOT_LIB"
upper=$(printf %s "$RUST_TARGET" | tr 'a-z-' 'A-Z_')
lower=$(printf %s "$RUST_TARGET" | tr '-' '_')
export "CARGO_TARGET_${upper}_LINKER=$TOOLCHAIN_BIN/${CROSS_PREFIX}gcc"
# A program says where in its source it failed. For the crates it is made
# with, that would be a place in the home folder of whoever built it.
export "CARGO_TARGET_${upper}_RUSTFLAGS=${RUST_FLAGS:-} --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=cargo"
export "CC_${lower}=$TOOLCHAIN_BIN/${CROSS_PREFIX}gcc"
export "CFLAGS_${lower}=${C_FLAGS:-}"
export "AR_${lower}=$TOOLCHAIN_BIN/${CROSS_PREFIX}ar"
# The player's program, once built.
program="$top/target/$RUST_TARGET/release/sonora-pocket"
