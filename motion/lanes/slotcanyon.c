// SPDX-License-Identifier: AGPL-3.0-only

// The rows of Slot Canyon (../src/pictures/slotcanyon.rs says how they are
// laid out). How far a wall stands out is told in 26400ths, which way it faces
// in 4096ths, the beds of its stone in 1024ths, how far a point is past the
// edge of the near walls in 128ths, and light in 16384ths. The two angles its
// fins go by have 65536 parts to half a round, so that a fin is where one of
// them is nothing.

#include "eights.h"

// --- what is soft -----------------------------------------------------------------

// Where a row of places is in the noises of a wall, in 65536ths of the way
// from one corner to the next, and what else its shape goes by there.
struct soft { struct even across[4]; int32_t down[4]; struct even fins[2], bent; int16_t sway, bed; };
// The same of the edge of the near walls.
struct edge { struct even phase, inner, outer, across; int32_t down; int16_t inner_at; };

// How far noise has gone over from one corner to the next, by the lowest
// sixteen bits of a place.
INLINE w8i w8_gone_over(w8u part) {
  const w8i u = (w8i)(part ^ (w8u)w8(-32768)), u2 = w8_times(u, u);
  return w8_more(W8(16384), w8_times(u, W8(30720) - w8_times(u2, W8(20480) - w8_by(u2, 0.1875f))));
}

// Noise at eight places, given which corners they are past, across and down,
// and how far each has gone over: finer than w8_noise, for what is seen by how
// it leans. All of it is 32640.
INLINE w8i w8_fine_noise(const uint32_t *restrict corners, w8u x, w8u y, w8i ex, w8i ey) {
  uint32_t at[4];
  w8_apart((w8i)((y << 8) | (x & 255)), at);
  w8i here, across, below, both;
#ifdef __ARM_NEON
#define TWO(i) vld1_lane_u32(corners + (at[i] >> 16), vld1_dup_u32(corners + (at[i] & 0xffff)), 1)
  const uint8x16x2_t side = vuzpq_u8(vreinterpretq_u8_u32(vcombine_u32(TWO(0), TWO(1))), vreinterpretq_u8_u32(vcombine_u32(TWO(2), TWO(3))));
#undef TWO
  const uint8x8x2_t left = vuzp_u8(vget_low_u8(side.val[0]), vget_high_u8(side.val[0])), right = vuzp_u8(vget_low_u8(side.val[1]), vget_high_u8(side.val[1]));
  here = (w8i)vshll_n_u8(left.val[0], 7), below = (w8i)vshll_n_u8(left.val[1], 7), across = (w8i)vshll_n_u8(right.val[0], 7), both = (w8i)vshll_n_u8(right.val[1], 7);
#else
  for (int i = 0; i < 8; i++) {
    const uint32_t v = corners[at[i / 2] >> (i % 2 * 16) & 0xffff];
    here[i] = (int16_t)((v & 255) << 7), across[i] = (int16_t)((v >> 8 & 255) << 7), below[i] = (int16_t)((v >> 16 & 255) << 7), both[i] = (int16_t)((v >> 24) << 7);
  }
#endif
  return w8_mix(w8_mix(here, across, ex), w8_mix(below, both, ex), ey);
}
// The lowest sixteen bits of each.
INLINE w8i w8_words(w8l p) {
#ifdef __ARM_NEON
  return (w8i)vcombine_u16(vmovn_u32((uint32x4_t)p.a), vmovn_u32((uint32x4_t)p.b));
#else
  w8i out;
  for (int i = 0; i < 4; i++) out[i] = (int16_t)p.a[i], out[4 + i] = (int16_t)p.b[i];
  return out;
#endif
}
// The same at places in 65536ths of the way from corner to corner, all of
// them as far down.
INLINE w8i w8_noise_in_row(const uint32_t *restrict corners, w8l x, int32_t y) {
  return w8_fine_noise(corners, w8_bits_of(x, 16), (w8u)w8(y >> 16), w8_gone_over((w8u)w8_words(x)), w8_gone_over((w8u)w8(y)));
}

// The sine of a part of a quarter round.
INLINE w8i w8_quarter_sine(w8i m) {
  const w8i m2 = w8_times(m, m);
  return w8_more(m, w8_times(m, W8(P15(0.57032)) - w8_times(m2, W8(P15(0.642113)) - w8_by(m2, 0.071861f))));
}
// The sine of an angle in 65536ths of a round.
INLINE w8i w8_sine(w8i angle) {
  const w8i c = W8(16384) - w8_absolute(angle - W8(16384));
  return w8_quarter_sine(w8_more(c, c));
}

INLINE w8l w8_places_from(struct even e, int i) {
  const uint32_t at = (uint32_t)e.at + (uint32_t)e.on * (uint32_t)i, on = (uint32_t)e.on;
  return (w8l){{at, at + on, at + 2 * on, at + 3 * on}, {at + 4 * on, at + 5 * on, at + 6 * on, at + 7 * on}};
}

// One wall at n places: the two angles of its fins, how far it stands out
// without them, and its beds without what those are bent by it, a row each.
void sonora_slotcanyon_soft(const uint32_t *restrict corners, const struct soft *restrict s, int n, int16_t *restrict out) {
  const w8i one = w8_even_by(s->fins[0]), two = w8_even_by(s->fins[1]), bent = w8_even_by(s->bent);
  for (int i = 0; i < n; i += 8) {
    const w8i x = w8_noise_in_row(corners, w8_places_from(s->across[0], i), s->down[0]), y = w8_noise_in_row(corners, w8_places_from(s->across[1], i), s->down[1]);
    // The third noise is moved by twice the first two.
    const w8l aside = w8_product((w8u)x, (w8u)W8(1028)), along = w8_product((w8u)y, (w8u)W8(1028)), from = w8_places_from(s->across[2], i);
    const w4u down = {(uint32_t)s->down[2], (uint32_t)s->down[2], (uint32_t)s->down[2], (uint32_t)s->down[2]};
    const w8l px = {from.a + (aside.a >> 8), from.b + (aside.b >> 8)}, py = {down + (along.a >> 8), down + (along.b >> 8)};
    const w8i third = w8_fine_noise(corners, w8_bits_of(px, 16), w8_bits_of(py, 16), w8_gone_over((w8u)w8_words(px)), w8_gone_over((w8u)w8_words(py)));
    const w8i sway = w8_sine(w8(s->sway) + w8_by(y, 0.607163f));
    w8_keep(out + i, w8_even(s->fins[0], one, i) + w8_by(x, 0.81487f) + w8_by(sway, 0.405844f));
    w8_keep(out + n + i, w8_even(s->fins[1], two, i) + x + w8_by(x, 0.39007f) + w8_by(sway, 0.692325f) + w8_by(y, 0.575204f));
    w8_keep(out + 2 * n + i, W8(23496) + w8_by(third, 0.242647f));
    w8_keep(out + 3 * n + i, w8(s->bed) + w8_by(w8_sine(w8_even(s->bent, bent, i)), 0.085f) + w8_by(w8_noise_in_row(corners, w8_places_from(s->across[3], i), s->down[3]), 0.026667f));
  }
}

// The angle whose sine says how far a place is past the edge of the near
// walls, in 65536ths of a round.
void sonora_slotcanyon_edge(const uint32_t *restrict corners, const struct edge *restrict s, int n, int16_t *restrict out) {
  const w8i phase = w8_even_by(s->phase), inner = w8_even_by(s->inner), outer = w8_even_by(s->outer);
  for (int i = 0; i < n; i += 8) {
    const w8i one = w8_sine(w8(s->inner_at) + w8_by(w8_sine(w8_even(s->inner, inner, i)), 0.413803f)), two = w8_sine(w8_even(s->outer, outer, i));
    const w8i grain = w8_noise_in_row(corners, w8_places_from(s->across, i), s->down);
    w8_keep(out + i, w8_even(s->phase, phase, i) + w8_by(one, 0.111408f) + w8_by(two, 0.063662f) + w8_by(grain, 0.0415425f));
  }
}

// --- how far the walls stand out ---------------------------------------------------

// A row of the walls: at every fourth point how far that is past the edge, for
// each wall what is soft at every eighth point, and at every fourth one the two
// angles, how far it stands out, and its beds; and for each eight of those
// whether the wall is seen near them.
enum { FINS = 0, OUT = 2, BEDS = 3, KINDS = 4 };
struct stand { int16_t *past, *soft[2], *at[2], *seen[2]; int fours, eighths, room; };

// Between four rows of angles, or of what is told as they are, which come
// round.
INLINE w8i w8_down(const int16_t *const of[4], const int16_t weights[4], int i) {
  const w4h w = w4_halves(weights);
  const w8i here = w8_load(of[1] + i);
  return here + w8_times_of(w8_load(of[0] + i) - here, w, 0) + w8_times_of(w8_load(of[2] + i) - here, w, 1) + w8_times_of(w8_load(of[3] + i) - here, w, 2);
}
// What is known at every eighth point, at eight of every fourth, the first of
// which is the second of those from `of` on.
INLINE w8i w8_doubled(const int16_t *of) {
#ifdef __ARM_NEON
  const int16x4_t a = vld1_s16(of), b = vld1_s16(of + 1), c = vld1_s16(of + 2), d = vld1_s16(of + 3);
  const int16x4_t bend = vsub_s16(vsub_s16(b, a), vsub_s16(d, c));
  const int16x4x2_t both = vzip_s16(b, vadd_s16(vadd_s16(b, vrshr_n_s16(vsub_s16(c, b), 1)), vrshr_n_s16(bend, 4)));
  return (w8i)vcombine_s16(both.val[0], both.val[1]);
#else
  w8i out;
  for (int i = 0; i < 4; i++) {
    const int16_t b = of[i + 1], on = (int16_t)(of[i + 2] - b), bend = (int16_t)(b - of[i] - (int16_t)(of[i + 3] - of[i + 2]));
    out[2 * i] = b, out[2 * i + 1] = (int16_t)(b + ((on + 1) >> 1) + ((bend + 8) >> 4));
  }
  return out;
#endif
}

// How far a wall stands out, by its two angles and what there is without them.
INLINE w8i w8_out(w8i one, w8i two, w8i rest) {
  return rest - w8_by(w8_quarter_sine(w8_absolute(one)), 0.99902f) - w8_by(w8_quarter_sine(w8_absolute(two)), 0.43506f);
}
#define BY_OUT 0.283542f

// How far every fourth point is past the edge, and which walls are seen near
// each eight of them. `rows` are four rows of what is soft, of so many places
// each: the angle of the edge, and four for either wall; `weights` how much
// there is of the first, the third, and the last of them.
void sonora_slotcanyon_past(const int16_t *const rows[4], const int16_t weights[4], const struct stand *restrict to) {
  const int n = to->eighths, many = to->fours;
  int16_t *angle = to->soft[0];
  for (int i = 0; i < n; i += 8) w8_keep(angle + i, w8_down(rows, weights, i));
  W8_WRITTEN(angle);
  for (int i = 0; i < many; i += 8) w8_keep(to->past + i, w8_by(w8_sine(w8_doubled(angle + i / 2)), 0.535156f) - W8(9820));
  W8_WRITTEN(to->past);
  // (With as much room as the edge may move by to the next place, and in the
  // rows that ask for this one.)
  for (int i = 0; i < many; i += 8) {
    const w8i a = w8_load(to->past + (i ? i - 4 : 0)), b = w8_load(to->past + (i + 12 < many ? i + 4 : many - 8));
    to->seen[0][i / 8] = (int16_t)w8_some(w8_least(a, b) < w8(to->room)), to->seen[1][i / 8] = (int16_t)w8_some(w8_greatest(a, b) > w8(-to->room));
  }
}

// One wall where it is seen: all of it, or for a row that only says how the
// wall leans, all but its beds.
void sonora_slotcanyon_stand(const int16_t *const rows[4], const int16_t weights[4], const struct stand *restrict to, int wall, int kinds) {
  const int n = to->eighths, many = to->fours, last = many / 8 - 1;
  const int16_t *seen = to->seen[wall];
  int16_t *soft = to->soft[wall], *at = to->at[wall];
  for (int k = 0; k < kinds; k++) {
    const int from = (1 + 4 * wall + k) * n;
    const int16_t *const of[4] = {rows[0] + from, rows[1] + from, rows[2] + from, rows[3] + from};
    for (int i = 0; i < n; i += 8) {
      // (Eight of them are for sixteen of every fourth point, and a few of
      // those beside them.)
      const int v = i / 4;
      if ((v && seen[v - 1 < last ? v - 1 : last]) || (v <= last && seen[v]) || (v + 1 <= last && seen[v + 1])) w8_keep(soft + k * n + i, w8_down(of, weights, i));
    }
  }
  W8_WRITTEN(soft);
  for (int i = 0; i < many; i += 8) {
    if (!seen[i / 8]) continue;
    const w8i one = w8_doubled(soft + i / 2), two = w8_doubled(soft + n + i / 2), out = w8_out(one, two, w8_doubled(soft + OUT * n + i / 2));
    w8_keep(at + i, one), w8_keep(at + many + i, two), w8_keep(at + OUT * many + i, out);
    if (kinds > BEDS) w8_keep(at + BEDS * many + i, w8_doubled(soft + BEDS * n + i / 2) + w8_by(out, BY_OUT));
  }
}

// --- how it is lit ----------------------------------------------------------------

// A wall's colors by how warm its light is, and by its beds how much lighter
// than usual they are, and how much of the dark between two there is; which way
// it faces by how far it stands out before a fourth point, after it, and at the
// one after that, by how far it does some rows below, and, for a point by
// itself, by how far it does so many points on; and how far on that is for a
// fourth point.
struct lamp { const int16_t *colors, *bands; int16_t across[3], down, aside, on, reach; };
// What there is over the walls: at every fourth point how much warmer the sky
// makes them, and what the veil of a list leaves; by how much more the row is
// warmer; how much the light catches the edge of a near wall by how far past
// it a point is, and how much of that there is in this row; and the colors of
// what is pale, of the dark between two beds, and of the veil.
struct above { const int16_t *sky, *veil, *glow; int16_t row, glows, pale[4], dark[4], veiled[4]; };
// How it is lit at eight places: three colors, how much of the light that
// comes over it, and how much is left of its own.
struct lit { w8i of[5]; };

// `more` is how much warmer it is there than its shape makes it, `open` how
// much of it nothing pale lies over, and `all` how much is left of both.
struct over { w8i more, open, all; };
INLINE struct lit w8_lit(const int16_t *restrict colors, w8i out, w8i x, w8i y, struct over over) {
  const w8i none = w8(0), length = w8_over_length(x, y, 1u << 24);
  const w8i up = w8_greatest(w8_more(W8(16384), w8_lift(w8_times(y - w8_by(x, 0.92f), length), 2)), none);
  const w8i high = w8_ease(w8_greatest(w8_more(w8_by(out, 0.88658f), W8(15214)), none));
  const w8i warm = w8_greatest(w8_more(w8_by(up, 0.95f) + over.more, w8_by(high, 0.42f)), none);
  const struct fours col = w8_four_from(colors, (w8i)((w8u)warm >> 5));
  // Along the edge of a fin the light catches.
  const w8i edge = w8_ease(w8_lift(w8_by(w8_greatest(w8_less(out, W8(11088)), none), 0.72163f), 2));
  const w8i left = w8_times(w8_times(32767 - (w8_times(edge, up) >> 1), over.open), over.all);
  return (struct lit){{w8_times(col.a, left), w8_times(col.b, left), w8_times(col.c, left), over.all - left, left}};
}

// How far over a wall's shade goes at a place so far past where it begins.
INLINE w8i w8_over_edge(w8i past) {
  const w8i far = w8(7680), x = w8_lift(w8_least(w8_greatest(past, w8(0)), far), 2);
  return w8_ease(w8_more(x, w8_by(x, 0.0666f)));
}
// What lies over the far wall, and over the near ones, at places so far past
// the edge, given how much warmer the sky makes them, what the veil leaves, and
// what the shafts of light do.
INLINE struct over w8_over_far(w8i past, w8i warm, w8i veil, w8i open) {
  return (struct over){warm - W8(P15(0.24)), open, w8_times(veil, 32767 - w8_by(w8_over_edge(past + W8(7680)), 0.24f))};
}
INLINE struct over w8_over_near(const struct above *restrict a, w8i past, w8i warm, w8i veil) {
  const w8i shine = w8_from(a->glow, (w8i)((w8u)w8_least(w8_greatest(past + W8(512), w8(0)), W8(8191)) >> 3));
  return (struct over){w8_by(warm, 0.6f) - w8_by(w8_over_edge(past), 0.12f) - W8(P15(0.44)), 32767 - w8_lift(w8_times_by(shine, a->glows), 2), veil};
}

// --- the nodes --------------------------------------------------------------------

// What there is at the nodes, every fourth point of every fourth row: how far
// each is past the edge, and what the shafts of light leave. For each wall,
// where it is seen near them: its two angles there; where a fin comes between
// one and the next, or so near that it is seen in how the wall leans; at every
// other point of the row its beds and what it is shown as, in 64ths of a step
// of 255 and not cut off at white; and at every other node, from the second on,
// how much more that is where the beds make it lighter, and where there is the
// dark between two.
enum { NEAR_FIN = 2, FINE = 3, SLOPES = 11, DARKS = 13, OF_WALL = 15, FINES = 4 };
struct nodes { int16_t *past, *open, *of[2], *seen[2]; };

// What is shown for three colors of light, of which none is darker than a
// quarter of white.
INLINE void w8_as_shown(const struct bound *restrict bound, w8i col[3]) {
  const w8i full = w8(FULL);
  w8i of[3];
  for (int c = 0; c < 3; c++) of[c] = full - col[c];
  const w8i k = w8_from(bound->held, (w8i)((w8u)w8_greatest(w8_by(of[0], 0.2126f) + w8_by(of[1], 0.7152f) + w8_by(of[2], 0.0722f), w8(0)) >> 3));
  for (int c = 0; c < 3; c++) {
    const w8i less = w8_times(of[c], k), d = w8_more(less, less);
    col[c] = W8(16320) - w8_times(d, W8(7042) + w8_times(d, W8(3517) + w8_times(d, w8_times_by(d, 5475) - W8(3417))));
  }
}

// Every other one of two eights, from the second on.
INLINE w8i w8_others(w8i a, w8i b) {
#ifdef __ARM_NEON
  return (w8i)vuzpq_s16(Q16(a), Q16(b)).val[1];
#else
  return (w8i){a[1], a[3], a[5], a[7], b[1], b[3], b[5], b[7]};
#endif
}
// The first four of three rows of numbers, one after another with a nothing
// after each three, and the last four.
INLINE void w8_keep_threes(int16_t *restrict first, int16_t *restrict last, const w8i v[3]) {
#ifdef __ARM_NEON
  const int16x4_t none = vdup_n_s16(0);
  vst4_s16(first, (int16x4x4_t){{vget_low_s16(Q16(v[0])), vget_low_s16(Q16(v[1])), vget_low_s16(Q16(v[2])), none}});
  vst4_s16(last, (int16x4x4_t){{vget_high_s16(Q16(v[0])), vget_high_s16(Q16(v[1])), vget_high_s16(Q16(v[2])), none}});
#else
  for (int i = 0; i < 4; i++) for (int c = 0; c < 4; c++) first[4 * i + c] = c < 3 ? v[c][i] : 0, last[4 * i + c] = c < 3 ? v[c][4 + i] : 0;
#endif
}

// Between the nodes of a row, at every other point: by a curve through the
// four about it, but where a fin is beside them.
INLINE void w8_fine(const int16_t *restrict v, w8i straight, int16_t *restrict to) {
  const w8i here = w8_load(v), next = w8_load(v + 1);
#ifdef __ARM_NEON
  const int16x8_t near = vhaddq_s16(Q16(here), Q16(next)), far = vhaddq_s16(vld1q_s16(v - 1), vld1q_s16(v + 2));
  const w8i middle = (w8i)near + ((w8i)vshrq_n_s16(vsubq_s16(near, far), 3) & ~straight);
#else
  const w8i before = w8_load(v - 1), after = w8_load(v + 2), near = EIGHT((int16_t)((here[i] + next[i]) >> 1));
  const w8i middle = near + (EIGHT((int16_t)((int16_t)(near[i] - ((before[i] + after[i]) >> 1)) >> 3)) & ~straight);
#endif
  const struct pairs both = w8_by_turns(here, middle);
  w8_keep(to, both.a), w8_keep(to + 8, both.b);
}

// `under` has the rows below that say how each of the two walls leans, and
// `room` is for three rows of so many, with a few beside them.
void sonora_slotcanyon_nodes(const struct bound *restrict bound, const struct lamp *const lamps[2], const struct stand *restrict here, const struct stand *restrict under, const struct above *restrict a, int16_t *restrict room, const struct nodes *restrict to) {
  const int many = here->fours;
  const w4h pale = w4_halves(a->pale), dark = w4_halves(a->dark), veiled = w4_halves(a->veiled);
  for (int wall = 0; wall < 2; wall++) {
    const struct lamp *l = lamps[wall];
    const int16_t *at = here->at[wall], *below = under->at[wall], *seen = here->seen[wall];
    int16_t *of = to->of[wall];
    for (int i = 0; i < many; i += 8) {
      if (!seen[i / 8]) continue;
      const int16_t *out = at + OUT * many + i;
      const w8i here_ = w8_load(out);
      const w4h across = w4_halves(l->across);
#define PART(k, n) w8_times_of(w8_lift(w8_load(out + (k)) - here_, 2), across, n)
      const w8i x = PART(-1, 0) + PART(1, 1) + PART(2, 2), y = w8_times_by(w8_lift(w8_load(below + OUT * many + i) - here_, 3), l->down);
#undef PART
      const w8i past = w8_load(to->past + i), warm = w8_load(a->sky + i) + w8(a->row), veil = w8_load(a->veil + i);
      const struct lit lit = w8_lit(l->colors, here_, x + x, y + y, wall ? w8_over_near(a, past, warm, veil) : w8_over_far(past, warm, veil, w8_load(to->open + i)));
      // As it is shown with the beds as light as they are for the most part,
      // and at every other node with them darker, and in the dark of a line.
      const w8i line = w8_by(lit.of[4], 0.3f), hidden = 32767 - veil;
      w8i col[3], other[3];
#define EACH(c) { \
        col[c] = w8_by(lit.of[c], 0.780488f) + w8_times_of(lit.of[3], pale, c) + w8_times_of(hidden, veiled, c); \
        other[c] = w8_others(col[c] - w8_by(lit.of[c], 0.0585366f), col[c] + w8_times_of(line, dark, c)); }
      EACH(0) EACH(1) EACH(2)
#undef EACH
      w8_as_shown(bound, col), w8_as_shown(bound, other);
      for (int c = 0; c < 3; c++) {
        w8_keep(room + c * many + i, col[c]);
        other[c] = (other[c] - w8_others(col[c], col[c])) * (w8i){-8, -8, -8, -8, 2, 2, 2, 2};
      }
      w8_keep_threes(of + SLOPES * many + 2 * i, of + DARKS * many + 2 * i, other);
      w8i near = w8(0);
      for (int k = 0; k < 2; k++) {
        const int16_t *angle = at + k * many + i, *lower = below + k * many + i;
        const w8i one = w8_load(angle), next = w8_load(angle + 1), on = w8_times_by(w8_load(angle + 2) - next, l->reach);
        near |= ((one ^ next) | (one ^ (next + on + on)) | (one ^ w8_load(lower)) | (one ^ w8_load(lower + 1))) & ~(one + W8(16384));
        w8_keep(of + k * many + i, one);
      }
      w8_keep(of + NEAR_FIN * many + i, near >> 15);
    }
    W8_WRITTEN(room);
    W8_WRITTEN(of);
    for (int i = 0; i < many; i += 8) {
      to->seen[wall][i / 8] = seen[i / 8];
      if (!seen[i / 8]) continue;
      const int16_t *near = of + NEAR_FIN * many + i;
      const w8i straight = w8_load(near - 1) | w8_load(near + 1);
      int16_t *fine = of + FINE * many + 2 * i;
      w8_fine(at + BEDS * many + i, straight, fine);
      for (int c = 0; c < 3; c++) w8_fine(room + c * many + i, straight, fine + 2 * (c + 1) * many);
    }
  }
}

// Where a fin is within four points of four rows, or so near that it is seen
// there, between the nodes of one row and those of the next.
void sonora_slotcanyon_cut(const struct nodes *restrict upper, const struct nodes *restrict lower, int many, int16_t *restrict cut) {
  for (int wall = 0; wall < 2; wall++) {
    const int16_t *a = upper->of[wall], *b = lower->of[wall];
    for (int i = 0; i < many; i += 8) {
      w8i cuts = w8(0);
      if (upper->seen[wall][i / 8] && lower->seen[wall][i / 8]) {
        for (int k = 0; k < 2; k++) {
          const w8i one = w8_load(a + k * many + i);
          cuts |= ((one ^ w8_load(b + k * many + i)) | (one ^ w8_load(b + k * many + i + 1))) & ~(one + W8(16384));
        }
        cuts = cuts >> 15 | w8_load(a + NEAR_FIN * many + i) | w8_load(b + NEAR_FIN * many + i);
      }
      w8_keep(cut + wall * many + i, cuts);
    }
  }
}

// --- four rows of them ------------------------------------------------------------

enum { FAR_ONE = 1, NEAR_ONE = 2, FAR_CUT = 4, NEAR_CUT = 8, FALLS = 16, EITHER = 64 };

// What the four rows that begin at a row of nodes ask for: that and the next,
// the one before, and the one after; where fins are above, here, and below; so
// many rows of what is soft, from the one before the row on; and what is made
// of these: for each wall where the way down is straight, at every other
// point; which eights of that are asked for; and which walls each eight points
// show, or that it changes on the way down, and which has a fin there.
struct slab { const struct nodes *nodes; const int16_t *cut[3], *soft[5]; int16_t *straight[2]; uint8_t *wanted[2], *kinds; };

// Whether the walls that are seen at eight points have no fin near, so that
// they go evenly between the nodes.
INLINE int w8_even_there(int kind) { return !(kind & FAR_ONE && kind & FAR_CUT) && !(kind & NEAR_ONE && kind & NEAR_CUT); }

// (There is room for three more kinds than there are eights.)
void sonora_slotcanyon_slab(const struct slab *restrict s, int many, int eights) {
  for (int wall = 0; wall < 2; wall++) {
    for (int i = 0; i < many; i += 8) {
      const struct pairs both = w8_twice(w8_load(s->cut[0] + wall * many + i) | w8_load(s->cut[2] + wall * many + i));
      w8_keep(s->straight[wall] + 2 * i, both.a), w8_keep(s->straight[wall] + 2 * i + 8, both.b);
    }
    for (int v = 0; v < many / 4; v++) s->wanted[wall][v] = 0;
  }
  for (int e = 0; e < eights; e += 4) {
    const int j = 2 * e + 2;
    w8i least = w8(32767), most = w8(-32768);
    for (int row = 1; row < 3; row++) for (int k = j; k < j + 3; k++) {
      const w8i v = w8_load(s->nodes[row].past + k);
      least = w8_least(least, v), most = w8_greatest(most, v);
    }
    const int16_t *cut = s->cut[1] + j;
    const w8i far = w8_load(cut) | w8_load(cut + 1), near = w8_load(cut + many) | w8_load(cut + many + 1);
    // (The edge goes between the nodes by a curve, and so a little past them.)
    const w8i kind = w8_pick(least > W8(160), w8(NEAR_ONE), w8_pick(most < W8(-160), w8(FAR_ONE), w8(EITHER))) | (far & w8(FAR_CUT)) | (near & w8(NEAR_CUT));
    // Every other one is an eight's.
#ifdef __ARM_NEON
    const uint16x4_t those = vmovn_u32((uint32x4_t)kind);
    vst1_lane_u32((void *)(s->kinds + e), vreinterpret_u32_u8(vmovn_u16(vcombine_u16(those, those))), 0);
#else
    for (int k = 0; k < 4; k++) s->kinds[e + k] = (uint8_t)kind[2 * k];
#endif
  }
  W8_WRITTEN(s->kinds);
  for (int wall = 0; wall < 2; wall++) {
    uint8_t *wanted = s->wanted[wall];
    for (int e = 0; e < eights; e++) {
      const int kind = s->kinds[e];
      if (kind & (FAR_ONE << wall | EITHER) && !(kind & FAR_CUT << wall)) wanted[(e + 1) / 2] = wanted[(e + 2) / 2] = 1;
    }
  }
}

// --- the pixels -------------------------------------------------------------------

// A row of points: which of the four it is; how far down it is between two
// soft rows, and the rows below that say how the walls lean, by which soft one
// is before each, and how far down from there; and what is laid over its
// points: the grain of the stone, three rows of the veil from one point on,
// and what a fall of sand hides and three rows of its color. `freed` is how
// much more light there is than what is left of it by the bound, by that.
struct row {
  const struct lamp *lamps[2];
  const struct above *above;
  const struct slab *slab;
  int many, eighths, down, from;
  int below[2];
  int16_t weights[3][4];
  const int8_t *grain;
  const int16_t *veil, *fall, *freed;
};
// Room to work in: how far each fourth point is past the edge, where that is
// asked for; which walls each eight points show, and what else; and what is
// known of the walls at every other point.
struct room { int16_t *past, *fine[2]; uint8_t *kinds; };

// Some way down between two rows of nodes, by a curve through those beside
// them, too: how much of the way, and how much of what the curve bends.
static const int16_t on_way[4] = {0, 8192, 16384, 24576}, bends[4] = {0, 1536, 2048, 1536};
INLINE w8i w8_curve(const int16_t *const of[4], int i, int16_t way, int16_t bent, w8i straight) {
  const w8i a = w8_load(of[0] + i), b = w8_load(of[1] + i), c = w8_load(of[2] + i), d = w8_load(of[3] + i);
  return w8_more(b + w8_times_by(c - b, way), w8_times_by((b - a - d + c) & ~straight, bent));
}

// Which walls each eight of a row's points shows, where that isn't the same in
// all four rows.
void sonora_slotcanyon_kinds(const struct row *restrict r, int eights, const struct room *restrict to) {
  const struct nodes *n = r->slab->nodes;
  const int16_t *const past[4] = {n[0].past, n[1].past, n[2].past, n[3].past};
  for (int e = 0; e < eights; e++) {
    int kind = r->slab->kinds[e];
    if (kind & EITHER) {
      int16_t *at = to->past + 2 * e + 1;
      w8_keep(at, w8_curve(past, 2 * e + 1, on_way[r->down], bends[r->down], w8(0)));
      const int a = at[1], b = at[2], c = at[3];
      kind ^= EITHER | (a < 106 || b < 106 || c < 106) | (a > -106 || b > -106 || c > -106) << 1;
    }
    to->kinds[e] = (uint8_t)kind;
  }
}

// What is known at every fourth point, at the eight from one of them on, with
// its bend.
INLINE w8i w8_fourth_bent(const int16_t *of, int e) {
  static const w8i bow = {0, 1536, 2048, 1536, 0, 1536, 2048, 1536};
  const int16_t one = (int16_t)(of[e] + of[e + 1] - of[e - 1] - of[e + 2]), two = (int16_t)(of[e + 1] + of[e + 2] - of[e] - of[e + 3]);
  return w8_of_fourths(of, e) + w8_times(bow, w8_twos(one, two));
}

// Four numbers some way down between two of four rows.
INLINE w4h w4_down(const int16_t *const of[4], const int16_t weights[4], int i) {
#ifdef __ARM_NEON
  const int16x4_t w = vld1_s16(weights), here = vld1_s16(of[1] + i);
  const int16x4_t a = vqrdmulh_lane_s16(vsub_s16(vld1_s16(of[0] + i), here), w, 0), b = vqrdmulh_lane_s16(vsub_s16(vld1_s16(of[2] + i), here), w, 1), c = vqrdmulh_lane_s16(vsub_s16(vld1_s16(of[3] + i), here), w, 2);
  return (w4h)vadd_s16(vadd_s16(here, a), vadd_s16(b, c));
#else
  w4h out;
  for (int k = 0; k < 4; k++) {
    int v = of[1][i + k];
    for (int j = 0; j < 3; j++) v += ((int16_t)(of[j + (j > 0)][i + k] - of[1][i + k]) * weights[j] + 16384) >> 15;
    out[k] = (int16_t)v;
  }
  return out;
#endif
}
// What is known at every eighth point, at the eight points after the second of
// four of them; `on` is how much further the next eight are asked for than
// those, in eighths of the way, if at all.
struct smooth { w8i here, on; };
INLINE struct smooth w8_smooth(w4h of, int on) {
  // (How much of its bend there is so many eighths on.)
  static const int16_t bow[20] __attribute__((aligned(16))) = {0, 3584, 6144, 7680, 8192, 7680, 6144, 3584, 0, -4608, -10240, -16896, -24576, -32768, -32768, -32768};
#ifdef __ARM_NEON
  const int16x4_t v = (int16x4_t)of, way = vsub_s16(vext_s16(v, v, 1), v), bend = vshr_n_s16(vsub_s16(way, vext_s16(way, way, 2)), 2);
  const int16x8_t start = vdupq_lane_s16(v, 1), straight = vaddq_s16(start, vqrdmulhq_lane_s16(Q16(w8_eighths), way, 1));
  struct smooth out = {(w8i)vaddq_s16(straight, vqrdmulhq_lane_s16(vld1q_s16(bow), bend, 0)), w8(0)};
  if (on) out.on = (w8i)vaddq_s16(vaddq_s16(straight, vqrdmulhq_lane_s16(vdupq_n_s16((int16_t)(4096 * on)), way, 1)), vqrdmulhq_lane_s16(vld1q_s16(bow + on), bend, 0));
#else
  const int16_t way = (int16_t)(of[2] - of[1]), bend = (int16_t)((int16_t)((int16_t)(of[1] - of[0]) - (int16_t)(of[3] - of[2])) >> 2);
  const w8i straight = w8(of[1]) + w8_times_by(w8_eighths, way);
  struct smooth out = {straight + w8_times_by(w8_load(bow), bend), w8(0)};
  if (on) out.on = straight + w8_times_by(w8((int16_t)(4096 * on)), way) + w8_times_by(w8_load(bow + on), bend);
#endif
  return out;
}

// One wall's light at eight points, each worked out by itself; and how much of
// all light there is.
static __attribute__((noinline)) w8i w8_wall(const struct row *restrict r, int wall, int e, w8i past, w8i col[3]) {
  const struct lamp *l = r->lamps[wall];
  const struct above *a = r->above;
  const int j = 2 * e + 2, i = (1 + 4 * wall) * r->eighths + e + 1, n = r->eighths;
  // What is soft there, so many points on, and some rows below.
  const int16_t *const *rows = r->slab->soft, *const *under = rows + r->below[wall], *weights = r->weights[0], *lower = r->weights[1 + wall];
  const struct smooth one = w8_smooth(w4_down(rows, weights, i), l->on), two = w8_smooth(w4_down(rows, weights, i + n), l->on), rest = w8_smooth(w4_down(rows, weights, i + OUT * n), l->on);
  const w8i out = w8_out(one.here, two.here, rest.here), aside = w8_out(one.on, two.on, rest.on);
  const w8i below = w8_out(w8_smooth(w4_down(under, lower, i), 0).here, w8_smooth(w4_down(under, lower, i + n), 0).here, w8_smooth(w4_down(under, lower, i + OUT * n), 0).here);
  const w8i x = w8_times_by(w8_lift(aside - out, 3), l->aside), y = w8_times_by(w8_lift(below - out, 3), l->down);
  const w8i warm = w8_of_fourths(a->sky, j) + w8(a->row), veil = w8_of_fourths(a->veil, j);
  struct over over;
  if (wall) {
    over = w8_over_near(a, past, warm, veil);
  } else {
    const struct nodes *nodes = r->slab->nodes;
    int16_t open[8];
    w8_keep(open, w8_load(nodes[1].open + j) + w8_times_by(w8_load(nodes[2].open + j) - w8_load(nodes[1].open + j), on_way[r->down]));
    W8_WRITTEN(open);
    over = w8_over_far(past, warm, veil, w8_of_fourths(open, 0));
  }
  const struct lit lit = w8_lit(l->colors, out, x + x, y + y, over);
  const w8i beds = w8_smooth(w4_down(rows, weights, i + BEDS * n), 0).here + w8_by(out, BY_OUT);
  const struct pairs band = w8_two_from(l->bands, (w8i)((w8u)(beds ^ W8(-32768)) >> 3));
  const w8i much = W8(P15(0.8)) + w8_by(band.a, 0.48f), line = w8_times(lit.of[4], w8_by(band.b, 0.6f));
  const w4h pale = w4_halves(a->pale), dark = w4_halves(a->dark);
#define EACH(c) const w8i over##c = w8_times_of(lit.of[3], pale, c) + w8_times_of(line, dark, c); col[c] = w8_times(lit.of[c], much) + over##c + w8_by(over##c, 0.025f);
  EACH(0) EACH(1) EACH(2)
#undef EACH
  return w8_more(lit.of[3], lit.of[4]);
}

// How much of the near wall there is at places so far past its edge.
INLINE w8i w8_near(w8i past) { return w8_ease(w8_least(w8_greatest(past + W8(102), w8(0)), W8(204)) * 160); }

// How far past the edge each of eight points is.
INLINE w8i w8_past(const struct row *restrict r, const struct room *restrict room, int e) {
  if (!(r->slab->kinds[e] & EITHER)) {
    const struct nodes *nodes = r->slab->nodes;
    const int16_t *const of[4] = {nodes[0].past, nodes[1].past, nodes[2].past, nodes[3].past};
    w8_keep(room->past + 2 * e + 1, w8_curve(of, 2 * e + 1, on_way[r->down], bends[r->down], w8(0)));
    W8_WRITTEN(room->past);
  }
  return w8_fourth_bent(room->past, 2 * e + 2);
}

// How light the stone is by its grain.
INLINE w8i w8_stone(w8i grain) { return W8(31969) + w8_by(grain, 0.585366f); }

// Eight points, each worked out by itself.
static __attribute__((noinline)) void alone(const uint8_t *restrict shown, const struct bound *restrict bound, const struct row *restrict r, const struct room *restrict room, int e, int n, w8i grain, uint8_t *restrict rgba) {
  const int kind = room->kinds[e];
  const w8i past = w8_past(r, room, e);
  w8i col[3];
  if (kind & FAR_ONE) {
    const w8i all = w8_wall(r, 0, e, past, col);
    if (kind & FALLS) {
      const w8i left = 32767 - w8_load(r->fall + 8 * e);
      for (int c = 0; c < 3; c++) col[c] = w8_times(col[c], left) + w8_times(w8_load(r->fall + (c + 1) * n + 8 * e), all);
    }
    if (kind & NEAR_ONE) {
      w8i rock[3];
      w8_wall(r, 1, e, past, rock);
      const w8i much = w8_near(past);
      for (int c = 0; c < 3; c++) col[c] = w8_mix(col[c], rock[c], much);
    }
  } else {
    w8_wall(r, 1, e, past, col);
  }
  const w8i stone = w8_stone(grain);
  for (int c = 0; c < 3; c++) col[c] = w8_times(col[c], stone);
  if (8 * e + 8 > r->from) for (int c = 0; c < 3; c++) col[c] += w8_load(r->veil + c * n + 8 * e);
  w8_in_steps(shown, bound, 1, col, 0);
  w8_put_bytes(col, rgba);
}

// One wall at eight points that go evenly between the nodes, in 64ths of a
// step; `fine` is what is known of it at every other point.
INLINE void w8_evenly(const struct row *restrict r, const int16_t *restrict fine, int wall, int e, w8i grain, w8i col[3]) {
  const int apart = 2 * r->many;
  const int16_t *of = fine + 4 * e + 4, *slopes = r->slab->nodes[r->down < 2 ? 1 : 2].of[wall] + 4 * e + 4;
  const struct pairs band = w8_two_from(r->lamps[wall]->bands, (w8i)((w8u)(w8_halfway(of) ^ W8(-32768)) >> 3));
  const w8i lighter = band.a + grain;
  const w4h more = w4_halves(slopes + SLOPES * r->many);
  col[0] = w8_halfway(of + apart) + w8_times_of(lighter, more, 0);
  col[1] = w8_halfway(of + 2 * apart) + w8_times_of(lighter, more, 1);
  col[2] = w8_halfway(of + 3 * apart) + w8_times_of(lighter, more, 2);
  if (w8_some(band.b)) {
    const w4h dark = w4_halves(slopes + DARKS * r->many);
    col[0] += w8_times_of(band.b, dark, 0), col[1] += w8_times_of(band.b, dark, 1), col[2] += w8_times_of(band.b, dark, 2);
  }
}

// A fall of sand before the far wall, where that goes evenly between the nodes:
// what is shown of it is told as light again, which the sand hides.
static __attribute__((noinline)) void before(const uint8_t *restrict shown, const struct bound *restrict bound, const struct row *restrict r, const struct room *restrict room, int e, int n, w8i grain, w8i col[3]) {
  const w8i none = w8(0);
  w8i less[3];
  for (int c = 0; c < 3; c++) {
    const w8i u = w8_lift(w8_greatest(W8(16320) - col[c], none), 2);
    less[c] = (u + w8_times(u, W8(P15(0.144409)) - w8_times(u, W8(P15(0.391355)) - w8_by(u, 0.0358843f)))) >> 1;
  }
  const w8i more = w8_from(r->freed, (w8i)((w8u)(w8_by(less[0], 0.2126f) + w8_by(less[1], 0.7152f) + w8_by(less[2], 0.0722f)) >> 3));
  const w8i much = w8_load(r->fall + 8 * e), left = 32767 - much, stone = w8_stone(grain);
  const w8i all = w8_over_far(w8_past(r, room, e), none, w8_of_fourths(r->above->veil, 2 * e + 2), none).all;
  for (int c = 0; c < 3; c++) {
    w8i sand = w8_times(w8_times(w8_load(r->fall + (c + 1) * n + 8 * e), all), stone);
    if (8 * e + 8 > r->from) sand += w8_times(w8_load(r->veil + c * n + 8 * e), much);
    col[c] = w8_times(W8(FULL) - less[c] - w8_times(less[c], more), left) + sand;
  }
  w8_in_steps(shown, bound, 1, col, 0);
  for (int c = 0; c < 3; c++) col[c] >>= 1;
}

void sonora_slotcanyon_row(const uint8_t *restrict shown, const struct bound *restrict bound, const struct row *restrict r, const struct room *restrict room, int n, uint8_t *restrict rgba) {
  const int eights = n / 8, many = r->many, apart = 2 * many;
  const struct slab *s = r->slab;
  // What is known at every other point of the rows of nodes, brought down to
  // this one.
  const int16_t *fine[2];
  for (int wall = 0; wall < 2; wall++) {
    const int16_t *of[4];
    for (int k = 0; k < 4; k++) of[k] = s->nodes[k].of[wall] + FINE * many;
    if (!r->down) {
      fine[wall] = of[1];
      continue;
    }
    int16_t *to = room->fine[wall];
    const int16_t way = on_way[r->down], bent = bends[r->down];
    for (int v = 0; v < many / 4; v++) {
      if (!s->wanted[wall][v]) continue;
      const w8i straight = w8_load(s->straight[wall] + 8 * v);
      for (int k = 0; k < FINES; k++) w8_keep(to + k * apart + 8 * v, w8_curve(of, k * apart + 8 * v, way, bent, straight));
    }
    W8_WRITTEN(to);
    fine[wall] = to;
  }
  for (int e = 0; e < eights; e++) {
#ifdef __ARM_NEON
    const w8i grain = (w8i)vmull_s8(vld1_s8(r->grain + 8 * e), vdup_n_s8(11));
#else
    const w8i grain = EIGHT((int16_t)(r->grain[8 * e + i] * 11));
#endif
    const int kind = room->kinds[e];
    if (!w8_even_there(kind)) {
      alone(shown, bound, r, room, e, n, grain, rgba + 32 * e);
      continue;
    }
    const int first = !(kind & FAR_ONE);
    w8i col[3];
    w8_evenly(r, fine[first], first, e, grain, col);
    if (kind & FALLS && !first) before(shown, bound, r, room, e, n, grain, col);
    if ((kind & (FAR_ONE | NEAR_ONE)) == (FAR_ONE | NEAR_ONE)) {
      w8i rock[3];
      w8_evenly(r, fine[1], 1, e, grain, rock);
      const w8i much = w8_near(w8_fourth_bent(room->past, 2 * e + 2));
      for (int c = 0; c < 3; c++) col[c] = w8_mix(col[c], rock[c], much);
    }
#ifdef __ARM_NEON
    vst4_u8(rgba + 32 * e, (uint8x8x4_t){{vqrshrun_n_s16(Q16(col[0]), 6), vqrshrun_n_s16(Q16(col[1]), 6), vqrshrun_n_s16(Q16(col[2]), 6), vdup_n_u8(255)}});
#else
    for (int i = 0; i < 8; i++) for (int c = 0; c < 4; c++) rgba[32 * e + 4 * i + c] = (uint8_t)(c == 3 ? 255 : s_max(s_min((col[c][i] + 32) >> 6, 255), 0));
#endif
  }
}

// --- the shafts of light, and the sand --------------------------------------------

// A shaft of light in a row, in 16ths of one of Sonora's units: how far each
// fourth point is from its middle, how wide it is and how much of that its
// edge is, what that is to be taken times, how strong it is, and which points
// it can be at.
struct shaft { struct even off; int16_t wide, edge, by, part, much; int16_t from, to; };
// What the shafts leave of a row, given four rows of the dust they are seen by.
void sonora_slotcanyon_shafts(const struct shaft *restrict of, int count, const int16_t *const rows[4], const int16_t weights[4], int n, int16_t *restrict out) {
  for (int i = 0; i < n; i += 8) w8_keep(out + i, w8(0));
  int first = n, last = 0;
  for (int k = 0; k < count; k++) {
    const struct shaft s = of[k];
    const w8i by = w8_even_by(s.off);
    for (int i = s.from; i < s.to; i += 8) {
      const w8i on = w8_least(w8_greatest(w8(s.wide) - w8_absolute(w8_even(s.off, by, i)), w8(0)), w8(s.edge)) * s.by;
      w8_keep(out + i, w8_more(w8_load(out + i), w8_times_by(w8_ease(w8_more(on, w8_times_by(on, s.part))), s.much)));
    }
    if (s.from < s.to) first = s.from < first ? s.from : first, last = s.to > last ? s.to : last;
  }
  for (int i = 0; i < n; i += 8) {
    w8i left = W8(32767);
    if (i >= first && i < last) left -= w8_times(w8_load(out + i), W8(P15(0.31)) + w8_by(w8_down(rows, weights, i), 0.465f));
    w8_keep(out + i, left);
  }
}

// A fall of sand in a row: how far each point is from its middle, in 32nds of
// a unit, where it is in the two noises of its threads, how far from there it
// goes, and what that is to be taken times to be all of `gone`.
struct fall { struct even off, fine, finer; int32_t fine_down, finer_down; int16_t most, by, pale[4], sand[4]; };
// How much it hides of `n` points, and its color as much: four rows, so many
// numbers apart. `gone` is how much of it there is by how far off a point is.
void sonora_slotcanyon_fall(const uint32_t *restrict corners, const struct fall *restrict s, const int16_t *restrict gone, int n, int apart, int16_t *restrict out) {
  const w8i by = w8_even_by(s->off);
  for (int i = 0; i < n; i += 8) {
    const w8i run = w8_by(w8_noise_in_row(corners, w8_places_from(s->fine, i), s->fine_down), 0.65f) + w8_by(w8_noise_in_row(corners, w8_places_from(s->finer, i), s->finer_down), 0.35f);
    const w8i threads = w8_ease(w8_part(run, 0.2f * 32640, 0.55f * 32640));
    const w8i off = w8_least(w8_absolute(w8_even(s->off, by, i)), w8(s->most));
    const w8i much = w8_times(threads, w8_from(gone, w8_times_by(off * 16, s->by)));
    const w8i pale = W8(P15(0.55)) + w8_by(run, 0.4015f);
    w8_keep(out + i, much);
    for (int c = 0; c < 3; c++) w8_keep(out + (c + 1) * apart + i, w8_times(w8_mix(w8(s->sand[c]), w8(s->pale[c]), pale), much));
  }
}
