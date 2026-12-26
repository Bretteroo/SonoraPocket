// SPDX-License-Identifier: AGPL-3.0-only

// The rows of dapple (../src/pictures/dapple.rs says how they are laid out).
// Lengths are told in 32nds of one of Sonora's.

#include "eights.h"

// One leaf where a row crosses it: from which point to which (whole eights),
// where it grows from the stem, on which side, how it is turned, how long it
// is, and what brings how far along it a point is to a place in `leaf`.
struct leaf { int16_t from, to, at, side, cos, sin, wide, over; };
// A spray in a row: how far along it and aside from it the first point is and
// each after that, how much it bends, how long it is and its leaves are, how
// far aside they go, how soft its edge is, and how dark it all is.
struct spray { struct even x, y; int16_t bend, length, size, aside, soft, dark; int32_t from, to; };
#define LEAF 512

// Takes the shade of a spray from what light there is, `clear`. `leaf` has
// half how wide a leaf is so far along it, and how much of it there is there.
void sonora_dapple_spray(const struct spray *restrict s, const struct leaf *restrict leaves, int many, const int16_t *restrict leaf, int16_t *restrict clear) {
  const int from = s->from, n = s->to - from;
  int16_t along[n + 8], aside[n + 8], shade[n + 8];
  const w8i x_by = w8_even_by(s->x), y_by = w8_even_by(s->y), none = w8(0);
  // Half of how wide the edge is, and what brings that to all of one.
  const int soft = s->soft, whole = 32767 / (2 * soft), rest = (int)(32768.0f * (32767.0f / (2 * soft) - whole));
  // The stem.
  const int wide = 51 + soft - 25, up = 32767 / (wide - 13), more = (int)(32768.0f * (32767.0f / (wide - 13) - up));
  for (int i = 0; i < n; i += 8) {
    const w8i x = w8_even(s->x, x_by, from + i), y = w8_even(s->y, y_by, from + i) - w8_times_by(w8_times(x, x), s->bend);
    const w8i in = w8_least(w8_greatest(w8(wide) - w8_greatest(y, -y), none), w8(wide - 13));
    w8_keep(along + i, x), w8_keep(aside + i, y);
    w8_keep(shade + i, w8_ease(in * (int16_t)up + w8_times_by(in, (int16_t)more)) & (x <= w8(s->length)));
  }
  for (const struct leaf *of = leaves; of < leaves + many; of++) {
    for (int i = of->from - from; i < of->to - from; i += 8) {
      const w8i x = w8_load(along + i) - w8(of->at), y = w8_load(aside + i) * of->side;
      const w8i on = w8_times_by(x, of->cos) + w8_times_by(y, of->sin), off = w8_times_by(y, of->cos) - w8_times_by(x, of->sin);
      const w8i place = w8_least(w8_greatest(w8_times_by(on, of->over) + W8(27), none), W8(LEAF - 1));
      const struct pairs its = w8_two_from(leaf, place);
      const w8i in = w8_least(w8_greatest(w8(soft + 13) + w8_times_by(its.a, of->wide) - w8_greatest(off, -off), none), w8(2 * soft));
      const w8i much = w8_times(w8_ease(in * (int16_t)whole + w8_times_by(in, (int16_t)rest)), its.b);
      // (No leaf is looked for before where it grows.)
      const w8i before = w8_load(along + i) >= w8(of->side < 0 ? of->at : of->at - (s->size * 7 >> 5));
      w8_keep(shade + i, w8_greatest(w8_load(shade + i), much & before));
    }
  }
  clear += from;
  for (int i = 0; i < n; i += 8) {
    const w8i x = w8_load(along + i), y = w8_load(aside + i), here = w8_load(clear + i);
    const w8i within = (x >= w8(-s->size)) & (x <= w8(s->length + s->size)) & (w8_greatest(y, -y) <= w8(s->aside));
    w8_keep(clear + i, here - w8_times(here, w8_times_by(w8_load(shade + i), s->dark) & within));
  }
}

// `light` has the color by how clear it is, in LIGHT steps, `suns` how much of
// the shade the small suns take away, if there are any, and `wall` how much
// lighter the wall itself is.
void sonora_dapple(const uint8_t *restrict shown, const struct bound *restrict bound, const int16_t *restrict light, const int16_t *restrict clear, const int16_t *restrict suns, const int16_t *restrict wall, int n, uint8_t *restrict rgba) {
  const w8i none[3] = {w8(0), w8(0), w8(0)};
  for (int i = 0; i < n; i += 8) {
    w8i here = w8_load(clear + i);
    if (suns) here += w8_times(32767 - here, w8_load(suns + i));
    const struct fours of = w8_four_from(light, (w8i)((w8u)here >> 5));
    const w8i its = w8_load(wall + i);
    const w8i col[3] = {of.a + w8_times(of.a, its), of.b + w8_times(of.b, its), of.c + w8_times(of.c, its)};
    w8_put(shown, bound, col, none, rgba + 4 * i);
  }
}
