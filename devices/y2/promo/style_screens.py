#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Makes the page's pictures of the styles: one player, and a picture of its
screen for each style, which the page lays over the player and crossfades.

    python3 style_screens.py BODIES SNAPSHOTS OUT [--width PX]

BODIES holds black.png and white.png, the player rendered by y2.py with an
all-black and an all-white picture on its screen. SNAPSHOTS holds a 480x360
simulator snapshot of the home screen for each style, named by the style's
id. As in animate_screens.py, each screen is laid on in linear light,
black + (white - black) * picture, so the glass's reflections stay.

OUT gets player.webp (the player, with the first style's screen, in
alphabetical order unless basic-black is there), screen-ID.webp for each
style (the same picture cut to the screen and a few pixels around it, so it
can lie exactly over player.webp), and screen-box.txt, where the cut lies
in player.webp, as percentages for CSS (left top width height).

Needs Pillow and NumPy.
"""
import argparse
import os
import sys

import numpy as np
from PIL import Image

# Run with python3 -I, which leaves this folder off the path.
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from animate_screens import linear, screen_rect, srgb  # noqa: E402


def main():
    parser = argparse.ArgumentParser(description=__doc__.split('\n\n')[0])
    parser.add_argument('bodies')
    parser.add_argument('snapshots')
    parser.add_argument('out')
    parser.add_argument('--width', type=int, default=560, help='width of the player picture in pixels (default 560)')
    args = parser.parse_args()
    os.makedirs(args.out, exist_ok=True)

    black = Image.open(os.path.join(args.bodies, 'black.png')).convert('RGBA')
    white = Image.open(os.path.join(args.bodies, 'white.png')).convert('RGBA')
    alpha = np.asarray(black)[..., 3]
    b, w = linear(black.convert('RGB')), linear(white.convert('RGB'))
    lit = np.clip(w - b, 0.0, None)
    x0, y0, x1, y1 = screen_rect(lit.mean(axis=2))
    size = black.size

    # Cut to the player with a little room around, as pack.py does.
    left, top, right, bottom = black.getchannel('A').getbbox()
    pad = round(0.03 * max(right - left, bottom - top))
    box = (max(0, left - pad), max(0, top - pad), min(size[0], right + pad), min(size[1], bottom + pad))
    scale = args.width / (box[2] - box[0])
    height = round((box[3] - box[1]) * scale)

    # The screen in the output picture, with a margin for the glow at its
    # edge, on whole pixels so the cut lies exactly over the player.
    margin = 4
    sx0 = max(0, int((x0 - box[0]) * scale) - margin)
    sy0 = max(0, int((y0 - box[1]) * scale) - margin)
    sx1 = min(args.width, int((x1 - box[0]) * scale) + 1 + margin)
    sy1 = min(height, int((y1 - box[1]) * scale) + 1 + margin)

    def compose(path):
        f = Image.open(path).convert('RGB')
        kx, ky = (x1 - x0) / f.width, (y1 - y0) / f.height
        edge = f.resize((f.width + 2, f.height + 2), Image.NEAREST)
        edge.paste(f, (1, 1))
        data = (1 / kx, 0, -x0 / kx + 1, 0, 1 / ky, -y0 / ky + 1)
        c = linear(edge.transform(size, Image.AFFINE, data, resample=Image.BICUBIC))
        rgb = srgb(b + lit * c).astype(np.uint8)
        im = Image.fromarray(np.dstack([rgb, alpha]), 'RGBA')
        return im.crop(box).resize((args.width, height), Image.LANCZOS)

    ids = sorted(n[:-4] for n in os.listdir(args.snapshots) if n.endswith('.png'))
    first = 'basic-black' if 'basic-black' in ids else ids[0]
    for name in ids:
        im = compose(os.path.join(args.snapshots, name + '.png'))
        if name == first:
            im.save(os.path.join(args.out, 'player.webp'), 'WEBP', quality=88, method=6)
        im.crop((sx0, sy0, sx1, sy1)).convert('RGB').save(os.path.join(args.out, f'screen-{name}.webp'), 'WEBP', quality=86, method=6)
    pct = (sx0 / args.width * 100, sy0 / height * 100, (sx1 - sx0) / args.width * 100, (sy1 - sy0) / height * 100)
    with open(os.path.join(args.out, 'screen-box.txt'), 'w') as fh:
        fh.write('%.4f%% %.4f%% %.4f%% %.4f%%\n' % pct)
    print('player', (args.width, height), 'screen', (sx0, sy0, sx1, sy1), len(ids), 'styles')


if __name__ == '__main__':
    main()
