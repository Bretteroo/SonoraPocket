// SPDX-License-Identifier: AGPL-3.0-only

// The rows of holofoil (../src/pictures/holofoil.rs says how they are laid
// out). How the sheet leans is told in 4096ths.

#include "eights.h"

// The silver in the shade and in the light, and a crease in the light and in
// the shade.
struct foil { int16_t dim[3], bright[3], lip[3], dent[3]; };

// `x` and `y` have how each point leans, `lip` how much of a crease it is
// on, and `brush` how much lighter the brush of the rolling makes it.
// `tip` has how the whole sheet is tipped at every eighth point, across and
// down; `place` is how far the colors have gone round by where a point is
// alone. `hues` has what the rulings do to each color by the angle, `vivid`
// how much of that there is, and `glare` how a face flares by how far off it
// is from standing straight to the lamp, squared.
void sonora_holofoil(const uint8_t *restrict shown, const struct bound *restrict bound, const struct foil *restrict s, const int16_t *restrict x, const int16_t *restrict y, const int16_t *restrict lip, const int16_t *restrict brush, const int16_t (*restrict tip)[2], struct even place, const int16_t *restrict hues, const int16_t *restrict vivid, const int16_t *restrict glare, int n, uint8_t *restrict rgba) {
  const w8i ramp = {0, 4096, 8192, 12288, 16384, 20480, 24576, 28672}, by = w8_even_by(place);
  for (int i = 0; i < n; i += 8, tip++) {
    const w8i across = w8_load(x + i), down = w8_load(y + i);
    const w8i tx = w8(tip[0][0]) + w8_times_by(ramp, (int16_t)(tip[1][0] - tip[0][0])), ty = w8(tip[0][1]) + w8_times_by(ramp, (int16_t)(tip[1][1] - tip[0][1]));
    const w8i lx = across + tx, ly = down + ty;
    const w8i round = w8_even(place, by, i) + 16 * (w8_by(lx, 0.92f) + w8_by(ly, 0.66f));
    const struct fours hue = w8_four_from(hues, (w8i)((w8u)round >> 6));
    const w8i too = 16 * (w8_by(lx, 0.795775f) - w8_by(ly, 0.63662f)) + W8(6258);
    const w8i much = w8_from(vivid, (w8i)((w8u)too >> 6));
    const w8i lit = 8 * w8_least(w8_greatest(W8(2048) - w8_by(across + (tx >> 1), 0.372f) - w8_by(down + (ty >> 1), 0.4836f), w8(0)), W8(4095));
    const w8i day = w8_ease(w8_part(lit, 1638, 26214)), fine = w8_load(brush + i), crease = w8_load(lip + i);
    const w8i of[3] = {hue.a, hue.b, hue.c};
    w8i col[3], light[3] = {w8(0), w8(0), w8(0)};
    for (int c = 0; c < 3; c++) {
      const w8i silver = w8(s->dim[c]) + w8_times_by(day, (int16_t)(s->bright[c] - s->dim[c]));
      col[c] = silver + w8_times(silver, w8_times(of[c], much));
      col[c] += w8_times(col[c], fine);
    }
    if (w8_some(crease > 0)) {
      const w8i up = w8_by(w8_times(crease, lit), 0.6f), in = w8_by(w8_times(crease, 32767 - lit), 0.35f);
      for (int c = 0; c < 3; c++) col[c] = w8_mix(col[c], w8(s->lip[c]), up), col[c] = w8_mix(col[c], w8(s->dent[c]), in);
    }
    const w8i ax = lx - W8(1475), ay = ly - W8(1229);
    const w8i bx = 8 * w8_least(w8_greatest(ax, -ax), W8(2867)), by_ = 8 * w8_least(w8_greatest(ay, -ay), W8(2867));
    const w8i off = w8_times(bx, bx) + w8_times(by_, by_);
    if (w8_some(off < W8(14563))) light[0] = light[1] = light[2] = w8_from(glare, off >> 5);
    w8_put(shown, bound, col, light, rgba + 4 * i);
  }
}
