// SPDX-License-Identifier: AGPL-3.0-only

// The rows of Planisphere, eight points at a time (../src/pictures/planisphere.rs
// says what is where, and ../src/eights/planisphere.rs hands it over).

#include "spread.h"
#include "more.h"

// What is soft on the chart is given at places apart, `wide` of each kind and
// then of the next: light as so many parts of the most there is, how much
// glow of stars, half of how much the gold gleams, and all that light as it
// is shown.
enum { RED, GREEN, BLUE, GLOW, GLEAM, FINISHED, KINDS = FINISHED + 3 };

INLINE w4f w4_load(const float *v) { w4f x; memcpy(&x, v, 16); return x; }

INLINE w8v3 part_of(const int16_t c[3], w8i k) { return (w8v3){w8_times_by(k, c[0]), w8_times_by(k, c[1]), w8_times_by(k, c[2])}; }
INLINE w8v3 plus(w8v3 a, w8v3 b) { return (w8v3){a.x + b.x, a.y + b.y, a.z + b.z}; }

// A row of places: how thick the clouds and the Milky Way are there and how
// much glow, and which way they are from the pole (`cos`, `sin`, and what the
// rays that stay give). Colors are in those parts: at no cloud, what more at
// all of it, the Milky Way, and a 16th of a star, as there is less than that
// of any glow.
struct sky { int16_t dark[3], cloud[3], milk[3], star[3]; float lean[2]; struct looks looks; };
void sonora_planisphere_places(const struct sky *restrict sky, const float *restrict cloud, const float *restrict milk, const float *restrict glow, const float *restrict rays, int wide, int16_t *restrict out) {
  const w4f x = w4(sky->lean[0]), y = w4(sky->lean[1]), half = w4(0.5f);
  const w8v3 dark = {w8(sky->dark[0]), w8(sky->dark[1]), w8(sky->dark[2])};
  for (int i = 0; i < wide; i += 8, out += 8) {
#define TWO(from, bits) w8_fixed(w4_load((from) + i), w4_load((from) + i + 4), bits)
    const w8i lit = TWO(glow, 19);
    const w8v3 col = plus(dark, plus(part_of(sky->cloud, TWO(cloud, 15)), part_of(sky->milk, TWO(milk, 15))));
#undef TWO
    // (A cosine to the eighth power, by that of four times the angle.)
    w4f gleam[2];
    for (int k = 0; k < 2; k++) {
      const float *const ray = rays + i + 4 * k;
      const w4f square = half + half * (w4_load(ray) * x - w4_load(ray + wide) * y), fourth = square * square;
      gleam[k] = half * (fourth * fourth + w4_load(ray + 2 * wide));
    }
    w8_keep(out + RED * wide, col.x), w8_keep(out + GREEN * wide, col.y), w8_keep(out + BLUE * wide, col.z);
    w8_keep(out + GLOW * wide, (lit + 8) >> 4), w8_keep(out + GLEAM * wide, w8_fixed(gleam[0], gleam[1], 15));
    const w8v3 all = all_shown(&sky->looks, plus(col, part_of(sky->star, lit)));
    w8_keep(out + FINISHED * wide, all.x), w8_keep(out + (FINISHED + 1) * wide, all.y), w8_keep(out + (FINISHED + 2) * wide, all.z);
  }
}

// What light is shown by: the table, and the style's bound.
struct shows { const uint8_t *shown; const int16_t *held; int32_t knee, day; };

// The chart's part of a row, which lies `part` of the way from one row of
// places to the next, one at every `apart` points; its first point is at the
// `first`th of them. `marks` is how much gold
// there is at each point, and how much starlight, of the kind the bound holds
// and of the other, `wide` of each; and `marked` says for each eight points
// whether there is any, or they are on the edge of the chart: which leaves
// points up to `edge` so much of their light (`dark`) and of the stars'
// (`fade`). `most` is the light the parts of the places' light are of; the
// inks are the light of gold, what a whole gleam adds to that, and what it adds
// that the bound leaves alone, and the light of a star, of either kind.
struct chart {
  const int16_t *above, *below, *marks, *dark, *fade;
  const uint8_t *marked;
  int32_t places, first, part, apart, wide, edge;
  int16_t most, gold[3], gleam[3], glint[3], white[3], shine[3];
};
INLINE void finish(const struct chart *restrict t, const struct shows *restrict s, int i, w8v3 col, w8i glow, w8i gleam, uint8_t *restrict to) {
  const int16_t *const at = t->marks + i;
  const w8i gold = w8_load(at), white = w8_load(at + t->wide);
  gleam = w8_times(gold, gleam);
  const int edge = i < t->edge;
  if (edge) glow = w8_times(glow, w8_load(t->fade + i));
  col = (w8v3){w8_times_by(col.x, t->most), w8_times_by(col.y, t->most), w8_times_by(col.z, t->most)};
  col = plus(plus(col, part_of(t->gold, gold)), plus(part_of(t->gleam, gleam), part_of(t->white, white)));
  if (edge) {
    const w8i dark = w8_load(t->dark + i);
    col = (w8v3){w8_times(col.x, dark), w8_times(col.y, dark), w8_times(col.z, dark)};
  }
  const w8v3 spark = plus(part_of(t->shine, glow + w8_load(at + 2 * t->wide)), part_of(t->glint, gleam));
  show(s->shown, s->held, s->knee, s->day, col, &spark, 0, 0, to);
}
void sonora_planisphere_chart(const struct chart *restrict t, const struct shows *restrict s, int many, uint8_t *restrict rgba) {
  const int wide = t->places;
  int16_t line[KINDS * wide];
  between(t->above, t->below, t->part, KINDS * wide, line);
#define RUN(apart) \
  for (int i = 0; i < many; i += 8 * apart, rgba += 32 * apart) { \
    const int16_t *const v = line + t->first + i / apart; \
    const uint8_t *const marked = t->marked + i / 8; \
    uint8_t rest[32 * apart], *const to = many - i < 8 * apart ? rest : rgba; \
    int marks = 0; \
    if (to == rest) memset(rest, 255, sizeof rest); /* (Marked ones leave each fourth byte as it is.) */ \
    for (int k = 0; k < apart; k++) marks += marked[k]; \
    if (marks < apart) { \
      w8i r[apart], g[apart], b[apart]; \
      SPREAD(v + FINISHED * wide, apart, r), SPREAD(v + (FINISHED + 1) * wide, apart, g), SPREAD(v + (FINISHED + 2) * wide, apart, b); \
      for (int k = 0; k < apart; k++) if (!marked[k]) EIGHT_PIXELS(r[k], g[k], b[k], 7, to + 32 * k); \
    } \
    if (marks > 0) { \
      w8i r[apart], g[apart], b[apart], glow[apart], gleam[apart]; \
      SPREAD(v, apart, r), SPREAD(v + wide, apart, g), SPREAD(v + 2 * wide, apart, b), SPREAD(v + GLOW * wide, apart, glow), SPREAD(v + GLEAM * wide, apart, gleam); \
      for (int k = 0; k < apart; k++) if (marked[k]) finish(t, s, i + 8 * k, (w8v3){r[k], g[k], b[k]}, glow[k], gleam[k], to + 32 * k); \
    } \
    if (to == rest) memcpy(rgba, rest, 4 * (size_t)(many - i)); \
  }
  if (t->apart == 4) RUN(4) else if (t->apart == 2) RUN(2) else RUN(8)
#undef RUN
}

// Waxed wood. Its grain runs down the screen, so along a row it goes by a
// table: what it is at each of 128 places and at the one after. `at` is where
// among these the first point is, and how far on the next, in 256ths. At
// every eighth point, `bend` is how much it is bent, by up to five of them, and
// `shade` how light the wood is. From one point on `edge` is how much of its
// light it has, and then, `wide` further on, how much of a line of brass.
struct wood { struct even at; int32_t from, wide; int16_t light[3], brass[3]; };
void sonora_planisphere_wood(const struct wood *restrict t, const int16_t *restrict grain, const int16_t *restrict bend, const int16_t *restrict shade, const int16_t *restrict edge, const struct shows *restrict s, int n, uint8_t *restrict rgba) {
  const w8i by = w8_even_by(t->at);
  for (int i = 0; i < n; i += 8, rgba += 32) {
    const w8i x = w8_even(t->at, by, i) + w8_times_by(w8_ramp(bend[i / 8], bend[i / 8 + 1]), 1290);
    const struct pairs side = w8_two_from(grain, (w8i)((w8u)x >> 8) & 127);
    // Eased as noise is (w8_noise_along).
    const w8i f = (x & 255) << 7, f2 = w8_times(f, f), f3 = w8_times(f2, f);
    const w8i eased = 8 * w8_least(f3 + w8_times(f3, W8(8192) - 2 * w8_times(f, W8(30720)) + w8_times(f2, W8(24576))), W8(4095));
    // (Half of how light it is.)
    const w8i light = w8_times(W8(P15(0.12f)) + w8_times_by(w8_mix(side.a, side.b, eased), P15(0.34f)), W8(P15(0.375f)) + w8_times_by(w8_ramp(shade[i / 8], shade[i / 8 + 1]), P15(0.175f)));
    w8v3 col = part_of(t->light, light);
    if (i >= t->from) {
      const int16_t *const here = edge + i - t->from;
      const w8i k = w8_load(here);
      col = plus((w8v3){w8_times(col.x, k), w8_times(col.y, k), w8_times(col.z, k)}, part_of(t->brass, w8_load(here + t->wide)));
    }
    show(s->shown, s->held, s->knee, s->day, col, 0, 0, 0, rgba);
  }
}
