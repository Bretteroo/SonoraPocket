#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
#
# Cross-build Sonora Pocket and Doom for one player.
#
#   scripts/build-device.sh DEVICE [CARGO ARGS]
#
# The player's facts (its CPU, its compiler, where its libraries are) come
# from devices/DEVICE/device.env. The program is
# target/<its Rust target>/release/sonora-pocket.
set -eu
. "$(dirname "$0")/device-env.sh"
shift
cd "$top"
# Doom is a program of its own (doom/), built beside the app.
scripts/build-doom.sh "$device" >/dev/null
exec cargo build --release -p "$PACKAGE" --target "$RUST_TARGET" "$@"
