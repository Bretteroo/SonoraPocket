// SPDX-License-Identifier: AGPL-3.0-only

// The ground of ../src/pictures/loworbit.rs: lit, a row of a map of it at a
// time, and read off such a map onto the screen. (../src/eights/loworbit.rs
// says what of.)
//
// A byte of NASA's maps is 128 parts here for each of its steps, so that all
// of one is 32640.

#include "eights.h"

// How many columns there are past the last of a row that is kept, which are
// its first ones again.
#define AGAIN 8
// The most columns a row may have.
#define MOST 2048

// --- reading it off -----------------------------------------------------------------

// Some eights of points of the screen. Each is between four of the map's:
// `across` says which column the left ones are in and how far on it is, in
// 32nds, before the ground has turned, `row` which row the upper ones are in,
// and `down` how far on it is from there, in 32nds.
void sonora_loworbit_read(const uint32_t *restrict cells, int wide, int turned, const uint16_t *restrict across, const uint16_t *restrict row, const uint8_t *restrict down, int eights, uint8_t *restrict rgba) {
  const int stride = 4 * (wide + AGAIN);
#if defined(__ARM_NEON) && !defined(__aarch64__)
  const uint16x8_t on = vdupq_n_u16((uint16_t)turned), all = vdupq_n_u16((uint16_t)(wide - 1)), parts = vdupq_n_u16(31);
  const uint32x4_t first = vdupq_n_u32((uint32_t)cells);
  const uint16x4_t by = vdup_n_u16((uint16_t)stride);
  for (; eights > 0; eights--, across += 8, row += 8, down += 8, rgba += 32) {
    const uint16x8_t at = vaddq_u16(vld1q_u16(across), on), column = vandq_u16(vshrq_n_u16(at, 5), all), rows = vld1q_u16(row);
    const uint32x4_t a = vmlal_u16(vaddq_u32(first, vshll_n_u16(vget_low_u16(column), 2)), vget_low_u16(rows), by);
    const uint32x4_t b = vmlal_u16(vaddq_u32(first, vshll_n_u16(vget_high_u16(column), 2)), vget_high_u16(rows), by);
    const uint8x8_t part = vmovn_u16(vandq_u16(at, parts)), low = vld1_u8(down);
    const uint8x8x2_t twice = vzip_u8(part, part);
    const uint16x4x2_t left = vzip_u16(vreinterpret_u16_u8(twice.val[0]), vreinterpret_u16_u8(twice.val[0])), right = vzip_u16(vreinterpret_u16_u8(twice.val[1]), vreinterpret_u16_u8(twice.val[1]));
    uint32_t p[8];
    w4_apart((w4i)a, (int *)p, (int *)p + 1, (int *)p + 2, (int *)p + 3);
    w4_apart((w4i)b, (int *)p + 4, (int *)p + 5, (int *)p + 6, (int *)p + 7);
#define BETWEEN(a, b, k) vrshrn_n_u16(vmlsl_u8(vmlal_u8(vshll_n_u8(a, 5), b, k), a, k), 5)
#define DOWN(n) ({ \
  const uint8_t *from_ = (const uint8_t *)p[n]; \
  __builtin_prefetch(from_ + 3 * stride); \
  const uint8x8_t upper_ = vld1_u8(from_), lower_ = vld1_u8(from_ + stride), much_ = vdup_lane_u8(low, n); \
  BETWEEN(upper_, lower_, much_); })
#define TWO(n, much) ({ \
  const uint32x2x2_t sides_ = vtrn_u32(vreinterpret_u32_u8(DOWN(n)), vreinterpret_u32_u8(DOWN(n + 1))); \
  const uint8x8_t left_ = vreinterpret_u8_u32(sides_.val[0]), right_ = vreinterpret_u8_u32(sides_.val[1]), on_ = vreinterpret_u8_u16(much); \
  BETWEEN(left_, right_, on_); })
    const uint8x8_t one = TWO(0, left.val[0]), two = TWO(2, left.val[1]);
    vst1q_u8(rgba, vcombine_u8(one, two));
    const uint8x8_t three = TWO(4, right.val[0]), four = TWO(6, right.val[1]);
    vst1q_u8(rgba + 16, vcombine_u8(three, four));
#undef TWO
#undef DOWN
#undef BETWEEN
  }
#else
  for (int i = 0; i < 8 * eights; i++) {
    const int at = (uint16_t)(across[i] + turned), on = at & 31, low = down[i];
    const uint8_t *upper = (const uint8_t *)cells + (size_t)row[i] * (size_t)stride + 4 * (at >> 5 & (wide - 1)), *lower = upper + stride;
#define BETWEEN(a, b, k) (((a) * (32 - (k)) + (b) * (k) + 16) >> 5)
    for (int c = 0; c < 4; c++) rgba[4 * i + c] = (uint8_t)BETWEEN(BETWEEN(upper[c], lower[c], low), BETWEEN(upper[c + 4], lower[c + 4], low), on);
#undef BETWEEN
  }
#endif
}

// --- the maps -----------------------------------------------------------------------

// Two rows of a map that comes round, one above the other, how far on from the
// upper to the lower it is, in 128ths, and from which column on. There may be
// none, and then there is nothing in it.
struct strip { const uint8_t *above, *below; int32_t wide, from, down; };

INLINE w8b eight_of(const uint8_t *restrict row, int at, int wide) {
  uint8_t some[8];
  at &= wide - 1;
  if (RARE(at + 8 > wide)) {
    for (int i = 0; i < 8; i++) some[i] = row[(at + i) & (wide - 1)];
    row = some, at = 0;
  }
#ifdef __ARM_NEON
  return (w8b)vld1_u8(row + at);
#else
  w8b of;
  memcpy(&of, row + at, 8);
  return of;
#endif
}
INLINE int within(int x, int least, int most) { return x < least ? least : x > most ? most : x; }
INLINE w8b w8_byte(int x) { const uint8_t v = (uint8_t)x; return (w8b){v, v, v, v, v, v, v, v}; }

static void laid(const struct strip *restrict s, int on, int n, int16_t *restrict out) {
  if (!s->above) {
    memset(out, 0, (size_t)((n + 7) & ~7) * 2);
    return;
  }
  const w8b upper = w8_byte(128 - s->down), lower = w8_byte(s->down);
  for (int i = 0; i < n; i += 8) {
    const int at = s->from + on + i;
    w8_keep(out + i, (w8i)w8_and_bytes(w8_bytes(eight_of(s->above, at, s->wide), upper), eight_of(s->below, at, s->wide), lower));
  }
}

// What a map has at some eights of columns, each `past` 256ths of one on from
// where it is itself, and as soft as `soft` says at every eighth: from none of
// the way to the next smaller size of it to all, in 255ths.
static void read(const struct strip two[2], int past, const uint8_t *restrict soft, int eights, int16_t *restrict out) {
  int16_t some[MOST + 16];
  const int n = 8 * eights;
  if (past & 255) {
    const int16_t on = (int16_t)((past & 255) << 7);
    laid(two, past >> 8, n + 1, some);
    for (int i = 0; i < n; i += 8) {
      const w8i here = w8_load(some + i);
      w8_keep(out + i, here + w8_times_by(w8_load(some + i + 1) - here, on));
    }
  } else {
    laid(two, past >> 8, n, out);
  }
  int any = 0;
  for (int e = 0; e <= eights; e++) any |= soft[e];
  if (!any) return;
  // A smaller one's columns are twice as wide, so of every two here one is
  // left of its middle, and one is right of it.
  const int left = past - 128, right = past + 128, later = (right >> 9) - (left >> 9);
  const int16_t by_left = (int16_t)((left & 511) << 6), by_right = (int16_t)((right & 511) << 6);
  laid(two + 1, left >> 9, n / 2 + 10, some);
  for (int e = 0; e < eights; e += 2) {
    const int16_t *from = some + 4 * e;
    if (!(soft[e] | soft[e + 1] | (e + 2 <= eights ? soft[e + 2] : 0))) continue;
    const w8i a = w8_load(from), b = w8_load(from + later);
    const struct pairs both = w8_by_turns(a + w8_times_by(w8_load(from + 1) - a, by_left), b + w8_times_by(w8_load(from + later + 1) - b, by_right));
    for (int k = 0; k < 2 && e + k < eights; k++) {
      const int low = soft[e + k] << 7, high = soft[e + k + 1] << 7;
      const w8i here = w8_load(out + 8 * (e + k)), much = w8(low) + w8_times_by(w8_eighths, (int16_t)(high - low));
      w8_keep(out + 8 * (e + k), here + w8_times((k ? both.b : both.a) - here, much));
    }
  }
}

void sonora_loworbit_soft(const struct strip two[2], int past, const uint8_t *restrict soft, int eights, int16_t *restrict out) { read(two, past, soft, eights, out); }

// --- lighting it ----------------------------------------------------------------------

struct orbit {
  const uint8_t *shown;
  struct bound bound;
  // By how much a place is turned to us, in 512ths: what the air leaves of its
  // light (three times), and of its lamps' light; how blue it makes it (three
  // times), and all; how light the air itself is there, how much more where
  // the sun lights it from behind, and where it is going down; and one over
  // how far out it is, in 4096ths.
  const int16_t (*up)[16];
  // By how high the sun stands, in 256ths from -1 on: the color of daylight,
  // and how many lamps are lit; the blue of the air in it, and how much of the
  // night there is.
  const int16_t (*high)[8];
  // And how much there is of dusk.
  const int16_t *dusk;
  // By how far toward the sun a place at the edge is, in 256ths from -1 on:
  // how far the air is lit, and how near it is to where the sun goes down.
  const int16_t (*side)[2];
  // The sun in the sea, by 4096ths from three quarters on, and the moon, by
  // 512ths.
  const int16_t *shine, *moon;
  // The colors of the air, of the sun going down, and of dusk; of a lamp, and
  // how much whiter a bright one is.
  int16_t air[8], late[8], twilight[8], lamp[4], whiter[4];
  // By how much more all that is bounded is there, in 32768ths, and whether
  // there is no map yet.
  int16_t more, plain;
};

struct line {
  struct strip ground[2], lights[2], cloud[2], glow[2];
  // The cloud's own part of the map, how far down it the row is, in 256ths,
  // and how far on, from the first column, it has gone.
  const uint8_t *clouds;
  int32_t clouds_wide, clouds_high, clouds_down, clouds_from, past;
  const int16_t *cosines, *sines;
  const uint8_t *soft;
  // The ground's colors by its byte, in half steps: by day, and how much of it
  // is water, and by night.
  const int16_t (*colors)[4];
  // Lightning, at each column, if there is any.
  const int16_t *storm;
  // Everything that goes by where a place is: what it is there, and how much
  // more of it by the cosine and by the sine of how far round that is.
  int16_t up[2], high[3], side[3], shine[3], moon[3], across[2], down[2];
  int32_t eights, first, wide;
};

// What there is at every eighth column.
struct edge { int16_t a[8], b[8]; int16_t glint, kind; };
enum { DAY = 1, NIGHT = 2 };

#define EDGES (MOST / 8 + 16)

static void edges(const struct orbit *restrict o, const struct line *restrict l, struct edge *restrict out, int16_t *restrict across, int16_t *restrict down) {
  int16_t up[EDGES], high[EDGES], side[EDGES], shine[EDGES], moon[EDGES];
  for (int e = 0; e <= l->eights; e += 8) {
    const w8i c = w8_load(l->cosines + e), s = w8_load(l->sines + e);
#define AT(of) (w8(l->of[0]) + w8_times_by(c, l->of[1]) + w8_times_by(s, l->of[2]))
    const w8i z = w8_greatest(w8(l->up[0]) + w8_times_by(c, l->up[1]), w8(0)), h = AT(high);
    w8_keep(up + e, (z + 32) >> 6), w8_keep(high + e, h);
    w8_keep(side + e, AT(side)), w8_keep(shine + e, AT(shine));
    w8_keep(moon + e, AT(moon) - (w8_times(z, z) >> 2));
#undef AT
    w8_keep(across + e, w8_times_by(c, l->across[0]) + w8_times_by(s, l->across[1]));
    w8_keep(down + e, w8(l->down[0]) + w8_times_by(h, l->down[1]));
  }
  for (int e = 0; e <= l->eights; e++) {
    struct edge *to = out + e;
    const int16_t *u = o->up[within(up[e], 0, 512)];
    const int h = within(high[e], -16384, 16383) + 16384;
    const w8i low = w8_load(o->high[h >> 6]), sun = low + w8_times_by(w8_load(o->high[(h >> 6) + 1]) - low, (int16_t)((h & 63) << 9));
    int16_t lit[8];
    w8_keep(lit, sun);
    w8_keep(to->a, w8_times(w8_load(u), sun));
    const int16_t *s = o->side[within((side[e] * u[11] >> 12) + 16384 + 32, 0, 32768) >> 6];
    const int air = u[8] + (u[9] * s[0] >> 15), late = u[10] * s[1] >> 15;
    w8i col = w8_times_by(w8_load(o->air), (int16_t)air) + w8_times_by(w8_load(o->late), (int16_t)late) + w8_times_by(w8_load(o->twilight), o->dusk[(h + 32) >> 6]);
    int16_t of[8];
    w8_keep(of, col);
    for (int k = 0; k < 3; k++) to->b[k] = of[k], of[k] += of[k] * o->more >> 15;
    const int light = (of[0] * 6966 + of[1] * 23436 + of[2] * 2366) >> 15;
    const int kept = light > o->bound.knee ? o->bound.held[light >> 3] : 32767;
    for (int k = 0; k < 3; k++) to->b[4 + k] = (int16_t)(of[k] * kept >> 15);
    to->b[3] = lit[3];
    const int m = moon[e] >> 4, g = shine[e] - 12288;
    to->b[7] = m >= 512 ? 0 : o->moon[within(m, 0, 511)];
    to->glint = g <= 0 ? 0 : o->shine[within(g >> 2, 0, 1024)];
    to->kind = (int16_t)((h > 16384 - 830 ? DAY : 0) | (h < 16384 + 3290 || o->plain ? NIGHT : 0));
  }
}

// How much of the clear is gone where the map has so much cloud.
INLINE w8i covered(w8i thick) { return w8_ease(w8_part(thick, 0.04f * 32640, 0.56f * 32640)); }

void sonora_loworbit_lit(const struct orbit *restrict o, const struct line *restrict l, uint32_t *restrict cells) {
  int16_t ground[MOST + 8], cloud[MOST + 8], lights[MOST + 8], glow[MOST / 4 + 16], glows[MOST / 4 + 16], across[EDGES], down[EDGES];
  struct edge edge[EDGES];
  const int eights = l->eights;
  edges(o, l, edge, across, down);
  int kinds = 0;
  for (int e = 0; e <= eights; e++) kinds |= edge[e].kind;
  read(l->ground, 0, l->soft, eights, ground);
  read(l->cloud, l->past, l->soft, eights, cloud);
  if (kinds & NIGHT) {
    read(l->lights, 0, l->soft, eights, lights);
    // (What there is at every fourth column's left edge.)
    laid(l->glow, 0, 2 * eights + 3, glow), laid(l->glow + 1, 0, 2 * eights + 3, glows);
  }
  const w8i all = W8(32767), none = w8(0);
  for (int e = 0; e < eights; e++) {
    const struct edge *here = edge + e, *next = here + 1;
    const int kind = here->kind | next->kind, i = 8 * e;
    const w4h a = w4_halves(here->a), a2 = w4_halves(here->a + 4), b = w4_halves(here->b), b2 = w4_halves(here->b + 4);
    const w4h da = w4_halves(next->a) - a, da2 = w4_halves(next->a + 4) - a2, db = w4_halves(next->b) - b, db2 = w4_halves(next->b + 4) - b2;
#define ALONG(of, n) (w8_all(of, n) + w8_times_of(w8_eighths, d##of, n))
    const w8i ground_ = w8_load(ground + i), thick = w8_load(cloud + i), cover = covered(thick);
    // (A place in a table of fours, of which there are two for each half step.)
    const w8i which = (w8i)(((w8u)ground_ >> 6) << 1);
    w8i light[3] = {none, none, none}, col[3];
    if (kind & DAY) {
      // The cloud a little further toward the sun, which throws its shadow
      // here.
      const int at = l->clouds_from + 256 * i + ((across[e] + across[e + 1]) >> 1), y = l->clouds_down + ((down[e] + down[e + 1]) >> 1);
      w8i before = none;
      if (l->clouds) {
        const int low = within(y, 0, ((l->clouds_high - 1) << 8) - 1);
        const uint8_t *above = l->clouds + (low >> 8) * l->clouds_wide, *below = above + l->clouds_wide;
        const w8b right = w8_byte((at & 255) >> 1), left = w8_byte(128) - right;
        const w8i one = (w8i)w8_and_bytes(w8_bytes(eight_of(above, at >> 8, l->clouds_wide), left), eight_of(above, (at >> 8) + 1, l->clouds_wide), right);
        const w8i two = (w8i)w8_and_bytes(w8_bytes(eight_of(below, at >> 8, l->clouds_wide), left), eight_of(below, (at >> 8) + 1, l->clouds_wide), right);
        before = one + w8_times_by(two - one, (int16_t)((low & 255) << 7));
      }
      const w8i shade = all - w8_by(covered(before), 0.6f);
      const w8i bright = w8_least(w8_greatest(W8(P14(0.3)) + w8_by(thick, 1.3f * 16384 / 32640) - w8_by(before, 0.8f * 16384 / 32640), W8(P14(0.14))), W8(16384));
      const struct fours day = w8_four_from(l->colors[0], which);
      w8i lit[3] = {w8_times(day.a, shade), w8_times(day.b, shade), w8_times(day.c, shade)};
      lit[0] = w8_mix(lit[0], w8_by(bright, 0.8f), cover), lit[1] = w8_mix(lit[1], w8_by(bright, 0.82f), cover), lit[2] = w8_mix(lit[2], w8_by(bright, 0.85f), cover);
      if (here->glint | next->glint) {
        const w8i glint = w8_times(w8_times(w8(here->glint) + w8_times_by(w8_eighths, (int16_t)(next->glint - here->glint)), day.d), all - cover);
        lit[0] += glint, lit[1] += w8_by(glint, 0.96f), lit[2] += w8_by(glint, 0.88f);
      }
      light[0] = w8_times(lit[0], ALONG(a, 0)) + ALONG(a2, 0);
      light[1] = w8_times(lit[1], ALONG(a, 1)) + ALONG(a2, 1);
      light[2] = w8_times(lit[2], ALONG(a, 2)) + ALONG(a2, 2);
    }
    uint8_t *to = (uint8_t *)(cells + (((l->first + e) << 3) & (l->wide - 1)));
    if (!(kind & NIGHT)) {
      w8_show(o->shown, light[0] + ALONG(b2, 0), light[1] + ALONG(b2, 1), light[2] + ALONG(b2, 2), to);
      continue;
    }
    const w4h lamp = w4_halves(o->lamp), whiter = w4_halves(o->whiter);
    const w8i dark = ALONG(b, 3);
    const struct fours night = w8_four_from(l->colors[0], which + 1);
    col[0] = night.a, col[1] = night.b, col[2] = night.c;
    if (here->b[7] | next->b[7]) {
      // The moon in the sea.
      const w8i moon = w8_times(ALONG(b2, 3), night.d);
      col[0] += w8_by(moon, 0.005f), col[1] += w8_by(moon, 0.0075f), col[2] += w8_by(moon, 0.013f);
    }
    // The glow of towns, on the ground, and on the cloud over it.
    const int soft = l->soft[e], softer = l->soft[e + 1];
    int16_t g[3];
    for (int k = 0; k < 3; k++) {
      const int from = glow[2 * e + k], to_ = glows[2 * e + k], much = k == 1 ? (soft + softer) >> 1 : k ? softer : soft;
      g[k] = (int16_t)(from + ((to_ - from) * much >> 8));
    }
    const w8i town = w8_greatest(w8_twos(g[0], g[1]) + w8_times(w8_quarters + 4096, w8_twos((int16_t)(g[1] - g[0]), (int16_t)(g[2] - g[1]))) - W8((int16_t)(0.012f * 32640)), none);
    const w8i lit = w8_times(town, dark);
    const w8i near = w8_times(w8_by(lit, 0.5f * 16384 / 32640), all - w8_by(cover, 0.45f)), over = w8_by(lit, 0.16f * 16384 / 32640), much = w8_by(cover, 0.8f);
    col[0] = w8_mix(col[0] + w8_times_of(near, lamp, 0), W8(P14(0.0075)) + w8_times_of(over, lamp, 0), much);
    col[1] = w8_mix(col[1] + w8_times_of(near, lamp, 1), W8(P14(0.01)) + w8_times_of(over, lamp, 1), much);
    col[2] = w8_mix(col[2] + w8_times_of(near, lamp, 2), W8(P14(0.0155)) + w8_times_of(over, lamp, 2), much);
    if (here->a[7] < 32760 || next->a[7] < 32760) {
      const w8i left = ALONG(a2, 3);
      for (int k = 0; k < 3; k++) col[k] = w8_times(col[k], left);
    }
    col[0] += ALONG(b, 0), col[1] += ALONG(b, 1), col[2] += ALONG(b, 2);
    if (l->storm) {
      const w8i bolt = w8_load(l->storm + i);
      if (w8_some(bolt > none)) {
        const w8i flash = w8_times(w8_times(w8_times(bolt, cover), cover), dark);
        col[0] += w8_by(flash, 0.62f), col[1] += w8_by(flash, 0.72f), col[2] += flash;
      }
    }
    if (o->more) for (int k = 0; k < 3; k++) col[k] += w8_times_by(col[k], o->more);
    // The lamps themselves.
    if (here->a[3] | next->a[3]) {
      w8i bright = w8_greatest(w8_load(lights + i) - W8((int16_t)(0.03f * 32640)), none);
      bright += w8_by(bright, 0.03f);
      const w8i white = w8_times(bright, bright);
      const w8i spark = w8_times(w8_times(w8_by(bright, 1.25f * 16384 / 32640) + w8_by(town, 0.18f * 16384 / 32640), all - much), ALONG(a, 3));
      light[0] += w8_times(spark, w8_all(lamp, 0) + w8_times_of(white, whiter, 0));
      light[1] += w8_times(spark, w8_all(lamp, 1) + w8_times_of(white, whiter, 1));
      light[2] += w8_times(spark, w8_all(lamp, 2) + w8_times_of(white, whiter, 2));
    }
    w8_put(o->shown, &o->bound, col, light, to);
#undef ALONG
  }
  memcpy(cells + l->wide, cells, 4 * AGAIN);
}
