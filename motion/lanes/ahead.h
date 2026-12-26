// SPDX-License-Identifier: AGPL-3.0-only

// What stands still in places of its own while the screen goes along over it
// (../src/drift.rs): noise at the places of a grid, for what is worked out ahead
// of the screen and kept, and how a row reads such a grid.

#ifndef SONORA_AHEAD_H
#define SONORA_AHEAD_H

#include "more.h"

// --- ahead -------------------------------------------------------------------------

// The grid is read from quite near, a cloud's soft edge for one, so its noise is
// finer than what eights.h has for a row: a corner's value has fifteen bits, and so
// has how far a place is past it.

// Where in noise the places of a grid are, across and down: the first, and how
// much more it is for each column and each row, in parts of 2 to the 56th of the
// way from one corner to the next, so that it comes round after 256.
struct places { int64_t from[2], across[2], down[2]; };

// The same at one of its rows: the first eight columns from one on, in parts of
// 2 to the 24th, and how much more for one column.
struct at { uint64_t at[2]; uint32_t on[2]; w8l by[2]; };

INLINE void begin(struct at *restrict at, const struct places *restrict of, int many, int64_t column, int64_t row) {
  for (int n = 0; n < many; n++) {
    for (int k = 0; k < 2; k++) {
      const uint32_t on = (uint32_t)(((uint64_t)of[n].across[k] + 0x80000000u) >> 32);
      at[n].at[k] = (uint64_t)of[n].from[k] + (uint64_t)of[n].across[k] * (uint64_t)column + (uint64_t)of[n].down[k] * (uint64_t)row;
      at[n].on[k] = on;
      at[n].by[k] = (w8l){{0, on, 2 * on, 3 * on}, {4 * on, 5 * on, 6 * on, 7 * on}};
    }
  }
}
INLINE void next_row(struct at *restrict at, const struct places *restrict of, int many) {
  for (int n = 0; n < many; n++) for (int k = 0; k < 2; k++) at[n].at[k] += (uint64_t)of[n].down[k];
}
// Eight of them, from the i-th column on.
INLINE w8l eight_at(const struct at *restrict at, int k, int i) {
  const uint32_t from = (uint32_t)(at->at[k] >> 32) + at->on[k] * (uint32_t)i;
  const w4u all = {from, from, from, from};
  return (w8l){all + at->by[k].a, all + at->by[k].b};
}
// Such places moved, by so many 65536ths times so many 256ths, twice.
INLINE w8l moved(w8l at, w8i x, int16_t much, w8i y, int16_t more) {
#ifdef __ARM_NEON
  const int16x8_t a = Q16(x), b = Q16(y);
  return (w8l){(w4u)vmlal_n_s16(vmlal_n_s16((int32x4_t)at.a, vget_low_s16(a), much), vget_low_s16(b), more),
               (w4u)vmlal_n_s16(vmlal_n_s16((int32x4_t)at.b, vget_high_s16(a), much), vget_high_s16(b), more)};
#else
  for (int i = 0; i < 4; i++) at.a[i] += (uint32_t)(x[i] * much + y[i] * more), at.b[i] += (uint32_t)(x[i + 4] * much + y[i + 4] * more);
  return at;
#endif
}

// How far one corner's value has gone over to the next one's: ten times what is
// left of x three times over, less fifteen of the fourth, and six of the fifth.
// (Ten less fifteen of x and six of its square is eight and what there is room
// for in 4096ths. That the sum runs over on the way does no harm.)
INLINE w8i w8_eased_over(w8i x) {
  const w8i x2 = w8_times(x, x), x3 = w8_times(x2, x);
  return 8 * w8_least(x3 + w8_times(x3, w8(8192) - 2 * w8_times(x, w8(30720)) + w8_times(x2, w8(24576))), w8(4095));
}

// `noise` at eight places, as a part of one: `pairs` has the value at each of 256
// by 257 corners and at the one after it.
INLINE w8i w8_noise_ahead(const int16_t *restrict pairs, w8l x, w8l y) {
  const w8u column = w8_bits_of(x, 16), row = w8_bits_of(y, 16);
  const w8i across = w8_eased_over((w8i)w8_bits_of(x, 9) & 32767), down = w8_eased_over((w8i)w8_bits_of(y, 9) & 32767);
  uint32_t at[4];
  w8_apart((w8i)((row & 0xff00) | column >> 8), at);
  const char *p[8];
  for (int i = 0; i < 4; i++) p[2 * i] = (const char *)(pairs + 2 * (at[i] & 0xffff)), p[2 * i + 1] = (const char *)(pairs + 2 * (at[i] >> 16));
  const struct pairs upper = w8_next(p, 1024), lower = w8_next(p, 0);
  return w8_among(upper, lower, w8_twice(down), across);
}

// How much there is of the n-th of so many sizes, each half as much as the last.
#define SIZE_OF(n, sizes) (0.5f / (1.0f - 1.0f / (1 << (sizes))) / (1 << (n)))

// --- in a row ----------------------------------------------------------------------

// Where a row reads what was worked out ahead: the two rows of it that this one
// is between, and a bit for each of their places that has something to see, of
// which `past` are of places before; how many places on from one point the next
// one is (where a place is two points wide); and how much of each place's number
// a point has, in 255ths: of the place above and to the left, above and to the
// right, and of those below, each for one point and for the one after it.
struct spot { const uint8_t *above, *below, *some[2]; int32_t past, next; uint8_t much[8]; };

// Points are done sixteen at a time.
enum { RUN = 16 };

#ifdef __ARM_NEON
struct much { uint8x8_t left, right, left_below, right_below; };
INLINE struct much much_of(const struct spot *restrict spot) {
  const uint16x4_t much = vreinterpret_u16_u8(vld1_u8(spot->much));
  return (struct much){vreinterpret_u8_u16(vdup_lane_u16(much, 0)), vreinterpret_u8_u16(vdup_lane_u16(much, 1)), vreinterpret_u8_u16(vdup_lane_u16(much, 2)), vreinterpret_u8_u16(vdup_lane_u16(much, 3))};
}
INLINE w8u blend(uint8x8_t above, uint8x8_t above_next, uint8x8_t below, uint8x8_t below_next, struct much much) {
  uint16x8_t of = vmull_u8(above, much.left);
  of = vmlal_u8(of, above_next, much.right), of = vmlal_u8(of, below, much.left_below);
  return (w8u)vmlal_u8(of, below_next, much.right_below);
}
// Sixteen points where a place is two points wide: of eight places from one
// on and as many from the next, each by turns with what the point after it has.
INLINE void blend_two(uint8x8_t a, uint8x8_t a_on, uint8x8_t b, uint8x8_t b_on, uint8x8_t c, uint8x8_t c_on, uint8x8_t d, uint8x8_t d_on, struct much much, w8u out[2]) {
  const uint8x8x2_t above = vzip_u8(a, a_on), above_next = vzip_u8(b, b_on), below = vzip_u8(c, c_on), below_next = vzip_u8(d, d_on);
  for (int k = 0; k < 2; k++) out[k] = blend(above.val[k], above_next.val[k], below.val[k], below_next.val[k], much);
}
#endif
#define AT(spot, i, of, many, k) ((of) + (many) * (twice ? ((i) + (k)) / 2 + (k) % 2 * (spot)->next : (i) + (k)))

// What there is at sixteen points, in 65025ths, of the first number of two that
// each place has, or of both. `twice` says that a place is two points wide.
INLINE void read_two(const struct spot *restrict spot, int i, int twice, int both, w8u first[2], w8u second[2]) {
#ifdef __ARM_NEON
  const struct much much = much_of(spot);
  if (twice) {
    const uint8_t *above = spot->above + i, *below = spot->below + i;
    const int on = 2 * spot->next;
    const uint8x8x2_t a = vld2_u8(above), b = vld2_u8(above + 2), c = vld2_u8(below), d = vld2_u8(below + 2);
    const uint8x8x2_t a_on = vld2_u8(above + on), b_on = vld2_u8(above + on + 2), c_on = vld2_u8(below + on), d_on = vld2_u8(below + on + 2);
    blend_two(a.val[0], a_on.val[0], b.val[0], b_on.val[0], c.val[0], c_on.val[0], d.val[0], d_on.val[0], much, first);
    if (both) blend_two(a.val[1], a_on.val[1], b.val[1], b_on.val[1], c.val[1], c_on.val[1], d.val[1], d_on.val[1], much, second);
  } else {
    for (int k = 0; k < 2; k++) {
      const uint8_t *above = spot->above + 2 * (i + 8 * k), *below = spot->below + 2 * (i + 8 * k);
      const uint8x8x2_t a = vld2_u8(above), b = vld2_u8(above + 2), c = vld2_u8(below), d = vld2_u8(below + 2);
      first[k] = blend(a.val[0], b.val[0], c.val[0], d.val[0], much);
      if (both) second[k] = blend(a.val[1], b.val[1], c.val[1], d.val[1], much);
    }
  }
#else
  const uint8_t *much = spot->much;
  for (int k = 0; k < RUN; k++) {
    for (int of = 0; of <= both; of++) {
      const int at = AT(spot, i, of, 2, k), odd = k % 2;
      (of ? second : first)[k / 8][k % 8] = (uint16_t)(spot->above[at] * much[odd] + spot->above[at + 2] * much[2 + odd] + spot->below[at] * much[4 + odd] + spot->below[at + 2] * much[6 + odd]);
    }
  }
#endif
}
// The same of a grid that has one number for each place.
INLINE void read_one(const struct spot *restrict spot, int i, int twice, w8u out[2]) {
#ifdef __ARM_NEON
  const struct much much = much_of(spot);
  if (twice) {
    const uint8_t *above = spot->above + i / 2, *below = spot->below + i / 2;
    const int on = spot->next;
    blend_two(vld1_u8(above), vld1_u8(above + on), vld1_u8(above + 1), vld1_u8(above + on + 1), vld1_u8(below), vld1_u8(below + on), vld1_u8(below + 1), vld1_u8(below + on + 1), much, out);
  } else {
    for (int k = 0; k < 2; k++) {
      const uint8_t *above = spot->above + i + 8 * k, *below = spot->below + i + 8 * k;
      out[k] = blend(vld1_u8(above), vld1_u8(above + 1), vld1_u8(below), vld1_u8(below + 1), much);
    }
  }
#else
  const uint8_t *much = spot->much;
  for (int k = 0; k < RUN; k++) {
    const int at = AT(spot, i, 0, 1, k), odd = k % 2;
    out[k / 8][k % 8] = (uint16_t)(spot->above[at] * much[odd] + spot->above[at + 1] * much[2 + odd] + spot->below[at] * much[4 + odd] + spot->below[at + 1] * much[6 + odd]);
  }
#endif
}
#undef AT
// The same for every other one of sixteen points, where a place is two points wide.
INLINE w8u read_half(const struct spot *restrict spot, int i) {
  const uint8_t *above = spot->above + i / 2, *below = spot->below + i / 2, *much = spot->much;
#ifdef __ARM_NEON
  uint16x8_t of = vmull_u8(vld1_u8(above), vld1_dup_u8(much));
  of = vmlal_u8(of, vld1_u8(above + 1), vld1_dup_u8(much + 2)), of = vmlal_u8(of, vld1_u8(below), vld1_dup_u8(much + 4));
  return (w8u)vmlal_u8(of, vld1_u8(below + 1), vld1_dup_u8(much + 6));
#else
  w8u of;
  for (int k = 0; k < 8; k++) of[k] = (uint16_t)(above[k] * much[0] + above[k + 1] * much[2] + below[k] * much[4] + below[k + 1] * much[6]);
  return of;
#endif
}

// Whether there is anything to see in a run of points.
INLINE int some(const struct spot *restrict spot, int i, int twice) {
  uint32_t above, below;
  if (twice) {
    memcpy(&above, spot->some[0] + i / 16, 4), memcpy(&below, spot->some[1] + i / 16, 4);
    return ((above | below) >> spot->past & 0x3ff) != 0;
  }
  memcpy(&above, spot->some[0] + i / 8, 4), memcpy(&below, spot->some[1] + i / 8, 4);
  return ((above | below) >> spot->past & 0x1ffff) != 0;
}

// A row of numbers for every other point, spread to sixteen points from one on: a
// point between two of them has the mean of both.
INLINE struct pairs w8_spread(const int16_t *of) {
#ifdef __ARM_NEON
  const int16x8_t here = vld1q_s16(of);
  const int16x8x2_t both = vzipq_s16(here, vhaddq_s16(here, vld1q_s16(of + 1)));
  return (struct pairs){(w8i)both.val[0], (w8i)both.val[1]};
#else
  struct pairs both;
  for (int i = 0; i < 16; i++) {
    const int16_t v = (int16_t)(i % 2 ? (of[i / 2] + of[i / 2 + 1]) >> 1 : of[i / 2]);
    if (i < 8) both.a[i] = v; else both.b[i - 8] = v;
  }
  return both;
#endif
}

// The bound of eight points' light (as w8_put has it), for what is worked out for
// every other point.
INLINE void w8_bounded(const struct bound *restrict bound, w8i col[3]) {
  const w8i full = w8(FULL), l = w8_by(col[0], 0.2126f) + w8_by(col[1], 0.7152f) + w8_by(col[2], 0.0722f), far = bound->day ? full - l : l;
  if (!w8_some(far > w8(bound->knee))) return;
  const w8i k = w8_from(bound->held, (w8i)((w8u)w8_greatest(far, w8(0)) >> 3));
  for (int n = 0; n < 3; n++) col[n] = bound->day ? full - w8_times(full - col[n], k) : w8_times(col[n], k);
}

// Eight points' light of one color as the bytes it is shown by; and sixteen points
// from those of every other one and of the one after them, for each color so many
// bytes on. What is between two of them is the mean of both.
INLINE void w8_shown(const uint8_t *restrict shown, w8i of, uint8_t *restrict to) {
  uint32_t at[4];
  w8_apart(w8_least(w8_greatest(of, w8(0)), w8(FULL)), at);
  for (int i = 0; i < 4; i++) to[2 * i] = shown[at[i] & 0xffff], to[2 * i + 1] = shown[at[i] >> 16];
}
INLINE void w8_show_spread(const uint8_t *restrict of, int on, uint8_t *restrict rgba) {
#ifdef __ARM_NEON
  uint8x16x4_t all;
  for (int n = 0; n < 3; n++, of += on) {
    const uint8x8_t here = vld1_u8(of);
    const uint8x8x2_t both = vzip_u8(here, vrhadd_u8(here, vld1_u8(of + 1)));
    all.val[n] = vcombine_u8(both.val[0], both.val[1]);
  }
  all.val[3] = vdupq_n_u8(255);
  vst4q_u8(rgba, all);
#else
  for (int n = 0; n < 3; n++, of += on) for (int i = 0; i < 16; i++) rgba[4 * i + n] = (uint8_t)(i % 2 ? (of[i / 2] + of[i / 2 + 1] + 1) >> 1 : of[i / 2]);
  for (int i = 0; i < 16; i++) rgba[4 * i + 3] = 255;
#endif
}

#endif
