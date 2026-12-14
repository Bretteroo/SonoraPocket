#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
#
# Cross-build sonora-doom, the separate Doom program in doom/ (GNU GPL,
# version 2 or later), for one player. The result is
# target/doom/DEVICE/sonora-doom.
#
#   scripts/build-doom.sh DEVICE
set -eu
. "$(dirname "$0")/device-env.sh"
shift
exec make -C "$top/doom/sonora" -j"$(nproc)" CC="$TOOLCHAIN_BIN/${CROSS_PREFIX}gcc" OUT="$top/target/doom/$device" "$@"
