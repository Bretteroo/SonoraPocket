// SPDX-License-Identifier: AGPL-3.0-only

// The clouds of field (../src/pictures/field.rs says how they are laid out).

#include "spread.h"

// One size of a noise over a grid: the place in it of the grid's first point,
// how much farther on each point after it is, and each row; how far all of
// what stirs it moves it (across and down by the one, then by the other); and
// how much of the whole it is.
struct size { struct even x, y; int32_t down[2]; int16_t stir[4]; int32_t much; };

// A noise that only drifts, kept at places as far from each other as it is
// wanted at: what it is at the first of the sixteen about the first one
// wanted, how many there are to a row of those kept, and how much each of
// four counts, across and down, which is the same for all.
struct drift { const int16_t *kept; int32_t wide; int16_t across[4], down[4]; };

struct clouds {
  // How many points of the grid there are across, by sixteens, and down.
  int32_t sixteens, high;
  // What stirs both gases (across and down) and the dust, each with a half
  // taken from it.
  struct drift drifts[3];
  // The larger sizes of the gases, which are worked out at every other point
  // both ways, and the smaller.
  struct size large[2][3], small[2][2];
  // The color of the sky, and of all of either gas and of the cover's light,
  // in parts of what 32768 is here.
  int16_t color[4][4];
  struct looks looks;
};

INLINE void drifted(const struct drift *restrict of, int row, int n, int16_t *restrict out) {
  int16_t line[n + 8];
  const int16_t *const a = of->kept + row * of->wide, *const b = a + of->wide, *const c = b + of->wide, *const d = c + of->wide;
  const w4h down = w4_halves(of->down), across = w4_halves(of->across);
  for (int i = 0; i < n + 8; i += 8) w8_keep(line + i, w8_times_of(w8_load(a + i), down, 0) + w8_times_of(w8_load(b + i), down, 1) + w8_times_of(w8_load(c + i), down, 2) + w8_times_of(w8_load(d + i), down, 3));
  for (int i = 0; i < n; i += 8) w8_keep(out + i, w8_times_of(w8_load(line + i), across, 0) + w8_times_of(w8_load(line + i + 1), across, 1) + w8_times_of(w8_load(line + i + 2), across, 2) + w8_times_of(w8_load(line + i + 3), across, 3));
}

// Add some sizes of noise along a row of the grid.
INLINE void add(const uint32_t *restrict corners, const struct size *restrict of, int many, int row, int n, const int16_t (*restrict stir)[n], int16_t *restrict out) {
  const struct easing ease = w8_easing();
  for (; many > 0; many--, of++) {
    const struct even x = {(int32_t)((uint32_t)of->x.at + (uint32_t)of->down[0] * (uint32_t)row), of->x.on}, y = {(int32_t)((uint32_t)of->y.at + (uint32_t)of->down[1] * (uint32_t)row), of->y.on};
    const w8i x_by = w8_even_by(x), y_by = w8_even_by(y);
    const w4h by = w4_halves(of->stir);
    for (int i = 0; i < n; i += 8) {
      const w8i a = w8_load(stir[0] + i), b = w8_load(stir[1] + i);
      const w8i at_x = w8_even(x, x_by, i) + w8_times_of(a, by, 0) + w8_times_of(b, by, 2), at_y = w8_even(y, y_by, i) + w8_times_of(a, by, 1) + w8_times_of(b, by, 3);
      w8_keep(out + i, w8_load(out + i) + w8_times_by(w8_noise(corners, ease, (w8u)at_x, (w8u)at_y), (int16_t)of->much));
    }
  }
}

enum { ACROSS, DOWN, DUST, GASES, FIELDS = 5 };

// Halfway from the second of four neighbors to the third.
INLINE w8i among(w8i a, w8i b, w8i c, w8i d) {
  const w8i near = w8_middle(b, c);
  return w8_more(near, (near - w8_middle(a, d)) >> 3);
}

// A number drawn away from the mean of its neighbors, by as much as going
// straight from one to the next takes from it on the whole.
INLINE w8i sharper(w8i before, w8i v, w8i after) { return w8_least(w8_greatest(w8_more(v, w8_by(v - w8_middle(before, after), 1.0f / 6.0f)), w8(0)), w8(255 * 128)); }

// The clouds as they are shown, by 128ths: reds, greens, and blues of each
// row, one after another. `glow`: how much there is of the cover's light.
void sonora_field_clouds(const uint32_t *restrict corners, const struct clouds *restrict t, const int16_t *restrict glow, int16_t *restrict out) {
  const int wide = 16 * t->sixteens, half = wide / 2 + 8;
  int16_t few[4][FIELDS][half], between[FIELDS][half], all[FIELDS][wide], line[3][wide + 16];
  memset(line, 0, sizeof line);
  for (int row = 0, there = 0; row < t->high; row++, out += 3 * wide) {
    // The larger sizes, at every other point of every other row, for four of
    // those; a point has another before it on both sides.
    for (; there < row / 2 + 4; there++) {
      int16_t (*const to)[half] = few[there & 3];
      memset(to[GASES], 0, sizeof to[0] * 2);
      for (int k = 0; k < 3; k++) drifted(t->drifts + k, there, half, to[k]);
      for (int k = 0; k < 2; k++) add(corners, t->large[k], 3, there, half, to, to[GASES + k]);
    }
    int16_t (*at)[half] = few[(row / 2 + 1) & 3];
    if (row & 1) {
      const int16_t (*const a)[half] = few[(row / 2) & 3], (*const b)[half] = few[(row / 2 + 1) & 3], (*const c)[half] = few[(row / 2 + 2) & 3], (*const d)[half] = few[(row / 2 + 3) & 3];
      for (int k = 0; k < FIELDS; k++) for (int i = 0; i < half; i += 8) w8_keep(between[k] + i, among(w8_load(a[k] + i), w8_load(b[k] + i), w8_load(c[k] + i), w8_load(d[k] + i)));
      at = between;
    }
    for (int k = 0; k < FIELDS; k++) for (int i = 0; i < wide / 2; i += 8) {
      const w8i v = w8_load(at[k] + i + 1);
      const struct pairs two = w8_by_turns(v, among(w8_load(at[k] + i), v, w8_load(at[k] + i + 2), w8_load(at[k] + i + 3)));
      w8_keep(all[k] + 2 * i, two.a), w8_keep(all[k] + 2 * i + 8, two.b);
    }
    for (int k = 0; k < 2; k++) add(corners, t->small[k], 2, row, wide, all, all[GASES + k]);
    // Their light, bounded, and as it is shown.
    const w4h sky = w4_halves(t->color[0]), gas = w4_halves(t->color[1]), more = w4_halves(t->color[2]), lit = w4_halves(t->color[3]);
    for (int i = 0; i < wide; i += 8) {
      const w8i a = w8_ease(w8_part(w8_load(all[GASES] + i), 0.46f * ALL_NOISE, 0.46f * ALL_NOISE)), b = w8_ease(w8_part(w8_load(all[GASES + 1] + i), 0.52f * ALL_NOISE, 0.43f * ALL_NOISE));
      const w8i clear = w8(10923) + w8_by(w8_ease(w8_part(w8_load(all[DUST] + i), -0.25f * ALL_NOISE, 0.5f * ALL_NOISE)), 0.66665f);
      const w8i near = glow ? w8_load(glow + i) : w8(0);
#define COLOR(n) (w8_times(w8_all(sky, n) + w8_times_of(a, gas, n) + w8_times_of(b, more, n), clear) + w8_times_of(near, lit, n))
      const w8v3 all_of = all_shown(&t->looks, (w8v3){COLOR(0), COLOR(1), COLOR(2)});
#undef COLOR
      w8_keep(line[0] + 8 + i, all_of.x), w8_keep(line[1] + 8 + i, all_of.y), w8_keep(line[2] + 8 + i, all_of.z);
    }
    for (int k = 0; k < 3; k++) for (int i = 0; i < wide; i += 8) w8_keep(out + k * wide + i, sharper(w8_load(line[k] + i + 7), w8_load(line[k] + i + 8), w8_load(line[k] + i + 9)));
    if (glow) glow += wide;
  }
  // And drawn away from those above and below.
  int16_t above[3 * wide];
  out -= t->high * 3 * wide;
  memcpy(above, out, sizeof above);
  for (int row = 1; row < t->high - 1; row++) {
    out += 3 * wide;
    for (int i = 0; i < 3 * wide; i += 8) {
      const w8i v = w8_load(out + i);
      w8_keep(out + i, sharper(w8_load(above + i), v, w8_load(out + 3 * wide + i))), w8_keep(above + i, v);
    }
  }
}
