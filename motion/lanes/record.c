// SPDX-License-Identifier: AGPL-3.0-only

// A row of Long Play (../src/pictures/record.rs says what is kept for it), an
// eight of points at a time. Between the label and the rim, and where there is
// only what the record lies on, a point's color goes by one number alone and
// is looked up; the rest is worked out. Light is told in 16384ths, parts in
// 32768ths.

#include "eights.h"

// The light over the grooves, from what it is at every eighth point or at
// every fourth, on a curve through the ones before and after them as well.
struct line { const int16_t *of; int32_t fourths; };
INLINE w8i light_at(struct line line, int e) {
  static const w8i bow = {0, 6144, 8192, 6144, 0, 6144, 8192, 6144};
  if (!line.fourths) { const int16_t *of = line.of + e + 1; return w8_greatest(w8_eighth_bent(of, 0), w8(0)); }
  const int16_t *of = line.of + 2 * e + 1;
  const int first = (of[0] + of[1] - of[-1] - of[2]) >> 2, second = (of[1] + of[2] - of[0] - of[3]) >> 2;
  return w8_greatest(w8_of_fourths(of, 0) + w8_times(bow, w8_twos((int16_t)first, (int16_t)second)), w8(0));
}

INLINE void eight_from(const uint32_t *colors, w8i of, uint32_t *rgba) {
  uint32_t at[4];
  w8_apart(of, at);
  for (int i = 0; i < 4; i++) rgba[2 * i] = colors[at[i] & 0xffff], rgba[2 * i + 1] = colors[at[i] >> 16];
}

// The grooves alone: how much of the light each gives back is kept.
void sonora_record_vinyl(const uint32_t *colors, const struct line *line, const int16_t *back, int32_t from, int32_t to, uint32_t *rgba) {
  for (int e = from; e < to; e++) eight_from(colors, w8_times(light_at(*line, e), w8_load(back + 8 * e)) >> 4, rgba + 8 * e);
}

// What it lies on, by what that is at every eighth point.
void sonora_record_ground(const uint32_t *colors, const int16_t *ground, int32_t from, int32_t to, uint32_t *rgba) {
  for (int e = from; e < to; e++) eight_from(colors, w8_greatest(w8_eighth(ground, e), w8(0)) >> 5, rgba + 8 * e);
}

// The colors of the style, each four numbers.
struct colors { int16_t of[6][4]; };
INLINE w8i vinyl(const struct colors *colors, int c, w8i lit) { return w8(colors->of[2][c]) + 2 * w8_times_by(lit, colors->of[3][c]); }

// About the rim. Of each point: how much of it the record covers, how much of
// what lies under it is seen, in its shadow, and what light the rim has of
// itself.
void sonora_record_rim(const uint8_t *shown, const struct bound *bound, const struct colors *colors, const struct line *line, const int16_t *ground, const int16_t *back, const w8i (*kept)[3], int32_t from, int32_t to, uint32_t *rgba) {
  const w8i none[3] = {w8(0), w8(0), w8(0)};
  for (int e = from; e < to; e++, kept++) {
    const w8i part = w8_eighth(ground, e), lit = w8_more(w8_times(light_at(*line, e), w8_load(back + 8 * e)), kept[0][2]);
    w8i col[3];
    for (int c = 0; c < 3; c++) {
      const w8i under = w8(colors->of[0][c]) + w8_times_by(part, (int16_t)(colors->of[1][c] - colors->of[0][c]));
      col[c] = w8_more(w8_times(under, kept[0][1]) + w8_times_by(kept[0][0], colors->of[2][c]), 2 * w8_times_by(lit, colors->of[3][c]));
    }
    w8_put(shown, bound, col, none, (uint8_t *)(rgba + 8 * e));
  }
}

#define FAR(x) ((int)((x) * 65536.0f + 0.5f))
#define UP(x, from, to) w8_ease(w8_part(x, FAR(from), FAR(to) - FAR(from)))
#define DOWN(x, from, to) w8_ease(w8_part(w8(0) - (x), -FAR(from), FAR(from) - FAR(to)))
// How far each is before the next place where it would be half a round, or a
// whole one, which way round it is seen: less than nothing on the first half.
INLINE w8i halfway(w8i round) {
  const w8i size = w8_absolute(round), near = w8_least(size, W8(32767) - size);
  return w8_pick(round < 0, near, w8(0) - near);
}

// The label, which goes round: how far round each point is, in 65536ths of a
// round, and how far out, in as many parts of the record's size, are kept.
// `lamp` is the light over it by how far round, at the middle and at its rim,
// and `soft` half of what an edge in the print takes, of the way from one to
// the next, in 65536ths.
void sonora_record_label(const uint8_t *shown, const struct bound *bound, const struct colors *colors, const struct line *line, const int16_t *back, const w8i (*kept)[2], const int16_t *lamp, int32_t gone, int32_t soft, int32_t from, int32_t to, uint32_t *rgba) {
  const w8i none[3] = {w8(0), w8(0), w8(0)};
  const int16_t sharp = (int16_t)(16383 / soft), sharper = (int16_t)((16383 % soft) * 32768 / soft);
  for (int e = from; e < to; e++, kept++) {
    const w8i round = kept[0][0], far = kept[0][1], turned = round - w8(gone);
    // Two colors of the cover, a ring, and print.
    const w8i half = w8_times(w8_ease(w8_part(halfway(turned), -209, 418)), UP(far, 0.2f, 0.21f));
    const w8i ring = w8_by(DOWN(w8_absolute(far - W8(FAR(0.3f))), 0.006f, 0.002f), 0.8f), other = half + ring - w8_times(half, ring);
    const w8i dash = w8_greatest(w8_least(halfway(turned * 21), w8(soft)), w8(-soft));
    const w8i print = w8_times(w8_ease(W8(16384) + dash * sharp + w8_times_by(dash, sharper)), DOWN(w8_absolute(far - W8(FAR(0.255f))), 0.012f, 0.006f));
    const w8i inked = W8(P15(0.82f)) + w8_by(print, 0.18f), hole = DOWN(far, 0.03f, 0.024f), label = DOWN(far, 0.342f, 0.336f);
    const struct pairs over = w8_two_from(lamp, (w8i)((w8u)round >> 7));
    const w8i light = w8_mix(over.a, over.b, w8_least(far, W8(FAR(0.342f))) + w8_by(w8_least(far, W8(FAR(0.342f))), 0.462f)), lit = w8_times(light_at(*line, e), w8_load(back + 8 * e));
    w8i col[3];
    for (int c = 0; c < 3; c++) {
      const int16_t one = colors->of[4][c], two = colors->of[5][c];
      w8i ink = w8_times(w8(one) + w8_times_by(other, (int16_t)(two - one)), inked);
      ink = w8_times(w8_mix(ink, w8(colors->of[2][c]), hole), light);
      col[c] = w8_mix(vinyl(colors, c, lit), ink, label);
    }
    w8_put(shown, bound, col, none, (uint8_t *)(rgba + 8 * e));
  }
}
