// SPDX-License-Identifier: AGPL-3.0-only

// The feathers of plumage (../src/pictures/plumage.rs says how they are laid
// out). Lengths are in 128ths of a unit unless it says otherwise.

#include "eights.h"

// How many eighths of a unit along its barbs a feather is laid out for, and
// how many units before its root that begins.
#define BARBS 1544
#define BEFORE 28

struct feather {
  // By eighths of a unit along its barbs: how long the hairs at their ends
  // are, and how far they part there. A byte of each, for one side of the
  // shaft and then the other.
  const int16_t *barbs;
  // Where a point is that lies 96 units on from its root, and what those come
  // to with its turn: across it, and along.
  int16_t at[4];
  // Its turn, how many 1250ths of its length a 128th of a unit is, and how
  // far its barbs can part.
  int16_t turn[4];
  // How far along it the edge of its tip is; how far under its edge there is
  // shade, both as it is and in all; and, by itself, how lifted it is.
  int16_t ends[4];
  // One over how far the shade goes, how dark that is, and how much of the
  // feather turns white by its light, and because it is lifted.
  int16_t much[4];
  // The light on it, by how far across and along it a point is; and how much
  // more or less that is by how far round the wheel.
  int16_t light[4], light_on[4];
  // Its color, and what is more or less of that at the tip. Before those,
  // where along it there is no light.
  int16_t base[4], far[4];
};

// A feather, and the eights of a row it may be seen in, no more than 32 of
// them; and which of those it comes into with no wind, a bit for each.
struct run { uint16_t feather, from, many, none; uint32_t calm; };

// Where the points of a row lie: how far round the wheel, and how far out;
// the same for the middle of each eight, and how far the others may be from
// that.
struct places { const int16_t *across, *out, *middle_across, *middle_out, *slack; };

struct inks {
  // The lightest color, that of a shaft's shadow, and the ground.
  int16_t light[4], dark[4], ground[4];
};

struct lines { int16_t *left, *shade, *sum[3]; };

// How far along a feather it is always under others.
#define UNDER (24 * 128)

// The barbs on one side of a feather, by the three noises they are made of.
void sonora_plumage_barbs(const uint32_t *restrict corners, const struct even at[3][2], int16_t *restrict to) {
  const struct easing ease = w8_easing();
  for (int i = 0; i < BARBS; i += 8) {
    w8i v[3];
    for (int k = 0; k < 3; k++) v[k] = w8_noise(corners, ease, (w8u)w8_even(at[k][0], w8_even_by(at[k][0]), i), (w8u)w8((int16_t)(at[k][1].at >> 16)));
    const w8i hairs = w8_times(w8_by(v[0], 0.6f) + w8_by(v[1], 0.4f), W8(257));
    const w8i gap = w8_times(w8_ease(w8_part(v[2], 0.66f * ALL_NOISE, 0.18f * ALL_NOISE)), W8(255));
    w8_keep(to + i, hairs | gap << 8);
  }
}

// Both of a row's places, as they come round every 512 units. `ends` has the
// first and the last of each eight as they are.
void sonora_plumage_places(float x, float y, float step, int n, uint16_t *restrict across, uint16_t *restrict out, float *restrict ends) {
  const w4f down = w4(y), first = x + step * (w4f){0, 1, 2, 3};
  for (int i = 0; i < n; i += 4) {
    const w4f px = first + step * i;
    const w4f round = w4_atan2(down, -px) * 640.0f, far = w4_sqrt(px * px + down * down) - 200.0f;
    w4_keep_round(across + i, round * 128.0f), w4_keep_round(out + i, far * 128.0f);
    float *end = ends + 4 * (i / 8);
    if (i % 8) end[1] = round[3], end[3] = far[3];
    else end[0] = round[0], end[2] = far[0];
  }
}

// Which eights of its run a feather comes into, a bit for each.
static __attribute__((noinline)) uint32_t comes_into(const struct feather *restrict f, const int16_t *restrict shape, const struct places *restrict p, const struct run *restrict r) {
  const w4h at = w4_halves(f->at), turn = w4_halves(f->turn), ends = w4_halves(f->ends);
  uint32_t which = 0;
  for (int k = 0; k < r->many; k += 8) {
    const int b = r->from + k;
    const w8i ax = w8_load(p->middle_across + b) - w8_all(at, 0), ay = w8_load(p->middle_out + b) - w8_all(at, 1), slack = w8_load(p->slack + b);
    const w8i ex = w8_times_of(ax, turn, 0) - w8_times_of(ay, turn, 1) - w8_all(at, 2);
    const w8i ey = w8_times_of(ax, turn, 1) + w8_times_of(ay, turn, 0) + w8_all(at, 3);
    const w8i half = w8_from(shape, w8_least_whole(w8_times_of(ey, turn, 2), W8(1023)) << 2);
    const w8i edge = w8_least(half - w8_greatest(ex, -ex), w8_all(ends, 0) - w8_by(ey, 0.9f));
    which |= w8_which((edge + slack + w8_all(ends, 1) > 0) & (ey > UNDER) & (w8_greatest(ax, -ax) - slack <= 68 * 128)) << k;
  }
  return r->many < 32 ? which & ((1u << r->many) - 1) : which;
}

// One feather on eight points, behind what is there already. Says, a bit for
// each, whether it can be seen there, and whether anything can behind it.
enum { SEEN = 1, OPEN = 2 };
INLINE int feather_on(const struct feather *restrict f, const int16_t *restrict shape, const struct inks *restrict inks, const struct places *restrict p, const struct lines *restrict l, int i) {
  static const int16_t numbers[2][4] __attribute__((aligned(8))) = {{P15(0.9f), P15(0.95f), P15(0.176f), 576}, {P15(0.4545f), P15(0.1212f), P15(0.035f), P15(0.4f)}};
  const w4h at = w4_halves(f->at), turn = w4_halves(f->turn), ends = w4_halves(f->ends), one = w4_halves(numbers[0]), other = w4_halves(numbers[1]);
  const int lifted = f->ends[3];
  const w8i ax = w8_load(p->across + i) - w8_all(at, 0), ay = w8_load(p->out + i) - w8_all(at, 1);
  const w8i ex = w8_times_of(ax, turn, 0) - w8_times_of(ay, turn, 1) - w8_all(at, 2);
  const w8i ey = w8_times_of(ax, turn, 1) + w8_times_of(ay, turn, 0) + w8_all(at, 3);
  const w8i away = w8_greatest(ex, -ex), v = w8_least_whole(w8_times_of(ey, turn, 2), W8(1023));
  // Half its width there, one over that, and how much there is of the color
  // at its tip and of the light along its edge.
  const struct fours by = w8_four_from(shape, v);
  w8i side = by.a - away;
  const w8i tip = w8_all(ends, 0) - w8_times_of(ey, one, 0);
  w8i edge = w8_least(side, tip);
  // (Far enough aside it is no longer drawn. Only the wind takes it there.)
  if (lifted) edge = w8_pick(w8_greatest(ax, -ax) <= W8(68 * 128), edge, W8(-32 * 128));
  if (!w8_some(edge + w8_all(ends, 1) > 0)) return OPEN;

  // Barbs lean out from the shaft toward the tip.
  const w8i square = w8_times(ex, ex);
  const w8i barb = w8_least(w8_greatest(ey - w8_times_of(away, one, 1) + 2 * square + w8_times_of(square, one, 2) + BEFORE * 128, w8(0)), W8(BARBS * 16 - 17));
  const struct pairs two = w8_pairs_from(f->barbs, (barb >> 4) + ((ex < 0) & W8(BARBS)));
  const w8i on = barb & 15, back = 16 - on;
  const w8i hairs = ((two.a & 255) * back + (two.b & 255) * on) << 3;
  const w8i left = w8_load(l->left + i), shade = w8_load(l->shade + i);
  w8i in = W8(32767), band = w8(0);
  const int near = w8_some(edge < W8(19 * 128));
  const w4h much = w4_halves(f->much);
  if (near) {
    const w8i gap = (w8i)(((w8u)two.a >> 8) * (w8u)back + ((w8u)two.b >> 8) * (w8u)on) << 3;
    if (w8_some(gap)) {
      // At the edge they part here and there: from halfway out on.
      const w8i part = w8_ease(32767 - (w8_least(w8_times(w8_greatest(side, w8(0)) << 2, by.b), W8(255)) << 7));
      side -= w8_times_of(w8_times(part, gap), turn, 3);
      edge = w8_least(edge, side);
    }
    // Its edge is down: hairs of one length and another, with nothing
    // between them.
    const w8i wide = 704 + (hairs >> 9), some = w8_least(w8_greatest(edge + 333 + w8_times_of(hairs, one, 3), w8(0)), wide) << 5;
    in = w8_ease(w8_more(some, w8_times(some, w8_all(other, 0) - w8_times_of(hairs, other, 1))));
    const w8i reach = w8_least(w8_greatest(edge + w8_all(ends, 1), w8(0)), w8_all(ends, 2)) << 3;
    const w8i under = w8_times(w8_ease(reach + w8_times_of(reach, much, 0)), 32767 - in);
    w8_keep(l->shade + i, w8_greatest(shade, w8_times_of(under, much, 1) & (left >= W8(328))));
    band = w8_times(by.d, w8_ease(w8_part(-edge, -9 * 128, 8 * 128)));
    if (!w8_some(in)) return SEEN | OPEN;
  }

  // Bowed across, and lit from the upper left. What that and the rest does to
  // a color comes to: so much of it, and so much white.
  const w4h light_ = w4_halves(f->light), light_on = w4_halves(f->light_on), base = w4_halves(f->base), far = w4_halves(f->far);
  const w8i light = w8_times(2 * ex, w8_all(light_, 0) + w8_times_of(ax, light_on, 0)) + w8_times(ey - w8_all(base, 3), w8_all(light_, 1) + w8_times_of(ax, light_on, 1));
  const w8i tint = W8(P14(0.955f)) + w8_times_of(hairs, other, 2);
  w8i white = w8_times_of(light, much, 2);
  if (lifted) white += w8_times_of(w8_ease(w8_part(v, 0.55f * 819.2f, 0.4f * 819.2f)), much, 3);
  white = w8_least(w8_greatest(white, w8(0)), W8((int16_t)(0.7f * 8192.0f))) << 2;
  w8i keep = w8_times(tint + w8_times(tint, w8_times_of(light, other, 3)), 32767 - white);
  const int shafted = w8_some(away < W8(3 * 128));
  w8i beside = w8(0);
  if (shafted) {
    // The shaft, and a shadow beside it.
    const w8i off = ex - 141;
    beside = w8_by(w8_times(w8_ease(w8_part(-w8_greatest(off, -off), -205, 166)), w8_ease(w8_part(-v, -0.92f * 819.2f, 0.32f * 819.2f))), 0.17f);
    const w8i shaft = w8_by(w8_times(w8_ease(w8_part(w8_by(819 - v, 0.15625f) - away, -77, 128)), w8_ease(w8_part(-v, -0.95f * 819.2f, 0.21f * 819.2f))), 0.75f);
    const w8i open = 32767 - shaft, both = w8_times(32767 - beside, open);
    keep = w8_times(keep, both), white = w8_times(white, both) + shaft, beside = w8_times(beside, open);
  }
  const w8i here = w8_times(w8_times(left, in), 32767 - w8_by(shade, 0.6f));
  keep = w8_times(keep, here), white = w8_times(white, here) >> 2;
  if (near) band = w8_times(band, keep), keep -= band;
  if (shafted) beside = w8_times(beside, here) >> 1;
  const w4h lightest = w4_halves(inks->light), dark = w4_halves(inks->dark);
#define COLOR(which) { \
    w8i col = w8_times(w8_all(base, which) + w8_times_of(by.c, far, which), keep) + white; \
    if (near) col += w8_times_of(band, lightest, which); \
    if (shafted) col += w8_times_of(beside, dark, which); \
    w8_keep(l->sum[which] + i, w8_load(l->sum[which] + i) + col); \
  }
  COLOR(0) COLOR(1) COLOR(2)
#undef COLOR
  const w8i now = w8_times(left, 32767 - in);
  w8_keep(l->left + i, now);
  return SEEN | (w8_some(now >= W8(328)) ? OPEN : 0);
}

// Some of a row's eights, a bit for each, from one on.
INLINE uint32_t some_of(const uint32_t *restrict which, int from) {
  const int at = from & 31;
  return which[from >> 5] >> at | (at ? which[(from >> 5) + 1] << (32 - at) : 0);
}
INLINE void put_some(uint32_t *restrict which, int from, uint32_t bits) {
  const int at = from & 31;
  which[from >> 5] |= bits << at;
  if (at) which[(from >> 5) + 1] |= bits >> (32 - at);
}

// Which eights of the runs of a row their feathers come into with no wind.
void sonora_plumage_calm(const struct feather *restrict calm, struct run *restrict runs, int many, const int16_t *restrict shape, const struct places *restrict p) {
  for (struct run *r = runs; r < runs + many; r++) r->calm = comes_into(calm + r->feather, shape, p, r);
}

// A row of them, the first the nearest to the eye: as they lie with no wind,
// or as the wind has them, where any is lifted. `pale` is how much of the
// lightest color lies over it, if any does. `seen` is told in which of its
// eights a run can be seen; or, if there is a row `kept` from when that was
// said, with no wind, it is read, and what has not changed is copied.
void sonora_plumage(const uint8_t *restrict shown, const struct bound *restrict bound, const struct feather *restrict calm, const struct feather *restrict now, const struct run *restrict runs, int many, const int16_t *restrict shape, const struct inks *restrict inks, const struct places *restrict p, const int16_t *restrict pale, const uint8_t *restrict kept, uint32_t *restrict seen, int n, uint8_t *restrict rgba) {
  int16_t all[5][n] __attribute__((aligned(16)));
  const struct lines l = {all[0], all[1], {all[2], all[3], all[4]}};
  // Which eights there is still something to be seen in: at first, all that
  // have to be painted.
  uint32_t open[n / 256 + 2], paint[n / 256 + 2], here[many + 1];
  memset(paint, kept ? 0 : 0xff, sizeof paint);
  for (int k = 0; k < many; k++) {
    const struct run *r = runs + k;
    const int lifted = now && now[r->feather].ends[3];
    here[k] = lifted ? comes_into(now + r->feather, shape, p, r) : r->calm;
    if (kept && lifted) put_some(paint, r->from, here[k] | seen[k]);
  }
  memcpy(open, paint, sizeof open);
  memset(all[1], 0, 8 * (size_t)n);
  for (int i = 0; i < n; i += 8) w8_keep(l.left + i, w8(32767));
  for (int k = 0; k < many; k++) {
    const struct run *r = runs + k;
    const struct feather *f = (now && now[r->feather].ends[3] ? now : calm) + r->feather;
    uint32_t sees = 0;
    for (uint32_t bits = here[k] & some_of(open, r->from); bits; bits &= bits - 1) {
      const int b = __builtin_ctz(bits), at = r->from + b, is = feather_on(f, shape, inks, p, &l, 8 * at);
      if (is & SEEN) sees |= 1u << b;
      if (!(is & OPEN)) open[at >> 5] &= ~(1u << (at & 31));
    }
    if (seen && !kept) seen[k] = sees;
  }
  const w4h lightest = w4_halves(inks->light), ground = w4_halves(inks->ground);
  for (int i = 0; i < n; i += 8) {
    if (!(paint[i >> 8] >> (i >> 3 & 31) & 1)) {
      memcpy(rgba + 4 * i, kept + 4 * i, 32);
      continue;
    }
    const w8i left = w8_load(l.left + i), shade = w8_load(l.shade + i);
    w8i col[3] = {2 * w8_load(l.sum[0] + i) + w8_times_of(left, ground, 0), 2 * w8_load(l.sum[1] + i) + w8_times_of(left, ground, 1), 2 * w8_load(l.sum[2] + i) + w8_times_of(left, ground, 2)};
    if (pale) {
      const w8i k = w8_load(pale + i);
      col[0] = w8_mix(col[0], w8_all(lightest, 0), k), col[1] = w8_mix(col[1], w8_all(lightest, 1), k), col[2] = w8_mix(col[2], w8_all(lightest, 2), k);
    }
    const w8i dark = -w8_by(shade, 0.05f), light[3] = {dark, dark, -w8_by(shade, 0.03f)};
    w8_put(shown, bound, col, light, rgba + 4 * i);
  }
}
