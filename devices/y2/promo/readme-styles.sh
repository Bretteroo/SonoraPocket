#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
#
# Makes the README's six moving pictures of styles, docs/images/y2-style-*.webp:
# the simulator films each screen, y2.py renders each player twice (with a
# black screen and a white one), and animate_screens.py lays the film onto
# the player.
#
#   readme-styles.sh BLENDER WORK
#
# BLENDER is the blender program (4.5), WORK a folder for the films and
# renders (they are large; keep it off /tmp). Needs the simulator built
# (cargo build --release -p sonora-sim), Pillow, and NumPy.
set -eu
blender=$1 work=$2
here=$(cd "$(dirname "$0")" && pwd)
top=$(cd "$here/../../.." && pwd)
sim=$top/target/release/sonora-sim
mkdir -p "$work/film" "$work/body" "$work/out"
python3 -I -c "
from PIL import Image
Image.new('RGB', (480, 360), (0, 0, 0)).save('$work/black.png')
Image.new('RGB', (480, 360), (255, 255, 255)).save('$work/white.png')"

# name, style, body color, and the keys of the film: before the bar is what
# is pressed first, after it what is filmed (4.5 seconds in all).
while IFS=' ' read -r name style color keys; do
    rm -rf "${work:?}/film/$name"
    "$sim" --device y2 --snapshot /dev/null --style "$style" --film "$work/film/$name" --keys "$keys" >/dev/null
    for screen in black white; do
        "$blender" -b -P "$here/y2.py" -- --shot front --screen "$work/$screen.png" --color "$color" \
            --out "$work/body/$name-$screen.png" --size 640x960 --lens 300 2>&1 | grep -E "Error|Traceback" || true
    done
    python3 -I "$here/animate_screens.py" "$work/body" "$work/film" "$work/out" "$name"
    cp "$work/out/$name.webp" "$top/docs/images/y2-style-$name.webp"
done <<'EOF'
poolside poolside blue |,w1,d,w1,d,w1,u,w0.75,u,w0.75
city-lights city-lights black s,|,w4.5
shoreline shoreline light-yellow s,s,|,w1.5,d,w1.5,u,w1.5
midnight-silk midnight-silk purple =Porch,s,|,w4.5
lava-lamp lava red s,s,d,s,|,w1,d,w1,d,w1,u,w0.75,u,w0.75
dragon-skin snake-scales teal s,s,d,d,d,s,s,|,w4.5
EOF
