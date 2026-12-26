// SPDX-License-Identifier: AGPL-3.0-only

// The land beneath the race, eight points at once: a row of the fields, the
// road over them, and what lies between two rows
// (../src/pictures/peloton.rs lays it all out).
//
// Lengths are in 128ths of a unit, light in 16384ths, and noise in parts of
// ALL_NOISE.

#include "more.h"

#define UNIT 128
#define WIDE (236 * UNIT)
#define DEEP (148 * UNIT)
// So much of noise.
#define NOISE(x) P15((x) * 32768.0f / ALL_NOISE)

static const w8i steps = {0, 1, 2, 3, 4, 5, 6, 7};

// What noise is at each corner along a row of its grid, which is `down` 255ths
// of the way from one row of corners to the next.
void sonora_peloton_line(const uint32_t *restrict corners, int x, int y, int down, int n, int16_t *restrict out) {
  const uint32_t *row = corners + ((y & 255) << 8);
  for (int i = 0; i < n;) {
    const int at = (x + i) & 255, left = n - i < 256 - at ? n - i : 256 - at;
    int k = 0;
#ifdef __ARM_NEON
    const uint8x8_t less = vdup_n_u8((uint8_t)(255 - down)), more = vdup_n_u8((uint8_t)down);
    for (; k + 8 <= left; k += 8) {
      const uint16x8x2_t both = vld2q_u16((const uint16_t *)(row + at + k));
      vst1q_s16(out + i + k, vreinterpretq_s16_u16(vshrq_n_u16(vmlal_u8(vmull_u8(vmovn_u16(both.val[0]), less), vmovn_u16(both.val[1]), more), 1)));
    }
#endif
    for (; k < left; k++) out[i + k] = (int16_t)(((row[at + k] & 255) * (uint32_t)(255 - down) + (row[at + k] >> 16 & 255) * (uint32_t)down) >> 1);
    i += left;
  }
}

// A kind of noise in a row: which corner each point is past, how far it has
// gone over to the next one, and what there is at each of them.
struct grain { const int16_t *past, *over, *line; };
INLINE w8i grain_at(const struct grain *restrict g, int i) {
  const struct pairs two = w8_pairs_from(g->line, w8_load(g->past + i));
  return w8_mix(two.a, two.b, w8_load(g->over + i));
}

// A field as far as a row is in it: its points; where its corner is; how far
// the furrows are at that, and how much further with each length on and down,
// in parts of a turn that come round at 32 bits; its crop, what shows of the
// ground beneath, and its trees, if there are any.
struct field {
  int from, to, x, y;
  uint32_t furrow;
  int on, down;
  int16_t crop[3], ground[3], tree[3], trees;
};

// `x` and `y` have where among the fields every eighth point is, and `clouds`
// how much more or less light the crop has there.
void sonora_peloton_fields(const struct field *restrict fields, int many, const int *restrict x, const int *restrict y, const int16_t *restrict clouds, const struct grain grains[3], int n, int16_t *restrict out) {
  for (const struct field *f = fields; f < fields + many; f++) {
    for (int b = f->from >> 3; b <= (f->to - 1) >> 3; b++) {
      const int i = 8 * b, across = x[b] - f->x, down = y[b] - f->y, more = x[b + 1] - x[b], further = y[b + 1] - y[b];
      const uint32_t turned = f->furrow + (uint32_t)f->on * (uint32_t)across + (uint32_t)f->down * (uint32_t)down;
      const int each = (int)((f->on * (int64_t)more + f->down * (int64_t)further) >> 19);
      const w8i turn = (w8i)((w8u)w8((int)(turned >> 16)) + (w8u)steps * (w8u)w8(each));
      // Near a sine, and then nearer.
      const w8i bow = w8_shifted(w8_times(turn, 32767 - w8_size(turn)), 2);
      const w8i sine = bow + w8_by(w8_times(bow, w8_size(bow)) - bow, 0.225f);
      w8i much = W8(P14(0.92f)) + w8_by(sine, 0.0225f) + w8_times_by(grain_at(grains, i), NOISE(0.045f));
      much += w8_times(much, w8_ramp(clouds[b], clouds[b + 1]));
      w8i col[3];
      for (int c = 0; c < 3; c++) col[c] = w8_times_by(much, f->crop[c]) + w8(f->ground[c]);
      // The hedges between them, with trees, and their shade.
      const w8u ax = (w8u)w8_ramp(across, across + more), ay = (w8u)w8_ramp(down, down + further);
      const w8i edge = w8_least(w8_least((w8i)ax, (w8i)((w8u)w8(WIDE) - ax)), w8_least((w8i)ay, (w8i)((w8u)w8(DEEP) - ay)));
      if (w8_some(edge < w8((int)(15.5f * UNIT)))) {
        const w8i hedge = w8_less(edge, w8(3 * UNIT) + w8_times_by(grain_at(grains + 1, i), (int16_t)(3.5f * UNIT * 32768.0f / ALL_NOISE)));
        const w8i shade = w8_by(w8_ease(w8_part(w8_less(w8(9 * UNIT), hedge), 0, 9 * UNIT)), 0.14f);
        for (int c = 0; c < 3; c++) col[c] -= w8_times(col[c], shade);
        if (f->trees && w8_some(hedge < w8(UNIT))) {
          const w8i there = w8_ease(w8_part(w8_less(w8(UNIT), hedge), 0, 2 * UNIT));
          const w8i light = W8(P14(0.9f)) + w8_times_by(grain_at(grains + 2, i), NOISE(0.125f));
          for (int c = 0; c < 3; c++) col[c] = w8_mix(col[c], w8_times_by(light, f->tree[c]), there);
        }
      }
      if (f->from > i || f->to < i + 8) {
        const w8i within = (steps >= w8(f->from - i)) & (steps < w8(f->to - i));
        for (int c = 0; c < 3; c++) col[c] = w8_pick(within, col[c], w8_load(out + c * n + i));
      }
      for (int c = 0; c < 3; c++) w8_keep(out + c * n + i, col[c]);
    }
  }
}

// The road in a row: the blocks of eight points it and its verge are in; how
// far from its middle each point is; where the wear of its asphalt is in
// noise; whether the line down it is there; and its colors.
struct road {
  int from, to;
  struct even off, wear;
  int along, broken;
  int16_t tar[3], verge[3];
};

void sonora_peloton_road(const uint32_t *restrict corners, const struct road *restrict r, const struct grain grains[3], int n, int16_t *restrict out) {
  const struct easing ease = w8_easing();
  const w8i off_by = w8_even_by(r->off), wear_by = w8_even_by(r->wear);
  for (int b = r->from; b < r->to; b++) {
    const int i = 8 * b;
    const w8i aside = w8_size(w8_even(r->off, off_by, i)), d = aside - w8(58 * UNIT);
    w8i col[3];
    for (int c = 0; c < 3; c++) col[c] = w8_load(out + c * n + i);
    if (w8_some(d > w8((int)(-0.8f * UNIT)))) {
      const w8i rough = d + w8_times_by(grain_at(grains, i), (int16_t)(3 * UNIT * 32768.0f / ALL_NOISE));
      const w8i there = w8_ease(w8_part(w8(16 * UNIT) - rough, 0, 3 * UNIT));
      const w8i shade = w8_by(w8_ease(w8_part(w8(20 * UNIT) - d, 0, 20 * UNIT)), 0.1f);
      const w8i light = W8(P14(0.95f)) + w8_times_by(grain_at(grains + 1, i), NOISE(0.05f));
      for (int c = 0; c < 3; c++) col[c] = w8_mix(col[c] - w8_times(col[c], shade), w8_times_by(light, r->verge[c]), there);
    }
    const int wide = (int)(0.8f * UNIT + 0.5f);
    if (w8_some(d < w8(wide))) {
      const w8i on = w8_ease(w8_part(w8(wide) - d, 0, 2 * wide));
      const w8i worn = W8(P15(-0.03f)) + w8_times_by(w8_noise(corners, ease, (w8u)w8_even(r->wear, wear_by, i), (w8u)w8(r->along)), NOISE(0.05f));
      w8i light = W8(P14(0.965f)) + w8_times_by(grain_at(grains + 2, i), NOISE(0.025f));
      light += w8_times(light, worn);
      w8i white = w8(0);
      const int line = (int)(1.7f * UNIT + 0.5f), side = (int)(1.5f * UNIT);
      if (r->broken && w8_some(aside < w8(line))) white = w8_ease(w8_part(w8(line) - aside, 0, UNIT));
      const w8i by_side = w8_size(d + w8(5 * UNIT));
      if (w8_some(by_side < w8(side))) white = w8_greatest(white, w8_ease(w8_part(w8(side) - by_side, 0, (int)(0.9f * UNIT))));
      white = w8_by(w8_times(white, on), 0.75f);
      for (int c = 0; c < 3; c++) {
        const w8i tar = w8_mix(col[c], w8_times_by(light, r->tar[c]), on);
        col[c] = w8_mix(tar, w8(FULL), white);
      }
    }
    for (int c = 0; c < 3; c++) w8_keep(out + c * n + i, col[c]);
  }
}

// A row's three colors, one after another, put side by side; and `part` of the
// way from one such row to another, as fractions. `n` is in whole eights.
void sonora_peloton_beside(const int16_t *restrict col, int n, int16_t *restrict out) {
  for (int i = 0; i < n; i += 8) {
#ifdef __ARM_NEON
    vst3q_s16(out + 3 * i, ((int16x8x3_t){{vld1q_s16(col + i), vld1q_s16(col + n + i), vld1q_s16(col + 2 * n + i)}}));
#else
    for (int k = i; k < i + 8; k++)
      for (int c = 0; c < 3; c++) out[3 * k + c] = col[c * n + k];
#endif
  }
}

void sonora_peloton_between(const int16_t *restrict one, const int16_t *restrict other, int part, int many, float *restrict out) {
  int i = 0;
#ifdef __ARM_NEON
  for (; i + 8 <= many; i += 8) {
    const int16x8_t v = Q16(w8_mix(w8_load(one + i), w8_load(other + i), w8(part)));
    vst1q_f32(out + i, vcvtq_n_f32_s32(vmovl_s16(vget_low_s16(v)), 14));
    vst1q_f32(out + i + 4, vcvtq_n_f32_s32(vmovl_s16(vget_high_s16(v)), 14));
  }
#endif
  for (; i < many; i++) out[i] = (float)(one[i] + (((other[i] - one[i]) * part + 16384) >> 15)) * (1.0f / 16384.0f);
}
