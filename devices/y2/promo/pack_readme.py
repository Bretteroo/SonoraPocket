#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Turns render-all.sh's PNGs into the pictures the README shows, in
docs/images/. The moving pictures of styles are made by readme-styles.sh.

    python3 pack_readme.py RENDERS

Needs Pillow.
"""
import os
import sys
from PIL import Image

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(os.path.dirname(os.path.dirname(os.path.dirname(HERE))), 'docs', 'images')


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


if __name__ == '__main__':
    main()
