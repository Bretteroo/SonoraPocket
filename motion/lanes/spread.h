// SPDX-License-Identifier: AGPL-3.0-only

// What is soft, worked out at some of the pixels as it is shown there, so
// that all others only have to be between them (../src/spread.rs).
//
// How something is shown is said here by 128ths of what a byte is.

#ifndef SONORA_SPREAD_H
#define SONORA_SPREAD_H

#include "whole.h"

// How light is shown: how much of it a point keeps under the style's bound,
// and how that comes out, both for every 16 of the 32768 parts that `most`
// light has here; how light a point is before any is taken from it; and how
// many parts full light is, for a light style.
struct looks { const int16_t *held, *shown; int32_t knee, day; };

INLINE w8i one_shown(const int16_t *restrict shown, w8i v) {
  const struct pairs two = w8_pairs_from(shown, w8_greatest(v, w8(0)) >> 4);
  return w8_mix(two.a, two.b, (v & 15) << 11);
}
INLINE w8v3 all_shown(const struct looks *restrict looks, w8v3 c) {
  const w8i full = w8(looks->day);
  if (looks->day) c.x = full - c.x, c.y = full - c.y, c.z = full - c.z;
  const w8i dark = w8_by(c.x, 0.2126f) + w8_by(c.y, 0.7152f) + w8_by(c.z, 0.0722f);
  if (w8_some(dark > w8(looks->knee))) {
    const w8i k = w8_from(looks->held, w8_greatest(dark, w8(0)) >> 4);
    c.x = w8_times(c.x, k), c.y = w8_times(c.y, k), c.z = w8_times(c.z, k);
  }
  if (looks->day) c.x = full - c.x, c.y = full - c.y, c.z = full - c.z;
  return (w8v3){one_shown(looks->shown, c.x), one_shown(looks->shown, c.y), one_shown(looks->shown, c.z)};
}

// Eight numbers and the one after each, to so many times as many, going
// evenly from each to the next.
INLINE void spread_2(w8i v, w8i next, w8i *restrict out) {
  const struct pairs two = w8_by_turns(v, w8_middle(v, next));
  out[0] = two.a, out[1] = two.b;
}
INLINE void spread_4(w8i v, w8i next, w8i *restrict out) {
  const w8i half = w8_middle(v, next);
  const struct pairs two = w8_by_turns(v, half), after = w8_by_turns(half, next);
  spread_2(two.a, after.a, out), spread_2(two.b, after.b, out + 2);
}
INLINE void spread_8(w8i v, w8i next, w8i *restrict out) {
  const w8i half = w8_middle(v, next);
  const struct pairs two = w8_by_turns(v, half), after = w8_by_turns(half, next);
  spread_4(two.a, after.a, out), spread_4(two.b, after.b, out + 4);
}
// `apart` is a constant: 2, 4, or 8.
#define SPREAD(from, apart, out) (apart == 2 ? spread_2(w8_load(from), w8_load((from) + 1), out) : apart == 4 ? spread_4(w8_load(from), w8_load((from) + 1), out) : spread_8(w8_load(from), w8_load((from) + 1), out))

// The bytes of eight pixels, from numbers that have so many bits more.
#ifdef __ARM_NEON
#define EIGHT_PIXELS(r, g, b, bits, rgba) vst4_u8(rgba, (uint8x8x4_t){{vqrshrun_n_s16((int16x8_t)(r), bits), vqrshrun_n_s16((int16x8_t)(g), bits), vqrshrun_n_s16((int16x8_t)(b), bits), vdup_n_u8(255)}})
#else
#define EIGHT_PIXELS(r, g, b, bits, rgba) eight_pixels(r, g, b, bits, rgba)
INLINE void eight_pixels(w8i r, w8i g, w8i b, int bits, uint8_t *restrict rgba) {
  const w8i of[3] = {r, g, b};
  for (int i = 0; i < 8; i++) {
    for (int c = 0; c < 3; c++) { const int v = (of[c][i] + (1 << bits >> 1)) >> bits; rgba[4 * i + c] = (uint8_t)(v < 0 ? 0 : v > 255 ? 255 : v); }
    rgba[4 * i + 3] = 255;
  }
}
#endif

// Rows of a grid, `part` of the way from the one to the other.
INLINE void between(const int16_t *restrict above, const int16_t *restrict below, int part, int n, int16_t *restrict out) {
  for (int i = 0; i < n; i += 8) w8_keep(out + i, w8_mix(w8_load(above + i), w8_load(below + i), w8(part)));
}

#endif
