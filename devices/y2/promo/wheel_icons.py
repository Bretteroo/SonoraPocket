#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Draws the four marks on the Y2's wheel (back and menu at the top,
previous and next at the sides, play, pause and stop at the bottom) as one
square mask, white where a mark is. y2.py lays it over the wheel.

    python3 wheel_icons.py            writes wheel-icons.png beside itself

Needs Pillow. The marks are drawn here from lines and triangles.
"""
import math
import os
from PIL import Image, ImageDraw

SIZE = 1024          # the finished mask, one side
OVER = 4             # drawn this many times larger, then reduced
REACH = 0.665        # how far out the side marks sit, as a share of the radius
REACH_UP = 0.60      # and the top and bottom ones
UNIT = 0.059         # half the height of a mark, as a share of the radius


def main():
    n = SIZE * OVER
    img = Image.new('L', (n, n), 0)
    d = ImageDraw.Draw(img)
    r = n / 2
    u = UNIT * r
    w = max(1, round(u * 0.20))

    def tri(cx, cy, facing):
        """A filled triangle one unit tall each way, pointing left or right."""
        tip = cx + facing * u * 0.8
        back = cx - facing * u * 0.8
        d.polygon([(tip, cy), (back, cy - u), (back, cy + u)], fill=255)

    def bar(cx, cy, width=None):
        width = width or u * 0.34
        d.rectangle([cx - width / 2, cy - u, cx + width / 2, cy + u], fill=255)

    # Previous at the left, next at the right.
    for side in (-1, 1):
        cx, cy = r + side * REACH * r, r
        tri(cx - side * u * 0.75, cy, side)
        tri(cx + side * u * 0.85, cy, side)
        bar(cx + side * u * 2.0, cy)

    # Play, pause and stop at the bottom.
    cx, cy = r, r + REACH_UP * r
    tri(cx - u * 3.4, cy, 1)
    bar(cx - u * 2.15, cy)
    bar(cx - u * 1.35, cy)
    d.line([(cx - u * 0.75, cy + u * 1.25), (cx + u * 0.35, cy - u * 1.25)], fill=255, width=w)
    d.rectangle([cx + u * 1.1, cy - u, cx + u * 3.1, cy + u], fill=255)

    # Back and menu at the top: an arrow that turns back on itself, and
    # four small squares, one of them on its corner.
    cx, cy = r, r - REACH_UP * r
    left, right = cx - u * 3.5, cx - u * 1.3
    top, bottom = cy - u * 0.55, cy + u * 0.95
    bend = (bottom - top) / 2
    d.line([(left + u * 0.2, top), (right - bend, top)], fill=255, width=w)
    d.arc([right - 2 * bend, top - w / 2, right, bottom + w / 2], -90, 90, fill=255, width=w)
    d.line([(left, bottom), (right - bend, bottom)], fill=255, width=w)
    d.line([(left + u * 0.75, top - u * 0.6), (left + u * 0.1, top), (left + u * 0.75, top + u * 0.6)], fill=255, width=w, joint='curve')
    d.line([(cx - u * 0.7, cy + u * 1.25), (cx + u * 0.4, cy - u * 1.25)], fill=255, width=w)
    side = u * 0.78
    for col in (0, 1):
        for row in (0, 1):
            x = cx + u * 1.75 + col * u * 1.25
            y = cy - u * 0.62 + row * u * 1.25
            if (col, row) == (1, 0):
                h = side * 0.72
                d.polygon([(x, y - h), (x + h, y), (x, y + h), (x - h, y)], outline=255, width=w)
            else:
                d.rounded_rectangle([x - side / 2, y - side / 2, x + side / 2, y + side / 2], radius=w, outline=255, width=w)

    out = os.path.join(os.path.dirname(os.path.abspath(__file__)), 'wheel-icons.png')
    img.resize((SIZE, SIZE), Image.LANCZOS).save(out, optimize=True)
    print(out)


if __name__ == '__main__':
    main()
