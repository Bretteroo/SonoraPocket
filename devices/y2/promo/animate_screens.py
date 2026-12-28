#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Lays simulator films onto still renders of the player, so that only the
screen moves, and writes each as a looping animated WebP.

    python3 animate_screens.py BODIES FILMS OUT NAME[,NAME...] [--width PX]

For each NAME, BODIES holds NAME-black.png and NAME-white.png, the player
rendered by y2.py with an all-black and an all-white picture on its screen,
and FILMS/NAME is a folder of 480x360 frames made with the simulator's
--film, thirty a second. The two renders differ only where the screen
gives off light, so in linear light every frame is
black + (white - black) * picture: the glass's reflections and the case
stay as rendered. The screen is straight on in a front shot, so the
picture is placed by the rectangle where the two renders differ.

Four seconds are kept, at fifteen frames a second. The film runs half a
second longer, and that half second is faded into the first frames, so
the loop has no jump. In so short a fade a style that moves far is seen to
slide, so one that the wheel leaves alone is filmed twice: FILMS/NAME-before
has the same page at the same moments, and the style as it was five seconds
earlier. Five seconds are kept then, after the first, in which the page may
still be opening. In the last two the style fades into that of the other
film, while the words are left sharp until the last half second. OUT gets
NAME.webp for each.

Needs Pillow and NumPy.
"""
import argparse
import os
import sys

import numpy as np
from PIL import Image

FPS_IN, FPS_OUT = 30, 15
LOOP, FADE = 4.0, 0.5
# With a second film: where the loop begins, how far apart the styles in the
# two are, which is how long the loop is, and how long the style takes to fade.
OPEN, APART, STYLE_FADE = 1.0, 5.0, 2.0
# How well a picture is kept: a dark and soft one shows squares with less.
QUALITY, FINER = 80, {'midnight-silk': 90}


def linear(im):
    c = np.asarray(im, dtype=np.float32) / 255.0
    return np.where(c <= 0.04045, c / 12.92, ((c + 0.055) / 1.055) ** 2.4)


def srgb(c):
    c = np.clip(c, 0.0, 1.0)
    return np.where(c <= 0.0031308, c * 12.92, 1.055 * np.power(c, 1 / 2.4) - 0.055) * 255.0


def screen_rect(lit):
    """Where the screen is, to a fraction of a pixel: the edges where the
    light the screen adds crosses half its height, along the middle row
    and column of the lit area."""
    on = lit > lit.max() * 0.5
    rows, cols = np.nonzero(on.any(axis=1))[0], np.nonzero(on.any(axis=0))[0]
    mid_r, mid_c = (rows[0] + rows[-1]) // 2, (cols[0] + cols[-1]) // 2
    half = lit.max() * 0.5

    def edges(line):
        idx = np.nonzero(line > half)[0]
        a, b = idx[0], idx[-1]
        left = a - (line[a] - half) / max(line[a] - line[a - 1], 1e-6)
        right = b + (line[b] - half) / max(line[b] - line[b + 1], 1e-6)
        return left + 0.5, right + 0.5

    x0, x1 = edges(lit[mid_r])
    y0, y1 = edges(lit[:, mid_c])
    return x0, y0, x1, y1


def frames(folder, seconds):
    names = sorted(f for f in os.listdir(folder) if f.endswith('.png'))
    need = round(seconds * FPS_IN)
    if len(names) < need:
        sys.exit(f'{folder} has {len(names)} frames; {need} are needed')
    return [os.path.join(folder, n) for n in names]


def mix(a, b, t):
    return a * (1 - t) + b * t


def once(paths, picture, step):
    """The loop of one film: what comes after it fades into its beginning."""
    keep, fade = round(LOOP * FPS_IN), round(FADE * FPS_IN)
    for i in range(0, keep, step):
        c = picture(paths[i])
        yield mix(picture(paths[keep + i]), c, i / fade) if i < fade else c


def twice(paths, before, picture, step):
    """The loop of two films: the style fades slowly, and then the words."""
    start, keep, fade, style_fade = (round(s * FPS_IN) for s in (OPEN, APART, FADE, STYLE_FADE))
    for i in range(start, start + keep, step):
        c, left = picture(paths[i]), start + keep - i
        if left < style_fade:
            c = mix(picture(before[i]), c, left / style_fade)
        if left < fade:
            c = mix(picture(paths[i - keep]), c, left / fade)
        yield c


def main():
    parser = argparse.ArgumentParser(description=__doc__.split('\n\n')[0])
    parser.add_argument('bodies')
    parser.add_argument('films')
    parser.add_argument('out')
    parser.add_argument('names')
    parser.add_argument('--width', type=int, default=300, help='width of each picture in pixels (default 300)')
    args = parser.parse_args()
    bodies, films, out, names, width = args.bodies, args.films, args.out, args.names.split(','), args.width
    os.makedirs(out, exist_ok=True)
    for name in names:
        black = Image.open(os.path.join(bodies, f'{name}-black.png')).convert('RGBA')
        white = Image.open(os.path.join(bodies, f'{name}-white.png')).convert('RGBA')
        alpha = np.asarray(black)[..., 3]
        b, w = linear(black.convert('RGB')), linear(white.convert('RGB'))
        lit = np.clip(w - b, 0.0, None)
        x0, y0, x1, y1 = screen_rect(lit.mean(axis=2))
        size = black.size
        # Cut to the player, with a little room around, as pack_readme.py
        # cuts the still pictures.
        left, top, right, bottom = black.getchannel('A').getbbox()
        pad = round(0.03 * max(right - left, bottom - top))
        box = (max(0, left - pad), max(0, top - pad), min(size[0], right + pad), min(size[1], bottom + pad))
        height = round((box[3] - box[1]) * width / (box[2] - box[0]))

        def picture(path):
            """The film's frame where the screen is in the render, stretched
            past the screen's edge so its soft edge has picture under it."""
            f = Image.open(path).convert('RGB')
            sx, sy = (x1 - x0) / f.width, (y1 - y0) / f.height
            # Image.transform maps each output pixel back into the frame. A
            # one-pixel border copied from the frame's edge carries it
            # outward.
            edge = f.resize((f.width + 2, f.height + 2), Image.NEAREST)
            edge.paste(f, (1, 1))
            data = (1 / sx, 0, -x0 / sx + 1, 0, 1 / sy, -y0 / sy + 1)
            placed = edge.transform(size, Image.AFFINE, data, resample=Image.BICUBIC)
            return linear(placed)

        def compose(c):
            rgb = srgb(b + lit * c).astype(np.uint8)
            im = Image.fromarray(np.dstack([rgb, alpha]), 'RGBA')
            return im.crop(box).resize((width, height), Image.LANCZOS)

        film, before, step = os.path.join(films, name), os.path.join(films, f'{name}-before'), FPS_IN // FPS_OUT
        if os.path.isdir(before):
            loop = twice(frames(film, OPEN + APART), frames(before, OPEN + APART), picture, step)
        else:
            loop = once(frames(film, LOOP + FADE), picture, step)
        out_frames = [compose(c) for c in loop]
        path = os.path.join(out, f'{name}.webp')
        out_frames[0].save(path, save_all=True, append_images=out_frames[1:], duration=round(1000 / FPS_OUT),
                           loop=0, quality=FINER.get(name, QUALITY), method=6, minimize_size=True, allow_mixed=True)
        print(name, f'screen {x0:.1f},{y0:.1f}-{x1:.1f},{y1:.1f}', f'{len(out_frames)} frames', f'{os.path.getsize(path) // 1024} KB')


if __name__ == '__main__':
    main()
