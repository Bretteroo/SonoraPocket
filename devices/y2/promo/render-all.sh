#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
#
# Renders every picture the Sonora Pocket page uses, from simulator
# snapshots, and saves the scene.
#
#   render-all.sh BLENDER SNAPSHOTS OUT
#
# BLENDER is the blender program, SNAPSHOTS a folder of 480x360 PNGs made
# with `cargo run -p sonora-sim -- --snapshot` (home.png, np.png, boot.png from `--boot-at 0.6`, menu2.png,
# out.png, group.png, and home-STYLE.png for each style below), OUT where
# the PNGs go.
set -eu
blender=$1 shots=$2 out=$3
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$out"
run() { "$blender" -b -P "$here/y2.py" -- "$@" 2>&1 | grep -E "Error|Traceback|Saved:" || true; }

run --shot hero --screen "$shots/np.png" --out "$out/hero.png" --save "$here/y2.blend"
run --shot hero --screen "$shots/boot.png" --out "$out/hero-logo.png"
run --shot trio --screens "$shots/home-city-lights.png,$shots/home.png,$shots/np-dune.png" --colors silver,black,teal --out "$out/trio.png"
run --shot front --screen "$shots/menu2.png" --out "$out/front-menu.png" --size 800x1200
run --shot front --screen "$shots/out.png" --color silver --out "$out/front-output.png" --size 800x1200
run --shot front --screen "$shots/group.png" --color teal --out "$out/front-group.png" --size 800x1200
for style in basic-black city-lights dune long-play northern-lights paper-white halftone poolside; do
    file=$shots/home-$style.png
    [ "$style" = basic-black ] && file=$shots/home.png
    run --shot front --screen "$file" --out "$out/style-$style.png" --size 640x960
done
