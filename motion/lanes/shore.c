// SPDX-License-Identifier: AGPL-3.0-only

// The rows of shore (../src/pictures/shore.rs says how they are laid out).
// How far down the beach a point is is told in 8192ths.

#include "eights.h"

// The sand's color, and how far from it to the wet sand's; the same of the
// shallow sea and the deep; and the foam's.
struct shore {
  int16_t sand[3], to_wet[3], shallow[3], to_deep[3], foam[3];
  // How dark the sand this wave has wet is, and the last wave's; how much of
  // the wave there is to see.
  int16_t wet, before, seen;
  // How far down the first point is and each after that, and where in
  // `edges`, in eighths of a place.
  struct even down, along;
};
// How many places the tables have: by how far a point is past the wave's
// edge, and past the sea's, from a little before it on.
#define PAST_WAVE 1688
#define PAST_SEA 520

// `edges` has where the sea's edge is, the wave's, that of the sand it has
// wet, and of the sand the last one had. `wave` has by how far past its edge
// a point is how much of the rim's foam there is, of that trailing behind,
// of the water, and of the wave at all; `sea` has the faint line of foam and
// the water. `grain` is how far the sand goes toward the wet sand's color by
// itself; `broad`, for every eighth point, what added to how far down it is
// says how deep the sea is; `lace` how the foam is broken up; and `light` the
// sun's glints, if there are any. Up to `from` all of it is dry sand, and
// after `to` open sea.
void sonora_shore(const uint8_t *restrict shown, const struct bound *restrict bound, const struct shore *restrict s, const int16_t *restrict edges, const int16_t *restrict wave, const int16_t *restrict sea, const int16_t *restrict grain, const int16_t *restrict broad, const int16_t *restrict lace, const int16_t *restrict light, int from, int to, int n, uint8_t *restrict rgba) {
  const w8i ramp = {0, 4096, 8192, 12288, 16384, 20480, 24576, 28672};
  const w8i down_by = w8_even_by(s->down), along_by = w8_even_by(s->along), none = w8(0);
  const int16_t rim[2] = {(int16_t)(0.9f * 0.55f * s->seen), (int16_t)(0.9f * 0.45f * s->seen)}, trail = (int16_t)(0.55f * s->seen);
  for (int i = 0; i < n; i += 8) {
    const w8i down = w8_even(s->down, down_by, i);
    w8i col[3];
    w8i lit[3] = {none, none, none};
    if (light) lit[0] = lit[1] = lit[2] = w8_load(light + i);
    if (i < from) {
      const w8i dry = w8_load(grain + i);
      for (int c = 0; c < 3; c++) col[c] = w8(s->sand[c]) + w8_times_by(dry, s->to_wet[c]);
      w8_put(shown, bound, col, lit, rgba + 4 * i);
      continue;
    }
    const int16_t *near = broad + i / 8;
    const w8i depth = w8_ease(w8_part(down + w8(near[0]) + w8_times_by(ramp, (int16_t)(near[1] - near[0])), 0, 3523));
    for (int c = 0; c < 3; c++) col[c] = w8(s->shallow[c]) + w8_times_by(depth, s->to_deep[c]);
    if (i >= to) {
      w8_put(shown, bound, col, lit, rgba + 4 * i);
      continue;
    }
    const struct fours edge = w8_four_from(edges, (w8i)((w8u)w8_even(s->along, along_by, i) >> 3));
    const struct fours of = w8_four_from(wave, w8_least(w8_greatest((down - edge.b + W8(98)) >> 1, none), W8(PAST_WAVE - 1)));
    const struct pairs its = w8_two_from(sea, w8_least(w8_greatest((down - edge.a + W8(57)) >> 1, none), W8(PAST_SEA - 1)));
    const w8i wet = w8_greatest(w8_times_by(w8_ease(w8_part(down - edge.c, -33, 115)), s->wet), w8_times_by(w8_ease(w8_part(down - edge.d, -33, 115)), s->before));
    const w8i dry = w8_load(grain + i), sand = dry + w8_times(32767 - dry, wet);
    const w8i water = w8_greatest(its.b, w8_times_by(of.c, s->seen)), broken = w8_load(lace + i);
    // The foam at the wave's edge, that trailing behind it, and the faint line
    // where the sea itself begins, under the wave when one runs over it.
    const w8i faint = w8_times(w8_times(its.a, W8(P15(0.1728)) + w8_by(broken, 0.1152f)), 32767 - w8_times_by(of.d, s->seen));
    const w8i foam = w8_more(w8_times(of.a, w8(rim[0]) + w8_times_by(broken, rim[1])), w8_more(faint, w8_times_by(w8_times(of.b, broken), trail)));
    for (int c = 0; c < 3; c++) {
      const w8i shore = w8(s->sand[c]) + w8_times_by(sand, s->to_wet[c]);
      col[c] = w8_mix(w8_mix(shore, col[c], water), w8(s->foam[c]), foam);
    }
    w8_put(shown, bound, col, lit, rgba + 4 * i);
  }
}
