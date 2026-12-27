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
# out.png, group.png, np-snake-scales.png, home-poolside.png,
# home-city-lights.png, and styles/ID.png, the home screen in each style that
# stands still, made with --style ID), OUT where the PNGs go. The styles
# section's pictures go to OUT/styles, already WebP; those of the styles that
# move are made by style_films.py.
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
# The styles section: one silver player rendered with a black and a white
# screen, and the screen of each style that stands still laid onto it.
mkdir -p "$out/styles-body"
python3 -I -c "
from PIL import Image
Image.new('RGB', (480, 360), (0, 0, 0)).save('$out/styles-body/black-screen.png')
Image.new('RGB', (480, 360), (255, 255, 255)).save('$out/styles-body/white-screen.png')"
for screen in black white; do
    run --shot front --screen "$out/styles-body/$screen-screen.png" --color silver --out "$out/styles-body/$screen.png" --size 1024x1536
done
python3 -I "$here/style_screens.py" "$out/styles-body" "$shots/styles" "$out/styles" --width 840
