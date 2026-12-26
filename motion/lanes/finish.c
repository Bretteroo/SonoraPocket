// SPDX-License-Identifier: AGPL-3.0-only

// The last thing done to the pictures carried over by hand, which are Rust:
// a row's light, worked out a point at a time, is finished here four at a
// time, as it is for the others.

#include "eights.h"

// Three numbers for each of four points, one after another.
INLINE w4v3 w4_threes(const float *v) {
#ifdef __ARM_NEON
  const float32x4x3_t all = vld3q_f32(v);
  return (w4v3){(w4f)all.val[0], (w4f)all.val[1], (w4f)all.val[2]};
#else
  return (w4v3){{v[0], v[3], v[6], v[9]}, {v[1], v[4], v[7], v[10]}, {v[2], v[5], v[8], v[11]}};
#endif
}

void sonora_finish(const struct stage *restrict stage, const float *restrict col, const float *restrict spark, float x, float y, float step, int n, uint8_t *restrict rgba) {
  for (int i = 0; i < n; i += 4) {
    const w4f across = x + step * (w4f){i, i + 1, i + 2, i + 3};
    float last[2][12] = {{0}};
    const float *c = col + 3 * i, *s = spark + 3 * i;
    if (RARE(n - i < 4)) {
      memcpy(last[0], c, sizeof(float) * 3 * (n - i)), memcpy(last[1], s, sizeof(float) * 3 * (n - i));
      c = last[0], s = last[1];
    }
    w4_finish(stage, w4_threes(c), w4_threes(s), across, y, rgba + 4 * i, n - i);
  }
}

// The same in whole numbers, for a style without rings of sound: it takes a
// third of the time, and comes to the same within a step of 255.
INLINE void w8_threes(const float *restrict v, w8i of[3]) {
#ifdef __ARM_NEON
  const float32x4x3_t one = vld3q_f32(v), two = vld3q_f32(v + 12);
  for (int c = 0; c < 3; c++) of[c] = w8_light(one.val[c], two.val[c]);
#else
  for (int c = 0; c < 3; c++) of[c] = EIGHT(s_bounded((int)s_max(s_min(v[3 * i + c] * 16384.0f, 4e4f), -4e4f)));
#endif
}

void sonora_finish_quick(const struct stage *restrict stage, const struct bound *restrict bound, const float *restrict col, const float *restrict spark, int n, uint8_t *restrict rgba) {
  for (int i = 0; i < n; i += 8) {
    float last[2][24] = {{0}};
    uint8_t shown[32];
    const float *c = col + 3 * i, *s = spark + 3 * i;
    const int few = n - i < 8;
    if (RARE(few)) {
      memcpy(last[0], c, sizeof(float) * 3 * (n - i)), memcpy(last[1], s, sizeof(float) * 3 * (n - i)), memcpy(shown, rgba + 4 * i, 4 * (n - i));
      c = last[0], s = last[1];
    }
    w8i of[3], light[3];
    w8_threes(c, of), w8_threes(s, light);
    w8_put(stage->shown, bound, of, light, few ? shown : rgba + 4 * i);
    if (RARE(few)) memcpy(rgba + 4 * i, shown, 4 * (n - i));
  }
}
