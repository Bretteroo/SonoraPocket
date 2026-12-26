// SPDX-License-Identifier: AGPL-3.0-only

// A row's light in whole numbers, eight points at a time (eights.h): what
// the pictures that keep it so have done for a row at once (../src/whole.rs
// says what each is).

#include "whole.h"

void sonora_whole_lay(int16_t *restrict light, const int16_t *restrict color, const int16_t *restrict much, int n) {
  const w8v3 ink = {w8(color[0]), w8(color[1]), w8(color[2])};
  for (; n >= 8; n -= 8, light += 24, much += 8) w8_keep_threes(light, w8_mix3(w8_threes_of(light), ink, w8_load(much)));
  if (n > 0) {
    int16_t some[24] = {0}, k[8] = {0};
    memcpy(some, light, sizeof(int16_t) * 3 * n), memcpy(k, much, sizeof(int16_t) * n);
    w8_keep_threes(some, w8_mix3(w8_threes_of(some), ink, w8_load(k)));
    memcpy(light, some, sizeof(int16_t) * 3 * n);
  }
}

void sonora_whole_show(const uint8_t *restrict shown, const int16_t *restrict held, int knee, int day, const int16_t *restrict light, const int16_t *restrict spark, const int16_t *restrict grain, int n, uint8_t *restrict rgba) {
  for (; n >= 8; n -= 8, light += 24, rgba += 32) {
    const w8v3 more = spark ? w8_threes_of(spark) : (w8v3){{0}};
    show(shown, held, knee, day, w8_threes_of(light), spark ? &more : 0, 0, grain, rgba);
    if (spark) spark += 24;
    if (grain) grain += 8;
  }
  if (n > 0) {
    int16_t some[2][24] = {{0}}, k[8] = {0};
    uint8_t out[32];
    memcpy(some[0], light, sizeof(int16_t) * 3 * n);
    if (spark) memcpy(some[1], spark, sizeof(int16_t) * 3 * n);
    if (grain) memcpy(k, grain, sizeof(int16_t) * n);
    const w8v3 more = w8_threes_of(some[1]);
    show(shown, held, knee, day, w8_threes_of(some[0]), &more, 0, k, out);
    for (int i = 0; i < n; i++) memcpy(rgba + 4 * i, out + 4 * i, 3);
  }
}

// --- grounds ----------------------------------------------------------------------

// How far apart the places are that a soft ground is given at.
#define APART 32
// From one place to the next in even steps: the first eight, and what each
// eight after them has more.
struct steps { w8i at, on; };
INLINE struct steps w8_steps(int16_t from, int16_t to) {
  static const int16_t part[8] = {0, 1024, 2048, 3072, 4096, 5120, 6144, 7168};
  const int way = to - from;
  return (struct steps){w8(from) + w8_times_by(w8_load(part), (int16_t)way), w8((way + 2) >> 2)};
}

// A soft ground, given at every 32nd point, and what fine lines ruled over it
// add to it where they are: the lines are `every` at'th of a turn apart, and
// wave as `wave` says, `lift` times. `rest`: how much of them there is at
// each point, if it is not all.
void sonora_whole_ruled(int16_t *restrict light, const int16_t (*restrict ground)[6], const int16_t *restrict wave, const int16_t *restrict rest, int at, int lift, int low, int gain, int n) {
  for (; n > 0; n -= APART, ground++) {
    struct steps s[6];
    for (int c = 0; c < 6; c++) s[c] = w8_steps(ground[0][c], ground[1][c]);
    for (int k = 0; k < APART && k < n; k += 8, wave += 8, light += 24) {
      const w8i turn = 4 * w8_times_by(w8_load(wave), (int16_t)lift) + w8((int16_t)at);
      const w8i far = w8_far(turn) - w8(low);
      w8i much = w8_ease(w8_greatest(w8_four(w8_times_by(far, (int16_t)gain)), w8(0)));
      if (rest) much = w8_times(much, w8_load(rest)), rest += 8;
      w8_keep_threes(light, (w8v3){s[0].at + w8_times(s[3].at, much), s[1].at + w8_times(s[4].at, much), s[2].at + w8_times(s[5].at, much)});
      for (int c = 0; c < 6; c++) s[c].at += s[c].on;
    }
  }
}

// Bring a row back to a soft ground: `rest` is how much is left of what is
// there now.
void sonora_whole_back(int16_t *restrict light, const int16_t (*restrict ground)[6], const int16_t *restrict rest, int n) {
  for (; n > 0; n -= APART, ground++) {
    struct steps s[3];
    for (int c = 0; c < 3; c++) s[c] = w8_steps(ground[0][c], ground[1][c]);
    for (int k = 0; k < APART && k < n; k += 8, rest += 8, light += 24) {
      const w8i much = w8_load(rest);
      const w8v3 was = w8_threes_of(light);
      w8_keep_threes(light, (w8v3){w8_mix(s[0].at, was.x, much), w8_mix(s[1].at, was.y, much), w8_mix(s[2].at, was.z, much)});
      for (int c = 0; c < 3; c++) s[c].at += s[c].on;
    }
  }
}

// Lay the pixels of thin lines (../src/lines.rs), all of one ink. Of those
// that lie over each other, there is as much as of the one there is more of.
// `there` is room for that, a number for each point, and is left at nothing.
// (Four numbers are read and written for a point's three, and the last, which
// is the next point's first, has to stay as it is.)
void sonora_whole_dots(int16_t *restrict light, const int16_t *restrict color, const uint32_t *restrict dots, uint16_t *restrict there, int n) {
  for (int i = 0; i < n; i++) {
    const uint32_t dot = dots[i], much = dot >> 20;
    uint16_t *is = there + (dot & 0x7ff);
    if (much > *is) *is = (uint16_t)much;
  }
#ifdef __ARM_NEON
  const int16x4_t ink = vld1_s16(color), three = {-1, -1, -1, 0};
#endif
  for (int i = 0; i < n; i++) {
    const uint32_t x = dots[i] & 0x7ff, much = there[x];
    if (!much) continue;
    there[x] = 0;
    int16_t *at = light + 3 * x;
#ifdef __ARM_NEON
    const int16x4_t was = vld1_s16(at);
    vst1_s16(at, vadd_s16(was, vqrdmulh_s16(vsub_s16(ink, was), vand_s16(vdup_n_s16((int16_t)(much << 3)), three))));
#else
    for (int c = 0; c < 3; c++) at[c] += (int16_t)((2 * (color[c] - at[c]) * (int)(much << 3) + 32768) >> 16);
#endif
  }
}

// --- fours -------------------------------------------------------------------------

// Finish a row of fours: there is room for a whole number of eights.
// (`spark` and `grain` may be missing.)
void sonora_fours_show(const uint8_t *restrict shown, const int16_t *restrict held, int knee, int day, const w4h *restrict light, const w4h *restrict spark, const int16_t *restrict grain, int n, uint8_t *restrict rgba) {
  for (; n > 0; n -= 8, light += 8, rgba += 32) {
    w8v3 more = {{0}};
    if (spark) more = w8_fours_of(spark), spark += 8;
    if (n >= 8) {
      show(shown, held, knee, day, w8_fours_of(light), spark ? &more : 0, 0, grain, rgba);
    } else {
      uint8_t out[32];
      show(shown, held, knee, day, w8_fours_of(light), &more, 0, grain, out);
      for (int i = 0; i < n; i++) memcpy(rgba + 4 * i, out + 4 * i, 3);
    }
    if (grain) grain += 8;
  }
}

// Points from two rows that have every second one of them: the row above and
// the one below, or one of them twice.
void sonora_fours_spread(w4h *restrict light, const w4h *above, const w4h *below, int n) {
  w4h last = h4_middle(above[0], below[0]);
  for (int i = 0; i < n; i += 2) {
    const w4h next = h4_middle(above[i / 2 + 1], below[i / 2 + 1]);
    light[i] = last, light[i + 1] = h4_middle(last, next);
    last = next;
  }
}

// Lay a color over a row of fours, `much` of it at each point.
void sonora_fours_lay(w4h *restrict light, const int16_t *restrict color, const int16_t *restrict much, int n) {
  const w4h ink = h4_load(color);
  for (int i = 0; i < n; i++) light[i] += h4_times(ink - light[i], h4_all(much + i));
}

// --- cells ------------------------------------------------------------------------

// A cell of a grid, for one row: its light where nothing is drawn, what the
// bound leaves alone there, and how much more there is of either where its
// shape is, of which `color` has the number last (less than nothing for a
// bare one).
struct cell { int16_t color[4], spark[4], base[4], glow[4]; };
// Finish them, each so many pixels after the last and as many eights wide.
// `much` and `lit` have how much of the first and of the second there is, for
// each shape, and `bare` eight finished pixels of one that has none. `part`
// is how light the row is, of all it could be.
void sonora_cells(const uint8_t *restrict shown, const int16_t *restrict held, int knee, int day, const struct cell *restrict cells, int n, const int16_t *restrict much, const int16_t *restrict lit, int eights, int part, const uint8_t *restrict bare, int step, uint8_t *restrict rgba) {
  for (; n > 0; n--, cells++, rgba += 4 * step) {
    if (cells->color[3] < 0) {
      for (int k = 0; k < eights; k++) memcpy(rgba + 32 * k, bare, 32);
      continue;
    }
    const w4h color = h4_times_by(h4_load(cells->color), (int16_t)part), base = h4_times_by(h4_load(cells->base), (int16_t)part), spark = h4_load(cells->spark), glow = h4_load(cells->glow);
    const int from = cells->color[3] * 8 * eights;
    for (int k = 0; k < eights; k++) {
      const w8i there = w8_load(much + from + 8 * k), on = w8_load(lit + from + 8 * k);
      const w8v3 c = {w8_all_of(base, 0) + w8_times_lane(there, color, 0), w8_all_of(base, 1) + w8_times_lane(there, color, 1), w8_all_of(base, 2) + w8_times_lane(there, color, 2)};
      const w8v3 more = {w8_all_of(glow, 0) + w8_times_lane(on, spark, 0), w8_all_of(glow, 1) + w8_times_lane(on, spark, 1), w8_all_of(glow, 2) + w8_times_lane(on, spark, 2)};
      show(shown, held, knee, day, c, &more, 0, 0, rgba + 32 * k);
    }
  }
}
