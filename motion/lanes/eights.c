// SPDX-License-Identifier: AGPL-3.0-only

// What a row wants done in whole numbers of sixteen bits, eight points at a
// time (../src/eights.rs says what each is).

#include "eights.h"

// Noise at `sizes` sizes laid over each other, half as much of each as of the
// one before, along a line: `at` has where in noise each size is, across and
// down, and all of them together make ALL_NOISE.
void sonora8_fbm(const uint32_t *restrict corners, const struct even (*restrict at)[2], int sizes, int n, int16_t *restrict out) {
  const struct easing ease = w8_easing();
  memset(out, 0, 2 * (size_t)n);
  float much = 16384.0f / (1.0f - 1.0f / (1 << sizes));
  for (int k = 0; k < sizes; k++, much *= 0.5f) {
    const struct even x = at[k][0], y = at[k][1];
    const w8i x_by = w8_even_by(x), y_by = w8_even_by(y);
    const int16_t part = (int16_t)(much + 0.5f);
    for (int i = 0; i < n; i += 8) w8_keep(out + i, w8_load(out + i) + w8_times_by(w8_noise(corners, ease, (w8u)w8_even(x, x_by, i), (w8u)w8_even(y, y_by, i)), part));
  }
}

// `noise` along a line, in parts of ALL_NOISE.
void sonora8_noise(const uint32_t *restrict corners, struct even x, struct even y, int n, int16_t *restrict out) {
  const struct easing ease = w8_easing();
  const w8i x_by = w8_even_by(x), y_by = w8_even_by(y);
  for (int i = 0; i < n; i += 8) w8_keep(out + i, w8_noise(corners, ease, (w8u)w8_even(x, x_by, i), (w8u)w8_even(y, y_by, i)));
}

// The rings a cover sends out: how much there is of them by how far off it is,
// which is given for every eighth point, added to what is there.
void sonora8_rings(const int16_t *restrict far, const int16_t *restrict much, int many, int16_t *restrict out) {
  const w8i ramp = {0, 4096, 8192, 12288, 16384, 20480, 24576, 28672};
  for (int i = 0; i < many; i += 8, far++) {
    w8_keep(out + i, w8_load(out + i) + w8_from(much, w8(far[0]) + w8_times_by(ramp, (int16_t)(far[1] - far[0]))));
  }
}

// What is some way from one row of numbers to another.
void sonora8_between(const int16_t *restrict upper, const int16_t *restrict lower, int16_t down, int n, int16_t *restrict out) {
  w8_rows_between(upper, lower, down, n, out);
}

// Shows a row from what was worked out at every other point of every other
// row, in 128ths of a step: three rows of so many numbers, one for each color,
// that begin four before the first of these points. A row that was itself
// worked out is `of[0]`; one that wasn't is between the middle two of the four
// in `of`, and goes through `between`, which has room for as many. Those
// eights that `done` marks are left.
void sonora8_from_halves(const int16_t *const of[4], int many, const uint8_t *restrict done, int n, int16_t *restrict between, uint8_t *restrict rgba) {
  const int16_t *from = of[0];
  if (of[1]) {
    const int16_t *before = of[0], *upper = of[1], *lower = of[2], *after = of[3];
    for (int k = 0; k < 3 * many; k += 8) w8_keep(between + k, w8_midway(w8_load_on(before, 16), w8_load_on(upper, 16), w8_load_on(lower, 16), w8_load_on(after, 16)));
    from = between;
  }
  for (int i = 0; i < n; i += 16) {
    const int two = i + 8 < n;
    if (done[i / 8] && (!two || done[i / 8 + 1])) continue;
    w8i here[3], next[3];
    for (int c = 0; c < 3; c++) {
      const int16_t *at = from + 3 + c * many + i / 2;
      const w8i before = w8_load_on(at, 2);
      here[c] = w8_load_on(at, 2);
      const w8i one = w8_load_on(at, 2);
      next[c] = w8_midway(before, here[c], one, w8_load(at));
    }
    if (two) {
      w8_put_turns(here, next, rgba + 4 * i);
    } else {
      const w8i last[3] = {w8_by_turns(here[0], next[0]).a, w8_by_turns(here[1], next[1]).a, w8_by_turns(here[2], next[2]).a};
      w8_put_bytes(last, rgba + 4 * i);
    }
  }
}
