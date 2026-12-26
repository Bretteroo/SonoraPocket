// SPDX-License-Identifier: AGPL-3.0-only

// What more than one picture works out ahead of the screen (../src/drift.rs).

#include "ahead.h"

// High thin cloud, which is `fbm` drawn out to streaks, at `wide` columns, whole
// eights, of `high` rows of its grid: how much of it there is, in 255ths, where it
// begins at so much noise and has all there is of it so much further on (32768ths).
void sonora_high_cloud(const int16_t *restrict pairs, const struct places *restrict of, int from, int further, int64_t column, int64_t row, int wide, int high, uint8_t *restrict out) {
  struct at at[5];
  begin(at, of, 5, column, row);
  for (int y = 0; y < high; y++, next_row(at, of, 5)) {
    for (int i = 0; i < wide; i += 8, out += 8) {
      w8i much = w8(0);
      for (int n = 0; n < 5; n++) much += w8_times_by(w8_noise_ahead(pairs, eight_at(&at[n], 0, i), eight_at(&at[n], 1, i)), P15(SIZE_OF(n, 5)));
      const w8b made = w8_low((w8u)(w8_ease(w8_part(much, from, further)) >> 7));
      memcpy(out, &made, 8);
    }
  }
}
