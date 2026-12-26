// SPDX-License-Identifier: AGPL-3.0-only

// The rows of mobile (../src/pictures/mobile.rs says how they are laid out).

#include "whole.h"

// Something laid over some of the rows.
struct stroke {
  // Which rows, and which of the spans is that of the first of them; and
  // within which eights of pixels it has to stay.
  int32_t first, many, span, least, most;
  // What it is; for a ring, which side of its middle (none: both); where its
  // colors begin, one for every column (three eights of numbers to each eight
  // of those), told by the first pixel of the row, unless it has but one; and
  // how much of it there is.
  int32_t kind, side, paint, much;
  int16_t color[4];
  // How far past its middle the first pixel is in the first row, how much
  // farther in each row after that, and for each pixel; and how far down that
  // row is, and each after it. The middle may be a line so `tall`, up from
  // there.
  float x, lean, on, y, down, tall;
  // Round: how far out it goes, how far in, and whether only its upper half
  // is there. An arm: where it ends from where it begins, and one over the
  // square of how long it is. A diamond: how wide it is to its height.
  float a, b, c;
  // How far it reaches, and one over the distance in which it goes from
  // nothing to all of it there.
  float reach, over;
};
enum { ROUND, ARM, DIAMOND };
// How far from its middle a diamond's corners are.
#define CORNER 36.8f

INLINE w4i below(w4f x) { const w4i i = w4_whole(x); return i + w4_less(x, w4_number(i)); }
INLINE w4i above(w4f x) { return -below(-x); }
INLINE w4i lesser(w4i a, w4i b) { return w4_pick_yes(a < b, a, b); }
INLINE w4i greater(w4i a, w4i b) { return w4_pick_yes(a < b, b, a); }
INLINE void keep(int16_t *restrict to, w4i a, w4i b, w4i c, w4i d) {
#ifdef __ARM_NEON
#define HALF(v) vmovn_s32((int32x4_t)(v))
  vst4_s16(to, (int16x4x4_t){{HALF(a), HALF(b), HALF(c), HALF(d)}});
#undef HALF
#else
  for (int i = 0; i < 4; i++) to[4 * i] = (int16_t)a[i], to[4 * i + 1] = (int16_t)b[i], to[4 * i + 2] = (int16_t)c[i], to[4 * i + 3] = (int16_t)d[i];
#endif
}

// How far off a row is from a middle that is so tall.
INLINE w4f off(w4f y, float tall) { return w4_max(w4_max(y, -y - tall), w4(0.0f)); }
// How far to either side a circle goes in a row so far off, that squared.
INLINE w4f half_of(float r, w4f squared) { return r > 0.0f ? w4_sqrt(w4_max(r * r - squared, w4(0.0f))) : w4(0.0f); }

// For every stroke, in each of its rows: over which eights of pixels it is
// laid, and in which of those there is all of it.
void sonora_mobile_spans(const struct stroke *restrict strokes, int many, int16_t (*restrict spans)[4]) {
  const w4f four = {0.0f, 1.0f, 2.0f, 3.0f};
  for (const struct stroke *s = strokes; s < strokes + many; s++) {
    const float over = 1.0f / s->on, full = s->reach - 1.0f / s->over;
    const w4i least = {s->least, s->least, s->least, s->least}, end = {s->most, s->most, s->most, s->most};
    for (int n = 0; n < s->many; n += 4) {
      const w4f row = (float)n + four, y = s->y + row * s->down, middle = (s->x + row * s->lean) * -over;
      // From where to where it goes, and where all of it is there; and up to
      // where there is another side to it.
      w4f from, to, solid = w4(1.0f), past = w4(0.0f);
      w4i begun = least;
      if (s->kind == ROUND) {
        const w4f d = off(y, s->tall), dd = d * d;
        const w4f most = half_of(s->a + s->reach, dd) * over, all = half_of(s->a + full, dd) * over;
        if (s->side) {
          const w4f hole = half_of(s->b - s->reach, dd) * over, clear = half_of(s->b - full, dd) * over;
          if (s->side < 0) from = middle - most, to = middle - hole, solid = middle - all, past = middle - clear;
          else from = middle + hole, to = middle + most, solid = middle + clear, past = middle + all, begun = greater((below(middle - hole) >> 3) + 1, least);
        } else {
          from = middle - most, to = middle + most, solid = middle - all, past = middle + all;
        }
        if (s->c != 0.0f) past = w4_pick(w4_less(w4(full), y), solid - 1.0f, past);
      } else if (s->kind == ARM) {
        from = w4(s_min(s->a, 0.0f) - s->reach), to = w4(s_max(s->a, 0.0f) + s->reach);
        if (s_abs(s->b) > 0.01f) {
          const w4f at = y * (s->a / s->b);
          const float wide = s->reach * s_sqrt(s->a * s->a + s->b * s->b) / s_abs(s->b);
          from = w4_max(from, at - wide), to = w4_min(to, at + wide);
        }
        from = middle + from * over, to = middle + to * over;
      } else {
        const w4f wide = (w4_min(CORNER + s->reach / s->a - w4_abs(y), w4(CORNER)) + s->reach / s->a) * over;
        from = middle - wide, to = middle + wide;
      }
#define WITHIN(v) w4_max(w4_min(v, w4(30000.0f)), w4(-30000.0f))
      const w4i a = above(WITHIN(from)), b = below(WITHIN(to)), some = a <= b;
      keep(spans[s->span + n], greater(a >> 3, begun) & some, lesser((b >> 3) + 1, end) & some, (above(WITHIN(solid)) + 7) >> 3, (below(WITHIN(past)) + 1) >> 3);
#undef WITHIN
    }
  }
}

// How far off a stroke is at four places, the row being so far off itself.
INLINE w4f away(const struct stroke *restrict s, w4f x, float y, float squared) {
  if (s->kind == ROUND) {
    const w4f far = w4_sqrt(x * x + squared), out = w4_max(far - s->a, s->b - far);
    return s->c != 0.0f ? w4_max(out, w4(y)) : out;
  }
  if (s->kind == ARM) {
    const w4f on = w4_part((x * s->a + y * s->b) * s->c), dx = x - on * s->a, dy = y - on * s->b;
    return w4_sqrt(dx * dx + dy * dy);
  }
  const w4f p = w4_abs((x - y) * 0.70710678f) - 26.0f, q = w4_abs((x + y) * 0.70710678f) - 26.0f;
  const w4f out = w4_max(p, w4(0.0f)), over = w4_max(q, w4(0.0f));
  return (w4_sqrt(out * out + over * over) + w4_min(w4_max(p, q), w4(0.0f))) * s->a;
}

struct paper {
  // Which of its colors the paper has at each pixel of the row, two to a
  // byte: one of eight pixels in the lower halves of eight bytes, and one of
  // the next eight in the upper.
  const uint8_t *which;
  // Those colors as they are shown, reds, greens, and blues; how light each
  // is, by 8192ths from `least` on; and the paper's color.
  uint8_t shown[3][16], grain[16];
  int16_t least, color[3];
};

#ifdef __ARM_NEON
#define TWO(v) (uint8x8x2_t){{vld1_u8(v), vld1_u8((v) + 8)}}
#define FOUR_OF(which) (uint8x8x4_t){{vtbl2_u8(r, which), vtbl2_u8(g, which), vtbl2_u8(b, which), full}}
#endif
// The paper alone, from one eight up to another.
INLINE void bare(const struct paper *restrict p, int from, int to, uint8_t *restrict rgba) {
#ifdef __ARM_NEON
  const uint8x8x2_t r = TWO(p->shown[0]), g = TWO(p->shown[1]), b = TWO(p->shown[2]);
  const uint8x8_t full = vdup_n_u8(255), low = vdup_n_u8(15);
  if (from & 1) vst4_u8(rgba + 32 * from, FOUR_OF(vshr_n_u8(vld1_u8(p->which + from / 2 * 8), 4))), from++;
  for (; from + 1 < to; from += 2) {
    const uint8x8_t two = vld1_u8(p->which + from / 2 * 8);
    vst4_u8(rgba + 32 * from, FOUR_OF(vand_u8(two, low)));
    vst4_u8(rgba + 32 * from + 32, FOUR_OF(vshr_n_u8(two, 4)));
  }
  if (from < to) vst4_u8(rgba + 32 * from, FOUR_OF(vand_u8(vld1_u8(p->which + from / 2 * 8), low)));
#else
  for (int n = from; n < to; n++) for (int i = 0; i < 8; i++) {
    const int which = p->which[n / 2 * 8 + i] >> (n & 1) * 4 & 15;
    uint8_t *const at = rgba + 32 * n + 4 * i;
    at[0] = p->shown[0][which], at[1] = p->shown[1][which], at[2] = p->shown[2][which], at[3] = 255;
  }
#endif
}

// And as light, in those of a stretch that nothing has been laid over yet.
INLINE void begin(const struct paper *restrict p, int from, int to, w8v3 *restrict light, uint8_t *restrict there) {
  const w8i least = w8(p->least), color[3] = {w8(p->color[0]), w8(p->color[1]), w8(p->color[2])};
#ifdef __ARM_NEON
  const uint8x8x2_t grain = TWO(p->grain);
#endif
  for (int n = from; n < to; n++) {
    if (there[n]) continue;
    there[n] = 1;
    const uint8_t *const two = p->which + n / 2 * 8;
#ifdef __ARM_NEON
    const uint8x8_t both = vld1_u8(two), which = n & 1 ? vshr_n_u8(both, 4) : vand_u8(both, vdup_n_u8(15));
    const w8i k = least + (w8i)vshll_n_u8(vtbl2_u8(grain, which), 1);
#else
    const w8i k = least + EIGHT((int16_t)(2 * p->grain[two[i] >> (n & 1) * 4 & 15]));
#endif
    light[n] = (w8v3){w8_times(k, color[0]), w8_times(k, color[1]), w8_times(k, color[2])};
  }
}

INLINE w8v3 w8_threes(const int16_t *v) { return (w8v3){w8_load(v), w8_load(v + 8), w8_load(v + 16)}; }

// Lay a stroke over the soft edges it has in a row: from one eight up to
// another.
INLINE void edges(const struct stroke *restrict s, int from, int to, float x, float y, float d, const int16_t *restrict paint, w8v3 color, w8v3 *restrict light) {
  const w4f first = x + (w4f){0.0f, 1.0f, 2.0f, 3.0f} * s->on, reach = w4(s->reach), over = w4(s->over);
  const w8i none = w8(0), much = w8(s->much);
  for (int n = from; n < to; n++) {
    const w4f one = first + (float)(8 * n) * s->on, two = one + 4.0f * s->on;
    const w8i part = w8_greatest(w8_fixed((reach - away(s, one, y, d * d)) * over, (reach - away(s, two, y, d * d)) * over, 15), none);
    light[n] = w8_mix3(light[n], paint ? w8_threes(paint + 24 * n) : color, w8_times(w8_ease(part), much));
  }
}

// One over the eights of a row that it comes into.
INLINE void lay(const struct stroke *restrict s, const int16_t *restrict span, int row, const struct paper *restrict paper, const int16_t *restrict paints, w8v3 *restrict light, uint8_t *restrict there) {
  const int from = span[0], to = span[1];
  if (from >= to) return;
  begin(paper, from, to, light, there);
  const float y = s->y + (float)row * s->down, d = s_max(s_max(y, -y - s->tall), 0.0f), x = s->x + (float)row * s->lean;
  const w8v3 color = {w8(s->color[0]), w8(s->color[1]), w8(s->color[2])};
  if (s->kind == ROUND && s->a == 0.0f && d == 0.0f) {
    // A line of its own width, straight down: in whole numbers, 1024 to one.
    const w8i steps = (w8i){0, 1, 2, 3, 4, 5, 6, 7} * w8((int)(s->on * 1024.0f + 0.5f)), none = w8(0), much = w8(s->much);
    const w8i reach = w8((int)(s->reach * 1024.0f + 0.5f)), over = w8((int)(s->over * 16384.0f));
    for (int n = from; n < to; n++) {
      const w8i near = w8_greatest(reach - w8_far(steps + w8((int)((x + (float)(8 * n) * s->on) * 1024.0f))), none);
      light[n] = w8_mix3(light[n], color, w8_times(w8_ease(w8_eight(w8_eight(w8_times(near, over)))), much));
    }
    return;
  }
  // (Where it is told that there is all of it may be past its ends.)
  const int solid = span[2] < from ? from : span[2] < to ? span[2] : to, past = span[3] < solid ? solid : span[3] < to ? span[3] : to;
  if (s->paint != INT32_MIN) {
    const int16_t *const paint = paints + 24 * (intptr_t)s->paint;
    const w8i much = w8(s->much);
    edges(s, from, solid, x, y, d, paint, color, light);
    for (int n = solid; n < past; n++) light[n] = w8_mix3(light[n], w8_threes(paint + 24 * n), much);
    edges(s, past, to, x, y, d, paint, color, light);
  } else {
    const w8i much = w8(s->much);
    edges(s, from, solid, x, y, d, 0, color, light);
    for (int n = solid; n < past; n++) light[n] = w8_mix3(light[n], color, much);
    edges(s, past, to, x, y, d, 0, color, light);
  }
}

void sonora_mobile(const uint8_t *restrict shown, const struct bound *restrict bound, const struct paper *restrict paper, const struct stroke *restrict strokes, int many, const int16_t (*restrict spans)[4], const int16_t *restrict paints, int row, int eights, uint8_t *restrict rgba) {
  w8v3 light[eights];
  uint8_t there[eights];
  memset(there, 0, (size_t)eights);
  for (const struct stroke *s = strokes; s < strokes + many; s++) {
    const int on = row - s->first;
    if (on >= 0 && on < s->many) lay(s, spans[s->span + on], on, paper, paints, light, there);
  }
  for (int n = 0; n < eights;) {
    const int from = n;
    if (there[n]) {
      do show(shown, bound->held, bound->knee, bound->day, light[n], 0, 0, 0, rgba + 32 * n); while (++n < eights && there[n]);
    } else {
      while (++n < eights && !there[n]) {}
      bare(paper, from, n, rgba);
    }
  }
}
