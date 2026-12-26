// SPDX-License-Identifier: AGPL-3.0-only

// What cloudsea works out of its floors of cloud ahead, and its rows
// (../src/pictures/cloudsea.rs says how they are laid out).

#include "ahead.h"

// --- ahead -------------------------------------------------------------------------

// Where in noise the places of a floor are: for the two noises that bend it, and for
// the heaps of each of four sizes. Those are bent across by so many 512ths of the first
// noise less so many of the second, and down by as many the other way round, added.
struct heaps { struct places at[6]; int16_t bent[4][2]; };

// How high the heaps are at eight places, in 16384ths.
INLINE w8i heap_of(const int16_t *restrict pairs, const struct at *restrict at, const int16_t (*restrict bent)[2], int i) {
  static const float much[4] = {0.54f, 0.54f * 0.47f, 0.54f * 0.47f * 0.47f, 0.54f * 0.47f * 0.47f * 0.47f};
  w8i by[2], sum = w8(0);
  for (int k = 0; k < 2; k++) by[k] = w8_noise_ahead(pairs, eight_at(&at[k], 0, i), eight_at(&at[k], 1, i));
  for (int k = 0; k < 4; k++) {
    const w8l x = moved(eight_at(&at[2 + k], 0, i), by[0], bent[k][0], by[1], (int16_t)-bent[k][1]), y = moved(eight_at(&at[2 + k], 1, i), by[0], bent[k][1], by[1], bent[k][0]);
    sum += w8_times_by(w8_size(w8_noise_ahead(pairs, x, y) - w8(16384)), P15(much[k]));
  }
  return sum;
}

// A floor at `wide` columns, whole eights, of `high` rows of its grid. There are two
// numbers for each place: how high its heaps are (32768ths), and how much light that
// gives it (16384ths), which is more where they fall away toward the light. `of` has
// the place itself, and the one a little up and to the left of it.
void sonora_cloudsea_heaps(const int16_t *restrict pairs, const struct heaps *restrict of, int64_t column, int64_t row, int wide, int high, int16_t *restrict out) {
  struct at here[6], toward[6];
  begin(here, of[0].at, 6, column, row), begin(toward, of[1].at, 6, column, row);
  for (int y = 0; y < high; y++, next_row(here, of[0].at, 6), next_row(toward, of[1].at, 6)) {
    for (int i = 0; i < wide; i += 8, out += 16) {
      const w8i h = heap_of(pairs, here, of[0].bent, i), falls = h - heap_of(pairs, toward, of[1].bent, i);
      const struct pairs both = w8_by_turns(2 * h, falls + w8_times_by(falls, P15(0.15f)) + w8_times_by(h, P15(0.62f)));
      w8_keep(out, both.a), w8_keep(out + 8, both.b);
    }
  }
}

// --- the rows ----------------------------------------------------------------------

// A floor in a frame. Its grid's rows lie one after another in a ring: where the first
// place is, how far one row is from the next, and after how many places it begins
// again. For each row of the screen there is how far across the grid it begins, and it
// is `at` such a row of the grid, with each column swayed so much further down (all in
// 65536ths); there are four rows of those, `apart` from each other, by how far past a
// column of the grid a row begins. Every column of the floor heaves up by so much
// (8192ths of how large its heaps are), and the screen's first row is so far `below`
// its level (parts of 2 to the 24th of the same). For every eight columns there is the
// first row of the screen that can have any of it, the least of which is `top`; from
// `until` on it has no row in the grid. Its edge goes over within `soft`, of which `by`
// and `part` make a part of one. There is a color for each 256th of light, and one that
// it has more of the deeper it is, and by the sun it takes on that of the haze, so much
// of the glow.
struct floor {
  const int16_t *cells, *ups, *begins, *colors;
  const int32_t *sways, *across;
  int32_t first, wide, round, at, on, below, below_on, apart, top, until;
  int16_t soft, by, part, glow, deep[4], haze[4];
};

// A peak in a row, `at` so far below its top: how far below that its skyline is at
// each point (128ths), and the least of these at every so many points as a run has.
// Of both its faces, the one toward the light first, two rows of how much there is of
// bare rock from one point to another, the lower of which has so many 128ths. The first
// point is so far `from` the line between the faces. Its colors are those of snow away
// from the light, how much more toward it, and how much more of either on rock.
struct peak {
  const int16_t *rises, *tops;
  const uint8_t *rock[2][2];
  int32_t from_rock[2], to_rock[2], from_run, to_run;
  float from;
  int16_t at, lower, colors[4][4];
};

// The sky at this height, what the sun adds to it at the most, and the color of the
// high cloud and of the sun's middle, with how much there is of that cloud at the
// most. `sun` has at every eighth point, from some before the first on, how much there
// is of the sun's warmth, of its middle, and of the glow the floors take from it;
// `past` is how far the first point is past the first of these. To the right everything
// goes over to one color, so much of it at each column, from one of the runs on.
struct sky {
  struct spot high;
  const int16_t (*sun)[4], *right;
  float step;
  int32_t from_right;
  int16_t past, most, plain[4], warmer[4], white[4], aside[4];
};

enum { FLOORS = 7, PEAKS = 4, DEPTHS = 320 };
// The peak behind each floor, from the nearest on.
static const int8_t behind[FLOORS] = {-1, 0, -1, 1, 2, 3, -1};

// What a row has so far, from the front on: how much is still open to what is behind,
// and the light. There are so many numbers of each.
struct light { int16_t *of; int wide; };

// A row as it is worked out. A run is eight columns, each of them a point, or two
// where a point is that small. What there is of a floor is worked out for its columns,
// which are the row's or twice as wide. A run that has some of a peak has its light at
// every point from there on, with the first of them among the columns' too. So many
// runs are `open`: something behind can still be seen there.
struct work {
  int16_t (*sun)[4], *cells, *few;
  struct light columns, points;
  uint8_t *closed, *whole, *there;
  int runs, wide, open;
};

INLINE void put_light(const struct light *restrict light, int i, w8i in, const w8i col[3]) {
  int16_t *restrict to = light->of + i;
  const w8i left = w8_load(to), much = w8_times(left, in);
  w8_keep(to, left - much);
  for (int n = 0; n < 3; n++) to += light->wide, w8_keep(to, w8_load(to) + w8_times(col[n], much));
}
// Whether what is behind eight of them can be seen at all.
INLINE int open_at(const struct light *restrict light, int i) { return w8_some(w8_load(light->of + i) > w8(48)); }
INLINE void close_if(struct work *restrict work, int r, int closed) { work->closed[r] = (uint8_t)closed, work->open -= closed; }

// One more after so many numbers, as much further on as the last is from the one
// before.
INLINE void go_on(int16_t *restrict after) { after[0] = (int16_t)(2 * after[-1] - after[-2]); }

// Have a run's light at every point.
INLINE void make_whole(const struct work *restrict work, int r) {
  for (int n = 0; n < 4; n++) {
    int16_t *of = work->columns.of + n * work->columns.wide + 8 * r, *to = work->points.of + n * work->points.wide + 16 * r;
    if (r == work->runs - 1) of[8] = of[7];
    const struct pairs all = w8_spread(of);
    w8_keep(to, all.a), w8_keep(to + 8, all.b);
  }
  work->whole[r] = 1;
}
INLINE void keep_first(const struct work *restrict work, int r) {
  for (int n = 0; n < 4; n++) work->columns.of[n * work->columns.wide + 8 * r] = work->points.of[n * work->points.wide + 16 * r];
}

// Where a row reads a floor.
struct lies { const int16_t *cells; const int32_t *sways; int32_t first, wide, round, at; int16_t past, plain; };
INLINE struct lies lies_in(const struct floor *restrict floor, int row) {
  const int32_t across = floor->across[row], below = floor->below + floor->below_on * row;
  return (struct lies){
    .cells = floor->cells, .sways = floor->sways + (across >> 14 & 3) * floor->apart,
    .first = floor->first + (across >> 16), .wide = floor->wide, .round = floor->round, .at = floor->at + floor->on * row,
    .past = (int16_t)(across >> 1 & 0x7fff), .plain = (int16_t)((below < -(3 << 24) ? -(3 << 24) : below > 5 << 23 ? 5 << 23 : below) >> 11),
  };
}
INLINE const int16_t *cell(const struct lies *restrict lies, int row, int column) {
  const int at = lies->first + row * lies->wide + column;
  return lies->cells + 2 * (at < lies->round ? at : at - lies->round);
}

// What a row has of a floor at its columns from one to another and at the one after
// them, each as far between two columns of the grid as the first is.
INLINE void go_along(const struct lies *restrict lies, int from, int to, int16_t *restrict out) {
  const int32_t at = lies->at, *sways = lies->sways;
#define ONE_OF(c, n) ({ \
  const int32_t place_ = at + sways[c]; \
  const int above_ = cell(lies, place_ >> 16, c)[n], below_ = cell(lies, (place_ >> 16) + 1, c)[n]; \
  (int16_t)(above_ + (((below_ - above_) * (place_ >> 1 & 0x7fff) + 16384) >> 15)); })
  int c = from + 1;
#ifdef __ARM_NEON
  // Four columns at a time, which have the same two rows of the grid, or three, where
  // the sway takes them past one.
  int16x8_t before = vdupq_n_s16(0);
  before = vsetq_lane_s16(ONE_OF(from, 0), before, 6), before = vsetq_lane_s16(ONE_OF(from, 1), before, 7);
  const int16x4_t past = vdup_n_s16(lies->past);
  const int16_t *rows[3] = {0};
  int was = -2;
  for (out += 2 * from; c <= to + 1; c += 4, out += 8) {
    const int first = (at + sways[c]) >> 16, last = (at + sways[c + 3]) >> 16, here = first < last ? first : last;
    if (here != was) {
      for (int n = 0; n < 3; n++) rows[n] = cell(lies, here + n, c), __builtin_prefetch(rows[n] + 32);
      was = here;
    }
    const int32x4_t places = vaddq_s32(vld1q_s32(sways + c), vdupq_n_s32(at - (here << 16)));
    const int16x8_t upper = vld1q_s16(rows[0]), lower = vld1q_s16(rows[1]);
    const int16x4_t part = vqshrn_n_s32(places, 1);
    const int16x4x2_t twice = vzip_s16(part, part);
    int16x8_t of = vaddq_s16(upper, vqrdmulhq_s16(vsubq_s16(lower, upper), vcombine_s16(twice.val[0], twice.val[1])));
    if (first + last > 2 * here + 1) {
      // (On a screen of few points it can take them further than that.)
      int16_t each[8];
      for (int k = 0; k < 8; k++) each[k] = ONE_OF(c + k / 2, k % 2);
      of = vld1q_s16(each);
    } else if (first != last) {
      const int16x4_t more = vmax_s16(vqshrn_n_s32(vsubq_s32(places, vdupq_n_s32(65536)), 1), vdup_n_s16(0));
      const int16x4x2_t both = vzip_s16(more, more);
      of = vaddq_s16(of, vqrdmulhq_s16(vsubq_s16(vld1q_s16(rows[2]), lower), vcombine_s16(both.val[0], both.val[1])));
    }
    rows[0] += 8, rows[1] += 8, rows[2] += 8;
    const int16x8_t left = vextq_s16(before, of, 6);
    vst1q_s16(out, vaddq_s16(left, vqrdmulhq_lane_s16(vsubq_s16(of, left), past, 0)));
    before = of;
  }
#else
  int16_t before[2] = {ONE_OF(from, 0), ONE_OF(from, 1)};
  for (; c <= to + 1; c++) {
    for (int n = 0; n < 2; n++) {
      const int16_t here = ONE_OF(c, n);
      out[2 * (c - 1) + n] = (int16_t)(before[n] + (((here - before[n]) * lies->past + 16384) >> 15));
      before[n] = here;
    }
  }
#endif
#undef ONE_OF
}

// One of the sun's numbers at eight columns from an eighth point on, which are so many
// points on the whole.
INLINE w8i of_the_sun(const int16_t (*restrict sun)[4], int number, int points) {
  if (points == 8) return w8_ramp(sun[0][number], sun[1][number]);
  return w8_ramps(sun[0][number], sun[points / 16][number], sun[points / 8][number]);
}

// How deep in a floor eight columns are, and with an edge how much of it they have.
INLINE w8i depth_of(int16_t plain, w8i high, w8i up) { return w8(plain) + up + w8_times_by(high, P15(0.95f / 4.0f)); }
INLINE w8i edge_of(const struct floor *restrict floor, w8i deep) {
  const w8i on = w8_least(w8_greatest(deep, w8(0)), w8(floor->soft));
  return w8_ease(on * floor->by + w8_times_by(on, floor->part));
}

// The light of a floor at eight of its columns: `levels` has by how deep it is what it
// is lit by from above, and how much there is of the color deep in it.
INLINE void shade(const struct floor *restrict floor, const int16_t *restrict levels, w8i deep, w8i light, w8i glow, w8i col[3]) {
  const struct pairs by_depth = w8_two_from(levels, w8_least(w8_greatest(deep, w8(0)) >> 6, w8(DEPTHS)));
  const struct fours by_light = w8_four_from(floor->colors, w8_least(w8_greatest(w8_more(light, by_depth.a), w8(0)), w8(FULL)) >> 6);
  const w8i much = w8_times_by(glow, floor->glow);
  col[0] = by_light.a, col[1] = by_light.b, col[2] = by_light.c;
  for (int n = 0; n < 3; n++) {
    col[n] += w8_times(w8(floor->deep[n]) - col[n], by_depth.b);
    col[n] += w8_times(w8(floor->haze[n]) - col[n], much);
  }
}

// Lay a floor behind what a run has at its columns, or at its points.
INLINE void lay(struct work *restrict work, int r, struct pairs all[4]) {
  put_light(&work->points, 16 * r, all[0].a, (w8i[3]){all[1].a, all[2].a, all[3].a});
  put_light(&work->points, 16 * r + 8, all[0].b, (w8i[3]){all[1].b, all[2].b, all[3].b});
  keep_first(work, r);
  close_if(work, r, !(open_at(&work->points, 16 * r) || open_at(&work->points, 16 * r + 8)));
}
INLINE void lay_few(struct work *restrict work, int r, w8i in, w8i a, w8i b, w8i c) {
  put_light(&work->columns, 8 * r, in, (w8i[3]){a, b, c});
  close_if(work, r, !open_at(&work->columns, 8 * r));
}

// What there is of a floor, laid behind what the row has. Its columns are the row's
// own, or twice as wide.
INLINE void floor_of(const struct floor *restrict floor, const int16_t *restrict levels, struct work *restrict work, int row, int coarse, int twice) {
  const int each = 1 + coarse, many = (work->runs + coarse) / each, wide = work->wide;
  const struct lies lies = lies_in(floor, row);
  int16_t *restrict few = work->few;
#define OPEN(g) (row >= floor->begins[g] && !(work->closed[each * (g)] && work->closed[each * (g) + coarse]))
  for (int from = 0, to; from < many; from = to + 1) {
    for (to = from; to < many && OPEN(to); to++) {}
    if (to == from) continue;
    go_along(&lies, 8 * from, 8 * to, work->cells);
    int shaded = 0;
    for (int g = from; g < to; g++) {
#ifdef __ARM_NEON
      const int16x8x2_t both = vld2q_s16(work->cells + 16 * g);
      const w8i high = (w8i)both.val[0], light = (w8i)both.val[1];
#else
      const struct pairs both = w8_sides(w8_load(work->cells + 16 * g), w8_load(work->cells + 16 * g + 8));
      const w8i high = both.a, light = both.b;
#endif
      const w8i deep = depth_of(lies.plain, high, w8_load(floor->ups + 8 * g));
      const int is = w8_some(deep > w8(0));
      w8_keep(few + 8 * g, is ? edge_of(floor, deep) : w8(0));
      if (is) {
        w8i col[3];
        shade(floor, levels, deep, light, of_the_sun((const int16_t (*)[4])work->sun + each * (1 + twice) * g, 2, 8 * each * (1 + twice)), col);
        for (int n = 0; n < 3; n++) w8_keep(few + (n + 1) * wide + 8 * g, col[n]);
      } else if (shaded) {
        for (int n = 1; n < 4; n++) go_on(few + n * wide + 8 * g);
      }
      work->there[g] = (uint8_t)is, shaded = is;
    }
    // (The last point of them all is between the last column and the one after it.)
    few[8 * to] = edge_of(floor, depth_of(lies.plain, w8(work->cells[16 * to]), w8(floor->ups[8 * to])))[0];
    if (shaded) for (int n = 1; n < 4; n++) go_on(few + n * wide + 8 * to);
    for (int g = from; g < to; g++) {
      if (!work->there[g]) continue;
      if (!coarse) {
        if (work->closed[g]) continue;
        if (!twice || !work->whole[g]) {
          lay_few(work, g, w8_load(few + 8 * g), w8_load(few + wide + 8 * g), w8_load(few + 2 * wide + 8 * g), w8_load(few + 3 * wide + 8 * g));
        } else {
          struct pairs all[4];
          for (int n = 0; n < 4; n++) all[n] = w8_spread(few + n * wide + 8 * g);
          lay(work, g, all);
        }
        continue;
      }
      struct pairs all[4];
      for (int n = 0; n < 4; n++) all[n] = w8_spread(few + n * wide + 8 * g);
      for (int half = 0; half < 2; half++) {
        const int r = 2 * g + half;
        if (work->closed[r]) continue;
        if (!twice || !work->whole[r]) {
          if (half) lay_few(work, r, all[0].b, all[1].b, all[2].b, all[3].b);
          else lay_few(work, r, all[0].a, all[1].a, all[2].a, all[3].a);
        } else {
          struct pairs finer[4];
          for (int n = 0; n < 4; n++) finer[n] = w8_finer(half ? all[n].b : all[n].a, half ? w8(few[n * wide + 8 * g + 8]) : all[n].b);
          lay(work, r, finer);
        }
      }
    }
  }
#undef OPEN
}

#define IN_128THS(x) ((int)((x) * 128.0f + ((x) < 0 ? -0.5f : 0.5f)))

// The same of a peak, whose skyline is firm: at every point.
INLINE void peak_of(const struct peak *restrict peak, struct work *restrict work, float step, int twice) {
  const int each = twice ? 16 : 8;
  const struct light *light = twice ? &work->points : &work->columns;
  for (int r = peak->from_run; r < peak->to_run; r++) {
    if (peak->at - peak->tops[r] <= IN_128THS(-0.6f) || work->closed[r]) continue;
    if (twice && !work->whole[r]) make_whole(work, r);
    int open = 0;
    for (int i = each * r; i < each * (r + 1); i += 8) {
      const w8i in = w8_ease(w8_part(w8_less(w8(peak->at), w8_load(peak->rises + i)), IN_128THS(-0.6f), IN_128THS(1.3f)));
      const float x = s_max(s_min(peak->from + step * (float)i, 100.0f), -100.0f);
      const w8i aside = w8((int)(x * 256.0f)) + w8_times_by(ramp, (int16_t)(step * 2048.0f));
      const w8i side = w8_ease(w8_part(w8(0) - aside, -768, 1536));
      // Most points are all on one side of the line.
      w8i rock[2] = {{0}, {0}};
      for (int k = 0; k < 2; k++) {
        if ((k ? x + 7.0f * step < 0.0f : x >= 0.0f) || i < peak->from_rock[k] || i + 8 > peak->to_rock[k]) continue;
        const int on = i - peak->from_rock[k];
        w8b above, below;
        memcpy(&above, peak->rock[k][0] + on, 8), memcpy(&below, peak->rock[k][1] + on, 8);
        const uint8_t lower = (uint8_t)peak->lower, upper = (uint8_t)(128 - peak->lower);
        rock[k] = (w8i)w8_and_bytes(w8_bytes(above, (w8b){upper, upper, upper, upper, upper, upper, upper, upper}), below, (w8b){lower, lower, lower, lower, lower, lower, lower, lower});
      }
      const w8i bare = w8_pick(aside < w8(0), rock[0], rock[1]);
      const w4h away = w4_halves(peak->colors[0]), more = w4_halves(peak->colors[1]), darker = w4_halves(peak->colors[2]), darker_more = w4_halves(peak->colors[3]);
      w8i col[3];
#define OF(n) col[n] = w8_all(away, n) + w8_times_of(side, more, n) + w8_times(w8_all(darker, n) + w8_times_of(side, darker_more, n), bare);
      OF(0) OF(1) OF(2)
#undef OF
      put_light(light, i, in, col);
      open |= open_at(light, i);
    }
    if (twice) keep_first(work, r);
    close_if(work, r, !open);
  }
}

// The sky at a run's columns.
INLINE void sky_of(const struct sky *restrict sky, const struct work *restrict work, int r, int twice, w8i col[3]) {
  const int points = 8 * (1 + twice);
  const int16_t (*sun)[4] = (const int16_t (*)[4])work->sun + (1 + twice) * r;
  const w8i warm = of_the_sun(sun, 0, points);
  w8i white = of_the_sun(sun, 1, points);
  if (sky->most > 0 && some(&sky->high, points * r, twice)) {
    w8u high[2];
    if (twice) high[0] = read_half(&sky->high, points * r); else read_one(&sky->high, points * r, 0, high);
    const w8i cloud = w8_times_by((w8i)(high[0] >> 1), sky->most);
    white += cloud - w8_times(white, cloud);
  }
  for (int n = 0; n < 3; n++) {
    col[n] = w8(sky->plain[n]) + w8_times_by(warm, sky->warmer[n]);
    col[n] += w8_times(w8(sky->white[n]) - col[n], white);
  }
}

// What all goes over to, and the bound.
INLINE void finish(const struct sky *restrict sky, const struct bound *restrict bound, int r, w8i right, w8i col[3]) {
  if (r >= sky->from_right) for (int n = 0; n < 3; n++) col[n] += w8_times(w8(sky->aside[n]) - col[n], right);
  w8_bounded(bound, col);
}

// `n` points of a row, whole sixteens. There is `room` for what is worked out: thirteen
// numbers for every point, and 300 more.
INLINE void row_of(const uint8_t *restrict shown, const struct bound *restrict bound, const struct floor *restrict floors, const struct peak *restrict peaks, const struct sky *restrict sky, const int16_t *restrict levels, int row, int twice, int n, int16_t *restrict room, uint8_t *restrict rgba) {
  const int runs = n / (twice ? 16 : 8), wide = 8 * runs + 16, many = n / 8 + 6;
  struct work work = {.sun = (int16_t (*)[4])room, .runs = runs, .wide = wide, .open = runs};
  room += 4 * many;
  work.cells = room, room += 2 * wide, work.few = room, room += 4 * wide;
  work.columns = (struct light){room, wide}, room += 4 * wide;
  if (twice) work.points = (struct light){room, n}, room += 4 * n;
  uint8_t *restrict bytes = (uint8_t *)room;
  work.closed = bytes + 3 * wide, work.whole = work.closed + runs + 1, work.there = work.whole + runs + 1;
  memset(work.closed, 0, (size_t)(2 * runs + 2)), work.closed[runs] = 1;
  for (int i = 0; i < 8 * runs; i += 8) w8_keep(work.columns.of + i, w8(32767));
  memset(work.columns.of + wide, 0, 6 * (size_t)wide);
#ifdef __ARM_NEON
  int16x4_t here = vld1_s16(sky->sun[0]);
  for (int i = 0; i < many; i++) {
    const int16x4_t next = vld1_s16(sky->sun[i + 1]);
    vst1_s16(work.sun[i], vadd_s16(here, vqrdmulh_n_s16(vsub_s16(next, here), sky->past)));
    here = next;
  }
#else
  for (int i = 0; i < many; i++) for (int k = 0; k < 4; k++) work.sun[i][k] = (int16_t)(sky->sun[i][k] + (((sky->sun[i + 1][k] - sky->sun[i][k]) * sky->past + 16384) >> 15));
#endif
  for (int f = 0; f < FLOORS && work.open; f++) {
    // (The two farthest have the smallest heaps.)
    if (row >= floors[f].top && row < floors[f].until) {
      if (f < FLOORS - 2) floor_of(&floors[f], levels, &work, row, 1, twice);
      else floor_of(&floors[f], levels, &work, row, 0, twice);
    }
    if (behind[f] >= 0) peak_of(&peaks[behind[f]], &work, sky->step, twice);
  }
  int16_t *restrict light = work.columns.of + wide;
  for (int r = 0; r < runs; r++) {
    const int16_t *right = sky->right + 8 * r;
    // (The sky is worked out only where any of it is to be seen.)
    w8i col[3], above[3];
    if (!work.closed[r]) sky_of(sky, &work, r, twice, above);
    if (twice && work.whole[r]) {
      struct pairs all[3];
      if (!work.closed[r]) {
        w8i next[3];
        sky_of(sky, &work, r + 1, twice, next);
        for (int k = 0; k < 3; k++) all[k] = w8_finer(above[k], next[k]);
      }
      const struct pairs aside = r >= sky->from_right ? w8_spread(right) : (struct pairs){{0}, {0}};
      for (int half = 0; half < 2; half++) {
        const int16_t *of = work.points.of + 16 * r + 8 * half;
        const w8i left = w8_load(of);
        for (int k = 0; k < 3; k++) {
          col[k] = w8_load(of + (k + 1) * n);
          if (!work.closed[r]) col[k] += w8_times(half ? all[k].b : all[k].a, left);
        }
        finish(sky, bound, r, half ? aside.b : aside.a, col);
        w8_show(shown, col[0], col[1], col[2], rgba + 64 * r + 32 * half);
        if (!half) for (int k = 0; k < 3; k++) bytes[k * wide + 8 * r] = rgba[64 * r + k];
      }
      continue;
    }
    const w8i left = w8_load(work.columns.of + 8 * r);
    for (int k = 0; k < 3; k++) {
      col[k] = w8_load(light + k * wide + 8 * r);
      if (!work.closed[r]) col[k] += w8_times(above[k], left);
    }
    finish(sky, bound, r, r >= sky->from_right ? w8_load(right) : w8(0), col);
    if (twice) for (int k = 0; k < 3; k++) w8_shown(shown, col[k], bytes + k * wide + 8 * r);
    else w8_show(shown, col[0], col[1], col[2], rgba + 32 * r);
  }
  if (!twice) return;
  for (int k = 0; k < 3; k++) bytes[k * wide + 8 * runs] = bytes[k * wide + 8 * runs - 1];
  for (int r = 0; r < runs; r++) if (!work.whole[r]) w8_show_spread(bytes + 8 * r, wide, rgba + 64 * r);
}

void sonora_cloudsea(const uint8_t *restrict shown, const struct bound *restrict bound, const struct floor *restrict floors, const struct peak *restrict peaks, const struct sky *restrict sky, const int16_t *restrict levels, int row, int twice, int n, int16_t *restrict room, uint8_t *restrict rgba) {
  if (twice) row_of(shown, bound, floors, peaks, sky, levels, row, 1, n, room, rgba);
  else row_of(shown, bound, floors, peaks, sky, levels, row, 0, n, room, rgba);
}
