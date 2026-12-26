// SPDX-License-Identifier: AGPL-3.0-only

// Figures that come round the middle of the wheel many times over
// (../src/wheel.rs): each is kept as a small picture of one time round, a
// line of it for each way out from the middle, and read here at eight points
// of a row at a time, wherever it has turned to.

#ifndef SONORA_WHEEL_H
#define SONORA_WHEEL_H

#include "whole.h"

// Which way a point is from the wheel's middle, once round being all of 32
// bits, and how far, in 4096ths. There is one for every eighth point, and as
// neither goes quite evenly from the one to the next, how much further on
// than halfway the point in the middle is (of the way, in 16ths of that).
struct place { uint32_t way; int32_t far; int16_t way_bend, far_bend; };

// How its picture lies: `across` places to a line, from the outside in, and
// `lines` lines. One time round is `once` of these, after `margin` others, so
// that a row can go past either end.
struct ring { int32_t across, lines; uint32_t many; int32_t once, margin, from, by; };

// Where eight points are in it: which line, and how far in, in 128ths.
struct points { w8u line, in; };

static const int16_t eighths[8] = {0, 4096, 8192, 12288, 16384, 20480, 24576, 28672};
static const int16_t bent[8] = {0, 14336, 24576, 30720, 32767, 30720, 24576, 14336};
INLINE w8i wheel_steps(int from, int to) { return w8(from) + w8_times_by(w8_load(eighths), (int16_t)(to - from)); }

INLINE int s_within(int v, int least, int most) { return v < least ? least : v > most ? most : v; }

// `at` has where the first of them is, and the one after the last. Whatever
// they are, the points are in the picture.
INLINE struct points wheel_points(const struct ring *restrict ring, const struct place *restrict at, uint32_t turn) {
  const uint32_t once = (uint32_t)ring->once * 128;
  const int most = ring->lines * 128 - 256, deep = ring->across * 128 - 129;
  const int from = ring->margin * 128 + (int)((uint64_t)((at[0].way + turn) * ring->many) * once >> 32);
  const int to = from + (int)((int64_t)(int32_t)((at[1].way - at[0].way) * ring->many) * once >> 32);
  const int bend = (int)((int64_t)(at[0].way_bend * 16 * (int)ring->many) * once >> 32);
  const int in = (ring->from - at[0].far) * ring->by >> 14, end = (ring->from - at[1].far) * ring->by >> 14, bow = -at[0].far_bend * ring->by >> 14;
  const w8i curve = w8_load(bent);
  struct points points;
  points.line = (w8u)(wheel_steps(s_within(from, 128, most), s_within(to, 128, most)) + w8_times_by(curve, (int16_t)bend));
  if (in < 0 || end < 0 || in > deep || end > deep) {
    points.in = (w8u)w8_least(w8_greatest(wheel_steps(s_within(in >> 1, -16000, 32767), s_within(end >> 1, -16000, 32767)), w8(0)), w8(deep >> 1)) << 1;
  } else points.in = (w8u)(wheel_steps(in, end) + w8_times_by(curve, (int16_t)bow));
  return points;
}

// Which place each of them is just past, counted from the first.
INLINE w8l wheel_places(const struct ring *restrict ring, struct points at) {
  return w8_and_wide(w8_product(at.line >> 7, (w8u)w8(ring->across)), at.in >> 7);
}

// The four numbers there of a picture that has as many bytes to a place, each
// between the four places about it: a byte that is 255 comes out as 16320.
INLINE w8f wheel_at(const struct ring *restrict ring, const uint8_t *restrict all, struct points at) {
  const w8b down = w8_low(at.line >> 1 & 63), up = 64 - down;
  const w8i in = (w8i)((at.in & 127) << 8);
  const int pitch = 4 * ring->across;
  const w8l on = wheel_places(ring, at);
  const char *p[8];
  w8_places(all, (w8l){on.a << 2, on.b << 2}, p);
#ifdef __ARM_NEON
#define ONE(k, half) ({ \
    const uint8x8_t a_ = vld1_u8((const uint8_t *)p[k]), b_ = vld1_u8((const uint8_t *)p[k] + pitch); \
    const int16x8_t two_ = (int16x8_t)vmlal_u8(vmull_u8(a_, vdup_lane_u8((uint8x8_t)up, k)), b_, vdup_lane_u8((uint8x8_t)down, k)); \
    const int16x4_t first_ = vget_low_s16(two_); \
    vadd_s16(first_, vqrdmulh_lane_s16(vsub_s16(vget_high_s16(two_), first_), vget_##half##_s16((int16x8_t)in), (k) & 3)); })
  const int16x4_t v0 = ONE(0, low), v1 = ONE(1, low), v2 = ONE(2, low), v3 = ONE(3, low), v4 = ONE(4, high), v5 = ONE(5, high), v6 = ONE(6, high), v7 = ONE(7, high);
#undef ONE
  const int16x8x2_t a = vtrnq_s16(vcombine_s16(v0, v4), vcombine_s16(v1, v5)), b = vtrnq_s16(vcombine_s16(v2, v6), vcombine_s16(v3, v7));
  const int32x4x2_t x = vtrnq_s32((int32x4_t)a.val[0], (int32x4_t)b.val[0]), y = vtrnq_s32((int32x4_t)a.val[1], (int32x4_t)b.val[1]);
  return (w8f){(w8i)x.val[0], (w8i)y.val[0], (w8i)x.val[1], (w8i)y.val[1]};
#else
  w8f out = {{0}};
  for (int k = 0; k < 8; k++) {
    int v[4];
    for (int n = 0; n < 4; n++) {
      const uint8_t *q = (const uint8_t *)p[k] + n;
      const int first = q[0] * up[k] + q[pitch] * down[k], next = q[4] * up[k] + q[pitch + 4] * down[k];
      v[n] = first + ((2 * (next - first) * in[k] + 32768) >> 16);
    }
    out.x[k] = v[0], out.y[k] = v[1], out.z[k] = v[2], out.none[k] = v[3];
  }
  return out;
#endif
}

// The same of a picture that has two bytes to a place, given which place each
// point is just past; one that is 255 comes out as twice as much here.
INLINE struct pairs wheel_two_at(const struct ring *restrict ring, const uint8_t *restrict all, struct points at, const uint32_t on[8]) {
  const w8b down = w8_low(at.line & 127), up = 128 - down;
  const w8i in = (w8i)((at.in & 127) << 8);
  const int pitch = 2 * ring->across;
#ifdef __ARM_NEON
#define FOUR(k, by) ({ \
    uint32x4_t of_ = vdupq_n_u32(0); \
    of_ = vld1q_lane_u32((const uint32_t *)(all + 2 * on[k] + (by)), of_, 0), of_ = vld1q_lane_u32((const uint32_t *)(all + 2 * on[(k) + 1] + (by)), of_, 1); \
    of_ = vld1q_lane_u32((const uint32_t *)(all + 2 * on[(k) + 2] + (by)), of_, 2), of_ = vld1q_lane_u32((const uint32_t *)(all + 2 * on[(k) + 3] + (by)), of_, 3); \
    (uint8x16_t)of_; })
  // Of the line above, and of the one below: the first number of each, here
  // and at the next place in, and then the second.
  const uint8x16x2_t upper = vuzpq_u8(FOUR(0, 0), FOUR(4, 0)), lower = vuzpq_u8(FOUR(0, pitch), FOUR(4, pitch));
#undef FOUR
#define BETWEEN(a, b) ({ \
    const w8i here_ = (w8i)vmlal_u8(vmull_u8((a).val[0], (uint8x8_t)up), (b).val[0], (uint8x8_t)down), next_ = (w8i)vmlal_u8(vmull_u8((a).val[1], (uint8x8_t)up), (b).val[1], (uint8x8_t)down); \
    here_ + w8_times(next_ - here_, in); })
#define SIDES(q) vuzp_u8(vget_low_u8(q), vget_high_u8(q))
  const uint8x8x2_t a = SIDES(upper.val[0]), b = SIDES(lower.val[0]), c = SIDES(upper.val[1]), d = SIDES(lower.val[1]);
#undef SIDES
  return (struct pairs){BETWEEN(a, b), BETWEEN(c, d)};
#else
  struct pairs out;
#define BETWEEN(q, by) ({ const int here_ = (q)[0] * up[k] + (q)[pitch] * down[k], next_ = (q)[by] * up[k] + (q)[pitch + (by)] * down[k]; here_ + ((2 * (next_ - here_) * in[k] + 32768) >> 16); })
  for (int k = 0; k < 8; k++) out.a[k] = BETWEEN(all + 2 * on[k], 2), out.b[k] = BETWEEN(all + 2 * on[k] + 1, 2);
  return out;
#endif
}
#undef BETWEEN

// And of one that has a single number of sixteen bits.
INLINE w8i wheel_one_at(const struct ring *restrict ring, const int16_t *restrict all, struct points at, const uint32_t on[8]) {
  const w8i down = (w8i)((at.line & 127) << 8), in = (w8i)((at.in & 127) << 8);
#ifdef __ARM_NEON
#define FOUR(k, by) ({ \
    uint32x4_t of_ = vdupq_n_u32(0); \
    of_ = vld1q_lane_u32((const uint32_t *)(all + on[k] + (by)), of_, 0), of_ = vld1q_lane_u32((const uint32_t *)(all + on[(k) + 1] + (by)), of_, 1); \
    of_ = vld1q_lane_u32((const uint32_t *)(all + on[(k) + 2] + (by)), of_, 2), of_ = vld1q_lane_u32((const uint32_t *)(all + on[(k) + 3] + (by)), of_, 3); \
    (w8i)of_; })
  const struct pairs upper = w8_sides(FOUR(0, 0), FOUR(4, 0)), lower = w8_sides(FOUR(0, ring->across), FOUR(4, ring->across));
#undef FOUR
#else
  struct pairs upper, lower;
  for (int k = 0; k < 8; k++) {
    const int16_t *q = all + on[k];
    upper.a[k] = q[0], upper.b[k] = q[1], lower.a[k] = q[ring->across], lower.b[k] = q[ring->across + 1];
  }
#endif
  const w8i here = w8_mix(upper.a, lower.a, down), next = w8_mix(upper.b, lower.b, down);
  return w8_mix(here, next, in);
}

// From a part of the way to all of it, eased: `x` counted from where it
// begins, `wide` how long the way is, and `gain` 32767 over that.
INLINE w8i w8_risen(w8i x, int16_t wide, int16_t gain) { return w8_ease(w8_least(w8_greatest(x, w8(0)), w8(wide)) * gain); }

#endif
