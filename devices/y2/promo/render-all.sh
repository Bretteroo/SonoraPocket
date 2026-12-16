#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
#
# Renders every picture the Sonora Pocket page uses, from simulator
# snapshots, and saves the scene.
#
#   render-all.sh BLENDER SNAPSHOTS OUT
#
# BLENDER is the blender program, SNAPSHOTS a folder of 480x360 PNGs made
# with `cargo run -p sonora-sim -- --snapshot` (home.png, np.png, boot.png from `--boot-at 0.6`, of which only the logo
# is kept, menu2.png,
# out.png, group.png, np-snake-scales.png, and home-STYLE.png for each style
# below), OUT where
# the PNGs go.
set -eu
blender=$1 shots=$2 out=$3
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$out"
run() { "$blender" -b -P "$here/y2.py" -- "$@" 2>&1 | grep -E "Error|Traceback|Saved:" || true; }

run --shot hero --screen "$shots/np.png" --out "$out/hero.png" --save "$here/y2.blend"
python3 "$here/logo_screen.py" "$shots/boot.png" "$out/logo-screen.png"
run --shot hero --screen "$out/logo-screen.png" --out "$out/hero-logo.png"
run --shot trio --screens "$shots/home-poolside.png,$shots/home-city-lights.png,$shots/np-snake-scales.png" --colors silver,black,teal --out "$out/trio.png"
run --shot front --screen "$shots/menu2.png" --color teal --out "$out/front-menu.png" --size 800x1200
run --shot front --screen "$shots/out.png" --color silver --out "$out/front-output.png" --size 800x1200
run --shot front --screen "$shots/group.png" --color teal --out "$out/front-group.png" --size 800x1200
# One body color each, so that with the three above the README shows all
# nine the player is sold in.
for pair in basic-black:black city-lights:purple dune:yellow long-play:red northern-lights:blue paper-white:pink halftone:silver poolside:light-yellow; do
    style=${pair%%:*} color=${pair#*:}
    file=$shots/home-$style.png
    [ "$style" = basic-black ] && file=$shots/home.png
    run --shot front --screen "$file" --color "$color" --out "$out/style-$style.png" --size 640x960
done
