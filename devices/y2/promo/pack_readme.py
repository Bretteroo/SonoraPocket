#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Turns render-all.sh's PNGs into the pictures the README shows, in
docs/images/.

    python3 pack_readme.py RENDERS

Needs Pillow.
"""
import os
import sys
from PIL import Image

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(os.path.dirname(os.path.dirname(os.path.dirname(HERE))), 'docs', 'images')
STRIP = ['city-lights', 'dune', 'long-play', 'northern-lights', 'paper-white', 'poolside']


def cut(path):
    """The picture cut to what is drawn in it, with a little room around."""
    im = Image.open(path).convert('RGBA')
    left, top, right, bottom = im.getbbox()
    pad = round(0.03 * max(right - left, bottom - top))
    return im.crop((max(0, left - pad), max(0, top - pad), min(im.width, right + pad), min(im.height, bottom + pad)))


def save(im, name, width):
    im = im.resize((width, round(im.height * width / im.width)), Image.LANCZOS)
    im.save(os.path.join(OUT, name), 'WEBP', quality=86, method=6)
    print(name, im.size)


def main():
    renders = sys.argv[1]
    save(cut(os.path.join(renders, 'hero-logo.png')), 'y2-logo.webp', 640)
    save(cut(os.path.join(renders, 'trio.png')), 'y2-trio.webp', 1500)
    save(cut(os.path.join(renders, 'hero.png')), 'y2-now-playing.webp', 520)
    save(cut(os.path.join(renders, 'front-menu.png')), 'y2-menu.webp', 480)
    save(cut(os.path.join(renders, 'front-output.png')), 'y2-output.webp', 480)
    # Six styles side by side.
    each = [cut(os.path.join(renders, f'style-{name}.png')) for name in STRIP]
    w, h = each[0].size
    strip = Image.new('RGBA', (w * len(each), h), (0, 0, 0, 0))
    for i, im in enumerate(each):
        strip.paste(im, (i * w, 0))
    save(strip, 'y2-styles.webp', 1800)


if __name__ == '__main__':
    main()
