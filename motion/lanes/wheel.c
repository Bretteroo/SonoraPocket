// SPDX-License-Identifier: AGPL-3.0-only

// The rows of pictures that go about the middle of the wheel (wheel.h).

#include "wheel.h"

// Goes over the points of a row from one on up to another, eight at a time,
// and puts down those of them that are asked for: what it is given finishes
// eight, from the place `i`, into `out`.
#define EIGHTS(...) \
  for (int i = from & ~7; i < to; i += 8) { \
    uint8_t some[32]; \
    const int whole = i >= from && i + 8 <= to; \
    uint8_t *const out = whole ? rgba + 4 * i : some; \
    __VA_ARGS__; \
    if (!whole) for (int k = 0; k < 8; k++) if (i + k >= from && i + k < to) memcpy(rgba + 4 * (i + k), some + 4 * k, 3); \
  }

// What there is of noise at eight points, given at every second one.
INLINE w8i of_halves(const int16_t *v) {
#ifdef __ARM_NEON
  const int16x8_t all = vld1q_s16(v);
  const int16x4_t here = vget_low_s16(all);
  const int16x4x2_t both = vzip_s16(here, vhadd_s16(here, vget_low_s16(vextq_s16(all, all, 1))));
  return (w8i)vcombine_s16(both.val[0], both.val[1]);
#else
  return EIGHT(i % 2 ? (v[i / 2] + v[i / 2 + 1]) >> 1 : v[i / 2]);
#endif
}

// --- knotwork ---------------------------------------------------------------------

// How a ring of knots is painted: its ground, and what a dot adds to that
// (`dotted`, if it has any), both a 1.03th too light. `page` is as much of
// the page's own color as everything has in it. `gilt` is the color of the
// gold about the ring, `glint` what more there is where that catches the
// light, and `ink` its lines' color. `edges` says how far from the middle
// the gold is, in 128ths, and then come how far from there it reaches, how
// wide its soft edge is, how far off its lines are, and the same of these.
struct knots {
  int16_t ground[4], dots[4], page[4], gilt[4], glint[4], ink[4];
  int32_t edges[2];
  int16_t reach, soft, gain, line, line_reach, line_soft, line_gain, dotted;
};

// What a whole row of it is told: how far the wheel has turned, and the light
// on its gold; some noise for every second point; where in the dots' grid
// each is; how much of the page, `paper`, lies over each, if any does; and
// the finishing.
struct leaf {
  const uint8_t *shown;
  const int16_t *held, *grain, *veil;
  const struct place *at;
  struct even dots[2];
  int32_t knee;
  uint32_t turn, light;
  int16_t paper[4];
};

// Finish eight points: `there` has the color of the knots at each, and how
// much of the ground is left. (`steps` are the dots' grid's own.)
INLINE void leaf_show(const struct leaf *restrict leaf, const struct knots *restrict knots, int i, w8f there, const w8i *restrict steps, uint8_t *restrict rgba) {
  const w4h ground = h4_load(knots->ground);
  const struct place *at = leaf->at + i / 8;
  // The ground, as far as it can be seen, and its dots.
  const w8i open = w8_times(there.none, W8(P15(0.97f / 1.03f)) + w8_times(of_halves(leaf->grain + i / 2), W8(P15(0.05f / 1.03f))));
  w8v3 c = {there.x + w8_times_lane(open, ground, 0), there.y + w8_times_lane(open, ground, 1), there.z + w8_times_lane(open, ground, 2)};
  if (knots->dotted) {
    const w4h dot = h4_load(knots->dots);
    const w8i x = w8_even(leaf->dots[0], steps[0], i) >> 1, y = w8_even(leaf->dots[1], steps[1], i) >> 1;
    const w8i near = w8_least(w8_greatest(W8(1887) - (w8_times(x, x) + w8_times(y, y)), w8(0)), W8(1415)) * (int16_t)23, near2 = w8_times(near, near);
    const w8i much = w8_times(near2, W8(P15(0.68561f)) + w8_times(near, W8(P15(0.48114f)) - w8_times(near, W8(P15(0.66408f)))));
    const w8i on = w8_times(open, w8_more(much, much));
    c.x += w8_times_lane(on, dot, 0), c.y += w8_times_lane(on, dot, 1), c.z += w8_times_lane(on, dot, 2);
  }
  // The gold about it.
  const int far = at[0].far >> 5, next = at[1].far >> 5, reach = knots->line + knots->line_reach;
  const int outer = far > knots->edges[0] - reach && next < knots->edges[0] + reach;
  if (outer || (far > knots->edges[1] - reach && next < knots->edges[1] + reach)) {
    const int from = knots->edges[!outer];
    const w8i off = w8_far(wheel_steps(s_within(far - from, -16000, 16000), s_within(next - from, -16000, 16000)));
    const uint32_t lit = at[0].way * 9 + leaf->light, to = at[1].way * 9 + leaf->light;
    const w8i shine = W8(P15(0.4f)) + w8_times(w8_sine((w8i)(w8((int)(lit >> 16)) + w8_times_by(w8_load(eighths), (int16_t)((int32_t)(to - lit) >> 16)))), W8(P15(0.4f)));
    const w4h gilt = h4_load(knots->gilt), glint = h4_load(knots->glint), ink = h4_load(knots->ink);
    const w8v3 gold = {w8_all_of(gilt, 0) + w8_times_lane(shine, glint, 0), w8_all_of(gilt, 1) + w8_times_lane(shine, glint, 1), w8_all_of(gilt, 2) + w8_times_lane(shine, glint, 2)};
    c = w8_mix3(c, gold, w8_risen(w8(knots->reach) - off, knots->soft, knots->gain));
    const w8i line = w8_times(w8_risen(w8(knots->line_reach) - w8_far(off - w8(knots->line)), knots->line_soft, knots->line_gain), W8(P15(0.92f)));
    c = w8_mix3(c, (w8v3){w8_all_of(ink, 0), w8_all_of(ink, 1), w8_all_of(ink, 2)}, line);
  }
  if (leaf->veil) {
    const w4h page = h4_load(leaf->paper);
    c = w8_mix3(c, (w8v3){w8_all_of(page, 0), w8_all_of(page, 1), w8_all_of(page, 2)}, w8_load(leaf->veil + i));
  }
  show(leaf->shown, leaf->held, leaf->knee, 1, c, 0, 0, 0, rgba);
}

// The points of a row that are in one ring: `there` is what eight have, from
// the place `i`.
#define KNOTS(...) \
  const w8i steps[2] = {w8_even_by(leaf->dots[0]), w8_even_by(leaf->dots[1])}; \
  EIGHTS(leaf_show(leaf, knots, i, __VA_ARGS__, steps, out))

// Those of a plait, whose figure is kept, four bytes to a place.
void sonora_knots_kept(const struct leaf *restrict leaf, const struct knots *restrict knots, const struct ring *restrict ring, const uint8_t *restrict all, int from, int to, uint8_t *restrict rgba) {
  KNOTS(wheel_at(ring, all, wheel_points(ring, leaf->at + i / 8, leaf->turn)))
}

// Two numbers, one from the lowest sixteen bits of each, and two more.
INLINE w4h h4_of(int a, int b, int c, int d) {
#if defined(__ARM_NEON) && !defined(__aarch64__)
  int16x4_t out;
  __asm__("vmov %P0, %1, %2" : "=w"(out) : "r"((a & 0xffff) | b << 16), "r"((c & 0xffff) | d << 16));
  return (w4h)out;
#else
  return (w4h){(int16_t)a, (int16_t)b, (int16_t)c, (int16_t)d};
#endif
}
// Eight numbers, evenly on from the first of two by the second at the ninth.
#define w8_going(of, n) (w8_all_of(of, 2 * (n)) + w8_times_lane(w8_load(eighths), of, 2 * (n) + 1))

// Those in the field: bands of two colors laid cornerwise, over one and under
// one. `bands` has the color of either by how far off its middle, in 32nds,
// and how much is left of what is beneath: first of the one below, then of
// the one on top, which has a shadow. `FIELD` is how many of these there are.
#define FIELD 385
INLINE w8f field_at(const struct place *at, uint32_t turn, const int16_t *restrict bands, const int16_t *restrict page) {
  const uint32_t way = (at[0].way + turn) * 24, on = (at[1].way - at[0].way) * 24;
  const int32_t out = at[0].far - (652 - 241) * 4096, by = at[1].far - at[0].far;
  // Across the bands of either color, twice round being from one to the
  // second next.
  const int a = way >> 16, da = (int32_t)on >> 16, b = 16621 + (int)((uint32_t)(out * 7598) >> 16), db = by * 7598 >> 16;
  const w4h across = h4_of(a + b, da + db, a - b, da - db);
  const w8i x = w8_going(across, 0), y = w8_going(across, 1);
  // How far off, in 1024ths: they lie closer together further in.
  const w4h wide = h4_of(at[0].far * 761 >> 16, by * 761 >> 16, 0, 0);
  const w8i k = w8_going(wide, 0), top = w8(-32768), most = W8((FIELD - 1) * 32);
  const w8i off_x = w8_least(w8_times(w8_far((x << 1) ^ top), k), most) >> 5, off_y = w8_least(w8_times(w8_far((y << 1) ^ top), k), most) >> 5;
  const w8i second = (x ^ y) >> 15, first = ~second;
  const struct fours p = w8_four_from(bands, off_x + (first & W8(FIELD))), q = w8_four_from(bands + 8 * FIELD, off_y + (second & W8(FIELD)));
  const w8i over = w8_pick(first, w8(32767), q.d), under = w8_pick(first, p.d, w8(32767));
  const w4h paper = h4_load(page);
  return (w8f){w8_times(p.a, over) + w8_times(q.a, under) + w8_all_of(paper, 0), w8_times(p.b, over) + w8_times(q.b, under) + w8_all_of(paper, 1), w8_times(p.c, over) + w8_times(q.c, under) + w8_all_of(paper, 2), w8_times(p.d, q.d)};
}
void sonora_knots_field(const struct leaf *restrict leaf, const struct knots *restrict knots, const int16_t *restrict bands, int from, int to, uint8_t *restrict rgba) {
  KNOTS(field_at(leaf->at + i / 8, leaf->turn, bands, knots->page))
}

// Those in the chain: rings of two colors by turns, each over its neighbor
// above and under it below. `links` has the color of either by how far from
// its middle, that times itself, from 289 on by twos, and how much is left of
// what is beneath, without a shadow and with one.
#define LINK 541
INLINE w8f chain_at(const struct place *at, uint32_t turn, const int16_t *restrict links, const int16_t *restrict page) {
  const uint32_t way = (at[0].way + turn) * 22;
  const w4h across = h4_of(way >> 16, (int32_t)((at[1].way - at[0].way) * 22) >> 16, at[0].far * 585 >> 16, (at[1].far - at[0].far) * 585 >> 16);
  const int from = s_within(at[0].far - (652 - 115) * 4096, -8 * 32767, 8 * 32767) >> 3, to = s_within(at[1].far - (652 - 115) * 4096, -8 * 32767, 8 * 32767) >> 3;
  const w8i round = w8_going(across, 0), x = w8_times((round << 1) ^ w8(-32768), w8_going(across, 1)), y = wheel_steps(from, to);
  const w8i far = w8_more(w8_times(w8_far(x), w8_far(x)), w8_times(w8_far(y), w8_far(y)));
  const w8i place = w8_least(w8_greatest(far - W8(289 * 8), w8(0)) >> 4, W8(LINK - 1));
  const struct fours p = w8_four_from(links, place + ((round >> 15) & W8(2 * LINK)) + (~((x ^ y) >> 15) & W8(LINK)));
  const w4h paper = h4_load(page);
  return (w8f){p.a + w8_all_of(paper, 0), p.b + w8_all_of(paper, 1), p.c + w8_all_of(paper, 2), p.d};
}
void sonora_knots_chain(const struct leaf *restrict leaf, const struct knots *restrict knots, const int16_t *restrict links, int from, int to, uint8_t *restrict rgba) {
  KNOTS(chain_at(leaf->at + i / 8, leaf->turn, links, knots->page))
}

// --- rosewindow -------------------------------------------------------------------

// What a whole row of it is told. For every point: how light the stone is
// there by itself, 1.25 being all of it (for the wall, 1.5), and how much is
// left of everything where there is a list. For every eighth: where it is,
// and the day behind, in 9642.3ths. `rib` has how much of a point is a rib of
// stone, and how round that looks, by how far it is from its middle, in 16ths
// of a unit. The three colors are five, 6.25, and 1.5 times too light.
struct rose {
  const uint8_t *shown;
  const int16_t *held, *still, *hush, *day, *rib;
  const struct place *at;
  int32_t knee;
  int16_t stone[4], ribs[4], wall[4];
};

// A round of openings: one time round of it, as two bytes to a place: how
// light the glass is by itself, in 174ths, and how far from its lead a place
// is, in 128ths of a unit. `outs` has how far out each is from where the
// border of its opening begins, in 3276.8ths. `kinds` has a byte for the
// middle between four places: the glass, one of `hues` (their lower bytes and
// then their upper ones), which of two the border has, and whether that is
// near, or nothing but stone. `edges` says where the ribs about it are, in
// 128ths.
struct round {
  struct ring ring;
  const uint8_t *all, *kinds;
  const int16_t *outs;
  uint32_t turn;
  int32_t edges[2];
  uint8_t hues[3][2][8];
};
#define KIND 7
#define OTHER 8
#define BORDER 0x80808080u
#define STONE 0x40404040u
#define RIB 113
// The two glasses a border has: the fourth of them, and the second.
#define BORDERS(kind) (3 - (((kind) & OTHER) >> 2))

INLINE w8i hue_of(const uint8_t (*restrict hues)[8], w8b kind) {
#ifdef __ARM_NEON
  const uint8x8_t low = vtbl1_u8(vld1_u8(hues[0]), (uint8x8_t)kind), high = vtbl1_u8(vld1_u8(hues[1]), (uint8x8_t)kind);
  return (w8i)vaddw_u8(vshll_n_u8(high, 8), low);
#else
  return EIGHT((int16_t)(hues[0][kind[i]] | hues[1][kind[i]] << 8));
#endif
}
INLINE w8b w8_bytes_of(uint32_t a, uint32_t b) {
#ifdef __ARM_NEON
  return (w8b)vcreate_u8((uint64_t)b << 32 | a);
#else
  w8b out;
  memcpy(&out, &a, 4), memcpy((char *)&out + 4, &b, 4);
  return out;
#endif
}
#define w8_lit(k, of) (w8v3){w8_times_lane(k, of, 0), w8_times_lane(k, of, 1), w8_times_lane(k, of, 2)}

INLINE void rose_show(const struct rose *restrict rose, const struct round *restrict round, int i, uint8_t *restrict rgba) {
  const struct place *at = rose->at + i / 8;
  const struct points points = wheel_points(&round->ring, at, round->turn);
  const w8l places = wheel_places(&round->ring, points);
  uint32_t on[8];
  w4_apart((w4i)places.a, (int *)on, (int *)on + 1, (int *)on + 2, (int *)on + 3);
  w4_apart((w4i)places.b, (int *)on + 4, (int *)on + 5, (int *)on + 6, (int *)on + 7);
  const uint8_t *kinds = round->kinds;
  const uint32_t first = kinds[on[0]] | kinds[on[1]] << 8 | kinds[on[2]] << 16 | (uint32_t)kinds[on[3]] << 24;
  const uint32_t second = kinds[on[4]] | kinds[on[5]] << 8 | kinds[on[6]] << 16 | (uint32_t)kinds[on[7]] << 24;

  const w8i day = wheel_steps(rose->day[i / 8], rose->day[i / 8 + 1]), still = w8_load(rose->still + i);
  // Stone: gray and deep.
  const w8i stone = w8_times(still, W8(5734) + w8_times(day, W8(P15(0.76463f))));
  const w4h gray = h4_load(rose->stone);
  w8v3 c, spark;
  const int glass = (first & second & STONE) != STONE;
  if (glass) {
    const struct pairs pane = wheel_two_at(&round->ring, round->all, points, on);
    const w8b kind = w8_bytes_of(first, second);
    w8b hue = kind & KIND;
    w8i much = w8_least(w8_greatest(pane.b - W8(8192), w8(0)), W8(16383)) << 1, edge = W8(49), open, glow;
    const int border = ((first | second) & BORDER) != 0;
    if (border) {
      const w8i out = wheel_one_at(&round->ring, round->outs, points, on), of = ~(out >> 15);
      const w8b its = w8_low((w8u)of);
      hue = (hue & ~its) | (BORDERS(kind) & its);
      much = w8_pick(of, w8_least(w8_greatest(w8_least(out, w8_less(W8(16384), out)) - W8(983), w8(0)), W8(3276)) * (int16_t)10, much);
      open = w8_risen(w8_less(W8(18724), out), 4680, 7);
      // A color of the light is caught on the edge of the stone.
      const w8i shut = 32767 - open;
      glow = w8_times(w8_times(w8_ease(w8_least(w8_less(W8(32767), out), W8(16383)) << 1), shut), shut);
    }
    much = w8_ease(much);
    if (border) much = w8_times(much, open);
    // How strong the light through it is, in 6553.6ths, and what is left of
    // that above two bounds.
    const w8i power = w8_times(pane.a, day);
    w8i light = w8_times(w8_times(power, much), W8(P15(0.425f)));
    const w8i bright = w8_times(w8_greatest(power - W8(2097), w8(0)), much), white = w8_times(w8_greatest(power - W8(4915), w8(0)), much);
    if (border) light += w8_times(w8_times(day, glow), W8(P15(0.08496f)));
    const w8i some = w8_times(white, W8(P15(0.165f))), all = w8_times(white, W8(P15(0.11f)));
    const w8i x = hue_of(round->hues[0], hue), y = hue_of(round->hues[1], hue), z = hue_of(round->hues[2], hue);
    c = (w8v3){w8_times(x, light), w8_times(y, light), w8_times(z, light)};
#define SPARK(x) ({ const w8i v_ = w8_more(w8_times(x, w8_more(w8_times(x, bright), some)), all); w8_more(v_, v_); })
    spark = (w8v3){SPARK(x), SPARK(y), SPARK(z)};
#undef SPARK
    if (border) {
      edge = w8_times(open, edge);
      const w8v3 beside = w8_lit(w8_times(stone, 32767 - open), gray);
      c.x += beside.x, c.y += beside.y, c.z += beside.z;
    }
    c.x += edge, c.y += edge, c.z += edge;
  } else c = w8_lit(stone, gray);

  // The great stone rings between one round and the next.
  const int far = at[0].far >> 5, next = at[1].far >> 5, reach = 7 * 128;
  const int outer = far > round->edges[0] - reach && next < round->edges[0] + reach;
  if (outer || (far > round->edges[1] - reach && next < round->edges[1] + reach)) {
    const int from = round->edges[!outer];
    const w8i off = w8_far(wheel_steps(s_within(far - from, -16000, 16000), s_within(next - from, -16000, 16000)));
    const struct pairs rib = w8_two_from(rose->rib, w8_least(off >> 3, W8(RIB - 1)));
    const w8i light = w8_times(w8_times(still, W8(6554) + w8_times(day, W8(P15(0.67970f)))), rib.b);
    const w4h color = h4_load(rose->ribs);
    c = w8_mix3(c, w8_lit(light, color), rib.a);
    if (glass) {
      const w8i left = 32767 - rib.a;
      spark.x = w8_times(spark.x, left), spark.y = w8_times(spark.y, left), spark.z = w8_times(spark.z, left);
    }
  }
  if (rose->hush) {
    const w8i left = w8_load(rose->hush + i);
    c.x = w8_times(c.x, left), c.y = w8_times(c.y, left), c.z = w8_times(c.z, left);
    if (glass) spark.x = w8_times(spark.x, left), spark.y = w8_times(spark.y, left), spark.z = w8_times(spark.z, left);
  }
  if (glass) show(rose->shown, rose->held, rose->knee, 0, c, &spark, 0, 0, rgba);
  else show(rose->shown, rose->held, rose->knee, 0, c, 0, 0, 0, rgba);
}
// The points of a row that are in one round.
void sonora_rose_round(const struct rose *restrict rose, const struct round *restrict round, int from, int to, uint8_t *restrict rgba) {
  EIGHTS(rose_show(rose, round, i, out))
}

// What hangs before the wall about it: the shafts of light, by the way from
// the middle, one for each 2 to the power of `SHAFT` of that from one on; how
// much of them is seen, for every eighth point; and what the bound leaves
// alone, if there is any.
struct wall {
  const w4h *shafts;
  const int16_t *dust;
  const w4h *motes;
  uint32_t from, last;
};
#define SHAFT 19

void sonora_rose_wall(const struct rose *restrict rose, const struct wall *restrict wall, int to, uint8_t *restrict rgba) {
  static const int16_t fourths[8] = {0, 8192, 16384, 24576, 0, 8192, 16384, 24576};
  const w8i on = w8_load(fourths);
  const int from = 0;
#ifdef __ARM_NEON
#define TWICE(a, b, n) (w8i)vcombine_s16(vdup_lane_s16((int16x4_t)(a), n), vdup_lane_s16((int16x4_t)(b), n))
#else
#define TWICE(a, b, n) (w8i){(a)[n], (a)[n], (a)[n], (a)[n], (b)[n], (b)[n], (b)[n], (b)[n]}
#endif
#define AT(way) ({ const uint32_t n_ = ((way) - wall->from) >> SHAFT; wall->shafts[n_ < wall->last ? n_ : wall->last]; })
#define AIR(n) (TWICE(a, b, n) + w8_times(TWICE(up, down, n), on))
  EIGHTS({
    const struct place *at = rose->at + i / 8;
    const w4h color = h4_load(rose->wall);
    const int dust = wall->dust[i / 8], next = wall->dust[i / 8 + 1];
    const w4h a = h4_times_by(AT(at[0].way), (int16_t)dust), b = h4_times_by(AT(at[0].way + ((int32_t)(at[1].way - at[0].way) >> 1)), (int16_t)((dust + next) >> 1)), c = h4_times_by(AT(at[1].way), (int16_t)next);
    const w4h up = b - a, down = c - b;
    const w8i stone = w8_load(rose->still + i);
    const w8v3 all = {w8_times_lane(stone, color, 0) + AIR(0), w8_times_lane(stone, color, 1) + AIR(1), w8_times_lane(stone, color, 2) + AIR(2)};
    if (wall->motes) {
      const w8v3 spark = w8_fours_of(wall->motes + i);
      show(rose->shown, rose->held, rose->knee, 0, all, &spark, 0, 0, out);
    } else show(rose->shown, rose->held, rose->knee, 0, all, 0, 0, 0, out);
  })
#undef AT
#undef AIR
#undef TWICE
}
