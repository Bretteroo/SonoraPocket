// SPDX-License-Identifier: AGPL-3.0-only

// How light a square of the quilt is, eight points at once: the threads it is
// woven of, and what the seams and the stitches beside them do to that
// (../src/pictures/patchwork.rs lays it out).

#include "more.h"

// How many points a square has across, and how many corners of noise there can
// be along them.
#define SHEET 256
#define CORNERS_ALONG 96

// Noise along `rows` rows of corners of its grid, one after another, in parts
// of ALL_NOISE: the first is row `y`, and a row begins at `x` and goes on by
// `on` with each point, in 65536ths of the way from one corner to the next.
void sonora_patchwork_threads(const uint32_t *restrict corners, int x, int on, int y, int rows, int16_t *restrict out) {
  // Which corner each point is past, and how far it has gone over to the next,
  // are the same in all of them.
  int16_t past[SHEET], over[SHEET], line[CORNERS_ALONG];
  struct along at = w8_along((struct even){x & 0xffff, on}, 0);
  for (int i = 0; i < SHEET; i += 8) {
    const w8l place = {at.four, at.four + at.by};
    at.four = place.b + at.by;
    w8_keep(past + i, (w8i)w8_bits_of(place, 16));
    const w8i f = (w8i)(w8_bits_of(place, 1) & 32767), f2 = w8_times(f, f), f3 = w8_times(f2, f);
    // (As w8_noise_along has it.)
    w8_keep(over + i, 8 * w8_least(f3 + (w8i)((w8u)w8_times(f3, (w8i)((w8u)w8(8192) - 2 * (w8u)w8_times(f, w8(30720)) + (w8u)w8_times(f2, w8(24576))))), w8(4095)));
  }
  const int last = past[SHEET - 1] + 1;
  for (int n = 0; n < rows; n++, out += SHEET) {
    const uint32_t *row = corners + ((y + n & 255) << 8);
    for (int i = 0; i <= last; i++) line[i] = (int16_t)((row[(x >> 16) + i & 255] & 255) * 255 >> 1);
    W8_WRITTEN(line);
    for (int i = 0; i < SHEET; i += 8) {
      const struct pairs two = w8_pairs_from(line, w8_load(past + i));
      w8_keep(out + i, w8_mix(two.a, two.b, w8_load(over + i)));
    }
  }
}

// A row of a square: the threads across it and down it are each so much of the
// way (`part`, of two) from one of those rows to another; `seams` has what the
// seams leave of the light, in 16384ths, and in its highest bit whether there
// is a stitch if `sewn` says so too.
struct shades { int16_t least, times; };
void sonora_patchwork_light(const int16_t *const restrict rows[4], const int16_t part[2], const uint16_t *restrict seams, const uint16_t *restrict sewn, const struct shades shades[2], int stitch, uint8_t *restrict out) {
  for (int i = 0; i < SHEET; i += 8) {
    const w8i across = w8_mix(w8_load(rows[0] + i), w8_load(rows[1] + i), w8(part[0])), down = w8_mix(w8_load(rows[2] + i), w8_load(rows[3] + i), w8(part[1]));
    // The weave, less one: 0.975, and a tenth of the two noises' product.
    const w8i weave = w8(P15(-0.025f)) + w8_times_by(w8_times(across, down), P15(0.1f * 32768.0f / ALL_NOISE * 32768.0f / ALL_NOISE));
    const w8i seam = w8_load((const int16_t *)seams + i), sunk = seam & 32767;
    const w8i light = sunk + w8_times(sunk, weave);
    w8i many = w8_times_by(light - w8(shades[0].least), shades[0].times);
    const w8i by_stitch = (seam & w8_load((const int16_t *)sewn + i)) < w8(0);
    if (w8_some(by_stitch)) many = w8_pick(by_stitch, w8(stitch) + w8_times_by(light - w8(shades[1].least), shades[1].times), many);
#ifdef __ARM_NEON
    vst1_u8(out + i, (uint8x8_t)w8_low((w8u)many));
#else
    for (int k = 0; k < 8; k++) out[i + k] = (uint8_t)many[k];
#endif
  }
}
