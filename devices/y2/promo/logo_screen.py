#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""The start screen with only the logo on it, centered.

    logo_screen.py BOOT.png OUT.png

BOOT.png is a snapshot of the start screen, which also carries a progress
bar, a line of status and the version. The logo is the first band of rows
with anything on them; it is moved to the middle of a black screen.
"""
import sys
from PIL import Image

GAP = 6        # empty rows that still belong to the logo
DARK = 12      # a channel at or under this is background


def main(src, dst):
    shot = Image.open(src).convert('RGB')
    lit = shot.point(lambda v: 255 if v > DARK else 0).convert('L')
    width, height = shot.size
    rows = [lit.crop((0, y, width, y + 1)).getbbox() is not None for y in range(height)]
    top = rows.index(True)
    bottom, empty = top, 0
    for y in range(top, height):
        if rows[y]:
            bottom, empty = y, 0
        else:
            empty += 1
            if empty > GAP:
                break
    left, _, right, _ = lit.crop((0, top, width, bottom + 1)).getbbox()
    logo = shot.crop((left, top, right, bottom + 1))
    out = Image.new('RGB', shot.size, (0, 0, 0))
    out.paste(logo, ((width - logo.width) // 2, (height - logo.height) // 2))
    out.save(dst)


if __name__ == '__main__':
    main(sys.argv[1], sys.argv[2])
