// SPDX-License-Identifier: AGPL-3.0-only

// The rows of parasol (../src/pictures/parasol.rs says how they are laid out).
// How far a point is from the middle of the parasol is in 32nds of one of
// Sonora's points, and where it is round it in 65536ths of two panels, so that
// sixteen bits of that say where it is between two ribs, and which of the two
// kinds each rib is.

#include "more.h"

// Where the parasol is at a point: how far round, and how far out, that in
// 256ths.
struct place { int32_t round, out; };

struct flower { int16_t x, y, cos, sin, size, side; };

// What never changes, by how far out it is unless said otherwise.
struct painted {
  // By 16ths of a point: how much of the paper is of the second color and of
  // the third (the rest is of the first); and by 4 points: as far as what for
  // it is the same all the way.
  const int16_t *paper, *same;
  // By 4 points: two over how wide half of a rib is.
  const int16_t *over;
  // The bar across the end of a strut, from 554 on.
  const int16_t *bar;
  // Of a flower, by how far from its middle, times itself: that itself, and
  // one over it in 32nds; by the cosine of five times how far round, in
  // 2048ths: how far its petals reach, and how far from a stamen it is; and
  // how much there is of its leaf, by how far that is times itself.
  const int16_t *root, *petals, *leaf;
};
enum { BAR = 192, ROOT = 4608, LEAF = 1024, CANE = 512 };

struct frame {
  int32_t turn, fibers[2], flowers;
  // Of each panel in sight: how it takes the light, where its ribs have their
  // knots, and by 2 points, how light its cane is.
  const int16_t *own, *knots, *cane;
  // The flowers in sight.
  const struct flower *all;
  // The light on the paper and through it at every fourth point, above the row
  // and below it, and how far down between them that is.
  const int16_t *bright[2], *warm[2];
  int32_t between;
  // How much of a point gives way to the page, if any does.
  const int16_t *page;
  // The first color, and how far from it the second, the third, and the last
  // are; the fourth, and how far from that the fifth is.
  int16_t first[3], second[3], third[3], last[3], dark[3], pale[3];
};

INLINE w8i w8_all_but(w8i x) { return W8(32767) - x; }

// How much of a point in the wide band is of each color but the first, about
// one of its flowers.
struct mixed { w8i second, third, last; };
INLINE struct mixed blossom(const struct painted *restrict painted, const struct flower *restrict flower, w8i across, w8i out) {
  struct mixed of = {W8(32767), w8(0), w8(0)};
  const w8i x = across - w8(flower->x), y = out - w8(flower->y);
  const w8i far = w8_more(w8_squared(x), w8_squared(y));
  if (w8_some(far < W8(3920))) {
    const struct pairs root = w8_two_from(painted->root, w8_least(far, W8(ROOT - 1)));
    // Which way it is from the middle, and the cosine of five times that.
    const w8i least = W8(-32767);
    const w8i a = w8_greatest(w8_shifted(w8_times(w8_times_by(x, flower->cos) - w8_times_by(y, flower->sin), root.b), 5), least);
    const w8i b = w8_greatest(w8_shifted(w8_times(w8_times_by(x, flower->sin) + w8_times_by(y, flower->cos), root.b), 5), least);
    const w8i a2 = w8_less(w8_squared(a), w8_squared(b)), b2 = w8_greatest(w8_shifted(w8_times(a, b), 1), least);
    const w8i a4 = w8_less(w8_squared(a2), w8_squared(b2)), b4 = w8_greatest(w8_shifted(w8_times(a2, b2), 1), least);
    const w8i five = w8_less(w8_times(a4, a), w8_times(b4, b));
    const struct pairs petals = w8_two_from(painted->petals, (w8i)((w8u)(five ^ W8(-32768)) >> 4));
    const w8i petal = w8_ease(w8_part(w8_times_by(petals.a, flower->size) - root.a, -655, 1311));
    w8i eye = w8_by(w8_ease(w8_part(W8(2130) - root.a, 0, 983)), 0.8f);
    const w8i near = (root.a < W8(5571)) & (root.a > W8(1638));
    if (w8_some(near)) eye += near & w8_by(w8_ease(w8_part(W8(524) - w8_by(w8_times(petals.b, root.a), 0.4f), 0, 393)), 0.35f);
    of.second = w8_times(w8_all_but(w8_by(petal, 0.94f)), w8_all_but(eye));
    of.third = eye;
  }
  const w8i u = x - W8(P15(0.42f)), v = y - w8(flower->side);
  if (w8_some((w8_size(u) < W8(5571)) & (w8_size(v) < W8(5571)))) {
    const int16_t turned = flower->side > 0 ? P15(0.644218f) : P15(-0.644218f);
    const w8i along = w8_size(w8_by(u, 0.764842f) - w8_times_by(v, turned));
    const w8i aside = w8_size(w8_shifted(w8_by(w8_times_by(u, turned) + w8_by(v, 0.764842f), 2.3f / 4.0f), 2));
    of.last = w8_by(w8_from(painted->leaf, w8_least(w8_more(w8_squared(along), w8_squared(aside)), W8(LEAF - 1))), 0.85f);
    const w8i rest = w8_all_but(of.last);
    of.second = w8_times(of.second, rest), of.third = w8_times(of.third, rest);
  }
  return of;
}

// The light on the paper in a row of the grid it is worked out on, and that
// which comes through it: from how much the leaves of a tree are in its way,
// those nearer and those further off, and how near the sun is.
void sonora_parasol_light(const int16_t *restrict near, const int16_t *restrict far, const int16_t *restrict sun, int n, int16_t *restrict bright, int16_t *restrict warm) {
  // (The panels, the paper's sag, and its fibers each take of it what is put
  // on here.)
#define MORE (1.01f * 1.01f * 1.015f)
  for (int i = 0; i < n; i += 8) {
    const w8i one = w8_ease(w8_part(w8_load(near + i), 16256, 3902)), other = w8_ease(w8_part(w8_load(far + i), 14956, 7803));
    const w8i light = w8_load(sun + i), through = w8_by(w8_times(light, w8_all_but(other)), 0.2f);
    const w8i lit = W8(P14(0.86f * MORE)) + w8_by(light, 0.1f * MORE) - w8_by(one, 0.05f * MORE) - w8_by(other, 0.06f * MORE);
    w8_keep(bright + i, w8_times(lit, w8_all_but(through)));
    w8_keep(warm + i, through >> 1);
  }
#undef MORE
}

// What there is at every point between two rows that have it at every fourth, so
// far down from the one to the other.
static void between_rows(const int16_t *const restrict rows[2], int down, int n, int16_t *restrict out) {
  const w8i part = w8(down);
  w8i next = w8_mix(w8_load(rows[0]), w8_load(rows[1]), part);
  for (int i = 0; i < n / 4; i += 8, out += 32) {
    const w8i here = next;
    // (There is one point after the last eight, and no more need be read.)
    next = i + 8 <= n / 4 ? w8_mix(w8_load(rows[0] + i + 8), w8_load(rows[1] + i + 8), part) : here;
    const struct pairs half = w8_finer(here, next), first = w8_finer(half.a, half.b), last = w8_finer(half.b, next);
    w8_keep(out, first.a), w8_keep(out + 8, first.b), w8_keep(out + 16, last.a), w8_keep(out + 24, last.b);
  }
}

// What the long fibers in the paper leave of its light, at every other point of
// a row and at the one after it: they are faint, and longer than that.
static void fibers_along(const uint32_t *restrict corners, const struct frame *restrict frame, const struct place *restrict places, int n, int16_t *restrict out) {
  const struct easing ease = w8_easing();
  for (int i = 0; i <= n / 8; i += 2, out += 8) {
    int x[3], x2[3], far[3];
    for (int k = 0; k < 3; k++) {
      const struct place at = places[i + k < n / 8 ? i + k : n / 8];
      x[k] = frame->fibers[0] + (int)((at.round * (int64_t)25983) >> 18);
      x2[k] = frame->fibers[1] + (int)((at.round * (int64_t)22271) >> 19);
      far[k] = at.out >> 3;
    }
    const w8i r = w8_ramps(far[0], far[1], far[2]);
    const w8i one = w8_noise(corners, ease, (w8u)w8_ramps(x[0], x[1], x[2]), (w8u)w8_by(r, 0.28f));
    const w8i other = w8_noise(corners, ease, (w8u)(w8_ramps(x2[0], x2[1], x2[2]) + w8_by(r, 0.4f)), (w8u)w8_by(r, 0.88f));
    w8_keep(out, w8_more(W8(P15(0.965f / 1.015f)), w8_by((one >> 1) + (other >> 1), 0.05f / 1.015f * 32768.0f / ALL_NOISE)));
  }
}

// `n` points, whole eights; `places` has one more than there are eights, and
// `room` is for three times as many numbers and 96.
void sonora_parasol(const uint8_t *restrict shown, const struct bound *restrict bound, const uint32_t *restrict corners, const struct painted *restrict painted, const struct frame *restrict frame, const struct place *restrict places, int n, int16_t *restrict room, uint8_t *restrict rgba) {
  int16_t *restrict bright = room, *restrict warm = room + n + 32, *restrict fibers = warm + n + 32;
  between_rows(frame->bright, frame->between, n, bright);
  between_rows(frame->warm, frame->between, n, warm);
  fibers_along(corners, frame, places, n, fibers);
  for (int i = 0; i < n; i += 8, places++, fibers += 4) {
    const int from = places[0].round + frame->turn, to = places[1].round + frame->turn, out = places[0].out >> 3, outer = places[1].out >> 3;
    const w8i on = w8_times_by(ramp, (int16_t)(to - from)), round = w8(from) + on, far = w8_ramp(out, outer);
    // Where it is between two ribs: from the middle of the panel, and how much
    // the paper hangs there.
    const w8i aside = (w8i)((w8u)round << 1) ^ W8(-32768), off = w8_size(aside), off2 = w8_squared(off);
    const w8i sag = W8(32767) - off2 - w8_times(off2, W8(P15(0.2337f)) - w8_times(off2, W8(P15(0.2534f)) - w8_by(off2, 0.0197f)));
    const w8i hung = far + (sag >> 8);
    // Which panel it is in: most often all of them are in one.
    const int first = from >> 15, last = (from + ((to - from) * 7 >> 3)) >> 15;
    w8i panel = w8(first);
    if (first != last) panel = (w8i)((w8u)w8_ramp(from >> 5, to >> 5) >> 10);

    // The light on it, and the fibers in it.
    w8i lit = w8_load(bright + i), through = w8_load(warm + i);
    lit = first == last ? w8_times_by(lit, frame->own[first]) : w8_times(lit, w8_from(frame->own, panel));
    lit = w8_times(lit, w8_more(W8(P15(0.95f / 1.01f)), w8_by(sag, 0.06f / 1.01f)));
    lit = w8_times(lit, w8_finer(w8_load(fibers), w8(0)).a);

    // How far outside a rib it is, in 1024ths of a point, and the shade there.
    const w8i wide = w8_by(far, 0.9666438f), beside = w8_times(w8_all_but(off), wide), past = beside - W8(1946) - w8_by(far, 0.0512f);
    const w8i ribbed = past < W8(5120);
    w8i rib = w8(0);
    const int shaded = w8_some(ribbed);
    if (shaded) {
      rib = w8_ease(w8_part(W8(614) - past, 0, 1229));
      const w8i left = w8_all_but(w8_by(w8_times(w8_ease(w8_part(W8(5120) - past, 0, 6144)), w8_all_but(rib)), 0.13f));
      lit = w8_times(lit, left), through = w8_times(through, left);
    }

    // What is painted on it.
    const int near = out < outer ? out : outer, hangs = (out < outer ? outer : out) + 128;
    struct mixed of = {w8(0), w8(0), w8(0)};
    int second = 0, third = 0, leaves = 0;
    if (hangs <= painted->same[near >> 7]) {
      const int much = painted->paper[2 * (near >> 1)];
      if (much) of.second = w8(much), second = 1;
      if (much == 32767 && hangs > 692 * 32 && near < 778 * 32) {
        const int at = frame->flowers + (int)(places[0].round * 1.2001404f), next = frame->flowers + (int)(places[1].round * 1.2001404f);
        const w8i along = w8_ramp(at, next), across = (w8i)((w8u)along >> 1) - W8(16384);
        const w8i down = w8_by(w8_shifted(hung - W8(735 * 32), 4), 32768.0f / (74.0f * 32.0f * 16.0f));
        const int one = at >> 16, other = (at + ((next - at) * 7 >> 3)) >> 16;
        of = blossom(painted, frame->all + one, across, down);
        if (one != other) {
          const struct mixed more = blossom(painted, frame->all + other, across, down);
          const w8i same = other > one ? (w8i)((w8u)along >= (w8u)w8(at)) : (w8i)((w8u)along <= (w8u)w8(at));
          of = (struct mixed){w8_pick(same, of.second, more.second), w8_pick(same, of.third, more.third), w8_pick(same, of.last, more.last)};
        }
        third = w8_some(of.third > w8(0)), leaves = w8_some(of.last > w8(0));
      }
    } else {
      const struct pairs much = w8_two_from(painted->paper, w8_least(hung, W8(32767)) >> 1);
      of.second = much.a, of.third = much.b, second = third = 1;
    }

    // The thread laced across from one rib to the next.
    w8i thread = w8(0);
    if (hangs > 390 * 32 && near < 426 * 32) {
      // (It is so thin that it wants finer parts: 128ths.)
      const w8i to_rib = w8_by(w8_size(round ^ W8(-32768)), 3840.0f / 32768.0f);
      const w8i at = w8_ramp((places[0].out >> 1) - 392 * 128, (places[1].out >> 1) - 392 * 128) + (sag >> 6);
      const w8i lace = w8_least(w8_size(at - to_rib), w8_size(at - W8(32 * 128) + to_rib));
      thread = w8_by(w8_ease(w8_part(W8(166) - lace, 0, 115)), 0.75f);
      const w8i left = w8_all_but(thread);
      lit = w8_times(lit, left), through = w8_times(through, left);
      thread = thread >> 1;
    }

    // The ribs on this side, and the struts that push up every other one.
    w8i dark = w8(0), pale = w8(0);
    int caned = 0;
    if (shaded && (w8_some(past < W8(614)) || (near < 560 * 32 && w8_some(past < W8(2253))))) {
      caned = 1;
      const w8i odd = (round + W8(16384)) < w8(0);
      const w8i one = w8_by(rib, 0.94f);
      w8i left = w8_all_but(one), cane = w8_by(rib, 0.94f * 1.03f);
      if (near < 560 * 32) {
        w8i strut = odd & w8_by(w8_ease(w8_part(W8(2253) - past, 0, 1434)), 0.9f);
        if (hangs > 556 * 32) strut = w8_times(strut, w8_ease(w8_part(W8(560 * 32) - far, 0, 128)));
        const w8i rest = w8_all_but(strut);
        left = w8_times(left, rest), cane = w8_times(cane, rest) + w8_by(strut, 0.93f * 1.03f);
      }
      lit = w8_times(lit, left), through = w8_times(through, left), thread = w8_times(thread, left);
      // Each is split and shaved, lighter on the one side.
      const w8i toward = w8_least(w8_pick(aside > w8(0), beside, w8(0) - beside), W8(4095));
      const w8i over = w8_greatest(w8_less(W8(16384), w8_times_by(8 * w8_greatest(toward, W8(-4095)), painted->over[near >> 7])), w8(0));
      const w8i light = W8(P15(0.45f)) + (w8_ease(over) >> 1);
      w8i grain, knot;
      if (first == last) {
        const int16_t *restrict row = frame->cane + CANE * first;
        grain = w8_ramp(row[out >> 6], row[outer >> 6]), knot = w8(frame->knots[first]);
      } else {
        grain = w8_from(frame->cane, (panel << 9) + (far >> 6)), knot = w8_from(frame->knots, panel);
      }
      dark = w8_times(cane, grain) >> 1;
      const w8i on_knots = far + knot, off_knot = w8_size(on_knots - w8_times_by(on_knots, 7) * W8(150 * 32));
      if (w8_some(off_knot < W8(51))) {
        const w8i much = w8_by(w8_ease(w8_part(W8(51) - off_knot, 0, 35)), 0.6f);
        dark = w8_times(dark, w8_all_but(much));
        pale = w8_times(dark, light);
        dark += w8_by(w8_times(cane, much), 0.86f / 1.03f / 2.0f);
      } else {
        pale = w8_times(dark, light);
      }
    }
    if (hangs > 554 * 32 && near < 560 * 32) {
      const w8i odd = (round + W8(16384)) < w8(0);
      const w8i bar = odd & w8_from(painted->bar, w8_least(w8_greatest(far - W8(554 * 32), w8(0)), W8(BAR - 1))), left = w8_all_but(bar);
      lit = w8_times(lit, left), through = w8_times(through, left), pale = w8_times(pale, left);
      dark = w8_times(dark, left) + w8_by(bar, 0.45f), caned = 1;
    }

    // All of it in its colors.
    w8i col[3];
    const w8i white = lit + thread;
    col[0] = through, col[1] = w8_by(through, 0.98f), col[2] = w8_by(through, 0.92f);
    for (int c = 0; c < 3; c++) col[c] += w8_times_by(white, frame->first[c]);
    if (second) {
      const w8i much = w8_times(lit, of.second);
      for (int c = 0; c < 3; c++) col[c] += w8_times_by(much, frame->second[c]);
    }
    if (third) {
      const w8i much = w8_times(lit, of.third);
      for (int c = 0; c < 3; c++) col[c] += w8_times_by(much, frame->third[c]);
    } else if (hangs > 390 * 32 && near < 426 * 32) {
      for (int c = 0; c < 3; c++) col[c] += w8_times_by(thread, frame->third[c]);
    }
    if (leaves) {
      const w8i much = w8_times(lit, of.last);
      for (int c = 0; c < 3; c++) col[c] += w8_times_by(much, frame->last[c]);
    }
    if (caned) for (int c = 0; c < 3; c++) col[c] += w8_times_by(dark, frame->dark[c]) + w8_times_by(pale, frame->pale[c]);
    if (frame->page && frame->page[i + 7]) {
      const w8i much = w8_load(frame->page + i);
      for (int c = 0; c < 3; c++) col[c] = w8_mix(col[c], w8(frame->first[c] >> 1), much);
    }
    const w8i none[3] = {w8(0), w8(0), w8(0)};
    w8_put(shown, bound, col, none, rgba + 4 * i);
  }
}
