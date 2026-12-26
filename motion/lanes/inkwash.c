// SPDX-License-Identifier: AGPL-3.0-only

// The rows of inkwash (../src/pictures/inkwash.rs says how it is laid out):
// the mist, the hills in it, and the ink laid on the paper.

#include "eights.h"

// What is worked out of each column of a rank of hills, `many` of each, one
// after another. How high they stand, in 64ths, and how much more where the
// grain of the paper pushes the brush aside, all the way and by its square;
// how far round to the shaded side it is; how far down the ink has run; the
// line along the top; the nearest tree, how far off, times itself, and how
// high; and where in the noise its grain, its strokes, and its hairs are.
enum { HIGH, LEAN, BEND, SIDE, RAN, EDGE, TREE_OUT, TREE_UP, GRAIN, STROKE, HAIR };
// The same of the hill that is painted again, and how much of it is there,
// how much darker it is while it is wet, how far its strokes and its trees
// have come, the ink that gathers where it has run to, and where in the
// noise that is by which it goes.
enum { OWN_HIGH, OWN_LEAN, OWN_BEND, OWN_SIDE, OWN_RAN, OWN_EDGE, OWN_THERE, OWN_WET, OWN_STROKES, OWN_TREES, OWN_LINE, OWN_GONE, OWN_GONE_TOO };

struct hills {
  const int16_t *columns, *own;
  // The highest of each eight columns; what there is of a wash, of strokes,
  // and of mist so many half units down a hill; and what there is of a tree
  // and of a line so far off.
  const int16_t *tops, *falls, *trees, *lines;
  int32_t many;
  // How far up from its foot the row is, how much ink there is that far up,
  // and how much paper is laid over what is behind.
  int32_t up, low, white;
  int32_t grain, strokes, tree;
  // Which eights the hill painted again is in, how far it has gone (nothing,
  // if it has not begun to), and where in the noise the row is by which it
  // goes.
  int32_t own_from, own_to, going, gone, gone_too;
};

// How much ink there is at eight points of a hill, `down` from its top, in
// 8192ths.
INLINE w8i inked(const struct hills *restrict h, const uint32_t *restrict corners, struct easing ease, const int16_t *restrict column, const int16_t *restrict own, w8i down, w8i wet, w8i fog) {
  const int many = h->many;
  const struct fours fall = w8_four_from(h->falls, (w8i)((w8u)(w8_greatest(down, w8(0)) + 16) >> 5));
  const w8i side = w8_load(own ? own + OWN_SIDE * many : column + SIDE * many);
  w8i a = fall.a;
  if (own) a += w8_times(a, w8_load(own + OWN_WET * many));
  // Strokes of a drier brush down the shaded side, for the rock.
  if (w8_some(side)) {
    const w8i strokes = w8_noise(corners, ease, (w8u)(w8_load(column + STROKE * many) + w8_by(down, 0.2f)), (w8u)(w8_by(down, 0.112f) + w8(h->strokes)));
    const w8i hairs = w8_noise(corners, ease, (w8u)w8_load(column + HAIR * many), (w8u)w8_by(down, 0.24f));
    w8i dry = w8_times(w8_times(w8_ease(w8_part(w8_by(strokes, 0.6f) + w8_by(hairs, 0.4f), 0.5f * ALL_NOISE, 0.28f * ALL_NOISE)), side), fall.b);
    if (own) dry = w8_times(dry, w8_load(own + OWN_STROKES * many));
    a += dry;
  }
  // A line along its top, and trees.
  if (w8_some(down < W8(7 * 64))) {
    const w8i line = w8_ease(w8_part(-w8_greatest(down - 64, 64 - down), -218, 205));
    a = w8_more(a, w8_times(line, w8_load(own ? own + OWN_EDGE * many : column + EDGE * many)));
    const w8i up = w8_least(w8_greatest((down - w8_load(column + TREE_UP * many)) >> 2, W8(-127)), W8(127));
    const w8i away = w8_least(w8_more(w8_load(column + TREE_OUT * many), up * up), W8(1735));
    if (w8_some(away < W8(1735))) {
      w8i tree = w8_times(w8_from(h->trees, (w8i)((w8u)away >> 2)), w8(h->tree));
      if (own) tree = w8_times(tree, w8_load(own + OWN_TREES * many));
      a = w8_more(a, tree);
    }
  }
  a = 2 * w8_times(w8_least(a, W8(26000)), wet);
  // Nothing below where it has run to.
  if (own || w8_some(down > W8(137 * 64))) {
    const w8i to = w8_load(own ? own + OWN_RAN * many : column + RAN * many) - down;
    a = w8_times(a, w8_ease(w8_part(to, -3 * 64, 16 * 64)));
    if (own) {
      const w8i off = w8_least(w8_greatest(to - 5 * 64, 5 * 64 - to) >> 4, W8(127));
      a = w8_more(a, w8_times(w8_from(h->lines, off), w8_load(own + OWN_LINE * many)) & (down >= W8(2 * 64)));
    }
  }
  a = w8_times(a, 32767 - w8_times(w8_ease(w8_part(fog, 0.4f * 32768.0f, 0.28f * 32768.0f)), fall.c));
  return w8_least(w8_times(a, w8(h->low)), W8((int16_t)(0.94f * 8192.0f)));
}

// How high the hills stand at eight columns, by the paper's grain there.
#define STANDS(of, high, lean, bend) (w8_load((of) + (high) * many) + w8_times(grain, w8_load((of) + (lean) * many) + w8_times(grain, w8_load((of) + (bend) * many))))
// Whether a point is under the skyline, or how much of it is.
#define UNDER(down) w8_ease(w8_part(down, -90, 179))

// A row of a rank of hills, laid in front of what comes after it: `left` is
// how much of that is still to be seen, and `clear` how much is clear of
// any hill.
void sonora_inkwash_hills(const struct hills *restrict h, const uint32_t *restrict corners, const uint8_t *restrict wet_, const int16_t *restrict fog, int n, int16_t *restrict left_, int16_t *restrict clear, int16_t *restrict ink) {
  const struct easing ease = w8_easing();
  const int many = h->many;
  const w8i up = w8(h->up), white = w8(h->white);
  for (int i = 0; i < n; i += 8) {
    if (h->tops[i / 8] < h->up) continue;
    const w8i left = w8_load(left_ + i);
    if (!w8_some(left)) continue;
    const int16_t *column = h->columns + i;
    const w8i grain = 2 * (w8_noise(corners, ease, (w8u)w8_load(column + GRAIN * many), (w8u)w8(h->grain)) - (int16_t)(ALL_NOISE / 2.0f));
    const w8i high = STANDS(column, HIGH, LEAN, BEND);
    w8i in = UNDER(high - up);
    const int own_here = i >= h->own_from && i < h->own_to;
    if (!w8_some(in) && !own_here) continue;
    w8b some;
    memcpy(&some, wet_ + i, 8);
    const w8i wet = (w8i)(w8_wide(some) << 5) + 12288, mist = w8_load(fog + i);
    w8i a = h->low && w8_some(in) ? 4 * w8_times(inked(h, corners, ease, column, 0, high - up, wet, mist), in) : w8(0);
    w8i keep = w8_times(32767 - in, 32767 - w8_times(in, white));
    if (own_here) {
      // The one whose turn it is, over the rest of its rank as that would be
      // without it. The stroke goes up it, over, and down.
      const int16_t *own = h->own + i;
      const w8i its = STANDS(own, OWN_HIGH, OWN_LEAN, OWN_BEND);
      w8i there = w8_load(own + OWN_THERE * many) & (its > high);
      if (w8_some(there) && h->going) {
        const w8i first = w8_noise(corners, ease, (w8u)w8_load(own + OWN_GONE * many), (w8u)w8(h->gone)), second = w8_noise(corners, ease, (w8u)w8_load(own + OWN_GONE_TOO * many), (w8u)w8(h->gone_too));
        there = w8_times(there, 32767 - w8_ease(w8_part(w8(h->going) - w8_by(first, 0.35f * 32768.0f / ALL_NOISE) - w8_by(second, 0.15f * 32768.0f / ALL_NOISE), 0, 0.3f * 16384.0f)));
      }
      if (w8_some(there)) {
        const w8i in2 = UNDER(its - up);
        const w8i a2 = h->low ? 4 * w8_times(inked(h, corners, ease, column, own, its - up, wet, mist), in2) : w8(0);
        a = w8_mix(a, a2, there), keep = w8_mix(keep, w8_times(32767 - in2, 32767 - w8_times(in2, white)), there), in = w8_mix(in, in2, there);
      }
    }
    w8_keep(ink + i, w8_load(ink + i) + w8_times(left, a));
    w8_keep(left_ + i, w8_times(left, keep));
    if (clear) w8_keep(clear + i, w8_times(w8_load(clear + i), 32767 - in));
  }
}

// The mist along a row, from two rows of it as it was laid out, `part` of
// the way from the one to the other: `at` is where in them the row begins,
// and `step` how far on each point is, in 256ths.
void sonora_inkwash_fog(const int16_t *restrict above, const int16_t *restrict below, int part, int across, int at, int step, int n, int16_t *restrict out) {
  int16_t row[across + 8] __attribute__((aligned(16)));
  const w8i down = w8(part);
  for (int i = 0; i < across; i += 8) w8_keep(row + i, w8_mix(w8_load(above + i), w8_load(below + i), down));
  W8_WRITTEN(row);
  const w8u apart = (w8u){0, 1, 2, 3, 4, 5, 6, 7} * (uint16_t)step;
  for (int i = 0; i < n; i += 8, at += 8 * step) {
    const w8u place = (w8u)w8(at) + apart;
    const struct pairs two = w8_pairs_from(row, (w8i)(place >> 8));
    w8_keep(out + i, w8_mix(two.a, two.b, (w8i)((place & 255) << 7)));
  }
}

// Lay ink that changes evenly from one eighth point to the next, wherever
// there is less.
void sonora_inkwash_even(const int16_t *restrict each, int n, int16_t *restrict ink) {
  const w8i part = {0, 4096, 8192, 12288, 16384, 20480, 24576, 28672};
  for (int i = 0; i < n; i += 8) {
    const int a = each[i / 8], b = each[i / 8 + 1];
    if (a | b) w8_keep(ink + i, w8_greatest(w8_load(ink + i), w8(a) + w8_times(part, w8(b - a))));
  }
}

struct inks {
  // The paper, and how much more of the other paper there can be; the ink
  // where there is little, and how much more of it where there is much; the
  // red; and the first paper again.
  int16_t paper[3], other[3], thin[3], thick[3], red[3];
};

// Ink on the paper, and a red over that. `fibers` has how much of the other
// paper there is and then how much fiber; `dry` is the paper as it looks
// with nothing on it, to be copied where that is so.
void sonora_inkwash_lay(const uint8_t *restrict shown, const struct bound *restrict bound, const struct inks *restrict k, const uint8_t *restrict fibers, const uint8_t *restrict dry, const int16_t *restrict ink, const int16_t *restrict red, const int16_t *restrict pale, int n, uint8_t *restrict rgba) {
  const w8i none[3] = {w8(0), w8(0), w8(0)};
  for (int i = 0; i < n; i += 8) {
    const w8i much = w8_load(ink + i), over = red ? w8_load(red + i) : w8(0);
    if (dry && !w8_some(much | over)) {
      memcpy(rgba + 4 * i, dry + 4 * i, 32);
      continue;
    }
    w8b first, second;
    memcpy(&first, fibers + i, 8), memcpy(&second, fibers + n + i, 8);
    const w8i other = (w8i)(w8_wide(first) << 7), fiber = (w8i)w8_wide(second);
    const w8i thick = w8_ease(w8_part(much, 0.25f * 32768.0f, 0.55f * 32768.0f));
    const w8i laid = w8_times(much, fiber * 6 + w8_by(fiber, 0.425f) + W8(P14(0.93f)));
    w8i col[3];
    for (int c = 0; c < 3; c++) {
      const w8i paper = w8(k->paper[c]) + w8_times(other, w8(k->other[c]));
      col[c] = paper + 2 * w8_times(w8(k->thin[c]) + w8_times(thick, w8(k->thick[c])) - paper, laid);
      if (red) col[c] = w8_mix(col[c], w8(k->red[c]), over);
      if (pale) col[c] = w8_mix(col[c], w8(k->paper[c]), w8_load(pale + i));
    }
    w8_put(shown, bound, col, none, rgba + 4 * i);
  }
}
