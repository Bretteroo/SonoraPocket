#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Turns render-all.sh's PNGs into the pictures the Sonora Pocket page
serves: WebP at the sizes the page shows them, the page's wordmark, and the
picture link previews use.

    python3 pack.py RENDERS OUT

RENDERS is render-all.sh's output folder and OUT the page's img folder.
Needs Pillow.
"""
import os
import shutil
import sys
from PIL import Image

HERE = os.path.dirname(os.path.abspath(__file__))
TOP = os.path.dirname(os.path.dirname(os.path.dirname(HERE)))


def webp(src, dst, width):
    """The picture cut to what is drawn in it, with a little room around,
    at this width."""
    im = Image.open(src).convert('RGBA')
    left, top, right, bottom = im.getbbox()
    pad = round(0.03 * max(right - left, bottom - top))
    im = im.crop((max(0, left - pad), max(0, top - pad), min(im.width, right + pad), min(im.height, bottom + pad)))
    im = im.resize((width, round(im.height * width / im.width)), Image.LANCZOS)
    im.save(dst, 'WEBP', quality=88, method=6)
    print(os.path.basename(dst), im.size)


def main():
    renders, out = sys.argv[1], sys.argv[2]
    os.makedirs(out, exist_ok=True)
    webp(os.path.join(renders, 'hero.png'), os.path.join(out, 'hero.webp'), 1000)
    webp(os.path.join(renders, 'trio.png'), os.path.join(out, 'trio.webp'), 2000)
    for name in sorted(os.listdir(renders)):
        base = name[:-4]
        if base.startswith('front-'):
            webp(os.path.join(renders, name), os.path.join(out, base + '.webp'), 640)
    webp(os.path.join(TOP, 'docs', 'images', 'sonora-pocket-logo.png'), os.path.join(out, 'wordmark.webp'), 1400)
    styles = os.path.join(renders, 'styles')
    if os.path.isdir(styles):
        os.makedirs(os.path.join(out, 'styles'), exist_ok=True)
        for name in os.listdir(styles):
            if name.endswith('.webp'):
                shutil.copyfile(os.path.join(styles, name), os.path.join(out, 'styles', name))

    # The link preview: the three players over the site's night colors,
    # with a low sun behind them.
    w, h = 1200, 630
    card = Image.new('RGB', (w, h), (23, 12, 26))
    glow = Image.new('RGB', (w, h), (23, 12, 26))
    px = glow.load()
    for y in range(h):
        for x in range(w):
            d = (((x - w / 2) / 640) ** 2 + ((y - h * 0.62) / 400) ** 2) ** 0.5
            t = max(0.0, 1.0 - d) ** 1.6
            px[x, y] = (round(23 + (232 - 23) * t * 0.62), round(12 + (116 - 12) * t * 0.62), round(26 + (59 - 26) * t * 0.62))
    card.paste(glow)
    trio = Image.open(os.path.join(renders, 'trio.png')).convert('RGBA')
    trio = trio.crop(trio.getbbox())
    scale = min((w - 120) / trio.width, (h - 60) / trio.height)
    trio = trio.resize((round(trio.width * scale), round(trio.height * scale)), Image.LANCZOS)
    card.paste(trio, ((w - trio.width) // 2, (h - trio.height) // 2), trio)
    card.save(os.path.join(out, 'og.jpg'), quality=88, optimize=True)
    print('og.jpg', card.size)


if __name__ == '__main__':
    main()
