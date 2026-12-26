// SPDX-License-Identifier: AGPL-3.0-only

// The sky of lights (../src/pictures/lights.rs says how it is laid out).

#include "spread.h"

enum { CURTAINS = 3 };

// One column of the sky: where in the table of what a curtain is from its hem
// up the first row finds each of them, and how strong its rays are here.
struct column { int32_t from[CURTAINS]; int16_t much[4]; };

// Eight rows of eight, each `on` after the one before, with what is across in
// them put down, `by` from one to the next.
INLINE void turned(const int16_t *restrict from, int on, int16_t *restrict to, int by) {
  w8i v[8];
  for (int i = 0; i < 8; i++) v[i] = w8_load(from + i * on);
  const struct pairs a = w8_by_turns(v[0], v[4]), b = w8_by_turns(v[1], v[5]), c = w8_by_turns(v[2], v[6]), d = w8_by_turns(v[3], v[7]);
  const struct pairs even = w8_by_turns(a.a, c.a), after = w8_by_turns(a.b, c.b), odd = w8_by_turns(b.a, d.a), last = w8_by_turns(b.b, d.b);
  const struct pairs all[4] = {w8_by_turns(even.a, odd.a), w8_by_turns(even.b, odd.b), w8_by_turns(after.a, last.a), w8_by_turns(after.b, last.b)};
  for (int i = 0; i < 4; i++) w8_keep(to + 2 * i * by, all[i].a), w8_keep(to + (2 * i + 1) * by, all[i].b);
}

// The sky as it is shown at every place of a grid, whose rows are a whole
// number of eights: reds, greens, and blues of each row, one after another.
// `dark` is it with no lights, by the row, the same way; `table` has how much
// green there is in a curtain, and `length` further on how much violet, and
// `colors` is all of either.
void sonora_lights_sky(const struct looks *restrict looks, const int16_t *restrict table, int length, const struct column *restrict columns, const int16_t *restrict dark, const int16_t (*restrict colors)[4], int wide, int high, int16_t *restrict out) {
  int16_t some[3][8][high];
  const w4h green = w4_halves(colors[0]), violet = w4_halves(colors[1]);
  for (int i = 0; i < wide; i += 8) {
    for (int k = 0; k < 8; k++, columns++) {
      const int16_t *const a = table + columns->from[0], *const b = table + columns->from[1], *const c = table + columns->from[2];
      const w4h much = w4_halves(columns->much);
      for (int n = 0; n < high; n += 8) {
        const w8i low = w8_times_of(w8_load(a + n), much, 0) + w8_times_of(w8_load(b + n), much, 1) + w8_times_of(w8_load(c + n), much, 2);
        const w8i up = w8_times_of(w8_load(a + length + n), much, 0) + w8_times_of(w8_load(b + length + n), much, 1) + w8_times_of(w8_load(c + length + n), much, 2);
#define COLOR(of) w8_load(dark + of * high + n) + w8_times_of(low, green, of) + w8_times_of(up, violet, of)
        const w8v3 light = all_shown(looks, (w8v3){COLOR(0), COLOR(1), COLOR(2)});
#undef COLOR
        w8_keep(some[0][k] + n, light.x), w8_keep(some[1][k] + n, light.y), w8_keep(some[2][k] + n, light.z);
      }
    }
    for (int of = 0; of < 3; of++) for (int n = 0; n < high; n += 8) turned(some[of][0] + n, high, out + (3 * n + of) * wide + i, 3 * wide);
  }
}
