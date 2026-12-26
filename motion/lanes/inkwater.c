// SPDX-License-Identifier: AGPL-3.0-only

// The rows of Ink Water (../src/pictures/inkwater.rs says how they are laid
// out). Places in the water are told in 8519.68ths of a unit, which is half
// the height of the screen: so many that the number of cells there are to a
// unit is a whole number of 65536ths of 256 for each of the five eddies.

#include "eights.h"

#ifndef __ARM_NEON
// a times b and then `on`, all 32 bits of each.
INLINE w8l w8_times_on(w8i a, int16_t b, uint32_t on) {
  return (w8l){{on + (uint32_t)(a[0] * b), on + (uint32_t)(a[1] * b), on + (uint32_t)(a[2] * b), on + (uint32_t)(a[3] * b)},
               {on + (uint32_t)(a[4] * b), on + (uint32_t)(a[5] * b), on + (uint32_t)(a[6] * b), on + (uint32_t)(a[7] * b)}};
}
#endif
// The upper bytes of each of two, y's first: a place in a square of 256.
INLINE w8i w8_in_square(w8u x, w8u y) {
#ifdef __ARM_NEON
  return (w8i)vsriq_n_u16((uint16x8_t)y, (uint16x8_t)x, 8);
#else
  return (w8i)((y & 0xff00) | x >> 8);
#endif
}

// --- the stir of the water ---------------------------------------------------------

// An eddy: where in its noise the middle of the picture is, in parts of a cell
// of which there are two to the 24th, how many cells there are to a unit, and
// how far it carries the water.
struct eddy { uint32_t across, down; int16_t size, pull, none[2]; };
// Where eight places are in the noise of an eddy, one way: which cell, in the
// upper eight bits, and how far on in it, less a half, in 32768ths of a half.
struct cells { w8u cell; w8i part; };
INLINE struct cells w8_cells(w8i at, uint32_t from, w4h size) {
#ifdef __ARM_NEON
  const int32x4_t begin = vdupq_n_s32((int)from);
  const uint16x8x2_t of = vuzpq_u16((uint16x8_t)vmlal_lane_s16(begin, vget_low_s16(Q16(at)), (int16x4_t)size, 0), (uint16x8_t)vmlal_lane_s16(begin, vget_high_s16(Q16(at)), (int16x4_t)size, 0));
  return (struct cells){(w8u)of.val[1], (w8i)(vsriq_n_u16(vshlq_n_u16(of.val[1], 8), of.val[0], 8) ^ vdupq_n_u16(0x8000))};
#else
  const w8l of = w8_times_on(at, size[0], from);
  return (struct cells){w8_bits_of(of, 16), (w8i)(w8_bits_of(of, 8) ^ 0x8000)};
#endif
}
// How steep noise is over a twentieth of the way from one corner to the next,
// `part` being the middle of that: so much of the most there is.
INLINE w8i w8_steep(w8i part) {
  const w8i all = W8(32685) - w8_times(part, part);
  return w8_times(all, all) + W8(109);
}
// How far noise has gone over from one corner to the next a fortieth of the
// way earlier, less a half.
INLINE w8i w8_over_before(w8i part) {
  const w8i u = w8_less(part, W8(1638)), u2 = w8_times(u, u);
  return w8_times(u, W8(30720) - w8_times(u2, W8(20480) - w8_by(u2, 0.1875f)));
}

// Water carried along by an eddy: sideways by how much more noise there is a
// little further down, and up by how much more there is a little further
// across. (What is between two places so near each other is how steep noise is
// halfway between them.) `slopes` has for each cell of its grid how much more
// there is on the way down and on the way across, halfway between its two
// sides, and how much more than on the one side that is on the other, all of
// noise being 16320.
INLINE void w8_stir(const int16_t *restrict slopes, const struct eddy *restrict e, w8i *restrict x, w8i *restrict y) {
  const w4h by = w4_halves(&e->size);
  const struct cells u = w8_cells(*x, e->across, by), v = w8_cells(*y, e->down, by);
  const struct fours of = w8_four_from(slopes, w8_in_square(u.cell, v.cell));
  *x += w8_times_of(w8_times(of.a + w8_times(of.c, w8_over_before(u.part)), w8_steep(v.part)), by, 1);
  *y -= w8_times_of(w8_times(of.b + w8_times(of.c, w8_over_before(v.part)), w8_steep(u.part)), by, 1);
}

// Places halfway between places, by a curve through the two on either side:
// of four rows, and, given eight along one, what is after each of the four
// after the first, or those four and these.
#ifdef __ARM_NEON
INLINE w8i w8_places_between(w8i before, w8i a, w8i b, w8i after) {
  const int16x8_t near = vrhaddq_s16(Q16(a), Q16(b)), far = vrhaddq_s16(Q16(before), Q16(after));
  return (w8i)vrsraq_n_s16(near, vsubq_s16(near, far), 3);
}
INLINE w4h w4_places_after(w8i v) {
  const int16x4_t low = vget_low_s16(Q16(v)), high = vget_high_s16(Q16(v));
  const int16x4_t near = vhadd_s16(vext_s16(low, high, 1), vext_s16(low, high, 2)), far = vhadd_s16(low, vext_s16(low, high, 3));
  return (w4h)vrsra_n_s16(near, vsub_s16(near, far), 3);
}
INLINE w8i w8_places_along(w8i v) {
  const int16x4x2_t both = vzip_s16(vext_s16(vget_low_s16(Q16(v)), vget_high_s16(Q16(v)), 1), (int16x4_t)w4_places_after(v));
  return (w8i)vcombine_s16(both.val[0], both.val[1]);
}
#else
INLINE w8i w8_places_between(w8i before, w8i a, w8i b, w8i after) {
  w8i out;
  for (int i = 0; i < 8; i++) {
    const int near = (a[i] + b[i] + 1) >> 1, far = (before[i] + after[i] + 1) >> 1;
    out[i] = (int16_t)(near + ((near - far + 4) >> 3));
  }
  return out;
}
INLINE w4h w4_places_after(w8i v) {
  w4h out;
  for (int i = 0; i < 4; i++) {
    const int near = (v[i + 1] + v[i + 2]) >> 1, far = (v[i] + v[i + 3]) >> 1;
    out[i] = (int16_t)(near + ((near - far + 4) >> 3));
  }
  return out;
}
INLINE w8i w8_places_along(w8i v) {
  const w4h after = w4_places_after(v);
  return (w8i){v[1], after[0], v[2], after[1], v[3], after[2], v[4], after[3]};
}
#endif

// Where water comes from that is at n places along a line: a row of how far
// across, and one of how far down, for the first `count` eddies.
void sonora_inkwater_line(const int16_t *restrict slopes, const struct eddy *restrict eddies, int count, struct even across, int down, int n, int16_t *restrict out) {
  const w8i by = w8_even_by(across);
  for (int i = 0; i < n; i += 8) {
    w8i x = w8_even(across, by, i), y = w8(down);
    for (int k = 0; k < count; k++) w8_stir(slopes, eddies + k, &x, &y);
    w8_keep(out + i, x), w8_keep(out + n + i, y);
  }
}

// --- the ink ----------------------------------------------------------------------

// A plume: its folds, which are a square of 256 by 256 places that comes round
// (and a row more), and where in it the middle of the picture is, in 256ths of
// one; where that is in the noise of its threads; and what it leaves of three
// colors, by how much ink there is.
struct plume { const uint8_t *folds; const int16_t *takes; int16_t fold_across, fold_down, thread_across, thread_down; };
// All of it: noise, how steep it is, and the eddies, of which `first` are for
// every fourth point and those up to `second` for every other one. By how far
// down a place is (`middles`): where the middle of each plume is, and one over
// how wide the first two are; and (`ends`) how much of those there is, how
// much of the third, and one over how wide that is. How much there is by how
// far from the middle (`core`). How strong the ink is (`much`), and how much
// of it is too little to show (`least`). Clear water where the light comes
// from, and how much more there is of each color further off.
struct water {
  const uint32_t *corners;
  const int16_t *slopes;
  const struct eddy *eddies;
  const uint8_t *shown;
  const struct bound *bound;
  const int16_t *middles, *ends, *core;
  struct plume plumes[3];
  int first, second;
  int16_t much, least, clear[4], further[4];
};
// How far from its middle a plume can be seen, and how far the table goes, in
// 512ths of how wide it is.
enum { SEEN = 940, CORE = 1024 };

INLINE void w8_inked(const struct water *restrict w, const struct easing *restrict easing, w8i x, w8i y, w8i col[3]) {
  const w8i none = w8(0), depth = (w8i)((w8u)w8_greatest(w8_more(y, W8(11076)), none) >> 6);
  const struct fours middles = w8_four_from(w->middles, depth), ends = w8_four_from(w->ends, depth);
  const w8i middle[3] = {middles.a, middles.b, middles.c}, over[3] = {middles.d, middles.d, ends.c}, much[3] = {ends.a, ends.a, ends.b};
  for (int k = 0; k < 3; k++) {
    const struct plume *p = &w->plumes[k];
    const w8i off = w8_absolute(w8_times(w8_less(x, middle[k]), over[k]));
    if (!w8_some((off < W8(SEEN)) & (much[k] > none))) continue;
    const w8i core = w8_times(w8_from(w->core, w8_least(off, W8(CORE - 1))), much[k]);
    // Its folds.
    const w8i half = w8_times(x, W8(P15(0.760216)));
    const w8u u = (w8u)(half + half + w8(p->fold_across)), v = (w8u)(w8_times(y, W8(P15(0.991586))) + w8(p->fold_down));
    uint32_t at[4];
    const char *four[8];
    w8_apart(w8_in_square(u, v), at);
    for (int i = 0; i < 4; i++) four[2 * i] = (const char *)p->folds + (at[i] & 0xffff), four[2 * i + 1] = (const char *)p->folds + (at[i] >> 16);
    const w8i fold = w8_among_bytes(four, 256, w8_low(u), (w8i)((v & 255) << 7)) - W8(2709);
    const w8i folded = w8_ease(w8_greatest(w8_more(fold, w8_by(fold, 0.209449f)), none));
    // Its threads.
    const w8i noise = w8_noise(w->corners, *easing, (w8u)(w8_by(x, 0.165264f) + w8(p->thread_across)), (w8u)(w8_by(y, 0.0961538f) + w8(p->thread_down)));
    const w8i from = w8_absolute(noise - W8(16256)), thread = W8(32512) - from - from;
    const w8i ink = w8_times(core, w8_by(folded, 0.666667f) + w8_by(w8_times(w8_times(thread, thread), thread), 0.34127f));
    const w8i shows = w8_greatest(w8_times_by(ink, w->much) - w8(w->least), none) >> 4;
    if (!w8_some(shows)) continue;
    const struct fours left = w8_four_from(p->takes, shows);
    col[0] = w8_times(col[0], left.a), col[1] = w8_times(col[1], left.b), col[2] = w8_times(col[2], left.c);
  }
}

// Clear water, `far` being how much further off than the light it is.
INLINE void w8_clear(const struct water *restrict w, w8i far, w8i col[3]) {
  const w4h further = w4_halves(w->further);
  col[0] = w8(w->clear[0]) + w8_times_of(far, further, 0), col[1] = w8(w->clear[1]) + w8_times_of(far, further, 1), col[2] = w8(w->clear[2]) + w8_times_of(far, further, 2);
}

// A row of every other point: what is shown there, in 128ths of a step, a row
// for each color, and where the water comes from but for the last eddy, across
// and down. `of` is that at every fourth point after the first of the eddies,
// two rows that are `apart`: one of them if it is the same row, or the four
// about it. The first is two before the first point's, and `far` is known at
// every eighth of these points.
void sonora_inkwater_halves(const struct water *restrict w, const int16_t *const of[4], int apart, const int16_t *restrict far, int n, int16_t *restrict out) {
  const struct easing easing = w8_easing();
  for (int i = 0; i < n; i += 8) {
    w8i at[2];
    for (int k = 0; k < 2; k++) {
      const int j = k * apart + i / 2 + 1;
      at[k] = w8_places_along(of[1] ? w8_places_between(w8_load(of[0] + j), w8_load(of[1] + j), w8_load(of[2] + j), w8_load(of[3] + j)) : w8_load(of[0] + j));
    }
    for (int k = w->first; k < w->second; k++) w8_stir(w->slopes, w->eddies + k, &at[0], &at[1]);
    w8_keep(out + 3 * n + i, at[0]), w8_keep(out + 4 * n + i, at[1]);
    for (int k = w->second; k < 5; k++) w8_stir(w->slopes, w->eddies + k, &at[0], &at[1]);
    w8i col[3];
    w8_clear(w, w8_eighth(far, i / 8), col);
    w8_inked(w, &easing, at[0], at[1], col);
    w8_in_steps(w->shown, w->bound, 1, col, 0);
    for (int c = 0; c < 3; c++) w8_keep(out + c * n + i, col[c]);
  }
}

// Which eights of a row's points are near something sharp: what is shown at
// every other point, in three rows of these (`of`), bends there by more than
// `most` 256ths of a step, along the row (1) or down (2). They begin four
// before the first of the row's.
void sonora_inkwater_sharp(const int16_t *const of[3], int apart, int most, int eights, uint8_t *restrict out) {
  uint8_t bent[2][16];
  for (int e = 0; e < eights; e += 2) {
    // (An eight's four, and the first of the next one's.)
    for (int half = 0; half < 2; half++) {
      w8i along = w8(0), down = w8(0);
      for (int c = 0; c < 3; c++) {
        const int j = c * apart + 4 * e + 4 + (half ? 1 : 0);
        const w8i here = w8_load(of[1] + j);
#ifdef __ARM_NEON
        along = w8_greatest(along, w8_absolute((w8i)vhaddq_s16(vld1q_s16(of[1] + j - 1), vld1q_s16(of[1] + j + 1)) - here));
        down = w8_greatest(down, w8_absolute((w8i)vhaddq_s16(vld1q_s16(of[0] + j), vld1q_s16(of[2] + j)) - here));
#else
        const int16_t *left = of[1] + j - 1, *right = of[1] + j + 1, *above = of[0] + j, *below = of[2] + j;
        along = w8_greatest(along, w8_absolute(EIGHT((int16_t)(((left[i] + right[i]) >> 1) - here[i]))));
        down = w8_greatest(down, w8_absolute(EIGHT((int16_t)(((above[i] + below[i]) >> 1) - here[i]))));
#endif
      }
      const w8b a = w8_low((w8u)(along > w8(most))), d = w8_low((w8u)(down > w8(most)));
      memcpy(bent[0] + 8 * half, &a, 8), memcpy(bent[1] + 8 * half, &d, 8);
    }
    for (int k = 0; k < 2 && e + k < eights; k++) {
      uint32_t four[4];
      for (int way = 0; way < 2; way++) for (int half = 0; half < 2; half++) memcpy(&four[2 * way + half], bent[way] + 8 * half + 4 * k, 4);
      out[e + k] = (uint8_t)(((four[0] | four[1]) != 0) | ((four[2] | four[3]) != 0) << 1);
    }
  }
}

// How far off than the light is, at places in two eights of a row, so many
// 32768ths of sixteen points after the beginning of each: `far` is known at
// every sixteenth, from eight before the first on.
INLINE w8i w8_far(const int16_t *restrict far, int one, int two, w8i on) {
  const int16_t *f = far + (one + 1) / 2, *g = far + (two + 1) / 2;
  const int16_t a = one % 2 ? 0 : 16384, b = two % 2 ? 0 : 16384, df = (int16_t)(f[1] - f[0]), dg = (int16_t)(g[1] - g[0]);
  if (one == two) return w8(f[0]) + w8_times_by(on + w8(a), df);
#ifdef __ARM_NEON
#define TWICE(x, y) (w8i)vcombine_s16(vdup_n_s16(x), vdup_n_s16(y))
#else
#define TWICE(x, y) (w8i){x, x, x, x, y, y, y, y}
#endif
  return TWICE(f[0], g[0]) + w8_times(on + TWICE(a, b), TWICE(df, dg));
#undef TWICE
}
// What is shown at eight places, given where they are but for the last eddy.
static __attribute__((noinline)) void w8_drawn(const struct water *restrict w, const struct easing *restrict easing, w8i at[2], w8i far, w8i col[3]) {
  for (int k = w->second; k < 5; k++) w8_stir(w->slopes, w->eddies + k, &at[0], &at[1]);
  w8_clear(w, far, col);
  w8_inked(w, easing, at[0], at[1], col);
  w8_in_steps(w->shown, w->bound, 1, col, 0);
}
// Two eights of a row that is one of every other point, too: those points are
// known, and the ones after them are worked out, four of each.
INLINE void w8_two_eights(const struct water *restrict w, const struct easing *restrict easing, const int16_t *restrict of, int apart, const int16_t *restrict far, int one, int two, uint8_t *restrict rgba) {
  const int16_t *places = of + 3 * apart;
  w8i at[2], col[3], a[3], b[3];
#ifdef __ARM_NEON
  for (int k = 0; k < 2; k++) at[k] = (w8i)vcombine_s16((int16x4_t)w4_places_after(w8_load(places + k * apart + 4 * one + 3)), (int16x4_t)w4_places_after(w8_load(places + k * apart + 4 * two + 3)));
  w8_drawn(w, easing, at, w8_far(far, one, two, (w8i){2048, 6144, 10240, 14336, 2048, 6144, 10240, 14336}), col);
  for (int c = 0; c < 3; c++) {
    const int16x4x2_t p = vzip_s16(vld1_s16(of + c * apart + 4 * one + 4), vget_low_s16(Q16(col[c]))), q = vzip_s16(vld1_s16(of + c * apart + 4 * two + 4), vget_high_s16(Q16(col[c])));
    a[c] = (w8i)vcombine_s16(p.val[0], p.val[1]), b[c] = (w8i)vcombine_s16(q.val[0], q.val[1]);
  }
#else
  for (int k = 0; k < 2; k++) {
    const w4h p = w4_places_after(w8_load(places + k * apart + 4 * one + 3)), q = w4_places_after(w8_load(places + k * apart + 4 * two + 3));
    at[k] = (w8i){p[0], p[1], p[2], p[3], q[0], q[1], q[2], q[3]};
  }
  w8_drawn(w, easing, at, w8_far(far, one, two, (w8i){2048, 6144, 10240, 14336, 2048, 6144, 10240, 14336}), col);
  for (int c = 0; c < 3; c++) for (int i = 0; i < 4; i++) {
    a[c][2 * i] = of[c * apart + 4 * one + 4 + i], a[c][2 * i + 1] = col[c][i];
    b[c][2 * i] = of[c * apart + 4 * two + 4 + i], b[c][2 * i + 1] = col[c][4 + i];
  }
#endif
  w8_put_bytes(a, rgba + 32 * one), w8_put_bytes(b, rgba + 32 * two);
}

// Those eights of a row that `sharp` marks, each point worked out by itself but
// for where the water comes from before the last eddy, which is between every
// other one of the row, or of the four rows about it: `of` has what `halves`
// gives for those, the rows of each `apart`.
void sonora_inkwater_row(const struct water *restrict w, const int16_t *const of[4], int apart, const int16_t *restrict far, const uint8_t *restrict sharp, int n, uint8_t *restrict rgba) {
  const struct easing easing = w8_easing();
  int before = -1;
  for (int e = 0; e < n / 8; e++) {
    if (!sharp[e]) continue;
    if (!of[1]) {
      if (before < 0) before = e;
      else w8_two_eights(w, &easing, of[0], apart, far, before, e, rgba), before = -1;
      continue;
    }
    w8i at[2], col[3];
    for (int k = 0; k < 2; k++) {
      const int j = (3 + k) * apart + 4 * e + 3;
      at[k] = w8_places_along(w8_places_between(w8_load(of[0] + j), w8_load(of[1] + j), w8_load(of[2] + j), w8_load(of[3] + j)));
    }
    w8_drawn(w, &easing, at, w8_far(far, e, e, (w8i)((w8u)w8_eighths >> 1)), col);
    w8_put_bytes(col, rgba + 32 * e);
  }
  if (before >= 0) w8_two_eights(w, &easing, of[0], apart, far, before, before, rgba);
}
