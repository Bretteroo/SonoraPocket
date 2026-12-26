// SPDX-License-Identifier: AGPL-3.0-only

// How a light style shows its light, eight points at a time (../src/day.rs).
//
// The curve a screen shows light by is cut into 32 straight pieces, which are
// few enough to be kept in registers: where a piece begins and how steep it
// is are had for eight points at once. Only light under a sixteenth of all
// there is bends too much for that, and a point that dark, which in a light
// style is ink, says so.

#ifndef SONORA_DAY_H
#define SONORA_DAY_H

#include "whole.h"

// How much the bound takes of how dark a point is, for every 32 of 16384;
// each piece of the curve, in 256ths of a byte (its low and its high byte),
// and 16 times how many bytes it rises by; and how every light is shown.
struct day { const int16_t *taken; const uint8_t *low, *high, *rise, *shown; };

// How much of its darkness a point keeps under the bound, less one: `dark` is
// no less than nothing and no more than all.
INLINE w8i day_taken(const struct day *restrict day, w8i dark) { return w8_from(day->taken, dark >> 5); }

#define DAY_DARK 1024
#ifdef __ARM_NEON
#if defined(__aarch64__)
#define DAY_TABLE(name, first, second, four) \
  INLINE uint8x8_t name(const uint8x16_t table[2], uint8x8_t at) { return vqtbl2_u8((uint8x16x2_t){{table[0], table[1]}}, at); }
#else
// (Each has registers of its own, as the tables of eights.h do.)
#define DAY_TABLE(name, first, second, four) \
  INLINE uint8x8_t name(const uint8x16_t table[2], uint8x8_t at) { \
    register uint8x16_t one __asm__(first) = table[0], two __asm__(second) = table[1]; \
    uint8x8_t out; \
    __asm__("vtbl.8 %P0, " four ", %P1" : "=w"(out) : "w"(at), "w"(one), "w"(two)); \
    return out; \
  }
#endif
DAY_TABLE(day_low, "q10", "q11", "{d20-d23}")
DAY_TABLE(day_high, "q12", "q13", "{d24-d27}")
DAY_TABLE(day_rise, "q14", "q15", "{d28-d31}")
#undef DAY_TABLE
#endif

// The pieces of the curve at hand, and by them light, of 16384ths, as it is
// shown: in 256ths of a byte, half a one more than it is, for the nearest.
#ifdef __ARM_NEON
struct day_pieces { uint8x16_t low[2], high[2], rise[2]; };
INLINE struct day_pieces day_pieces(const struct day *restrict day) {
  return (struct day_pieces){{vld1q_u8(day->low), vld1q_u8(day->low + 16)}, {vld1q_u8(day->high), vld1q_u8(day->high + 16)}, {vld1q_u8(day->rise), vld1q_u8(day->rise + 16)}};
}
INLINE w8u day_curve(const struct day_pieces *restrict of, w8i v) {
  const uint16x8_t all = vqshluq_n_s16((int16x8_t)v, 2);
  const uint8x8_t at = vshr_n_u8(vshrn_n_u16(all, 8), 3), on = vshrn_n_u16(all, 3);
  const uint16x8_t from = vaddw_u8(vshll_n_u8(day_high(of->high, at), 8), day_low(of->low, at));
  return (w8u)vsraq_n_u16(from, vmull_u8(day_rise(of->rise, at), on), 4);
}
#else
struct day_pieces { const uint8_t *low, *high, *rise; };
INLINE struct day_pieces day_pieces(const struct day *restrict day) { return (struct day_pieces){day->low, day->high, day->rise}; }
INLINE w8u day_curve(const struct day_pieces *restrict of, w8i v) {
  w8u out;
  for (int i = 0; i < 8; i++) {
    const int all = v[i] < 0 ? 0 : v[i] > 16383 ? 65535 : v[i] * 4, at = all >> 11;
    out[i] = (uint16_t)(of->low[at] + (of->high[at] << 8) + (of->rise[at] * (all >> 3 & 255) >> 4));
  }
  return out;
}
#endif

// What the bound leaves of light.
INLINE w8v3 day_bounded(const struct day *restrict day, w8v3 c) {
  const w8i full = w8(FULL), dark = full - w8_by(c.x, 0.2126f) - w8_by(c.y, 0.7152f) - w8_by(c.z, 0.0722f), taken = day_taken(day, w8_least(w8_greatest(dark, w8(0)), full));
  return (w8v3){c.x + w8_times(full - c.x, taken), c.y + w8_times(full - c.y, taken), c.z + w8_times(full - c.z, taken)};
}

// Light as it is shown, bound and all, in 128ths of a byte.
INLINE w8v3 day_shown(const struct day *restrict day, const struct day_pieces *restrict pieces, w8v3 c) {
  c = day_bounded(day, c);
#define ONE(v) (w8i)((day_curve(pieces, v) - 128) >> 1)
  return (w8v3){ONE(c.x), ONE(c.y), ONE(c.z)};
#undef ONE
}

// Rows of light, which the bound has left, as they are shown: `many` of each
// and so many pixels, which are whole eights; those of which `flags` has
// `which`, a byte for each.
INLINE void day_show(const struct day *restrict day, const int16_t *const light[3], const uint8_t *restrict flags, int which, int many, uint8_t *restrict rgba) {
  const struct day_pieces pieces = day_pieces(day);
  for (int i = 0; i < many; i += 8) {
    const int flag = flags[i >> 3];
    if (!(flag & which)) continue;
    const w8i r = w8_load(light[0] + i), g = w8_load(light[1] + i), b = w8_load(light[2] + i);
    if (RARE(w8_some(w8_least(w8_least(r, g), b) < w8(DAY_DARK)))) {
      w8_show(day->shown, r, g, b, rgba + 4 * i);
      for (int k = 0; k < 8; k++) rgba[4 * (i + k) + 3] = 255;
      continue;
    }
#ifdef __ARM_NEON
#define ONE(v) vshrn_n_u16((uint16x8_t)day_curve(&pieces, v), 8)
    vst4_u8(rgba + 4 * i, (uint8x8x4_t){{ONE(r), ONE(g), ONE(b), vdup_n_u8(255)}});
#undef ONE
#else
    const w8u of[3] = {day_curve(&pieces, r), day_curve(&pieces, g), day_curve(&pieces, b)};
    for (int k = 0; k < 8; k++) {
      for (int c = 0; c < 3; c++) rgba[4 * (i + k) + c] = (uint8_t)(of[c][k] >> 8);
      rgba[4 * (i + k) + 3] = 255;
    }
#endif
  }
}

#endif
