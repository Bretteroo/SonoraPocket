// SPDX-License-Identifier: AGPL-3.0-only

#include "spread.h"

// Pixels of a row between two of a grid, `part` of the way from the one to
// the other: `apart` pixels from one of its points to the next, of which the
// first is before the first pixel. The first pixel asked for is that of the
// `from`th point after it. Reds come first, then `wide` further on greens,
// and then blues.
void sonora_spread(const int16_t *restrict above, const int16_t *restrict below, int wide, int part, int apart, int from, int pixels, uint8_t *restrict rgba) {
  int16_t line[3 * wide];
  if (part) {
    // (Only as many places as the pixels take. There are whole eights.)
    const int first = from & ~7, last = (from + (pixels + 8 * apart - 1) / (8 * apart) * 8 + 9) & ~7, many = (last < wide ? last : wide) - first;
    for (int of = 0; of < 3; of++) between(above + of * wide + first, below + of * wide + first, part, many, line + of * wide + first);
    above = line;
  }
#define RUN(apart) \
  for (const int16_t *v = above + 1 + from; pixels > 0; v += 8, pixels -= 8 * apart, rgba += 32 * apart) { \
    w8i r[apart], g[apart], b[apart]; \
    uint8_t rest[32 * apart], *const to = pixels < 8 * apart ? rest : rgba; \
    SPREAD(v, apart, r), SPREAD(v + wide, apart, g), SPREAD(v + 2 * wide, apart, b); \
    for (int i = 0; i < apart; i++) EIGHT_PIXELS(r[i], g[i], b[i], 7, to + 32 * i); \
    if (to == rest) memcpy(rgba, rest, 4 * (size_t)pixels); \
  }
  if (apart == 4) RUN(4) else if (apart == 2) RUN(2) else RUN(8)
#undef RUN
}

// The light at the places of a row as it is shown there: all reds, then `wide`
// further on greens, and then blues. There are whole eights of them, and
// `part` is what a light of one is of the most there can be.
void sonora_spread_shown(const struct looks *restrict looks, const float *restrict light, float part, int wide, int16_t *restrict out) {
  for (int i = 0; i < wide; i += 8, light += 24) {
    w8i c[3];
#ifdef __ARM_NEON
    const float32x4x3_t a = vld3q_f32(light), b = vld3q_f32(light + 12);
#define PART(of) c[of] = w8_fixed(vmulq_n_f32(a.val[of], part), vmulq_n_f32(b.val[of], part), 15)
#else
#define FOUR(n) (w4f){light[n], light[n + 3], light[n + 6], light[n + 9]}
#define PART(of) c[of] = w8_fixed(FOUR(of) * part, FOUR(of + 12) * part, 15)
#endif
    PART(0), PART(1), PART(2);
#undef PART
    const w8v3 all = all_shown(looks, (w8v3){c[0], c[1], c[2]});
    w8_keep(out + i, all.x), w8_keep(out + wide + i, all.y), w8_keep(out + 2 * wide + i, all.z);
  }
}
