// SPDX-License-Identifier: AGPL-3.0-only

// What lights or covers a row of fours from place to place: straight lines
// with their glow (../src/beams.rs), and tiles with cut edges
// (../src/cut.rs).

#include "whole.h"

#define FAR(off) ((off) < 0 ? -(off) : (off))
// Of the last four points of a stretch, the ones that are of it.
static const int16_t among[4][4] = {{0, 0, 0, 0}, {-1, 0, 0, 0}, {-1, -1, 0, 0}, {-1, -1, -1, 0}};

// The side of something that is lit along it: how much further from it each
// point of a row is than the last, in 65536ths of a pixel; what is left of
// its glow after none, one, two, three, and four points; and the light of the
// glow, of the bright line in it, and of what of that the bound leaves alone.
struct side { int32_t slope; int16_t powers[4], fourth, spare, glow[4], core[4], spark[4]; };
// A stretch of a row that is lit by one, from one point up to another, the
// first point past the line itself (or whichever end is nearest to it), and
// how far that is from it.
struct stretch { uint16_t from, cross, to, side; int32_t off; };

// (For a row of which there is every second point, unlike the slope.)
void sonora_beams_glow(w4h *restrict light, const struct side *restrict sides, const struct stretch *restrict stretches, int n, const int16_t *restrict fades) {
#define ADD(to, lane) to = h4_more(to, h4_times_one(glow, left, lane));
  for (; n > 0; n--, stretches++) {
    const struct stretch at = *stretches;
    const struct side *side = sides + at.side;
    const w4h powers = h4_load(side->powers), glow = h4_load(side->glow);
    const int16_t fourth = side->fourth;
    int many = at.to - at.cross;
    if (many > 0) {
      w4h left = h4_times_by(powers, fades[FAR(at.off) >> 10]), *to = light + at.cross;
      for (; many >= 4; many -= 4, to += 4) {
        ADD(to[0], 0) ADD(to[1], 1) ADD(to[2], 2) ADD(to[3], 3)
        left = h4_times_by(left, fourth);
      }
      if (many > 0) {
        left &= h4_load(among[many]);
        ADD(to[0], 0) ADD(to[1], 1) ADD(to[2], 2)
      }
    }
    many = at.cross - at.from;
    if (many > 0) {
      const int off = at.off - 2 * side->slope;
      w4h left = h4_times_by(powers, fades[FAR(off) >> 10]), *to = light + at.cross - 4;
      for (; many >= 4; many -= 4, to -= 4) {
        ADD(to[3], 0) ADD(to[2], 1) ADD(to[1], 2) ADD(to[0], 3)
        left = h4_times_by(left, fourth);
      }
      if (many > 0) {
        left &= h4_load(among[many]);
        ADD(to[3], 0) ADD(to[2], 1) ADD(to[1], 2)
      }
    }
  }
#undef ADD
}

void sonora_beams_core(w4h *restrict light, w4h *restrict spark, const struct side *restrict sides, const struct stretch *restrict stretches, int n, const int16_t *restrict cores, int reach) {
  for (; n > 0; n--, stretches++) {
    const struct stretch at = *stretches;
    const struct side *side = sides + at.side;
    const w4h core = h4_load(side->core), more = h4_load(side->spark);
    const int slope = side->slope;
    for (int x = at.cross, off = at.off; x < at.to && FAR(off) >> 8 < reach; x++, off += slope) {
      const w4h much = h4_all(cores + (FAR(off) >> 8));
      light[x] = h4_more(light[x], h4_times(core, much)), spark[x] = h4_more(spark[x], h4_times(more, much));
    }
    for (int x = at.cross - 1, off = at.off - slope; x >= at.from && FAR(off) >> 8 < reach; x--, off -= slope) {
      const w4h much = h4_all(cores + (FAR(off) >> 8));
      light[x] = h4_more(light[x], h4_times(core, much)), spark[x] = h4_more(spark[x], h4_times(more, much));
    }
  }
}
#undef FAR

// A row from two that have every second point of it, four times as finely:
// the row above and the one below, or itself twice.
void sonora_beams_spread(w4h *restrict light, const w4h *above, const w4h *below, int n) {
  w4h last = h4_middle(above[0], below[0]);
  for (int i = 0; i < n; i += 2) {
    const w4h next = h4_middle(above[i / 2 + 1], below[i / 2 + 1]);
    light[i] = h4_fourth(last), light[i + 1] = h4_fourth(h4_middle(last, next));
    last = next;
  }
}

INLINE void fours_fill(w4h *restrict light, int n, w4h ink) {
  for (; n > 1; n -= 2, light += 2) light[0] = ink, light[1] = ink;
  if (n > 0) light[0] = ink;
}

// A tile with four sides and its edges cut (../src/cut.rs): how far its sides
// are from its middle, in 65536ths, and with each point, how much further one
// is from the line through the middle that goes along one pair of them, and
// along the other; its color, and how much more there is where each of the
// edges is cut, and how much more of what lies around it by each of them.
struct tile { int32_t half, a, b, spare; w4h flat, cut[4], around[4]; };
// The stretch of a row that is in one, and that within the cuts, and how far
// its first point is from those lines.
struct cut { uint16_t from, in, out, to, tile, spare; int32_t a, b; };

void sonora_tiles(w4h *restrict light, const struct tile *restrict tiles, const struct cut *restrict cuts, int n, const int16_t *restrict cut_by, const int16_t *restrict around_by) {
#define ROUND(from, to) \
  for (int x = from; x < to; x++, a += tile->a, b += tile->b) { \
    const int along = a < 0 ? -a : a, other = b < 0 ? -b : b, near = along > other, far = near ? along : other; \
    const int side = near ? (a < 0) : 2 + (b < 0), in = tile->half > far ? (tile->half - far) >> 10 : 0; \
    light[x] = flat + h4_times(tile->cut[side], h4_all(cut_by + in)) + h4_times(tile->around[side], h4_all(around_by + in)); \
  }
  for (; n > 0; n--, cuts++) {
    const struct cut at = *cuts;
    const struct tile *tile = tiles + at.tile;
    const w4h flat = tile->flat;
    int a = at.a, b = at.b;
    ROUND(at.from, at.in)
    fours_fill(light + at.in, at.out - at.in, flat);
    a += tile->a * (at.out - at.in), b += tile->b * (at.out - at.in);
    ROUND(at.out, at.to)
  }
#undef ROUND
}
