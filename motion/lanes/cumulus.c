// SPDX-License-Identifier: AGPL-3.0-only

// What cumulus works out of its clouds ahead, and its rows
// (../src/pictures/cumulus.rs says how they are laid out).

#include "ahead.h"

// --- ahead -------------------------------------------------------------------------

// One depth of heaped cloud. It is noise at five sizes, bent about by noise at
// three, and its edge heaped by that at three more. `turned` is how far that
// bends each size, in 256ths, and `sunward` how much farther toward the sun the
// other look at it is; `edge` is where the cloud's edge begins, and its shaded
// side with it.
struct heaps { struct places bent[2][3], heaped[3], cloud[5]; int16_t turned[5][2]; int32_t sunward[5][2]; int32_t edge; };

// Eight numbers as bytes, none less than nothing or more than there is room
// for, and two of them by turns.
INLINE void keep_two(uint8_t *restrict to, w8i a, w8i b) {
#ifdef __ARM_NEON
  vst2_u8(to, ((uint8x8x2_t){{vqmovun_s16(Q16(a)), vqmovun_s16(Q16(b))}}));
#else
  for (int i = 0; i < 8; i++) to[2 * i] = (uint8_t)(a[i] < 0 ? 0 : a[i] > 255 ? 255 : a[i]), to[2 * i + 1] = (uint8_t)(b[i] < 0 ? 0 : b[i] > 255 ? 255 : b[i]);
#endif
}

// A depth of cloud at `wide` columns, whole eights, of `high` rows of its
// grid. For each place there are two bytes: how far up its edge the cloud is, in
// 128ths and from half of that below it on, and how far into its shaded side
// the place is, in 255ths.
void sonora_cumulus_heaps(const int16_t *restrict pairs, const struct heaps *restrict of, int64_t column, int64_t row, int wide, int high, uint8_t *restrict out) {
  struct at bent[2][3], heaped[3], cloud[5];
  for (int k = 0; k < 2; k++) begin(bent[k], of->bent[k], 3, column, row);
  begin(heaped, of->heaped, 3, column, row), begin(cloud, of->cloud, 5, column, row);
  for (int y = 0; y < high; y++) {
    for (int i = 0; i < wide; i += 8, out += 16) {
#define NOISE(at) w8_noise_ahead(pairs, eight_at(&(at), 0, i), eight_at(&(at), 1, i))
      // How far it is bent, in 65536ths.
      w8i by[2];
      for (int k = 0; k < 2; k++) {
        by[k] = w8(0);
        for (int n = 0; n < 3; n++) by[k] += w8_times_by(NOISE(bent[k][n]), P15(0.34f * 2.0f * SIZE_OF(n, 3)));
      }
      w8i heap = w8(-P15(0.035f));
      for (int n = 0; n < 3; n++) heap += w8_times_by(NOISE(heaped[n]), P15(0.07f * SIZE_OF(n, 3)));
#undef NOISE
      w8i here = w8(0), sunward = w8(0);
      for (int n = 0; n < 5; n++) {
        const int16_t a = of->turned[n][0], b = of->turned[n][1];
        w8l px = moved(eight_at(&cloud[n], 0, i), by[0], a, by[1], (int16_t)-b), py = moved(eight_at(&cloud[n], 1, i), by[0], b, by[1], a);
        here += w8_times_by(w8_noise_ahead(pairs, px, py), P15(SIZE_OF(n, 5)));
        px.a += (uint32_t)of->sunward[n][0], px.b += (uint32_t)of->sunward[n][0], py.a += (uint32_t)of->sunward[n][1], py.b += (uint32_t)of->sunward[n][1];
        sunward += w8_times_by(w8_noise_ahead(pairs, px, py), P15(SIZE_OF(n, 5)));
      }
      const w8i edge = w8_times_by(w8_less(w8_more(here, heap), w8(of->edge)), P15(128.0f / P15(0.05f)));
      // Where the cloud thins toward the sun, this side of it is lit.
      const w8i thins = w8_less(w8_more(sunward, heap), w8(of->edge)), part = w8_ease(w8_part(thins, 0, P15(0.125f)));
      keep_two(out, edge + w8(64), w8_ease(w8_part(part, P15(0.15f), P15(0.85f))) >> 7);
    }
    for (int k = 0; k < 2; k++) next_row(bent[k], of->bent[k], 3);
    next_row(heaped, of->heaped, 3), next_row(cloud, of->cloud, 5);
  }
}

// --- the rows ----------------------------------------------------------------------

// A depth of cloud in a row: where it is read, and where its shadow is; how much
// of it there is at this height, and how much light its shadow takes; what color
// it is where the sun is on it, and how much less there is of that in the shade.
struct depth { struct spot here, shadow; int16_t much, shade, lit[3], less[3], unused[2]; };

// The sky at this height, the most there is of the glow about the sun, the high
// cloud's color, and how much of it there is at the most.
struct sky { struct depth depth[3]; struct spot high; int16_t plain[3], glow[3], cloud[3], most; };

// The edge of a cloud begins at so many of what a place has.
enum { EDGE = 64 };

// How far up its edge a cloud is, eased.
INLINE w8i body_of(w8u edge) {
#ifdef __ARM_NEON
  return w8_ease((w8i)vminq_u16(vqsubq_u16((uint16x8_t)edge, vdupq_n_u16(EDGE * 255)), vdupq_n_u16(128 * 255)));
#else
  return w8_ease(EIGHT((int16_t)(edge[i] < EDGE * 255 ? 0 : edge[i] - EDGE * 255 > 128 * 255 ? 128 * 255 : edge[i] - EDGE * 255)));
#endif
}

// One depth laid over a row, where there is any of it: its shadow on what is
// behind it, and itself.
INLINE void lay(const struct depth *restrict depth, int twice, int n, int16_t *restrict col) {
  const w4h lit = w4_halves(depth->lit), less = w4_halves(depth->less);
  for (int i = 0; i < n; i += RUN, col += RUN) {
    const int is_here = some(&depth->here, i, twice), is_shadow = some(&depth->shadow, i, twice);
    if (!is_here && !is_shadow) continue;
    w8u edge[2], shaded[2], thrown[2];
    if (is_here) read_two(&depth->here, i, twice, 1, edge, shaded);
    if (is_shadow) read_two(&depth->shadow, i, twice, 0, thrown, 0);
    for (int k = 0; k < 2; k++) {
      int16_t *restrict of = col + 8 * k;
      w8i c[3] = {w8_load(of), w8_load(of + n), w8_load(of + 2 * n)};
      w8i shade = is_shadow ? w8_times_by(body_of(thrown[k]), depth->shade) : w8(0);
      if (is_here) {
        const w8i there = body_of(edge[k]), body = w8_times_by(there, depth->much), much = w8_times((w8i)(shaded[k] >> 1), w8_ease(w8_more(there, there)));
        if (is_shadow) shade -= w8_times(shade, body);
#define OF(n) { \
          if (is_shadow) c[n] -= w8_times(c[n], shade); \
          c[n] += w8_times(w8_all(lit, n) - w8_times_of(much, less, n) - c[n], body); }
        OF(0) OF(1) OF(2)
#undef OF
      } else {
        for (int n = 0; n < 3; n++) c[n] -= w8_times(c[n], shade);
      }
      w8_keep(of, c[0]), w8_keep(of + n, c[1]), w8_keep(of + 2 * n, c[2]);
    }
  }
}

// `n` points of a row, whole sixteens; `glow` is how much there is of the glow
// at every eighth and how much more at the next, and there is `room` for three
// numbers at each.
INLINE void row_of(const uint8_t *restrict shown, const struct bound *restrict bound, const struct sky *restrict sky, const int16_t (*restrict glow)[2], int twice, int n, int16_t *restrict room, uint8_t *restrict rgba) {
  const w4h plain = w4_halves(sky->plain), bright = w4_halves(sky->glow), cloud = w4_halves(sky->cloud);
  int16_t *restrict col = room;
  for (int i = 0; i < n; i += RUN) {
    const int clouded = some(&sky->high, i, twice);
    w8u high[2];
    if (clouded) read_one(&sky->high, i, twice, high);
    for (int k = 0; k < 2; k++, glow++) {
      const w8i near = w8((*glow)[0]) + w8_times_by(ramp, (*glow)[1]), much = clouded ? w8_times_by((w8i)(high[k] >> 1), sky->most) : w8(0);
#define OF(c) { \
        w8i of = w8_all(plain, c) + w8_times_of(near, bright, c); \
        if (clouded) of += w8_times(w8_all(cloud, c) - of, much); \
        w8_keep(col + c * n + i + 8 * k, of); }
      OF(0) OF(1) OF(2)
#undef OF
    }
  }
  for (int d = 0; d < 3; d++) lay(&sky->depth[d], twice, n, col);
  const w8i none[3] = {w8(0), w8(0), w8(0)};
  for (int i = 0; i < n; i += 8, rgba += 32) {
    const w8i of[3] = {w8_load(col + i), w8_load(col + n + i), w8_load(col + 2 * n + i)};
    w8_put(shown, bound, of, none, rgba);
  }
}

void sonora_cumulus(const uint8_t *restrict shown, const struct bound *restrict bound, const struct sky *restrict sky, const int16_t (*restrict glow)[2], int twice, int n, int16_t *restrict room, uint8_t *restrict rgba) {
  if (twice) row_of(shown, bound, sky, glow, 1, n, room, rgba);
  else row_of(shown, bound, sky, glow, 0, n, room, rgba);
}
