// SPDX-License-Identifier: AGPL-3.0-only

// More for eight points at once (eights.h), for pictures whose rows are gone
// along with one thing after another.

#ifndef SONORA_MORE_H
#define SONORA_MORE_H

#include "eights.h"

// (In loops as long as these have, constants written out are quicker than
// read.)
#undef W8
#define W8(x) w8(x)

#ifdef __ARM_NEON
// How large each is, whichever side of nothing it is on; and each so many
// times doubled, no further than sixteen bits go.
INLINE w8i w8_size(w8i x) { return (w8i)vqabsq_s16(Q16(x)); }
#define w8_shifted(x, by) ((w8i)vqshlq_n_s16(Q16(x), by))
// Each times itself, which is never less than nothing.
INLINE w8i w8_squared(w8i x) { return w8_times(x, x); }
// One number four times, and another four times.
INLINE w8i w8_halves(int a, int b) { return (w8i)vcombine_s16(vdup_n_s16((int16_t)a), vdup_n_s16((int16_t)b)); }
// Four from one place, and four from another.
INLINE w8i w8_fours(const int16_t *a, const int16_t *b) { return (w8i)vcombine_s16(vld1_s16(a), vld1_s16(b)); }
// Eight and the one after them, with what lies halfway between each two.
INLINE struct pairs w8_finer(w8i a, w8i next) {
  const int16x8x2_t both = vzipq_s16(Q16(a), vhaddq_s16(Q16(a), vextq_s16(Q16(a), Q16(next), 1)));
  return (struct pairs){(w8i)both.val[0], (w8i)both.val[1]};
}
#else
INLINE w8i w8_size(w8i x) { return w8_greatest(x, w8_less(w8(0), x)); }
INLINE w8i w8_squared(w8i x) { return w8_times(x, w8_greatest(x, w8(-32767))); }
#define w8_shifted(x, by) ({ const w8i x_ = (x); EIGHT(s_bounded(x_[i] * (1 << (by)))); })
INLINE w8i w8_halves(int a, int b) { return EIGHT((int16_t)(i < 4 ? a : b)); }
INLINE w8i w8_fours(const int16_t *a, const int16_t *b) { return EIGHT(i < 4 ? a[i] : b[i - 4]); }
INLINE struct pairs w8_finer(w8i a, w8i next) {
  struct pairs both;
  for (int i = 0; i < 16; i++) {
    const int16_t v = (int16_t)(i % 2 == 0 ? a[i / 2] : (a[i / 2] + (i == 15 ? next[0] : a[i / 2 + 1])) >> 1);
    if (i < 8) both.a[i] = v; else both.b[i - 8] = v;
  }
  return both;
}
#endif

// How far eight points are from the first of them, of the way to the next
// eight; and the same of each four.
static const w8i ramp __attribute__((unused)) = {0, 4096, 8192, 12288, 16384, 20480, 24576, 28672}, ramps __attribute__((unused)) = {0, 8192, 16384, 24576, 0, 8192, 16384, 24576};
// Eight points between one number and the next, or (of three) between those at
// every fourth.
INLINE w8i w8_ramp(int from, int to) { return w8(from) + w8_times_by(ramp, (int16_t)(to - from)); }
INLINE w8i w8_ramps(int a, int b, int c) { return w8_halves(a, b) + w8_times(w8_halves(b - a, c - b), ramps); }

#endif
