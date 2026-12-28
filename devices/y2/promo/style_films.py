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
light. WORK holds the frames while a style is made. OUT gets film-ID.mp4 and,
for before it plays, its first frame as screen-ID.webp.

A film goes round without a jump, because its end fades into what came just
before its beginning. The fade is at the end, so that a film begins with a
clean picture and isn't seen sliding into place as it comes in. Many a style
sways and comes back to where it was, so each is filmed for longer than its
film lasts, and the film is cut from where the fade shows the least. Some rest
between two waves, where a cut would go unseen, and a film of that would stand
still: a cut also has to move as much as the style usually does.

H.264 stores sizes that are multiples of 16. A film of any other is cut as it
plays, and Firefox on Android does that twice, which moves the picture. So a
film gets a margin on the right and below, up to the next multiple of 16,
which the page cuts off.

A film made small loses what is faint and moves: a bird in a flock stands
still for a while, then jumps to where it should be. So each film is held
against the frames it was made from, and made again with more room until
nearly all that moves in them moves in it.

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
HALF = FPS // 2

# Seconds a style is filmed for, how long the page shows each, how many of a
# film go by before its end may begin to fade, the most a film may last, and
# how long the fade may take.
LOOK, SHOWN, CLEAN, LONGEST = 14, 5, 5.5, 10
FADES = (0.5, 1.0, 1.5, 2.0)
# How much less the fade has to show for each second a film is longer, and for
# standing still while the page shows it.
WORTH, RESTING = 0.04, 2

# Seconds that go by before a film begins, for a style that looks its best
# later: Running Neon's ribbon is spread out then, and bunched up at first,
# and a wave sets out over the tiles of Azulejos, which rest for five seconds
# between two of them. Such a film begins right there.
BEFORE = {'running-neon': 70, 'azulejos': 3}

# A part of the film (16 points square) moves if its light changes this much
# within so many frames, of 219. It stands still if it has less than KEPT of
# that movement, and of the parts that move no more than STILL may.
MOVES, WITHIN = 2.0, 10
KEPT, STILL = 0.4, 0.05


class Body:
    """The player the screens are laid onto, and the part of it a film shows."""

    def __init__(self, folder, width):
        black = Image.open(os.path.join(folder, 'black.png')).convert('RGBA')
        white = Image.open(os.path.join(folder, 'white.png')).convert('RGBA')
        b, w = linear(black.convert('RGB')), linear(white.convert('RGB'))
        lit = np.clip(w - b, 0.0, None)
        x0, y0, x1, y1 = self.rect = screen_rect(lit.mean(axis=2))

        # The cut style_screens.py makes, in the render's own pixels.
        left, top, right, bottom = black.getchannel('A').getbbox()
        pad = round(0.03 * max(right - left, bottom - top))
        box = (max(0, left - pad), max(0, top - pad), min(black.width, right + pad), min(black.height, bottom + pad))
        scale = width / (box[2] - box[0])
        height = round((box[3] - box[1]) * scale)
        down = (box[3] - box[1]) / height
        margin = 4
        sx0 = max(0, int((x0 - box[0]) * scale) - margin)
        sy0 = max(0, int((y0 - box[1]) * scale) - margin)
        sx1 = min(width, int((x1 - box[0]) * scale) + 1 + margin)
        sy1 = min(height, int((y1 - box[1]) * scale) + 1 + margin)
        cut = (box[0] + sx0 / scale, box[1] + sy0 * down, box[0] + sx1 / scale, box[1] + sy1 * down)
        # Only that part is worked out, with room for the filter around it.
        ox, oy = max(0, int(cut[0]) - 12), max(0, int(cut[1]) - 12)
        ex, ey = min(black.width, int(cut[2]) + 13), min(black.height, int(cut[3]) + 13)
        self.b, self.lit = b[oy:ey, ox:ex], lit[oy:ey, ox:ex]
        self.around = (ox, oy, ex, ey)
        self.inner = (cut[0] - ox, cut[1] - oy, cut[2] - ox, cut[3] - oy)
        # Even sides, for the film's colors; and its size with the margin.
        self.size = (sx1 - sx0 + (sx1 - sx0) % 2, sy1 - sy0 + (sy1 - sy0) % 2)
        self.stored = tuple((side + 15) // 16 * 16 for side in self.size)

    def light(self, path):
        """What a frame of the screen adds, in linear light."""
        x0, y0, x1, y1 = self.rect
        ox, oy, ex, ey = self.around
        f = Image.open(path).convert('RGB')
        kx, ky = (x1 - x0) / f.width, (y1 - y0) / f.height
        edge = f.resize((f.width + 2, f.height + 2), Image.NEAREST)
        edge.paste(f, (1, 1))
        data = (1 / kx, 0, (ox - x0) / kx + 1, 0, 1 / ky, (oy - y0) / ky + 1)
        return linear(edge.transform((ex - ox, ey - oy), Image.AFFINE, data, resample=Image.BICUBIC))

    def lay(self, paths, start, long, fade, out):
        """Writes the film's frames to a file, uncompressed. Gives the first."""
        first = None
        with open(out, 'wb') as file:
            for i in range(long):
                c = self.light(paths[start + fade + i])
                late = i - (long - fade)
                if late > 0:
                    t = late / fade
                    c = c * (1 - t) + self.light(paths[start + late]) * t
                im = Image.fromarray(srgb(self.b + self.lit * c).astype(np.uint8), 'RGB').resize(self.size, Image.LANCZOS, box=self.inner)
                margin = ((0, self.stored[1] - self.size[1]), (0, self.stored[0] - self.size[0]), (0, 0))
                file.write(np.pad(np.asarray(im), margin, mode='edge').tobytes())
                first = first or im
        return first


def shoot(sim, name, folder):
    """Films a style in the simulator. Gives the frames' paths, in order."""
    shutil.rmtree(folder, ignore_errors=True)
    before = f'w{BEFORE[name]},' if name in BEFORE else ''
    subprocess.run([sim, '--device', 'y2', '--snapshot', '/dev/null', '--style', name, '--film', folder, '--keys', f'{before}|,w{LOOK}'],
                   check=True, stdout=subprocess.DEVNULL)
    paths = sorted(os.path.join(folder, n) for n in os.listdir(folder) if n.endswith('.png'))
    if len(paths) < LOOK * FPS:
        sys.exit(f'{name}: {len(paths)} frames; {LOOK * FPS} are needed')
    return paths[:LOOK * FPS]


def cut(paths, stay):
    """Where a film goes round with the least to be seen: the frame its fade
    leads up to begins at, its length, and the fade's, all in frames. With
    stay it begins where the filming did. Gives also how much the picture
    changes in half a second about the fade, at most, and at other times, and
    how much it moves while the page shows it, against the usual."""
    small = np.stack([np.asarray(Image.open(p).convert('RGB').reduce(6), np.float32).ravel() for p in paths])
    changes = np.abs(small[HALF:] - small[:-HALF]).mean(axis=1)
    usual = float(changes.mean())

    def moves(start, long, fade):
        begins = start + fade
        return float(changes[begins:begins + SHOWN * FPS - HALF].mean()) / max(usual, 1e-6)

    def shows(start, long, fade):
        # From half a second before the fade to half a second after it.
        t = np.arange(fade + 1, dtype=np.float32)[:, None] / fade
        end, begins = start + long, start + fade + 1
        seam = np.concatenate((small[end - HALF:end], small[end:end + fade + 1] * (1 - t) + small[start:begins] * t, small[begins:begins + HALF]))
        return float(np.abs(seam[HALF:] - seam[:-HALF]).mean(axis=1).max())

    def cost(place):
        return max(shows(*place), usual) * (1 + WORTH * place[1] / FPS) * (1 + RESTING * max(0, 1 - moves(*place)))

    def places(fade, longs, starts):
        shortest = round(CLEAN * FPS) + fade
        for long in longs:
            for start in starts:
                if shortest <= long <= LONGEST * FPS and 0 <= start < len(paths) - long - fade and not (stay and start):
                    yield start, long, fade

    best = min((p for fade in (round(f * FPS) for f in FADES) for p in places(fade, range(0, LONGEST * FPS + 1, 4), range(0, len(paths), 8))), key=cost)
    best = min(places(best[2], range(best[1] - 4, best[1] + 5), range(best[0] - 8, best[0] + 9, 2)), key=cost)
    return best, shows(*best), usual, moves(*best)


def raw(stored):
    return ['-f', 'rawvideo', '-pix_fmt', 'rgb24', '-s', f'{stored[0]}x{stored[1]}', '-r', str(FPS)]


COLORS = 'scale=out_color_matrix=bt709:out_range=tv,format=yuv420p'


def encode(frames, stored, crf, path):
    subprocess.run(['ffmpeg', '-loglevel', 'error', '-y', *raw(stored), '-i', frames, '-vf', COLORS, '-c:v', 'libx264', '-preset', 'veryslow', '-crf', str(crf),
                    '-colorspace', 'bt709', '-color_primaries', 'bt709', '-color_trc', 'bt709', '-color_range', 'tv', '-movflags', '+faststart', path], check=True)


def light(stored, size, *source, colors='null'):
    """The light of each frame, without the margin, cut to whole parts of 16 points."""
    out = subprocess.run(['ffmpeg', '-loglevel', 'error', *source, '-vf', f'{colors},extractplanes=y', '-f', 'rawvideo', '-'], check=True, stdout=subprocess.PIPE).stdout
    return np.frombuffer(out, np.uint8).reshape(-1, stored[1], stored[0])[:, :size[1] // 16 * 16, :size[0] // 16 * 16]


def standing(frames, film):
    """How much of what moves in the frames stands still in the film, 0 to 1."""
    def parts(a):
        return a.reshape(a.shape[0] // 16, 16, a.shape[1] // 16, 16).sum(axis=(1, 3))

    move, still = 0, 0
    for i in range(len(frames)):
        was, now = i, (i + WITHIN) % len(frames)
        there = frames[now].astype(np.float32) - frames[was]
        here = film[now].astype(np.float32) - film[was]
        much, kept = parts(there * there), parts(there * here)
        moves = much > 256 * MOVES ** 2
        move += moves.sum()
        still += (kept[moves] < KEPT * much[moves]).sum()
    return still / max(1, move)


def main():
    parser = argparse.ArgumentParser(description=__doc__.split('\n\n')[0])
    for name in ('sim', 'bodies', 'work', 'out', 'ids'):
        parser.add_argument(name)
    parser.add_argument('--width', type=int, default=560, help='width of the player picture in pixels (default 560)')
    parser.add_argument('--crf', type=int, default=22, help='how small a film gets at first; lower is larger and closer to the player (default 22)')
    parser.add_argument('--least', type=int, default=14, help='how far down that may go for what moves (default 14)')
    args = parser.parse_args()
    os.makedirs(args.out, exist_ok=True)
    body = Body(args.bodies, args.width)
    for name in args.ids.split(','):
        folder = os.path.join(args.work, name)
        paths = shoot(args.sim, name, folder)
        frames = os.path.join(folder, 'frames.rgb')
        place, shows, usual, moves = cut(paths, name in BEFORE)
        body.lay(paths, *place, frames).save(os.path.join(args.out, f'screen-{name}.webp'), 'WEBP', quality=86, method=6)
        there = light(body.stored, body.size, *raw(body.stored), '-i', frames, colors=COLORS)
        path = os.path.join(args.out, f'film-{name}.mp4')
        for crf in range(args.crf, args.least - 1, -2):
            encode(frames, body.stored, crf, path)
            still = standing(there, light(body.stored, body.size, '-i', path))
            if still <= STILL:
                break
        shutil.rmtree(folder)
        print(name, body.size, 'in', body.stored, f'{os.path.getsize(path) // 1024} KB at {crf}, {still:.1%} stands still;'
              f' {place[1] / FPS:.1f} s from {place[0] / FPS:.1f} s with a fade of {place[2] / FPS:.1f} s, which changes {shows:.1f} in half a second (usually {usual:.1f}); moves {moves:.0%} of the usual', flush=True)


if __name__ == '__main__':
    main()
