// SPDX-License-Identifier: AGPL-3.0-only

// The rows of Snow Globe, painted eight points at a time from the back of the
// picture to the front (../src/pictures/snowglobe.rs says what is where, and
// ../src/eights/snowglobe.rs hands it over).

#include "spread.h"
#include "more.h"

// A row being painted: the light of its points, all reds, then `wide` further
// on all greens, and then blues; and in the same way what is too small to
// matter to the type over it. There is room for eight points past the last.
struct paint { int16_t *col, *spark; int32_t wide; };

INLINE w8v3 at_of(const int16_t *restrict from, int wide, int i) { return (w8v3){w8_load(from + i), w8_load(from + wide + i), w8_load(from + 2 * wide + i)}; }
INLINE void keep_at(int16_t *restrict to, int wide, int i, w8v3 c) { w8_keep(to + i, c.x), w8_keep(to + wide + i, c.y), w8_keep(to + 2 * wide + i, c.z); }
INLINE w8v3 all_of(const int16_t c[3]) { return (w8v3){w8(c[0]), w8(c[1]), w8(c[2])}; }
INLINE w8v3 part_of(const int16_t c[3], w8i k) { return (w8v3){w8_times_by(k, c[0]), w8_times_by(k, c[1]), w8_times_by(k, c[2])}; }
INLINE w8v3 plus(w8v3 a, w8v3 b) { return (w8v3){a.x + b.x, a.y + b.y, a.z + b.z}; }
INLINE w8v3 less(w8v3 a, w8i k) { return (w8v3){a.x - w8_times(a.x, k), a.y - w8_times(a.y, k), a.z - w8_times(a.z, k)}; }
// Those of the next eight points that are among so many.
INLINE w8i among(int many) { return (w8i){0, 1, 2, 3, 4, 5, 6, 7} < w8(many); }
// How much of something there is where its edge is so near, `soft` to either
// side of it: all of it further in.
#define covers(in, soft) w8_ease(w8_part(in, -(soft), 2 * (soft)))

// The sky, and nothing on it yet. It is given at every eighth point of two
// rows, `part` of the way from the one to the other: so many places.
void sonora_snowglobe_sky(const struct paint *restrict to, const int16_t *restrict above, const int16_t *restrict below, int part, int places) {
  int16_t line[places];
  for (int c = 0; c < 3; c++) {
    int16_t *restrict col = to->col + c * to->wide;
    between(above + c * places, below + c * places, part, places, line);
    for (int i = 0; i < to->wide; i += 64) {
      w8i all[8];
      SPREAD(line + i / 8, 8, all);
      for (int k = 0; k < 8 && i + 8 * k < to->wide; k++) w8_keep(col + i + 8 * k, all[k]);
    }
  }
  for (int i = 0; i < 3 * to->wide; i += 8) w8_keep(to->spark + i, w8(0));
}

// The light about the windows, in the same way.
void sonora_snowglobe_glow(const struct paint *restrict to, const int16_t *restrict above, const int16_t *restrict below, int part, int places, const int16_t color[3]) {
  int16_t line[places];
  between(above, below, part, places, line);
  for (int i = 0; i < to->wide; i += 64) {
    const w8i here = w8_load(line + i / 8), next = w8_load(line + i / 8 + 1);
    if (!w8_some(here | next)) continue;
    w8i all[8];
    spread_8(here, next, all);
    for (int k = 0; k < 8 && i + 8 * k < to->wide; k++) keep_at(to->spark, to->wide, i + 8 * k, plus(at_of(to->spark, to->wide, i + 8 * k), part_of(color, all[k])));
  }
}

// A hill's snow, blue in the hollows: its color where it is darkest, what is
// added to that, the light along the top of it, and the light that what is
// behind it has to have for some to come through. Heights are in 64ths, and
// `ends` has where the line is highest and lowest in each eight points.
struct slope { int16_t dark[3], more[3], top[3], behind[3]; };
void sonora_snowglobe_snow(const struct paint *restrict to, const struct slope *restrict hill, const int16_t *restrict line, const int16_t (*restrict ends)[2], int y, const int16_t *restrict uneven, const int16_t *restrict top) {
  const w8v3 dark = all_of(hill->dark), behind = all_of(hill->behind);
  const w8i none = w8(0);
  for (int i = 0; i < to->wide; i += 8, uneven++, ends++) {
    if (y <= ends[0][0] - 51) continue;
    const w8i over = w8(y) - w8_load(line + i);
    w8i k = w8_ramp(uneven[0], uneven[1]);
    if (y < ends[0][1] + 5760) k -= w8_times_by(w8_ease(w8_part(over, 0, 5760)), P15(0.24f)); else k -= w8(P15(0.24f));
    w8v3 white = plus(dark, part_of(hill->more, k));
    if (y < ends[0][1] + 2048) {
      const w8i near = over < w8(2048);
      white = plus(white, part_of(hill->top, w8_from(top, (w8_greatest(over + w8(52), none) >> 2) & near) & near));
    }
    // What there was before the hill, its windows' light too, stays on it.
    const w8v3 was = at_of(to->col, to->wide, i);
    white.x += w8_greatest(was.x - behind.x, none) >> 2;
    white.y += w8_greatest(was.y - behind.y, none) >> 2;
    white.z += w8_greatest(was.z - behind.z, none) >> 2;
    if (y < ends[0][1] + 51) {
      const w8i within = covers(over, 51);
      keep_at(to->col, to->wide, i, w8_mix3(was, white, within));
      keep_at(to->spark, to->wide, i, less(at_of(to->spark, to->wide, i), within));
    } else {
      keep_at(to->col, to->wide, i, white);
      keep_at(to->spark, to->wide, i, (w8v3){none, none, none});
    }
  }
}

INLINE void lay(const struct paint *restrict to, int i, w8v3 color, w8i cover) {
  keep_at(to->col, to->wide, i, w8_mix3(at_of(to->col, to->wide, i), color, cover));
  keep_at(to->spark, to->wide, i, less(at_of(to->spark, to->wide, i), cover));
}

// A row of a fir, from one point on: how far each is from the middle of it,
// and how wide it is there, in 128ths; and how much snow there would be on it
// were the noise nothing, in 8192nds.
struct fir { struct even across, x, snow; int32_t y, wide, from, many; };
void sonora_snowglobe_fir(const struct paint *restrict to, const uint32_t *restrict corners, const int16_t colors[2][3], const struct fir *restrict fir) {
  const struct easing ease = w8_easing();
  const w8i across_by = w8_even_by(fir->across), x_by = w8_even_by(fir->x), snow_by = w8_even_by(fir->snow);
  const w8v3 green = all_of(colors[0]), white = all_of(colors[1]);
  for (int i = 0; i < fir->many; i += 8) {
    const w8i cover = covers(w8(fir->wide) - w8_size(w8_even(fir->across, across_by, i)), 102) & among(fir->many - i);
    const w8i noise = w8_noise(corners, ease, (w8u)w8_even(fir->x, x_by, i), (w8u)w8(fir->y));
    const w8i snow = w8_ease(w8_part(w8_more(w8_even(fir->snow, snow_by, i), w8_times_by(noise, P15(0.4f * 8192.0f / ALL_NOISE))), 3441, 2703));
    lay(to, fir->from + i, w8_mix3(green, white, snow), cover);
  }
}

// A row of a house, in 128ths of its own units: how far out its walls and its
// roof go there, its chimney, the snow on it, and its windows, of which
// `lit` says for either side whether there is light in them.
struct house {
  struct even across, waves;
  int16_t wall[3], white[3], dim[3], lamp[3];
  int16_t wide, foot, roof, high, chimney, stack, cap, snowy, side, pane, bar, lit[2];
  int32_t from, many;
};
void sonora_snowglobe_house(const struct paint *restrict to, const struct house *restrict house) {
  const w8i across_by = w8_even_by(house->across), waves_by = w8_even_by(house->waves);
#define UNITS(x) ((int)((x) * 128.0f + 0.5f))
  for (int i = 0; i < house->many; i += 8) {
    const int at = house->from + i;
    const w8i x = w8_even(house->across, across_by, i), side = w8_size(x), here = among(house->many - i);
    const w8i by = w8_size(x - w8(house->chimney));
    const w8i slope = w8_times_by(side, P15(0.684f)) - w8(house->roof), roof = w8_greatest(slope, w8(house->high));
    const w8i wall = w8_greatest(side - w8(house->wide), w8(house->foot)), chimney = w8_greatest(by - w8(UNITS(3.4f)), w8(house->stack));
    lay(to, at, all_of(house->wall), covers(-w8_least(w8_least(wall, roof), chimney), 90) & here);
    w8v3 col = at_of(to->col, to->wide, at);
    if (house->snowy) {
      const w8i cap = w8_greatest(by - w8(UNITS(4.4f)), w8(house->cap));
      const w8i under = -(slope + w8(UNITS(4.6f)) + w8_times_by(w8_sine(w8_even(house->waves, waves_by, i)), UNITS(0.5f)));
      col = w8_mix3(col, all_of(house->white), covers(-w8_least(w8_greatest(roof, under), cap), 90) & here);
      keep_at(to->col, to->wide, at, col);
    }
    if (house->bar) {
      const w8i lit = w8_pick(x > w8(0), w8(house->lit[1]), w8(house->lit[0])) & here;
      const w8i off = w8_size(side - w8(house->side)), pane = w8_greatest(off - w8(UNITS(3.9f)), w8(house->pane));
      const w8i bars = w8_greatest(w8_ease(w8_part(off, UNITS(0.35f), UNITS(0.55f))), w8(P15(0.35f)));
      const w8i light = w8_times_by(w8_times(w8_ease(w8_part(-pane, -90, 166)), bars), house->bar) & lit;
      if (!w8_some(light)) continue;
      keep_at(to->col, to->wide, at, w8_mix3(col, all_of(house->dim), light));
      keep_at(to->spark, to->wide, at, plus(at_of(to->spark, to->wide, at), part_of(house->lamp, light)));
    }
  }
#undef UNITS
}

// How much there is of something so far from its middle, in 4096ths of how
// wide it is.
INLINE w8i in_bell(const int16_t *restrict bell, w8i part) { return w8_from(bell, w8_least(w8_size(part), w8(20479)) >> 5); }

// Smoke going over a row, and the light from the windows on the snow before a
// house, which begins at a hill's line.
struct smoke { struct even part, x; int32_t y, from, many; int16_t color[3], strong; };
void sonora_snowglobe_smoke(const struct paint *restrict to, const uint32_t *restrict corners, const int16_t *restrict bell, const struct smoke *restrict smoke) {
  const struct easing ease = w8_easing();
  const w8i part_by = w8_even_by(smoke->part), x_by = w8_even_by(smoke->x);
  const w8v3 color = all_of(smoke->color);
  for (int i = 0; i < smoke->many; i += 8) {
    const int at = smoke->from + i;
    const w8i much = w8_times_by(in_bell(bell, w8_even(smoke->part, part_by, i)), smoke->strong) & among(smoke->many - i);
    const w8i noise = w8_noise(corners, ease, (w8u)w8_even(smoke->x, x_by, i), (w8u)w8(smoke->y));
    const w8i there = 2 * w8_times(much, w8(P15(0.25f)) + w8_times_by(noise, P15(0.35f * 32768.0f / ALL_NOISE)));
    keep_at(to->col, to->wide, at, w8_mix3(at_of(to->col, to->wide, at), color, there));
  }
}
void sonora_snowglobe_spill(const struct paint *restrict to, const int16_t *restrict bell, const int16_t color[3], struct even part, const int16_t *restrict line, int y, int from, int many) {
  const w8i part_by = w8_even_by(part);
  for (int i = 0; i < many; i += 8) {
    const w8i there = ~(w8(y) < w8_load(line + from + i)) & among(many - i);
    if (!w8_some(there)) continue;
    keep_at(to->col, to->wide, from + i, plus(at_of(to->col, to->wide, from + i), part_of(color, in_bell(bell, w8_even(part, part_by, i)) & there)));
  }
}

// The row as it is shown. `keep`, if it is there, is what each point has of
// its light besides all of it, and after `wide` of those what it has so of
// the light apart.
void sonora_snowglobe_show(const struct paint *restrict to, const int16_t *restrict keep, const uint8_t *restrict shown, const int16_t *restrict held, int knee, int day, int n, uint8_t *restrict rgba) {
  for (int i = 0; i < n; i += 8, rgba += 32) {
    w8v3 col = at_of(to->col, to->wide, i), spark = at_of(to->spark, to->wide, i);
    if (keep) {
      const w8i k = w8_load(keep + i), l = w8_load(keep + to->wide + i);
      col.x += w8_times(col.x, k), col.y += w8_times(col.y, k), col.z += w8_times(col.z, k);
      spark.x += w8_times(spark.x, l), spark.y += w8_times(spark.y, l), spark.z += w8_times(spark.z, l);
    }
    show(shown, held, knee, day, col, &spark, 0, 0, rgba);
  }
}
