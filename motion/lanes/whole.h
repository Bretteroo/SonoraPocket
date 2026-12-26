// SPDX-License-Identifier: AGPL-3.0-only

// A row's light in whole numbers, eight points at a time (eights.h): how it
// is read and written, and how it is finished. The pictures that keep it so
// share this (../src/whole.rs, ../src/fours.rs, ../src/threads.rs).

#ifndef SONORA_WHOLE_H
#define SONORA_WHOLE_H

#include "eights.h"

typedef struct { w8i x, y, z; } w8v3;

// The three numbers of each of eight points.
INLINE w8v3 w8_threes_of(const int16_t *v) {
#ifdef __ARM_NEON
  const int16x8x3_t all = vld3q_s16(v);
  return (w8v3){(w8i)all.val[0], (w8i)all.val[1], (w8i)all.val[2]};
#else
  return (w8v3){EIGHT(v[3 * i]), EIGHT(v[3 * i + 1]), EIGHT(v[3 * i + 2])};
#endif
}
INLINE void w8_keep_threes(int16_t *v, w8v3 all) {
#ifdef __ARM_NEON
  const int16x8x3_t of = {{(int16x8_t)all.x, (int16x8_t)all.y, (int16x8_t)all.z}};
  vst3q_s16(v, of);
#else
  for (int i = 0; i < 8; i++) v[3 * i] = all.x[i], v[3 * i + 1] = all.y[i], v[3 * i + 2] = all.z[i];
#endif
}
INLINE w8v3 w8_mix3(w8v3 a, w8v3 b, w8i k) { return (w8v3){w8_mix(a.x, b.x, k), w8_mix(a.y, b.y, k), w8_mix(a.z, b.z, k)}; }

// Four times as much, as far as sixteen bits go, and how far from nothing.
#ifdef __ARM_NEON
INLINE w8i w8_four(w8i v) { return (w8i)vqshlq_n_s16((int16x8_t)v, 2); }
INLINE w8i w8_far(w8i v) { return (w8i)vqabsq_s16((int16x8_t)v); }
#else
INLINE w8i w8_four(w8i v) { return EIGHT(s_bounded(4 * v[i])); }
INLINE w8i w8_far(w8i v) { return EIGHT(s_bounded(v[i] < 0 ? -v[i] : v[i])); }
#endif

// The mean of two.
#ifdef __ARM_NEON
INLINE w8i w8_middle(w8i a, w8i b) { return (w8i)vrhaddq_s16((int16x8_t)a, (int16x8_t)b); }
#else
INLINE w8i w8_middle(w8i a, w8i b) { return EIGHT((int16_t)((a[i] + b[i] + 1) >> 1)); }
#endif

// Eight times as much, or 2 to the power of `by`, as far as sixteen bits go.
#ifdef __ARM_NEON
INLINE w8i w8_eight(w8i v) { return (w8i)vqshlq_n_s16((int16x8_t)v, 3); }
INLINE w8i w8_up(w8i v, int by) { return (w8i)vqshlq_s16((int16x8_t)v, vdupq_n_s16((int16_t)by)); }
#else
INLINE w8i w8_eight(w8i v) { return EIGHT(s_bounded(8 * v[i])); }
INLINE w8i w8_up(w8i v, int by) { return EIGHT(s_bounded(v[i] * (1 << by))); }
#endif

// The sine of eight angles, 65536 being once round, as parts of one: to
// within a 5000th.
INLINE w8i w8_sine(w8i x) {
  const w8i far = w8_far(x), near = w8_least(far, 32767 - far), up = w8_more(near, near), up2 = w8_times(up, up);
  const w8i v = w8_more(up, w8_times(up, 18688 - w8_times(up2, 21041 - w8_times(up2, W8(2355))))), below = x >> 15;
  return (v ^ below) - below;
}

// Four numbers a point, of which the last is nothing.
typedef int16_t w4h __attribute__((vector_size(8)));
#ifdef __ARM_NEON
INLINE w4h h4_times_by(w4h a, int16_t b) { return (w4h)vqrdmulh_n_s16((int16x4_t)a, b); }
INLINE w4h h4_times(w4h a, w4h b) { return (w4h)vqrdmulh_s16((int16x4_t)a, (int16x4_t)b); }
INLINE w4h h4_more(w4h a, w4h b) { return (w4h)vqadd_s16((int16x4_t)a, (int16x4_t)b); }
INLINE w4h h4_middle(w4h a, w4h b) { return (w4h)vrhadd_s16((int16x4_t)a, (int16x4_t)b); }
INLINE w4h h4_fourth(w4h a) { return (w4h)vrshr_n_s16((int16x4_t)a, 2); }
#define h4_times_one(a, b, lane) ((w4h)vqrdmulh_lane_s16((int16x4_t)(a), (int16x4_t)(b), lane))
#else
INLINE w4h h4_times_by(w4h a, int16_t b) { w4h out; for (int i = 0; i < 4; i++) out[i] = s_bounded((2 * a[i] * b + 32768) >> 16); return out; }
INLINE w4h h4_times(w4h a, w4h b) { w4h out; for (int i = 0; i < 4; i++) out[i] = s_bounded((2 * a[i] * b[i] + 32768) >> 16); return out; }
INLINE w4h h4_more(w4h a, w4h b) { w4h out; for (int i = 0; i < 4; i++) out[i] = s_bounded(a[i] + b[i]); return out; }
INLINE w4h h4_middle(w4h a, w4h b) { w4h out; for (int i = 0; i < 4; i++) out[i] = (int16_t)((a[i] + b[i] + 1) >> 1); return out; }
INLINE w4h h4_fourth(w4h a) { w4h out; for (int i = 0; i < 4; i++) out[i] = (int16_t)((a[i] + 2) >> 2); return out; }
#define h4_times_one(a, b, lane) h4_times_by(a, (b)[lane])
#endif
INLINE w4h h4_load(const int16_t *v) { w4h x; memcpy(&x, v, 8); return x; }
INLINE w4h h4_all(const int16_t *v) {
#ifdef __ARM_NEON
  return (w4h)vld1_dup_s16(v);
#else
  return (w4h){*v, *v, *v, *v};
#endif
}
// Eight points times one of four numbers, and that number at all eight.
#ifdef __ARM_NEON
#define w8_times_lane(v, k, lane) ((w8i)vqrdmulhq_lane_s16((int16x8_t)(v), (int16x4_t)(k), lane))
#define w8_all_of(k, lane) ((w8i)vdupq_lane_s16((int16x4_t)(k), lane))
#else
#define w8_times_lane(v, k, lane) w8_times_by(v, (k)[lane])
#define w8_all_of(k, lane) w8((k)[lane])
#endif
typedef struct { w8i x, y, z, none; } w8f;
INLINE w8f w8_fours_all(const w4h *v) {
#ifdef __ARM_NEON
  const int16x8x4_t all = vld4q_s16((const int16_t *)v);
  return (w8f){(w8i)all.val[0], (w8i)all.val[1], (w8i)all.val[2], (w8i)all.val[3]};
#else
  return (w8f){EIGHT(v[i][0]), EIGHT(v[i][1]), EIGHT(v[i][2]), EIGHT(v[i][3])};
#endif
}
INLINE void w8_keep_fours(w4h *v, w8f all) {
#ifdef __ARM_NEON
  const int16x8x4_t of = {{(int16x8_t)all.x, (int16x8_t)all.y, (int16x8_t)all.z, (int16x8_t)all.none}};
  vst4q_s16((int16_t *)v, of);
#else
  for (int i = 0; i < 8; i++) v[i] = (w4h){all.x[i], all.y[i], all.z[i], all.none[i]};
#endif
}
INLINE w8v3 w8_fours_of(const w4h *v) {
#ifdef __ARM_NEON
  const int16x8x4_t all = vld4q_s16((const int16_t *)v);
  return (w8v3){(w8i)all.val[0], (w8i)all.val[1], (w8i)all.val[2]};
#else
  return (w8v3){EIGHT(v[i][0]), EIGHT(v[i][1]), EIGHT(v[i][2])};
#endif
}


// The last thing done to a row, as w8_finish does it, and first what is given
// for each point is added of its own light (`grain`: 32768 for all of it).
// `spark` is what the bound leaves alone, and `loose` how much of its hold it
// lets go of. All three may be missing.
INLINE void show(const uint8_t *restrict shown, const int16_t *restrict held, int knee, int day, w8v3 c, const w8v3 *spark, const w8i *loose, const int16_t *restrict grain, uint8_t *restrict to) {
  const w8i none = w8(0), full = w8(FULL);
  if (grain) {
    const w8i k = w8_load(grain);
    c.x += w8_times(c.x, k), c.y += w8_times(c.y, k), c.z += w8_times(c.z, k);
  }
  if (day) c.x = full - c.x, c.y = full - c.y, c.z = full - c.z;
  const w8i l = w8_greatest(w8_times_by(c.x, P15(0.2126f)) + w8_times_by(c.y, P15(0.7152f)) + w8_times_by(c.z, P15(0.0722f)), none);
  if (w8_some(l > w8(knee))) {
    uint32_t at[4];
    w8_apart((w8i)((w8u)l >> 3), at);
    const w4i kept = {(int)(uint16_t)held[at[0] & 0xffff] | held[at[0] >> 16] << 16, (int)(uint16_t)held[at[1] & 0xffff] | held[at[1] >> 16] << 16, (int)(uint16_t)held[at[2] & 0xffff] | held[at[2] >> 16] << 16, (int)(uint16_t)held[at[3] & 0xffff] | held[at[3] >> 16] << 16};
    w8i k = (w8i)kept;
    if (loose) k += w8_times(32767 - k, *loose);
    c.x = w8_times(c.x, k), c.y = w8_times(c.y, k), c.z = w8_times(c.z, k);
  }
  if (day) c.x = full - c.x, c.y = full - c.y, c.z = full - c.z;
  if (spark) c.x = w8_more(c.x, spark->x), c.y = w8_more(c.y, spark->y), c.z = w8_more(c.z, spark->z);
  // Within nothing and full light, and so within the table: four times as
  // large, and no larger than sixteen bits hold.
#ifdef __ARM_NEON
#define WITHIN(v) (w8i)vqshluq_n_s16((int16x8_t)(v), 2)
#else
#define WITHIN(v) (w8i)({ w8u out_; for (int i = 0; i < 8; i++) out_[i] = (v)[i] < 0 ? 0 : (v)[i] >= FULL ? 65535 : (v)[i] * 4; out_; })
#endif
#define PUT(v, at, down) { \
    uint32_t two[4]; \
    w8_apart(WITHIN(v), two); \
    to[at] = shown[(uint16_t)two[0] >> down], to[at + 4] = shown[two[0] >> (16 + down)], to[at + 8] = shown[(uint16_t)two[1] >> down], to[at + 12] = shown[two[1] >> (16 + down)]; \
    to[at + 16] = shown[(uint16_t)two[2] >> down], to[at + 20] = shown[two[2] >> (16 + down)], to[at + 24] = shown[(uint16_t)two[3] >> down], to[at + 28] = shown[two[3] >> (16 + down)]; \
  }
  // (For a light style the table is an eighth as long: whole.rs.)
  if (day) {
    PUT(c.x, 0, 5) PUT(c.y, 1, 5) PUT(c.z, 2, 5)
  } else {
    PUT(c.x, 0, 2) PUT(c.y, 1, 2) PUT(c.z, 2, 2)
  }
#undef PUT
#undef WITHIN
}

#endif
