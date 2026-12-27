#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Makes the page's films of the styles that move: the screen alone, cut as
style_screens.py cuts its stills, so a film can lie exactly over one.

    python3 style_films.py SIM BODIES WORK OUT ID[,ID...] [--width PX]

SIM is the simulator (cargo build --release -p sonora-sim) and BODIES the
same folder style_screens.py takes. Each style is filmed on the home screen
with the room in hand playing, which is when a style moves at its full pace,
at thirty frames a second and in step with the clock, so the film moves as
the player does. As in animate_screens.py the picture is laid on in linear
light, and the end is faded into the start so the loop has no jump. WORK
holds the frames while a style is made. OUT gets film-ID.mp4
and, for before it plays, its first frame as screen-ID.webp.

H.264 stores sizes that are multiples of 16. A film of any other is cut as it
plays, and Firefox on Android does that twice, which moves the picture. So a
film gets a margin on the right and below, up to the next multiple of 16,
which the page cuts off.

Give --width as it was given to style_screens.py. Needs Pillow, NumPy, and
ffmpeg.
"""
import argparse
import os
import shutil
import subprocess
import sys

import numpy as np
from PIL import Image

# Run with python3 -I, which leaves this folder off the path.
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from animate_screens import linear, screen_rect, srgb  # noqa: E402

FPS = 30
LOOP, FADE = 6, 0.5


def main():
    parser = argparse.ArgumentParser(description=__doc__.split('\n\n')[0])
    for name in ('sim', 'bodies', 'work', 'out', 'ids'):
        parser.add_argument(name)
    parser.add_argument('--width', type=int, default=560, help='width of the player picture in pixels (default 560)')
    parser.add_argument('--crf', type=int, default=18)
    args = parser.parse_args()
    os.makedirs(args.out, exist_ok=True)

    black = Image.open(os.path.join(args.bodies, 'black.png')).convert('RGBA')
    white = Image.open(os.path.join(args.bodies, 'white.png')).convert('RGBA')
    b, w = linear(black.convert('RGB')), linear(white.convert('RGB'))
    lit = np.clip(w - b, 0.0, None)
    x0, y0, x1, y1 = screen_rect(lit.mean(axis=2))

    # The cut style_screens.py makes, in the render's own pixels.
    left, top, right, bottom = black.getchannel('A').getbbox()
    pad = round(0.03 * max(right - left, bottom - top))
    box = (max(0, left - pad), max(0, top - pad), min(black.width, right + pad), min(black.height, bottom + pad))
    scale = args.width / (box[2] - box[0])
    height = round((box[3] - box[1]) * scale)
    down = (box[3] - box[1]) / height
    margin = 4
    sx0 = max(0, int((x0 - box[0]) * scale) - margin)
    sy0 = max(0, int((y0 - box[1]) * scale) - margin)
    sx1 = min(args.width, int((x1 - box[0]) * scale) + 1 + margin)
    sy1 = min(height, int((y1 - box[1]) * scale) + 1 + margin)
    cut = (box[0] + sx0 / scale, box[1] + sy0 * down, box[0] + sx1 / scale, box[1] + sy1 * down)
    # Only that part is worked out, with room for the filter around it.
    ox, oy = max(0, int(cut[0]) - 12), max(0, int(cut[1]) - 12)
    ex, ey = min(black.width, int(cut[2]) + 13), min(black.height, int(cut[3]) + 13)
    b, lit = b[oy:ey, ox:ex], lit[oy:ey, ox:ex]
    inner = (cut[0] - ox, cut[1] - oy, cut[2] - ox, cut[3] - oy)
    # Even sides, for the film's colors; and its size with the margin.
    size = (sx1 - sx0 + (sx1 - sx0) % 2, sy1 - sy0 + (sy1 - sy0) % 2)
    stored = tuple((side + 15) // 16 * 16 for side in size)
    around = ((0, stored[1] - size[1]), (0, stored[0] - size[0]), (0, 0))

    def picture(path):
        f = Image.open(path).convert('RGB')
        kx, ky = (x1 - x0) / f.width, (y1 - y0) / f.height
        edge = f.resize((f.width + 2, f.height + 2), Image.NEAREST)
        edge.paste(f, (1, 1))
        data = (1 / kx, 0, (ox - x0) / kx + 1, 0, 1 / ky, (oy - y0) / ky + 1)
        return linear(edge.transform((ex - ox, ey - oy), Image.AFFINE, data, resample=Image.BICUBIC))

    keep, fade = LOOP * FPS, round(FADE * FPS)
    for name in args.ids.split(','):
        folder = os.path.join(args.work, name)
        shutil.rmtree(folder, ignore_errors=True)
        subprocess.run([args.sim, '--device', 'y2', '--snapshot', '/dev/null', '--style', name, '--film', folder, '--keys', f'|,w{LOOP + FADE}'],
                       check=True, stdout=subprocess.DEVNULL)
        paths = sorted(os.path.join(folder, n) for n in os.listdir(folder) if n.endswith('.png'))
        if len(paths) < keep + fade:
            sys.exit(f'{name}: {len(paths)} frames; {keep + fade} are needed')
        path = os.path.join(args.out, f'film-{name}.mp4')
        encode = subprocess.Popen(
            ['ffmpeg', '-loglevel', 'error', '-y', '-f', 'rawvideo', '-pix_fmt', 'rgb24', '-s', f'{stored[0]}x{stored[1]}', '-r', str(FPS), '-i', '-',
             '-vf', 'scale=out_color_matrix=bt709:out_range=tv,format=yuv420p', '-c:v', 'libx264', '-preset', 'veryslow', '-crf', str(args.crf),
             '-colorspace', 'bt709', '-color_primaries', 'bt709', '-color_trc', 'bt709', '-color_range', 'tv', '-movflags', '+faststart', path],
            stdin=subprocess.PIPE)
        for i in range(keep):
            c = picture(paths[i])
            if i < fade:
                t = i / fade
                c = picture(paths[keep + i]) * (1 - t) + c * t
            im = Image.fromarray(srgb(b + lit * c).astype(np.uint8), 'RGB').resize(size, Image.LANCZOS, box=inner)
            encode.stdin.write(np.pad(np.asarray(im), around, mode='edge').tobytes())
            if i == 0:
                im.save(os.path.join(args.out, f'screen-{name}.webp'), 'WEBP', quality=86, method=6)
        encode.stdin.close()
        if encode.wait():
            sys.exit(f'{name}: ffmpeg failed')
        shutil.rmtree(folder)
        print(name, size, 'in', stored, f'{os.path.getsize(path) // 1024} KB', flush=True)


if __name__ == '__main__':
    main()
