// SPDX-License-Identifier: AGPL-3.0-only

// The rows of city (../src/pictures/city.rs says how they are laid out).

#include "more.h"

// One of the lights that a row crosses: how far each point is from its middle,
// in 8192ths of how large it is, from the first of its blocks of eight points
// on; how far down it the row is, times itself, in 2048ths of the same; its
// blocks; and its color.
struct disc { struct even across; int32_t down, from, to; int16_t color[4]; };

enum { RIM = 2048 };

// `n` points, whole eights. `much` is how much of its color a light has, by how
// far from its middle, times itself; `back` is what is behind the lights. There
// is room for the row's three colors in `room`, and for a mark for each block in
// `lit`.
void sonora_city(const uint8_t *restrict shown, const struct bound *restrict bound, const int16_t *restrict much, const int16_t *restrict back, const struct disc *restrict discs, int many, int n, int16_t *restrict room, uint8_t *restrict lit, uint8_t *restrict rgba) {
  memset(lit, 0, (size_t)n / 8);
  for (const struct disc *disc = discs; disc < discs + many; disc++) {
    const struct even across = disc->across;
    const w8i by = w8_even_by(across), down = w8(disc->down);
    for (int b = disc->from; b < disc->to; b++) {
      const w8i x = w8_even(across, by, 8 * (b - disc->from));
      const w8i of = w8_from(much, w8_least(w8_more(w8_squared(x), down), w8(RIM)));
      int16_t *restrict col = room + 24 * b;
      if (!lit[b]) {
        lit[b] = 1;
        for (int c = 0; c < 3; c++) w8_keep(col + 8 * c, w8(back[c]) + w8_times_by(of, disc->color[c]));
      } else {
        for (int c = 0; c < 3; c++) w8_keep(col + 8 * c, w8_more(w8_load(col + 8 * c), w8_times_by(of, disc->color[c])));
      }
    }
  }
  const w8i none[3] = {w8(0), w8(0), w8(0)}, behind[3] = {w8(back[0]), w8(back[1]), w8(back[2])};
  uint8_t plain[32];
  memset(plain, 255, 32);
  w8_put(shown, bound, behind, none, plain);
  for (int b = 0; b < n / 8; b++, rgba += 32) {
    if (!lit[b]) {
      memcpy(rgba, plain, 32);
      continue;
    }
    const w8i col[3] = {w8_load(room + 24 * b), w8_load(room + 24 * b + 8), w8_load(room + 24 * b + 16)};
    w8_put(shown, bound, col, none, rgba);
  }
}
