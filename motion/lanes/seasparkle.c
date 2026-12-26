// SPDX-License-Identifier: AGPL-3.0-only

// The rows of seasparkle's sea and beach (../src/pictures/seasparkle.rs says
// how they are laid out).

#include "eights.h"

// A place in noise, or whatever else goes by three things: how far along the
// row a point is, how far the waves bend there, and which wave it is in,
// counted from the first there is in the row.
struct place { struct even along; int32_t bend, wave; };

struct sea {
  // The noise the waves bend by, wide and narrow; how far through its wave a
  // point is, in 16384ths; and how far out it is, in 512ths.
  struct even wide, narrow;
  struct place wave, out;
  // Where in noise is what makes a wave break or not, the color of the water
  // far out, the lace of the foam in its three sizes, and a finer one; and
  // which spark a point may be in.
  struct place breaks, water[2], lace[3][2], fine[2], sparks[2];
  // The grain of the sand, along the row and down.
  struct even grain;
  int32_t grain_down;
  // The row of the noise that is the first wave's, how far down the row is,
  // in 64ths, and how much more light there is while a song is new.
  int32_t first, down, more;
  float time;
  // Whether there is any water in the row, whether any of it may break, how
  // much of the other color there is far out, and whether the beach is near.
  int32_t water_here, breaks_here, far, beach_here;
  // The water, that other color, what the foam is lit with where there is
  // little and where there is much, and the sand.
  int16_t base[3], other[3], blue[3], light[3], sand[3];
};

struct tables {
  // The noise the waves bend by, at each of 256 corners and the next.
  const int16_t *wide, *narrow;
  // By 1024ths of a wave: how much foam there still is behind its crest, how
  // much of the threads it thins out to, how much the water is lit, and how
  // dark the face is in front of the next; and how much the sparks fade.
  const int16_t *waves, *fades;
  // The crest itself, by 4096ths of a wave from both its ends.
  const int16_t *crests;
  // By 16ths of a unit up or down from where a wave has run to on the beach:
  // how light its edge is, and how wet the sand.
  const int16_t *shore;
  // Where in each cell of the grid there is a spark, how light that is so far
  // off its middle, and the random numbers of the grid.
  const uint16_t *sparks;
  const int16_t *spots;
  const float *pairs;
  const uint32_t *corners;
};

// So many points are worked out one step after another before the next ones
// are begun, so that all that is passed on stays in the first cache.
#define AT_ONCE 240
typedef int16_t line[AT_ONCE] __attribute__((aligned(16)));
struct lines { line bend, wave, part, breaks, lace, fine, glow, lit, dark, sand, wet, shine; };

#define STEP static __attribute__((noinline)) void

#define PLACE(of, by) (w8u)(w8_even((of).along, by, from + i) + w8_times_by(w8_load(l->bend + i), (int16_t)(of).bend) + w8_load(l->wave + i) * (int16_t)(of).wave)

// How far the waves bend at each point.
STEP bend_at(const struct sea *restrict s, const struct tables *restrict t, int from, int n, struct lines *restrict l) {
  struct along wide = w8_along(s->wide, from), narrow = w8_along(s->narrow, from);
  const w8i half = W8((int16_t)(ALL_NOISE / 2));
  for (int i = 0; i < n; i += 8) {
    const w8i a = w8_noise_along(t->wide, &wide) - half, b = w8_noise_along(t->narrow, &narrow) - half;
    w8_keep(l->bend + i, w8_by(a, 0.85f * 32768.0f / ALL_NOISE) + w8_by(b, 0.25f * 32768.0f / ALL_NOISE));
  }
}

// Which wave each is in, how far through, and how much it breaks there:
// further out not at all.
STEP breaks_at(const struct sea *restrict s, const struct tables *restrict t, int from, int n, struct lines *restrict l) {
  const struct easing ease = w8_easing();
  const w8i wave_by = w8_even_by(s->wave.along), out_by = w8_even_by(s->out.along), breaks_by = w8_even_by(s->breaks.along);
  for (int i = 0; i < n; i += 8) {
    const w8i bend = w8_load(l->bend + i);
    const w8u at = (w8u)(w8_even(s->wave.along, wave_by, from + i) + w8_times_by(bend, (int16_t)s->wave.bend));
    const w8i out = w8_even(s->out.along, out_by, from + i) + w8_times_by(bend, (int16_t)s->out.bend);
    const w8i near = w8_part(-out, -17 * 512, 5888);
    w8i much = w8(0);
    w8_keep(l->wave + i, (w8i)(at >> 14)), w8_keep(l->part + i, (w8i)(at & 16383));
    if (w8_some(near)) {
      const w8i noise = w8_noise(t->corners, ease, PLACE(s->breaks, breaks_by), (w8u)(w8_load(l->wave + i) + (int16_t)s->first) << 8);
      much = w8_times(w8_ease(near), W8(P15(0.35f)) + w8_by(w8_ease(w8_part(noise, 0.25f * ALL_NOISE, 0.35f * ALL_NOISE)), 0.65f));
    }
    w8_keep(l->breaks + i, much);
  }
}

// The lace of the foam, and a finer one.
STEP lace_at(const struct sea *restrict s, const struct tables *restrict t, int from, int n, struct lines *restrict l) {
  const struct easing ease = w8_easing();
  w8i by[4][2];
  for (int k = 0; k < 2; k++) {
    for (int o = 0; o < 3; o++) by[o][k] = w8_even_by(s->lace[o][k].along);
    by[3][k] = w8_even_by(s->fine[k].along);
  }
#define NOISE(of, n) w8_noise(t->corners, ease, PLACE((of)[0], by[n][0]), PLACE((of)[1], by[n][1]))
  for (int i = 0; i < n; i += 8) {
    if (!w8_some(w8_load(l->breaks + i))) continue;
    w8i lace = w8_by(NOISE(s->lace[0], 0), 0.571429f);
    lace += w8_by(NOISE(s->lace[1], 1), 0.285714f);
    lace += w8_by(NOISE(s->lace[2], 2), 0.142857f);
    w8_keep(l->lace + i, lace), w8_keep(l->fine + i, NOISE(s->fine, 3));
  }
#undef NOISE
}

// How much of it glows, in 8192ths: at the crest the light, and behind it
// foam that thins out to threads. And how the wave lights the water it has
// gone over, and how dark its face is.
STEP glow_at(const struct tables *restrict t, int n, struct lines *restrict l) {
  for (int i = 0; i < n; i += 8) {
    const w8i breaks = w8_load(l->breaks + i);
    if (!w8_some(breaks)) {
      w8_keep(l->glow + i, w8(0)), w8_keep(l->lit + i, w8(0)), w8_keep(l->dark + i, w8(0));
      continue;
    }
    const w8i part = w8_load(l->part + i), lace = w8_load(l->lace + i), fine = w8_load(l->fine + i);
    const struct fours by = w8_four_from(t->waves, part >> 4);
    w8i glow = w8_times(by.a, w8_ease(w8_part(lace, 0.36f * ALL_NOISE, 0.3f * ALL_NOISE)));
    glow += w8_times(by.b, w8_ease(w8_part(w8_by(lace, 0.6f) + w8_by(fine, 0.4f), 0.5f * ALL_NOISE, 0.25f * ALL_NOISE)));
    const w8i start = part < W8(2048);
    if (w8_some(start | (part >= W8(14336)))) {
      const w8i crest = w8_from(t->crests, w8_pick(start, part >> 2, w8_greatest((part >> 2) - 3072, W8(511))));
      glow += w8_times(crest, W8((int16_t)(0.55f * 8192.0f)) + w8_by(fine, 0.77f * 8192.0f / ALL_NOISE));
    }
    w8_keep(l->glow + i, w8_times(glow, breaks)), w8_keep(l->lit + i, w8_times(by.c, breaks)), w8_keep(l->dark + i, w8_times(by.d, breaks));
  }
}

// The beach: how much of each point is sand, by how far up it the last wave
// has run, how wet that is, and the light along the wave's edge.
STEP beach_at(const struct sea *restrict s, const struct tables *restrict t, const int16_t *restrict run, const int16_t *restrict froth, int n, struct lines *restrict l) {
  for (int i = 0; i < n; i += 8) {
    const w8i down = w8(s->down) - w8_load(run + i);
    const w8i sand = w8_ease(w8_part(down, -3 * 64, 6 * 64));
    const struct pairs at = w8_two_from(t->shore, (w8_least(w8_greatest(down, W8(-112 * 64)), W8(96 * 64 - 1)) + 112 * 64) >> 2);
    w8_keep(l->glow + i, w8_times(w8_load(l->glow + i), 32767 - sand) + w8_times(at.a, w8_load(froth + i)));
    w8_keep(l->sand + i, sand), w8_keep(l->wet + i, at.b);
  }
}

// Each living spark of it: in the foam, in the water it has stirred, and
// left behind on the sand.
STEP sparks_at(const struct sea *restrict s, const struct tables *restrict t, int from, int n, struct lines *restrict l) {
  const w8i x_by = w8_even_by(s->sparks[0].along), y_by = w8_even_by(s->sparks[1].along);
  for (int i = 0; i < n; i += 8) {
    if (!w8_some(w8_load(l->glow + i) | w8_load(l->breaks + i) | w8_load(l->sand + i))) continue;
    const w8u x = PLACE(s->sparks[0], x_by), y = PLACE(s->sparks[1], y_by);
    const w8u cell = (y & 0xff00) | x >> 8, spark = (w8u)w8_from((const int16_t *)t->sparks, (w8i)cell);
    const w8u dx = (x & 255) - (spark & 255), dy = (y & 255) - (spark >> 8);
    const w8u off = dx * dx + dy * dy;
    const w8i in = (w8i)(off < 6711) & (w8i)(spark != 0);
    if (!w8_some(in)) continue;
    uint16_t cells[8] __attribute__((aligned(16))), offs[8] __attribute__((aligned(16)));
    int16_t yes[8] __attribute__((aligned(16)));
    memcpy(cells, &cell, 16), memcpy(offs, &off, 16), w8_keep(yes, in);
    for (int k = 0; k < 8; k++) {
      if (!yes[k]) continue;
      const int at = i + k;
      const float sand = l->sand[at] * (1.0f / 32768.0f);
      const float much = l->glow[at] * (0.75f / 8192.0f) + l->breaks[at] * (0.4f / 32768.0f) * (1.0f - sand) * (t->fades[l->part[at] >> 4] * (1.0f / 32768.0f)) + sand * l->wet[at] * (0.55f / 32768.0f);
      const float h = t->pairs[2 * cells[k] + 1];
      const float live = 0.5f + 0.5f * s_sin(s->time * (1.0f + 3.0f * h) + 40.0f * h);
      l->shine[at] += (int16_t)(0.55f * 0.25f * t->spots[offs[k] >> 3] * live * live * live * s_min(much, 1.0f));
    }
  }
}

// All of its light together, bounded and shown.
STEP show(const uint8_t *restrict shown, const struct bound *restrict bound, const struct sea *restrict s, const struct tables *restrict t, int from, int n, struct lines *restrict l, uint8_t *restrict rgba) {
  const struct easing ease = w8_easing();
  const w8i x_by = w8_even_by(s->water[0].along), y_by = w8_even_by(s->water[1].along), grain_by = w8_even_by(s->grain);
  for (int i = 0; i < n; i += 8) {
    w8i col[3], light[3];
    for (int c = 0; c < 3; c++) col[c] = w8(s->base[c]);
    if (s->far) {
      const w8i noise = w8_noise(t->corners, ease, PLACE(s->water[0], x_by), PLACE(s->water[1], y_by));
      for (int c = 0; c < 3; c++) col[c] += w8_times_by(noise, s->other[c]);
    }
    if (s->breaks_here) {
      const w8i left = 32767 - w8_load(l->dark + i), lit = w8_load(l->lit + i);
      for (int c = 0; c < 3; c++) col[c] = w8_times(col[c], left) + w8_times_by(lit, s->blue[c]);
    }
    if (s->beach_here) {
      const w8i sand = w8_load(l->sand + i);
      if (w8_some(sand)) {
        const w8i grain = W8(P14(0.75f)) + w8_by(w8_noise(t->corners, ease, (w8u)w8_even(s->grain, grain_by, from + i), (w8u)w8(s->grain_down)), 0.35f * 16384.0f / ALL_NOISE);
        const w8i wet = w8_by(w8_load(l->wet + i), 0.035f * 0.5f);
        for (int c = 0; c < 3; c++) col[c] = w8_mix(col[c], w8_times_by(grain, s->sand[c]) + w8_times_by(wet, s->blue[c]), sand);
      }
    }
    const w8i glow = w8_load(l->glow + i), much = w8_by(glow, 0.54f);
    w8i shine = w8_load(l->shine + i), turned = w8(0);
    if (w8_some(glow > W8(2048))) {
      turned = w8_times(much, w8_ease(w8_part(glow, 0.35f * 8192.0f, 0.85f * 8192.0f)));
      shine = w8_more(shine, w8_times(w8_by(w8_times(glow, glow), 0.96f), w8_ease(w8_part(glow, 0.25f * 8192.0f, 0.75f * 8192.0f))));
    }
    const w8i plain = much - turned;
    for (int c = 0; c < 3; c++) col[c] += w8_times_by(plain, s->blue[c]) + w8_times_by(turned, s->light[c]), light[c] = w8_times_by(shine, s->light[c]), light[c] = w8_more(light[c], light[c]);
    w8_put(shown, bound, col, light, rgba + 4 * i);
  }
}

void sonora_seasparkle(const uint8_t *restrict shown, const struct bound *restrict bound, const struct sea *restrict s, const struct tables *restrict t, const int16_t *restrict run, const int16_t *restrict froth, int many, uint8_t *restrict rgba) {
  struct lines l;
  for (int from = 0; from < many; from += AT_ONCE) {
    const int n = many - from < AT_ONCE ? many - from : AT_ONCE;
    const size_t all = 2 * (size_t)n;
    memset(l.bend, 0, all), memset(l.wave, 0, all), memset(l.part, 0, all), memset(l.breaks, 0, all), memset(l.glow, 0, all), memset(l.shine, 0, all), memset(l.sand, 0, all);
    if (s->water_here) bend_at(s, t, from, n, &l);
    if (s->breaks_here) breaks_at(s, t, from, n, &l), lace_at(s, t, from, n, &l), glow_at(t, n, &l);
    if (s->beach_here) beach_at(s, t, run + from, froth + from, n, &l);
    if (s->more) for (int i = 0; i < n; i += 8) w8_keep(l.glow + i, w8_more(w8_load(l.glow + i), w8_times_by(w8_load(l.glow + i), (int16_t)s->more)));
    if (s->breaks_here || s->beach_here) sparks_at(s, t, from, n, &l);
    show(shown, bound, s, t, from, n, &l, rgba + 4 * from);
  }
}
