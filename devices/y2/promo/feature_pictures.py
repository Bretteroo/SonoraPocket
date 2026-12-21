#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Makes the pictures the page shows over its feature cards, 960x720 like
the main site's: the player with a simulator screen on it, framed on the
screen, or on the wheel, or three players side by side.

    python3 feature_pictures.py BODIES OUT NAME=SPEC [NAME=SPEC...]

BODIES holds black.png and white.png, the player rendered by y2.py with an
all-black and an all-white screen (as for style_screens.py). Each SPEC is
one of

    screen:FILE        the top of the player, FILE on its screen
    wheel:FILE         the wheel and the keys, FILE on the screen
    three:A,B,C        three whole players, A in front and B and C behind
    whole:FILE         the whole player alone, cut close, FILE on its screen

where FILE, A, B, and C are 480x360 simulator snapshots. OUT gets
NAME.webp for each, with a transparent background (fading out at the
bottom for a screen picture), so the color behind it shows through.

Needs Pillow and NumPy.
"""
import os
import sys

import numpy as np
from PIL import Image, ImageFilter

# Run with python3 -I, which leaves this folder off the path.
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from animate_screens import linear, screen_rect, srgb  # noqa: E402

W, H = 960, 720


def player_maker(bodies):
    black = Image.open(os.path.join(bodies, 'black.png')).convert('RGBA')
    white = Image.open(os.path.join(bodies, 'white.png')).convert('RGBA')
    alpha = np.asarray(black)[..., 3]
    b, w = linear(black.convert('RGB')), linear(white.convert('RGB'))
    lit = np.clip(w - b, 0.0, None)
    x0, y0, x1, y1 = screen_rect(lit.mean(axis=2))
    box = black.getchannel('A').getbbox()

    def player(path):
        f = Image.open(path).convert('RGB')
        kx, ky = (x1 - x0) / f.width, (y1 - y0) / f.height
        edge = f.resize((f.width + 2, f.height + 2), Image.NEAREST)
        edge.paste(f, (1, 1))
        data = (1 / kx, 0, -x0 / kx + 1, 0, 1 / ky, -y0 / ky + 1)
        c = linear(edge.transform(black.size, Image.AFFINE, data, resample=Image.BICUBIC))
        rgb = srgb(b + lit * c).astype(np.uint8)
        return Image.fromarray(np.dstack([rgb, alpha]), 'RGBA')

    return player, box, (x0, y0, x1, y1)


def fade_bottom(im, start):
    """Fades the picture out from `start` (a fraction of its height) down."""
    a = np.asarray(im.getchannel('A'), dtype=np.float32)
    ramp = np.clip((1.0 - np.linspace(0, 1, im.height)) / (1.0 - start), 0, 1)[:, None]
    im.putalpha(Image.fromarray((a * ramp).astype(np.uint8)))
    return im


def framed(im, cx, top, width):
    """A 4:3 cut `width` wide, centered on `cx`, starting at `top`."""
    height = width * 3 / 4
    cut = im.crop((round(cx - width / 2), round(top), round(cx + width / 2), round(top + height)))
    return cut.resize((W, H), Image.LANCZOS)


def main():
    bodies, out, specs = sys.argv[1], sys.argv[2], sys.argv[3:]
    os.makedirs(out, exist_ok=True)
    player, box, (x0, y0, x1, y1) = player_maker(bodies)
    left, top, right, bottom = box
    cx, pw, ph = (left + right) / 2, right - left, bottom - top
    for spec in specs:
        name, kind = spec.split('=', 1)
        kind, files = kind.split(':', 1)
        if kind == 'screen':
            # The screen, with the top of the wheel below it.
            width = pw * 1.18
            pic = fade_bottom(framed(player(files), cx, top - pw * 0.06, width), 0.72)
        elif kind == 'wheel':
            # The wheel and the keys, centered in the picture.
            width = pw * 1.25
            middle = y1 + (bottom - y1) * 0.5
            pic = framed(player(files), cx, middle - width * 0.75 / 2, width)
        elif kind == 'three':
            a, b2, c = files.split(',')
            pic = Image.new('RGBA', (W, H), (0, 0, 0, 0))
            for path, scale, dx, shade in ((b2, 0.78, -0.27, 0.55), (c, 0.78, 0.27, 0.55), (a, 0.95, 0.0, 1.0)):
                p = player(path).crop(box)
                h = round(H * scale)
                p = p.resize((round(p.width * h / p.height), h), Image.LANCZOS)
                if shade < 1:
                    rgb = Image.eval(p.convert('RGB'), lambda v, s=shade: round(v * s))
                    rgb.putalpha(p.getchannel('A'))
                    p = rgb
                x = round(W / 2 + dx * W - p.width / 2)
                y = round((H - h) / 2 + (H * 0.04 if shade < 1 else 0))
                shadow = Image.new('RGBA', p.size, (0, 0, 0, 0))
                shadow.putalpha(p.getchannel('A').point(lambda v: v * 0.5).filter(ImageFilter.GaussianBlur(14)))
                pic.alpha_composite(shadow, (x + 6, y + 14))
                pic.alpha_composite(p, (x, y))
        elif kind == 'whole':
            pic = player(files).crop(box)
            pic = pic.resize((480, round(pic.height * 480 / pic.width)), Image.LANCZOS)
        else:
            sys.exit(f'{name}: no picture kind {kind}')
        path = os.path.join(out, name + '.webp')
        pic.save(path, 'WEBP', quality=84, method=6)
        print(name, os.path.getsize(path) // 1024, 'KB')


if __name__ == '__main__':
    main()
