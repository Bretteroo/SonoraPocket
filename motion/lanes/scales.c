// SPDX-License-Identifier: AGPL-3.0-only

// The rows of scales (../src/pictures/scales.rs says how they are laid out).
//
// A place on the skin is in 2048ths of the way from one scale of a row to the
// next. The rows are half as far apart, and every other one is half a scale
// further on. How steep something is is in 8192ths, and what goes by how it
// faces the light in 4096ths.

#include "eights.h"

#define CELL 2048
#define HALF 1024

struct skin {
  // By how far a point is from the middle of the nearest even row: how far a
  // scale of that row reaches to either side there, and one of the odd row;
  // and how much of the way to its edge that is in itself, for each.
  const int16_t *down;
  // By how far to the right of a scale's middle a point is, in twos: how much
  // of the way to its edge that is, and to those of the scales half a one and
  // a whole one further left; and how far it has gone over to the other color.
  const int16_t *across;
  // By how near the edge a point is, from the middle: how high the scale is
  // there, how much of a shadow can be seen, and the seam. And by how near the
  // edge of a scale that lies over it, how much shadow that casts.
  const int16_t *inside, *shadow;
  // By how much a point faces the light: how much sheen there is, and gloss.
  const int16_t *facing;
  // The colors of the sheen, and the fine grain, all the way round each.
  const int16_t *film, *grain;
  // By every 1024th of a round: the band that travels along the body.
  const int16_t *band;
  // A random number for each scale, 64 to a row of them.
  const int16_t *own;
  // Where the light comes from, and the way that throws it straight back.
  int16_t light[3], halfway[3];
  int16_t first[3], other[3], dark[3];
};

struct skin_row {
  // How far along the body each point is.
  struct even along;
  // How far across it, at every eighth point from the first, and how much
  // more that is for the whole row, both in 65536ths.
  const int32_t *bend;
  int32_t across;
  // How the round body slopes there.
  int32_t slope;
  // Where in the colors a point is, and in the band.
  struct even sweep;
  uint32_t band, band_on;
  int32_t many;
};

// One over how long eight directions are, in 16384ths.
INLINE w8i w8_over_lengths(w8i x, w8i y, w8i z) {
#ifdef __ARM_NEON
  const int16x4_t xa = vget_low_s16(Q16(x)), xb = vget_high_s16(Q16(x)), ya = vget_low_s16(Q16(y)), yb = vget_high_s16(Q16(y)), za = vget_low_s16(Q16(z)), zb = vget_high_s16(Q16(z));
  const float32x4_t a = vcvtq_f32_s32(vmlal_s16(vmlal_s16(vmull_s16(xa, xa), ya, ya), za, za)), b = vcvtq_f32_s32(vmlal_s16(vmlal_s16(vmull_s16(xb, xb), yb, yb), zb, zb));
  return (w8i)vcombine_s16(vqmovn_s32(vcvtq_n_s32_f32((float32x4_t)w4_inversesqrt((w4f)a), 27)), vqmovn_s32(vcvtq_n_s32_f32((float32x4_t)w4_inversesqrt((w4f)b), 27)));
#else
  return EIGHT(s_bounded((int)(134217728.0f / __builtin_sqrtf((float)(x[i] * x[i] + y[i] * y[i] + z[i] * z[i])))));
#endif
}

void sonora_scales(const uint8_t *restrict shown, const struct bound *restrict bound, const struct skin *restrict s, const struct skin_row *restrict r, uint8_t *restrict rgba) {
  const w8i along_by = w8_even_by(r->along), sweep_by = w8_even_by(r->sweep);
  const w8i ramp = {0, 4096, 8192, 12288, 16384, 20480, 24576, 28672}, none[3] = {w8(0), w8(0), w8(0)};
#define ALONG(from_, to_) (w8(from_) + w8_times_by(ramp, (int16_t)((to_) - (from_))))
  int down = (r->across + r->bend[0]) >> 16, band = s->band[r->band >> 22];
  for (int i = 0; i < r->many; i += 8, rgba += 32) {
    const int down_on = (r->across + r->bend[i / 8 + 1]) >> 16, band_on = s->band[(r->band + r->band_on * (uint32_t)(i / 8 + 1)) >> 22];
    const w8i x = w8_even(r->along, along_by, i), y = ALONG(down, down_on);
    // How far from the middle of the nearest row of either kind.
    const w8i even = ((y + HALF) & (CELL - 1)) - HALF, odd = (y & (CELL - 1)) - HALF;
    const struct fours by_row = w8_four_from(s->down, w8_greatest(even, -even));
    // In each the scale farthest to the left that comes as far as this; and of
    // those two, that one is on top of which the middle is farther left.
    const w8i in_even = ((x - by_row.a) & (CELL - 1)) + by_row.a - CELL, in_odd = ((x - HALF - by_row.b) & (CELL - 1)) + by_row.b - CELL;
    const w8i is_even = in_even > in_odd, lx = w8_greatest(in_even, in_odd), ly = w8_pick(is_even, even, odd);
    const w8i up = w8_pick(is_even, by_row.c, by_row.d), other_up = w8_pick(is_even, by_row.d, by_row.c);
    const struct fours by_side = w8_four_from(s->across, (lx + 1440) >> 1);
    const struct fours in = w8_four_from(s->inside, w8_least((by_side.a + up) >> 3, W8(1024)));
    // (A row may be up to 32 scales long, so its places are without a sign.)
    const w8i own = w8_from(s->own, (((y - ly) >> 10) << 6) + (w8i)((w8u)(x - lx) >> 10));
    // How it faces the light.
    const w8i nx = w8_by(lx, -0.6f) * 4, ny = w8(r->slope) - w8_by(ly * 4, 0.9f), nz = W8((int16_t)(0.9f * 8192)) + w8_by(in.a, 0.3f), over = w8_over_lengths(nx, ny, nz);
#define DOT(way) w8_times(w8_times_by(nx, (way)[0]) + w8_times_by(ny, (way)[1]) + w8_times_by(nz, (way)[2]), over)
    const w8i lit = w8_greatest(DOT(s->light), w8(0)), face = w8_least(w8_greatest(DOT(s->halfway), w8(0)), W8(4095)), off = W8(4096) - face;
    const struct pairs facing = w8_two_from(s->facing, face >> 1);
    const struct fours film = w8_four_from(s->film, (w8i)((w8u)(w8_even(r->sweep, sweep_by, i) + off * 21 - w8_by(off, 0.2f) + w8_by(own, 0.16f)) >> 6));
    const w8i grain = w8_from(s->grain, (w8i)((w8u)(ly * 356 + w8_by(ly, 0.507f) + own + w8_by(own, 0.27324f)) >> 6));
    const w8i lights = w8_times(w8_more(W8(P15(0.86f)), w8_by(lit * 4, 0.28f)), grain);
    const w8i bands = ALONG(band, band_on), sheen = w8_times(W8(P15(0.135f)) + w8_by(bands, 0.615f), facing.a), gloss = w8_times(facing.b, W8(P15(0.4f)) + w8_by(bands, 0.6f));
    // The free edge of the scale lying over this one, and the seam all round.
    const w8i near = w8_least(by_side.b + other_up, by_side.c + up), shade = w8_from(s->shadow, w8_least(w8_greatest(near - W8(8192), w8(0)) >> 2, W8(1023)));
    const w8i edge = w8_times(in.b, shade) + in.c, much = by_side.d + w8_by(own, 0.12f), films[3] = {film.a, film.b, film.c};
    w8i col[3];
    for (int c = 0; c < 3; c++) {
      w8i one = w8_times(w8(s->first[c]) + w8_times_by(much, (int16_t)(s->other[c] - s->first[c])), lights);
      one = one + w8_times(one, w8_times(sheen, films[c])) + gloss;
      col[c] = one + w8_times(w8(s->dark[c]) - one, edge);
    }
    w8_put(shown, bound, col, none, rgba);
    down = down_on, band = band_on;
  }
}
