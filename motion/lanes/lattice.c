// SPDX-License-Identifier: AGPL-3.0-only

// The rows of impossible (../src/lattice.rs): three sets of beams, of which
// each goes over the next and under the one before. The beams of a set are
// 118 units apart, and that is 65536 here, so that a number of sixteen bits
// that goes round by itself is how far a place is from the middle of the
// nearest beam. A row goes on in eights, and most of these lie on one side of
// one beam, or between all of them; only where an edge comes through is it
// worked out which beam each of a pixel's four samples falls on.

#include "whole.h"

#define SETS 3
#define APART 118.0f
#define OF_UNITS(v) ((int16_t)((v) * (65536.0f / APART) + 0.5f))
// Half as wide as a beam is.
#define HALF OF_UNITS(22.0f)

struct beams {
  // How far on from the first of them eight points are. (Not a w8i, which not
  // every processor lays out in the same way.)
  int16_t ramp[8];
  // Where the four samples of a pixel are, from one edge.
  int16_t samples[4];
  // What there is every so often along each beam, for the side below its
  // middle and the one above: the color, with the light that runs along it on
  // it, and how much of that light there is.
  const int16_t (*colors)[2][4];
  // How many of those there are to a beam, and how far on the next eight are:
  // across, 2 to the power of 24 being from beam to beam, and along, 65536
  // being from one color to the next.
  int32_t many, on, along;
  // What eight points can lie on, by the first 8 bits of where the first is:
  // the side below a beam's middle (1), the one above it (2), and if they may
  // see an edge 4 more.
  uint8_t zones[256];
};
struct lattice {
  struct beams sets[SETS];
  // Of what the three say together, what there is to do: nothing but the
  // ground (0), one side of one beam (1 to 6), a beam's edge with nothing
  // else there (8 to 10, for each set), or with a beam under it (11 to 13, by
  // the one on top), or all three (7).
  uint8_t kinds[512];
  // The ground next to a beam, and the light it has further off.
  int16_t ground[2][4];
};
struct start { int32_t at, along; };

INLINE w4f four_of(const float *v) { w4f x; memcpy(&x, v, 16); return x; }

// The colors along a beam: a ring of five, `on` being how far round it the
// first is, and a run of light. Of each side, how much of the ring's color
// there is and how much white. `inks` is the ring, and its first two again.
void sonora_lattice_colors(const float (*restrict inks)[4], const float (*restrict sides)[2][4], float on, float on_more, float round, float round_more, int many, int16_t (*restrict out)[2][4]) {
  for (int i = 0; i < many; i += 4) {
    const w4f place = {i, i + 1, i + 2, i + 3};
    w4f ring = on + on_more * place;
    ring = w4_max(ring - 5.0f * w4_floor(ring * 0.2f), w4(0.0f));
    const w4f first = w4_floor(ring), part = ring - first, much = part * part * (3.0f - 2.0f * part);
    const w4f wave = 0.5f + 0.5f * w4_sin(round + round_more * place), wave2 = wave * wave, wave4 = wave2 * wave2, run = 0.45f * wave4 * wave4;
    int at[4];
    w4_apart(w4_whole(first), at, at + 1, at + 2, at + 3);
#define ONE(lane) { \
      const w4f from = four_of(inks[at[lane]]), ink = from + (four_of(inks[at[lane] + 1]) - from) * w4(much[lane]), light = w4(run[lane]); \
      for (int side = 0; side < 2; side++) { const w4f color = ink * four_of(sides[side][0]) + four_of(sides[side][1]); w4_keep_part(out[i + lane][side], 0.5f * (color + (1.0f - color) * light)); } \
    }
    ONE(0) ONE(1) ONE(2) ONE(3)
#undef ONE
  }
}

// The shade that a beam throws on the ones under it, by how far a place is
// from the middle of it: to within a 1000th of exp(-far / 8), and 0.26 of it.
INLINE w8i shade_at(w8i off) {
  const w8i past = w8_greatest(w8_far(off) - HALF, w8(0));
  const w8i v = 32767 + w8_times(past, w8_times(past, W8(P15(0.36034f))) - W8(P15(0.91577f)));
  const w8i v2 = w8_times(v, v), v4 = w8_times(v2, v2);
  return w8_by(w8_times(v4, v4), 0.26f);
}
// The bright line along an edge: the middle one of the four samples' own.
INLINE w8i line_at(w8i off) {
  const w8i v = w8_up(w8_by(off, 0.73426f), 5), u = w8_times(v, v), left = 32767 - u;
  const w8i k = w8_times(left, left + w8_times(w8_times(u, u), W8(P15(0.95504f)))), k2 = w8_times(k, k);
  return w8_by(w8_times(k2, k2), 0.5654f);
}
// What is between the beams, by how far from the nearest of them it is.
INLINE w8v3 ground_at(const struct lattice *l, w8i a, w8i b, w8i c) {
  const w8i far = w8_greatest(w8_least(w8_least(w8_far(a), w8_far(b)), w8_far(c)) - HALF, w8(0)), twice = w8_more(far, far);
  const w8i on = w8_ease(w8_more(twice, w8_by(twice, 0.13462f)));
  const w4h from = h4_load(l->ground[0]), more = h4_load(l->ground[1]);
  return (w8v3){w8_all_of(from, 0) + w8_times_lane(on, more, 0), w8_all_of(from, 1) + w8_times_lane(on, more, 1), w8_all_of(from, 2) + w8_times_lane(on, more, 2)};
}

// One side of a beam at eight points: its colors where the first of them is
// and where the next eight begin, and the shade that is on it.
INLINE w4h color_at(const int16_t (*restrict colors)[2][4], int side, int32_t along) {
  const int16_t *const at = colors[along >> 16][side];
  const w4h from = h4_load(at);
  return from + h4_times_by(h4_load(at + 8) - from, (int16_t)((along & 0xffff) >> 1));
}
#define SHADED(from, more, lane) ({ const w8i v_ = w8_all_of(from, lane) + w8_times_lane(on, more, lane); v_ - w8_times(v_ - run, shade); })

void sonora_lattice_row(const struct lattice *restrict l, const struct start *restrict starts, const int16_t *restrict veil, int veiled, const uint8_t *restrict shown, const int16_t *restrict held, int knee, int n, uint8_t *restrict rgba) {
  static const int16_t eighths[8] = {0, 4096, 8192, 12288, 16384, 20480, 24576, 28672};
  uint8_t some[32];
  int32_t at[SETS], along[SETS];
  for (int k = 0; k < SETS; k++) at[k] = starts[k].at, along[k] = starts[k].along;
  const w4h paper = h4_load(l->ground[0]) + h4_load(l->ground[1]);
  for (int i = 0; i < n; i += 8) {
#define OFF(k) (w8(at[k] >> 8) + w8_load(l->sets[k].ramp))
#define COLORS(k) (l->sets[k].colors + ((at[k] + (l->sets[k].on >> 1) + (1 << 23)) >> 24) * l->sets[k].many)
#define ZONE(k) l->sets[k].zones[(uint8_t)(at[k] >> 16)]
#define OVER(k) ((k) ? (k) - 1 : SETS - 1)
    const uint32_t zones = ZONE(0) | ZONE(1) << 3 | ZONE(2) << 6;
    const int kind = l->kinds[zones];
    w8v3 c;
    if (kind == 0) {
      c = ground_at(l, OFF(0), OFF(1), OFF(2));
    } else if (kind < 7) {
      const int k = (kind - 1) >> 1, side = (kind - 1) & 1;
      const int16_t (*const colors)[2][4] = COLORS(k);
      const w4h from = color_at(colors, side, along[k]), more = color_at(colors, side, along[k] + l->sets[k].along) - from;
      const w8i on = w8_load(eighths), shade = shade_at(OFF(OVER(k))), run = w8_all_of(from, 3) + w8_times_lane(on, more, 3);
      c = (w8v3){SHADED(from, more, 0), SHADED(from, more, 1), SHADED(from, more, 2)};
    } else {
      const w8i off[SETS] = {OFF(0), OFF(1), OFF(2)};
      // How many of the samples are on each set, and on the side above its
      // middle, counted down from none.
      w8i all[SETS], above[SETS];
      uint32_t there;
#define SAMPLE(k, j) const w8i at##k = off[k] + w8(l->sets[k].samples[j]), on##k = (w8i)((w8u)at##k <= (w8u)w8(2 * HALF)), up##k = (w8i)((w8u)at##k >= (w8u)w8(HALF));
#define COUNT(k, yes) { const w8i yes_ = (yes); all##k += yes_, above##k += yes_ & up##k; }
      if (kind == 7) {
        w8i all0 = w8(0), all1 = w8(0), all2 = w8(0), above0 = w8(0), above1 = w8(0), above2 = w8(0);
        // Where all three meet, each is on top of the next as far as the
        // middle.
        const w8i below = ((off[0] >> 1) + (off[1] >> 1) + (off[2] >> 1)) <= 0;
        for (int j = 0; j < 4; j++) {
          SAMPLE(0, j) SAMPLE(1, j) SAMPLE(2, j)
          const w8i three = on0 & on1 & on2, a = (at0 > at1) ^ below, b = (at0 > at2) ^ below, d = (at1 > at2) ^ below;
          const w8i second = a & b, third = d & ~a;
          COUNT(0, (on0 & ~on2) | (three & ~(second | third))) COUNT(1, (on1 & ~on0) | (three & second)) COUNT(2, (on2 & ~on1) | (three & third))
        }
        all[0] = all0, all[1] = all1, all[2] = all2, above[0] = above0, above[1] = above1, above[2] = above2;
        there = 7;
      } else if (kind < 11) {
        const int a = kind - 8;
        w8i alla = w8(0), abovea = w8(0);
        for (int j = 0; j < 4; j++) {
          SAMPLE(a, j)
          COUNT(a, ona)
        }
        all[a] = alla, above[a] = abovea;
        there = 1u << a;
      } else {
        const int a = kind - 11, b = a == SETS - 1 ? 0 : a + 1;
        w8i alla = w8(0), abovea = w8(0), allb = w8(0), aboveb = w8(0);
        for (int j = 0; j < 4; j++) {
          SAMPLE(a, j) SAMPLE(b, j)
          COUNT(a, ona) COUNT(b, onb & ~ona)
        }
        all[a] = alla, above[a] = abovea, all[b] = allb, above[b] = aboveb;
        there = 1u << a | 1u << b;
      }
#undef COUNT
#undef SAMPLE
      c = (w8v3){w8(0), w8(0), w8(0)};
      w8i bare = w8(4);
      const w8i on = w8_load(eighths);
      for (; there; there &= there - 1) {
        const int k = __builtin_ctz(there), sides = zones >> (3 * k) & 3;
        if (!w8_some(all[k])) continue;
        bare += all[k];
        const int16_t (*const colors)[2][4] = COLORS(k);
        const int32_t next = along[k] + l->sets[k].along;
        const w8i far = w8_far(off[k]), shade = shade_at(off[OVER(k)]), line = line_at(w8_least(far, HALF - far));
        const w8i much = w8_up(-all[k], 13);
        if (sides < 3) {
          const w4h from = color_at(colors, sides - 1, along[k]), more = color_at(colors, sides - 1, next) - from;
          const w8i run = w8_all_of(from, 3) + w8_times_lane(on, more, 3);
#define CHANNEL(to, lane) { const w8i v = SHADED(from, more, lane); to += w8_times(v + w8_times(FULL - v, line), much); }
          CHANNEL(c.x, 0) CHANNEL(c.y, 1) CHANNEL(c.z, 2)
#undef CHANNEL
        } else {
          const w4h from0 = color_at(colors, 0, along[k]), from1 = color_at(colors, 1, along[k]), more0 = color_at(colors, 0, next) - from0, more1 = color_at(colors, 1, next) - from1;
          const w8i run = w8_times(w8_all_of(from0, 3) + w8_times_lane(on, more0, 3), much), whole = all[k] * -4096, up = w8_up(-above[k], 13), down = w8_up(above[k] - all[k], 13);
#define CHANNEL(to, lane) { \
            const w8i v_ = w8_times(w8_all_of(from0, lane) + w8_times_lane(on, more0, lane), down) + w8_times(w8_all_of(from1, lane) + w8_times_lane(on, more1, lane), up), \
                      v = v_ - w8_times(v_ - run, shade); \
            to += v + w8_times(whole - v, line); \
          }
          CHANNEL(c.x, 0) CHANNEL(c.y, 1) CHANNEL(c.z, 2)
#undef CHANNEL
        }
      }
      if (w8_some(bare)) {
        const w8i much = w8_up(bare, 13);
        const w8v3 ground = ground_at(l, off[0], off[1], off[2]);
        c.x += w8_times(ground.x, much), c.y += w8_times(ground.y, much), c.z += w8_times(ground.z, much);
      }
    }
    if (veil && veil[i + 7]) {
      const w8i much = w8_times_by(w8_load(veil + i), (int16_t)veiled);
      c.x += w8_times(w8_all_of(paper, 0) - c.x, much), c.y += w8_times(w8_all_of(paper, 1) - c.y, much), c.z += w8_times(w8_all_of(paper, 2) - c.z, much);
    }
    show(shown, held, knee, 1, c, 0, 0, 0, i + 8 <= n ? rgba + 4 * i : some);
    if (i + 8 > n) for (int k = 0; i + k < n; k++) memcpy(rgba + 4 * (i + k), some + 4 * k, 3);
    for (int k = 0; k < SETS; k++) at[k] += l->sets[k].on, along[k] += l->sets[k].along;
#undef OFF
#undef COLORS
#undef ZONE
#undef OVER
  }
}
