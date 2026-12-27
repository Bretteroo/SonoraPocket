// SPDX-License-Identifier: AGPL-3.0-only

// The rows of lanterns (../src/pictures/lanterns.rs says how they are laid
// out). How far a point is from a lantern is told in lanterns: a near one is
// two high, and a far one is as far from its middle to its side.

#include "more.h"

enum { FINE = 1024, BODY = 128, GLOW = 2410, LINES = 640, HALVES = 288, ROUND = 1024, LIT = 800 };

// The tables (../src/pictures/lanterns.rs has what each goes by), and the
// colors of a glow and of a flame.
struct tables {
  const int16_t *far, *body, *near, *lines, *across, *round, *paper;
  int16_t glow[4], flame[4];
};

// A lantern far off in a row of the sky: how far its points are from its middle,
// of as far as its glow goes, in 8192ths, from the first of its blocks of eight
// on; how far down from there the row is, times itself; that way of its glow in
// lanterns, times itself, in 128ths; how bright its glow and its flame are here;
// and its blocks, and those its flame is in.
struct far { struct even across; int16_t down, over, glow, flame; int32_t from, to, burns, burnt; };

// A near lantern: how bright its glow is, its light, and its paper, and how much
// it shines past the bound; how sharp its edge is; and for the lake, where it is,
// in 64ths, and how it is turned.
struct lamp { int16_t glow, light, much, shine, edge, at[2], turned[2], unused; };

// One that is in a row: which, how far from its middle its points are, as a glow
// goes, from the first of its blocks of eight points on, times itself and more
// by `off`; the first and the last of its points; the blocks its paper is in;
// and where on it those are, across and down, from the first of them on.
struct hung { int32_t lamp; struct even out; int32_t off, first, last, from, to; struct even x, y; };

// What there is of each thing in a row of the sky, a block of eight points after
// another, and what there is anything of in each block.
struct amounts { w8i *restrict glow, *restrict flame, *restrict near, *restrict shine, *restrict paper; uint8_t *restrict marks; };
enum { A_GLOW = 1, A_FLAME = 2, NEAR = 4, PAPER = 8 };

INLINE void add(w8i *restrict to, uint8_t *restrict mark, int bit, w8i much) {
  if (*mark & bit) *to = w8_more(*to, much); else *to = much, *mark |= (uint8_t)bit;
}

// A glow, by how far off a point is times itself, in 128ths.
INLINE w8i far_glow(const struct tables *restrict tables, w8i off) {
  return w8_from(tables->far, w8_pick(off < w8(FINE), off, w8(FINE - FINE / 16) + (off >> 4)));
}
// A flame, by how far across and down a point is times themselves, in 128ths.
INLINE w8i far_flame(const struct tables *restrict tables, w8i xx, w8i yy) {
  xx = w8_least(xx, w8(4 * BODY)), yy = w8_least(yy, w8(4 * BODY));
  return w8_from(tables->body, w8_least(w8_more(xx + (xx >> 1) + (xx >> 4), w8_by(yy, 0.81f)), w8(BODY)));
}
// How much of its glow there is, from how far a point is times itself: it is
// gone where that comes to one.
INLINE w8i far_light(const struct tables *restrict tables, w8i off, int16_t over) {
  return w8_times(far_glow(tables, w8_times_by(off, over)), w8_squared(w8(32767) - off));
}

static void lay_far(const struct tables *restrict tables, const struct far *restrict of, const struct amounts *restrict to) {
  const w8i by = w8_even_by(of->across), down = w8(of->down);
  for (int b = of->from; b < of->to; b++) {
    const w8i xx = w8_squared(4 * w8_least(w8_size(w8_even(of->across, by, 8 * (b - of->from))), w8(8191)));
    add(to->glow + b, to->marks + b, A_GLOW, w8_times_by(far_light(tables, w8_more(xx, down), of->over), of->glow));
    if (b >= of->burns && b < of->burnt) add(to->flame + b, to->marks + b, A_FLAME, w8_times_by(far_flame(tables, w8_times_by(xx, of->over), w8_times_by(down, of->over)), of->flame));
  }
}

// A near lantern's paper, by how far across it a point is and how far down it,
// in 8192ths: how much of the point is in it, its color, and how much it shines.
struct paper { w8i in, color[3], shine; };
static __attribute__((noinline)) struct paper paper_at(const struct tables *restrict tables, const struct lamp *restrict lamp, w8i x, w8i y) {
  const w8i off = w8_size(x);
  const struct fours line = w8_four_from(tables->lines, w8_least(w8_greatest(w8_more(y, w8(10240)), w8(0)) >> 5, w8(LINES - 1)));
  const struct fours across = w8_four_from(tables->across, w8_least(off >> 5, w8(HALVES - 1)));
  // A bag, open below, and wider at its crown than at its mouth.
  const w8i past = w8_greatest(w8_less(off, line.a), w8_greatest(w8_less(across.b, y), w8_less(y, across.c)));
  const w8i in = w8_ease(w8_greatest(w8_less(w8(16384), w8_shifted(w8_times_by(past, lamp->edge), 7)), w8(0)));
  const w8i shade = w8_from(tables->round, w8_least(w8_times(off, line.b) >> 1, w8(ROUND)));
  const w8i lit = w8_times_by(w8_times(line.c + w8_times(line.d, across.a), shade), lamp->light);
  const struct fours paper = w8_four_from(tables->paper, w8_least(lit >> 5, w8(LIT - 1)));
  const w8i much = w8_times_by(in, lamp->much);
  return (struct paper){in, {w8_times(paper.a, much), w8_times(paper.b, much), w8_times(paper.c, much)}, w8_times(w8_times_by(in, lamp->shine), paper.d)};
}

INLINE void add_paper(const struct amounts *restrict to, int b, const struct paper *restrict paper) {
  if (to->marks[b] & PAPER) {
    for (int c = 0; c < 3; c++) to->paper[3 * b + c] = w8_more(to->paper[3 * b + c], paper->color[c]);
    to->shine[b] = w8_more(to->shine[b], paper->shine);
  } else {
    for (int c = 0; c < 3; c++) to->paper[3 * b + c] = paper->color[c];
    to->shine[b] = paper->shine, to->marks[b] |= PAPER;
  }
}

static void lay_lamp(const struct tables *restrict tables, const struct lamp *restrict lamp, const struct hung *restrict hung, const struct amounts *restrict to) {
  const w8i by = w8_even_by(hung->out), off = w8(hung->off), count = {0, 1, 2, 3, 4, 5, 6, 7};
  const w8i bx = w8_even_by(hung->x), down = w8_even_by(hung->y);
  const int start = hung->first >> 3;
  for (int b = start; b <= hung->last >> 3; b++) {
    const w8i u = w8_even(hung->out, by, 8 * (b - start));
    w8i glow = w8_times_by(w8_from(tables->near, w8_least(w8_more(w8_squared(u), off) >> 2, w8(GLOW - 1))), lamp->glow);
    if (8 * b < hung->first || 8 * b + 7 > hung->last) {
      const w8i i = w8(8 * b) + count;
      glow &= (i >= w8(hung->first)) & (i <= w8(hung->last));
    }
    if (b >= hung->from && b < hung->to) {
      const int at = 8 * (b - hung->from);
      const struct paper paper = paper_at(tables, lamp, w8_even(hung->x, bx, at), w8_even(hung->y, down, at));
      glow = w8_times(glow, w8(32767) - paper.in);
      add_paper(to, b, &paper);
    }
    add(to->near + b, to->marks + b, NEAR, glow);
  }
}

// The colors of a block, and what of them is past the bound.
INLINE void put_together(const struct tables *restrict tables, const struct amounts *restrict of, int b, w8i col[3], w8i spark[3]) {
  const int mark = of->marks[b];
  for (int c = 0; c < 3; c++) {
    spark[c] = w8(0);
    if (mark & (A_GLOW | A_FLAME)) {
      w8i far = mark & A_GLOW ? w8_times_by(of->glow[b], tables->glow[c]) : w8(0);
      if (mark & A_FLAME) far += w8_times_by(of->flame[b], tables->flame[c]);
      col[c] += far, spark[c] = w8_by(far, 0.3f);
    }
    if (mark & NEAR) col[c] = w8_more(col[c], w8_times_by(of->near[b], tables->glow[c]));
    if (mark & PAPER) col[c] = w8_more(col[c], of->paper[3 * b + c]), spark[c] += w8_times_by(of->shine[b], tables->flame[c]);
  }
}

// `n` points, whole eights, of a row of the sky. `behind` is what it is where
// nothing is on it; `hills`, if the land comes into the row, how far down each of
// its points begins, in 512ths, `high` being how far down the row is; and
// `ground` is its color. There is room for seven numbers for each point in
// `room`, and for a mark for each block in `marks`.
void sonora_lanterns_sky(const uint8_t *restrict shown, const struct bound *restrict bound, const struct tables *restrict tables, const struct far *restrict far, int fars, const struct lamp *restrict lamps, const struct hung *restrict hung, int many, const int16_t *restrict behind, const int16_t *restrict hills, int high, const int16_t *restrict ground, int n, w8i *restrict room, uint8_t *restrict marks, uint8_t *restrict rgba) {
  const int blocks = n / 8;
  const struct amounts amounts = {room, room + blocks, room + 2 * blocks, room + 3 * blocks, room + 4 * blocks, marks};
  memset(marks, 0, (size_t)blocks);
  for (int k = 0; k < fars; k++) lay_far(tables, far + k, &amounts);
  for (int k = 0; k < many; k++) lay_lamp(tables, lamps + hung[k].lamp, hung + k, &amounts);
  const w8i none[3] = {w8(0), w8(0), w8(0)}, all[3] = {w8(behind[0]), w8(behind[1]), w8(behind[2])}, land[3] = {w8(ground[0]), w8(ground[1]), w8(ground[2])};
  uint8_t plain[32], earth[32];
  memset(plain, 255, 32), memset(earth, 255, 32);
  w8_put(shown, bound, all, none, plain);
  if (hills) w8_put(shown, bound, land, none, earth);
  for (int b = 0; b < blocks; b++, rgba += 32) {
    w8i under = w8(0);
    int some = 0;
    if (hills) {
      under = w8_greatest(w8_more(w8(16384), w8_shifted(w8_by(w8_less(w8(high), w8_load(hills + 8 * b)), 32768.0f / 1.4f / 512.0f / 64.0f), 6)), w8(0));
      if (!w8_some(under < w8(32767))) {
        memcpy(rgba, earth, 32);
        continue;
      }
      some = w8_some(under > w8(0));
    }
    if (!marks[b] && !some) {
      memcpy(rgba, plain, 32);
      continue;
    }
    w8i col[3] = {all[0], all[1], all[2]}, spark[3];
    put_together(tables, &amounts, b, col, spark);
    if (some) {
      under = w8_ease(under);
      for (int c = 0; c < 3; c++) col[c] = w8_mix(col[c], land[c], under), spark[c] = w8_times(spark[c], w8(32767) - under);
    }
    w8_put(shown, bound, col, spark, rgba);
  }
}

// A lantern far off as the lake shows it: where it is, in 64ths across and in
// 128ths down; the way of its glow in lanterns, times itself, in 128ths; how
// bright its glow and its flame are; whether it is of the larger ones; and the
// blocks it can be seen in.
struct dipped { int16_t at[2], over, glow, flame, large; int32_t from, to; };

// The lake: how the water stands at each point of a row, of two kinds of ripple,
// as which corner of it is before the point, and how far past that it is.
struct lake {
  const int16_t *corner[2], *past[2];
  // What the sky is at every quarter of one down, and how bright the smaller of
  // the far ones are there.
  const int16_t *skies;
};

// A row of it: the corners of both, how far they move what is seen, across in
// 64ths and down in 128ths, where the row's points would show without, how bright
// all is, and the lamps that can be seen, and in which blocks.
struct seen { int32_t lamp, from, to; };
struct water { const int16_t *line[2]; int16_t sway[2]; struct even across; int32_t down; int16_t much, unused; const struct dipped *far; const struct seen *seen; int32_t fars, many; };

// How far off, of as far as a glow goes: that is 9 for the smaller ones, and 17
// for the larger, told in 64ths, or in 128ths.
#define OF_WAY(off, up, large) ({ \
  const w8i way_ = large ? w8_least(off, w8(17 * 64 << (4 - up))) << up : w8_least(off, w8(9 * 64 << (5 - (up + 1)))) << (up + 1); \
  way_ + w8_times_by(way_, large ? 28900 : 25470); })
INLINE void far_in_lake(const struct tables *restrict tables, const struct dipped *restrict of, w8i x, w8i y, w8i bright, const struct amounts *restrict to) {
  const w8i dx = w8_size(w8_less(x, w8(of->at[0]))), dy = w8_size(w8_less(y, w8(of->at[1])));
  const w8i xx = w8_squared(OF_WAY(dx, 4, of->large)), yy = w8_squared(OF_WAY(dy, 3, of->large)), off = w8_more(xx, yy);
  if (!w8_some(off < w8(32500))) return;
  w8i glow = w8_times_by(far_light(tables, off, of->over), of->glow);
  if (!of->large) glow = w8_times(glow, bright);
  add(to->glow, to->marks, A_GLOW, glow);
  const w8i ax = w8_times_by(xx, of->over), ay = w8_times_by(yy, of->over);
  if (!w8_some(w8_more(ax, ay) < w8(160))) return;
  w8i flame = w8_times_by(far_flame(tables, ax, ay), of->flame);
  if (!of->large) flame = w8_times(flame, bright);
  add(to->flame, to->marks, A_FLAME, flame);
}
#undef OF_WAY

INLINE void lamp_in_lake(const struct tables *restrict tables, const struct lamp *restrict lamp, w8i x, w8i y, const struct amounts *restrict to) {
  const w8i dx = w8_less(x, w8(lamp->at[0])), dy = w8_less(y >> 1, w8(lamp->at[1]));
  const w8i across = w8_shifted(w8_less(w8_times_by(dx, lamp->turned[0]), w8_times_by(dy, lamp->turned[1])), 3);
  const w8i down = w8_shifted(w8_more(w8_times_by(dx, lamp->turned[1]), w8_times_by(dy, lamp->turned[0])), 3);
  const w8i here = (w8_size(across) <= w8(13107)) & (w8_size(down) <= w8(13926));
  if (!w8_some(here)) return;
  const w8i low = w8_by(down, 0.86f);
  w8i glow = here & w8_times_by(w8_from(tables->near, w8_least(w8_more(w8_squared(across), w8_squared(low)) >> 2, w8(GLOW - 1))), lamp->glow);
  if (w8_some((w8_size(across) < w8(3800)) & (down > w8(-4750)) & (down < w8(4450)))) {
#define TWICE(v) 2 * w8_least(w8_greatest(v, w8(-16000)), w8(16000))
    const struct paper paper = paper_at(tables, lamp, TWICE(across), TWICE(down));
#undef TWICE
    glow = w8_times(glow, w8(32767) - paper.in);
    add_paper(to, 0, &paper);
  }
  add(to->near, to->marks, NEAR, glow);
}

// `n` points, whole eights, of a row of the lake.
void sonora_lanterns_lake(const uint8_t *restrict shown, const struct bound *restrict bound, const struct tables *restrict tables, const struct lake *restrict lake, const struct lamp *restrict lamps, const struct water *restrict water, int n, uint8_t *restrict rgba) {
  const w8i by = w8_even_by(water->across);
  for (int i = 0; i < n; i += 8, rgba += 32) {
    w8i ripple[2];
    for (int k = 0; k < 2; k++) {
      const struct pairs side = w8_pairs_from(water->line[k], w8_load(lake->corner[k] + i));
      ripple[k] = w8_times_by(w8_mix(side.a, side.b, w8_load(lake->past[k] + i)), water->sway[k]);
    }
    const w8i x = w8_even(water->across, by, i) + ripple[0], y = w8(water->down) + ripple[1];
    const struct fours sky = w8_four_from(lake->skies, (w8i)(((w8u)y + 18944) >> 5));
    w8i amount[7], col[3] = {sky.a, sky.b, sky.c}, spark[3];
    uint8_t mark = 0;
    const struct amounts amounts = {amount, amount + 1, amount + 2, amount + 3, amount + 4, &mark};
    for (const struct dipped *far = water->far; far < water->far + water->fars; far++) if (i >= 8 * far->from && i < 8 * far->to) far_in_lake(tables, far, x, y, sky.d, &amounts);
    for (const struct seen *seen = water->seen; seen < water->seen + water->many; seen++) if (i >= 8 * seen->from && i < 8 * seen->to) lamp_in_lake(tables, lamps + seen->lamp, x, y, &amounts);
    put_together(tables, &amounts, 0, col, spark);
    for (int c = 0; c < 3; c++) col[c] = w8_times_by(col[c], water->much), spark[c] = w8_by(spark[c], 0.3f);
    w8_put(shown, bound, col, spark, rgba);
  }
}
