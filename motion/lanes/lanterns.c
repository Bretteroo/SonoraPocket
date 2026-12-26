// SPDX-License-Identifier: AGPL-3.0-only

// The rows of lanterns (../src/pictures/lanterns.rs says how they are laid
// out). How far a point is from a lantern is told in lanterns: a near one is
// two high, and a far one is as far from its middle to its side.

#include "more.h"

enum { FINE = 1024, BODY = 128, GLOW = 2410, LINES = 640, HALVES = 288, ROUND = 1024, LIT = 800, PAD = 16, PHASES = 16 };

// A square of the sky for a lantern far off: where in it the lantern is, in
// 32768ths; how bright it is, which one that isn't there is not at all; and how
// many times as large as the lantern its square is, in 1024ths.
struct square { int16_t at[2], bright, larger; };

// The tables (../src/pictures/lanterns.rs has what each goes by), and the
// colors of a glow and of a flame.
struct tables {
  const int16_t *far, *body, *near, *lines, *across, *round, *paper;
  int16_t glow[4], flame[4];
};

// A row of the squares of one size: how many, where the first begins, in
// 65536ths of a point, and how wide each is; how much of one a point is, in
// 32768ths; how much of a glow there is by how far a point is from its sides,
// `line` to each sixteenth of a point that a square can begin at; how far down
// them the row is, and how much of a glow there is so far down; and how bright a
// glow and a flame are in this row.
struct squares { const struct square *at; int32_t many, left, wide, each, line; const int16_t *sides; int16_t down, side, glow, flame; };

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
// A flame, by how far across and down a point is times themselves.
INLINE w8i far_flame(const struct tables *restrict tables, w8i xx, w8i yy) {
  xx = w8_least(xx, w8(4 * BODY)), yy = w8_least(yy, w8(4 * BODY));
  return w8_from(tables->body, w8_least(w8_more(xx + (xx >> 1) + (xx >> 4), w8_by(yy, 0.81f)), w8(BODY)));
}

static void lay_squares(const struct tables *restrict tables, const struct squares *restrict of, int n, const struct amounts *restrict to) {
  const w8i side = w8(of->side);
  for (int k = 0; k < of->many; k++) {
    const struct square *square = of->at + k;
    if (!square->bright) continue;
    const int down = ((of->down - square->at[1]) * square->larger) >> 14;
    if (down > 28000 || down < -28000) continue;
    const int left = of->left + k * of->wide, first = (left + 65535) >> 16, last = (left + of->wide) >> 16;
    if (last < 0 || first >= n) continue;
    const int part = (first << 16) - left, yy = (down * down) >> 15;
    const int16_t *restrict sides = of->sides + (part >> 12) * of->line + PAD - first;
    // How far across it the row's first point is, and how much on each is.
    const struct even across = {(int32_t)((uint32_t)((int)(((int64_t)part * of->each) >> 16) - square->at[0]) * (uint32_t)square->larger * 4u - (uint32_t)first * ((uint32_t)of->each * square->larger * 4u)), (int32_t)((uint32_t)of->each * square->larger * 4u)};
    const w8i by = w8_even_by(across), high = w8(yy);
    const int16_t glow = (int16_t)((square->bright * of->glow) >> 15);
    const int end = last < n - 1 ? last >> 3 : (n - 1) >> 3;
    for (int b = first > 0 ? first >> 3 : 0; b <= end; b++) {
      const w8i x = w8_even(across, by, 8 * b);
      const w8i there = w8_least(w8_load(sides + 8 * b), side);
      add(to->glow + b, to->marks + b, A_GLOW, w8_times_by(w8_times(far_glow(tables, w8_more(w8_squared(x), high)), there), glow));
    }
    if (yy < 160) {
      // Its flame is a few points across.
      const int middle = left + (int)(((int64_t)square->at[0] * of->wide) >> 15);
      const int reach = (int)(((int64_t)of->wide * 820) / square->larger);
      const int from = (middle - reach) >> 16, until = (middle + reach + 65535) >> 16;
      const int16_t flame = (int16_t)((square->bright * of->flame) >> 15);
      for (int b = from > 0 ? from >> 3 : 0; b <= until >> 3 && b < n >> 3; b++) {
        const w8i x = w8_even(across, by, 8 * b);
        add(to->flame + b, to->marks + b, A_FLAME, w8_times_by(far_flame(tables, w8_squared(x), high), flame));
      }
    }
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
void sonora_lanterns_sky(const uint8_t *restrict shown, const struct bound *restrict bound, const struct tables *restrict tables, const struct squares *restrict squares, const struct lamp *restrict lamps, const struct hung *restrict hung, int many, const int16_t *restrict behind, const int16_t *restrict hills, int high, const int16_t *restrict ground, int n, w8i *restrict room, uint8_t *restrict marks, uint8_t *restrict rgba) {
  const int blocks = n / 8;
  const struct amounts amounts = {room, room + blocks, room + 2 * blocks, room + 3 * blocks, room + 4 * blocks, marks};
  memset(marks, 0, (size_t)blocks);
  for (int k = 0; k < 2; k++) if (squares[k].glow) lay_squares(tables, squares + k, n, &amounts);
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

// The squares of one size as the lake shows them: `wide` to a row, `fine` places
// to each, as a power of two; how many of those it is to a 64th across and to a
// 128th down, from where on, and how much farther across for each 128th down.
struct mirrored { const struct square *at; int32_t wide, last, fine; int16_t across, down, aslant, from[2], unused; };

// The lake: how the water stands at each point of a row, of two kinds of ripple,
// as which corner of it is before the point, and how far past that it is.
struct lake {
  const int16_t *corner[2], *past[2];
  // What the sky is at every quarter of one down, and how bright the smaller of
  // the far ones are there.
  const int16_t *skies;
  int16_t glow[2], flame[2];
};

// A row of it: the corners of both, how far they move what is seen, across in
// 64ths and down in 128ths, where the row's points would show without, how bright
// all is, and the lamps that can be seen, and in which blocks.
struct seen { int32_t lamp, from, to; };
struct water { struct mirrored far[2]; const int16_t *line[2]; int16_t sway[2]; struct even across; int32_t down; int16_t much, unused; const struct seen *seen; int32_t many; };

INLINE void far_in_lake(const struct tables *restrict tables, const struct mirrored *restrict of, w8i x, w8i y, w8i bright, int16_t glow, int16_t flame, const struct amounts *restrict to) {
  const w8i gx = w8_times_by(x, of->across) + w8_times_by(y, of->aslant) + w8(of->from[0]), gy = w8_times_by(y, of->down) + w8(of->from[1]);
  const w8i within = w8((1 << of->fine) - 1);
  const int up = 15 - of->fine;
  const w8i fx = (gx & within) * w8(1 << up), fy = (gy & within) * w8(1 << up);
  const w8i cell = (of->fine == 9 ? gy >> 9 : gy >> 10) * w8(of->wide) + (of->fine == 9 ? gx >> 9 : gx >> 10);
  const struct fours square = w8_four_from((const int16_t *)of->at, w8_least_whole(cell, w8(of->last)));
  if (!w8_some(square.c > w8(0))) return;
  const w8i dx = w8_shifted(w8_times(fx - square.a, square.d), 1), dy = w8_shifted(w8_times(fy - square.b, square.d), 1);
  const w8i xx = w8_squared(dx), yy = w8_squared(dy), off = w8_more(xx, yy);
  const w8i side = w8_least(w8_least(fx, w8(32767) - fx), w8_least(fy, w8(32767) - fy)), much = w8_times(square.c, bright);
  add(to->glow, to->marks, A_GLOW, w8_times_by(w8_times(w8_times(far_glow(tables, off), w8_ease(w8_part(side, 0, 7209))), much), glow));
  if (w8_some(off < w8(160))) add(to->flame, to->marks, A_FLAME, w8_times_by(w8_times(far_flame(tables, xx, yy), much), flame));
}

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
    far_in_lake(tables, water->far, x, y, sky.d, lake->glow[0], lake->flame[0], &amounts);
    far_in_lake(tables, water->far + 1, x, y, w8(32767), lake->glow[1], lake->flame[1], &amounts);
    for (const struct seen *seen = water->seen; seen < water->seen + water->many; seen++) if (i >= 8 * seen->from && i < 8 * seen->to) lamp_in_lake(tables, lamps + seen->lamp, x, y, &amounts);
    put_together(tables, &amounts, 0, col, spark);
    for (int c = 0; c < 3; c++) col[c] = w8_times_by(col[c], water->much), spark[c] = w8_by(spark[c], 0.3f);
    w8_put(shown, bound, col, spark, rgba);
  }
}
