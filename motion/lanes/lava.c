// SPDX-License-Identifier: AGPL-3.0-only

// The rows of lava (../src/pictures/lava.rs says how they are laid out).

#include "eights.h"

// One lump of wax: where it is across, how much of it there is, and what a
// row is off it by, squared.
struct lump { float x, much, off; };
#define LUMPS 8
// What the lumps come to is told in 1024ths, and past this it is all one.
#define MOST 2816

struct lava {
  struct lump lumps[LUMPS];
  // What has pooled at the foot of the lamp or gathered at its head, here.
  float pooled;
  // The liquid's light in this row, and that of the lamp.
  int16_t liquid[3], lamp[3];
};

// `look` has how much of the liquid's light is left for so much wax, and the
// light there is besides; `lit` how much of the lamp's comes to each point,
// if any does.
void sonora_lava(const uint8_t *restrict shown, const struct bound *restrict bound, const struct lava *restrict s, const int16_t *restrict look, const int16_t *restrict lit, float x, float step, int n, uint8_t *restrict rgba) {
  // Every other point is near enough to have the ones between from.
  int16_t wax[n / 2 + 16];
  const w4f by = (w4f){0, 2, 4, 6} * step;
  for (int i = 0; i <= n / 2; i += 8) {
    const w4f a = w4(x + (float)(2 * i) * step) + by, b = a + 8.0f * step;
    w4f fa = w4(s->pooled), fb = fa;
    for (int k = 0; k < LUMPS; k++) {
      const w4f at = w4(s->lumps[k].x), much = w4(s->lumps[k].much), off = w4(s->lumps[k].off);
      const w4f da = a - at, db = b - at;
      fa += much * w4_over(da * da + off), fb += much * w4_over(db * db + off);
    }
    w8_keep(wax + i, w8_fixed(fa, fb, 10));
  }
  const w8i none[3] = {w8(0), w8(0), w8(0)};
  for (int i = 0; i < n; i += 8) {
    const struct fours of = w8_four_from(look, w8_least(w8_halfway(wax + i / 2), W8(MOST)));
    w8i col[3] = {of.b, of.c, of.d};
    for (int c = 0; c < 3; c++) col[c] += w8_times_by(of.a, s->liquid[c]);
    if (lit) for (int c = 0; c < 3; c++) col[c] += w8_times_by(w8_load(lit + i), s->lamp[c]);
    w8_put(shown, bound, col, none, rgba + 4 * i);
  }
}
