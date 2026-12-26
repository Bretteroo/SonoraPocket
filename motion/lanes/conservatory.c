// SPDX-License-Identifier: AGPL-3.0-only

// The rows of conservatory (../src/pictures/conservatory.rs says how they are
// laid out). Where a point is on a leaf goes by how long the leaf is: along it
// in 16384ths of that, and across it in 32768ths.

#include "more.h"

enum { MONSTERA, PALM, BANANA };

// What is the same in every frame, by how far along a leaf: how wide it is
// there, in 32768ths, and one over that, in 256ths; which strips of a banana
// leaf are torn, those of its upper half first; and square roots.
struct shapes { const int16_t *wide[3], *torn, *root; };
#define ALONG(x) ((w8i)((w8u)w8_least(w8_greatest((x) + W8(8192), w8(0)), W8(28672)) >> 3))

struct leaf {
  // Where a point of the screen is along the leaf and across it: that of the
  // screen's corner, and how much more with each of one to the right and down.
  float at[2], across[2], down[2];
  // How it bends, how far off its shade falls, and how long it is.
  float bend, off[2], long_;
  int32_t kind;
  // How dark its shade is.
  int16_t shade;
  // For its two halves, the upper one first: how much light falls on each, and
  // how much of that shines on what swells.
  int16_t lit[2], shine[2];
  int16_t green[3];
};

// A leaf in one row: the blocks of eight points that it comes into, and those
// its shade does; and how much sun comes through it, at every fourth point, a
// little above the row and a little below it, and how far down it is between
// them.
struct on_row { const struct leaf *leaf; int32_t from, to, shade_from, shade_to; const int16_t *sun[2]; int32_t between; };

// The rest of what a row is told: colors, as light; how much noise there is in
// the shafts at every block, and how much of them there is so far down; and
// how much of the picture is pale beneath a list, if any is.
struct air { int16_t through[3], pale[3], sun[3], ground[3]; const int16_t *shafts; int32_t down; const int16_t *hush; };

// A mote: which point, and how bright.
struct mote { uint16_t at; int16_t much; };

// What is so many times something, less than it by 16: for a number whose
// edge lies close to nothing, and which matters only there.
INLINE w8i w8_steep(w8i x, w8i sixteenths) { return w8_shifted(w8_times(w8_shifted(x, 4), sixteenths), 4); }

// How far outside a leaf eight points are, and for its ribs, how far each is
// from the nearest, of the way from one to the next, in 32768ths.
struct on_leaf { w8i outside, rib; };
INLINE struct on_leaf leaf_at(const int kind, const int soft, const struct shapes *restrict shapes, w8i x, w8i y) {
  const w8i off = w8_size(y);
  const struct pairs wide = w8_two_from(shapes->wide[kind], ALONG(x));
  w8i outside = w8_less(off, wide.a);
  const w8i ratio = w8_times(off, wide.b);
  if (kind == MONSTERA) {
    // Cut in from the edge between one rib and the next, and holed near the
    // middle.
    const w8i round = (w8i)(((w8u)x * (w8u)W8(28) - (w8u)off * (w8u)W8(6) + (w8u)w8_by(off, 0.12f)) ^ (w8u)w8(-32768)), rib = (w8i)((w8u)w8_size(round) >> 1);
    outside = w8_greatest(outside, w8_by(w8_by(w8_ease(w8_part(ratio, 92, 87)), 0.13f) - rib, 0.14f));
    // (How far from the hole's middle: by 0.03 of the leaf's length, and by
    // twice that for the shade, whose edge is so much wider.)
    const w8i hx = w8_by(rib, 0.5952381f), hy = w8_by(w8_size(off - w8_by(wide.a, 0.2f)), 0.6458333f);
    const w8i to_x = soft ? w8_shifted(hx, 2) : w8_shifted(hx, 3), to_y = soft ? w8_shifted(hy, 4) : w8_shifted(hy, 5);
    const w8i far = w8_more(w8_squared(to_x), w8_squared(to_y));
    if (w8_some(far < (soft ? W8(20200) : W8(30800)))) {
      const w8i root = w8_from(shapes->root, far >> 5);
      outside = w8_greatest(outside, W8(557) - (soft ? w8_by(root, 0.06f) : w8_by(root, 0.03f)));
    }
    return (struct on_leaf){outside, rib};
  }
  if (kind == PALM) {
    const w8i round = (w8i)(((w8u)x * (w8u)W8(96) - (w8u)off * (w8u)W8(30) + (w8u)w8_by(off, 0.24f)) ^ (w8u)w8(-32768)), rib = (w8i)((w8u)w8_size(round) >> 1);
    const w8i blade = w8_by(rib - W8(11796) + w8_least(ratio, W8(512)) * W8(37), 0.0354167f);
    const w8i stalk = w8_greatest(off - W8(197), w8_shifted(w8_size(x - W8(8192)) - W8(8192), 1));
    return (struct on_leaf){w8_least(w8_greatest(outside, blade), stalk), rib};
  }
  // (By 1024ths of the way from one rib to the next, so that there is room to
  // say which it is, too.)
  const w8i on = 2 * w8_by(x, 0.8125f) - w8_by(off, 0.40625f), rib = w8_size((on & W8(1023)) - W8(512)) << 5;
  const w8i torn = w8_from(shapes->torn, (((on >> 10) + W8(24)) & W8(63)) + ((y > w8(0)) & W8(64)));
  outside = w8_greatest(outside, torn & (w8_by(w8_ease(w8_part(ratio, 51, 205)), 0.018f) - w8_by(rib, 1.0f / 26.0f)));
  return (struct on_leaf){outside, rib};
}

// Where a row goes over a leaf: along it and across it at a block, and on from
// there.
struct way { struct even x, y; w8i x_by, y_by, bend; };
INLINE struct way over(const struct leaf *restrict leaf, float x, float y, float step, float off_x, float off_y) {
  struct way way;
  const float along = leaf->at[0] + leaf->across[0] * x + leaf->down[0] * y - off_x, across = leaf->at[1] + leaf->across[1] * x + leaf->down[1] * y - off_y;
  way.x = (struct even){(int32_t)(along * 1073741824.0f), (int32_t)(leaf->across[0] * step * 1073741824.0f)};
  way.y = (struct even){(int32_t)(s_max(s_min(across, 0.999f), -0.999f) * 2147483648.0f), (int32_t)(leaf->across[1] * step * 2147483648.0f)};
  way.x_by = w8_even_by(way.x), way.y_by = w8_even_by(way.y), way.bend = w8((int)(leaf->bend * 131072.0f));
  return way;
}
#define X_AT(way, i) w8_even((way).x, (way).x_by, i)
#define Y_AT(way, x, i) (w8_even((way).y, (way).y_by, i) + w8_times(w8_squared(x), (way).bend))

// Which of eight points are no further along than a leaf is looked at.
#define ON_IT(px, off) (((px) >= w8(-4915 - (off))) & ((px) <= w8(18022 - (off))))

// A leaf, where it can be seen: `left` is how much of what lies behind shows
// at each point yet. Both lines begin at the row's first point.
INLINE void leaf_on(const int kind, const struct shapes *restrict shapes, const struct air *restrict air, const struct on_row *restrict on, float x, float y, float step, int16_t *restrict left, int16_t *const restrict col[3], uint8_t *restrict met) {
  const struct leaf *restrict leaf = on->leaf;
  const struct way way = over(leaf, x + step * 8 * on->from, y, step, 0.0f, 0.0f);
  const float steep = leaf->long_;
  const w8i edge = w8(P15(steep * (1.0f / (1.8f * 2.0f * 256.0f)))), middle = w8(P15(steep * (1.0f / (1.4f * 2.0f * 256.0f))));
  const w8i vein = w8(P15(steep * (kind == MONSTERA ? 1.0f / (6.3f * 2.0f * 64.0f) : 1.0f / (23.4f * 2.0f * 16.0f))));
  // How near a line has to be, to be looked at.
  const w8i near_middle = w8((int)(2.0f * 32768.0f / steep) + 1), near_rib = w8((int)s_min((kind == MONSTERA ? 7.7f : 28.6f) * 32768.0f / steep + 1.0f, 32000.0f));
  for (int b = on->from, i = 0; b < on->to; b++, i += 8) {
    const w8i there = w8_load(left + 8 * b);
    if (!w8_some(there)) continue;
    const w8i px = X_AT(way, i), py = Y_AT(way, px, i);
    const struct on_leaf at = leaf_at(kind, 0, shapes, px, py);
    // How much of each point it covers: the edge is a little under two wide.
    const w8i in = w8_ease(2 * w8_least(w8_greatest(w8_less(W8(8192), w8_steep(at.outside, edge)), w8(0)), W8(16383))) & ON_IT(px, 0);
    if (!w8_some(in)) continue;
    met[b] = 1;
    w8i much = w8_times(there, in);
    w8_keep(left + 8 * b, there - much);
    much = w8_times(much, 32767 - w8_by(w8_ease(w8_part(at.outside, -393, 393)), 0.14f));
    w8i red = w8_load(col[0] + 8 * b), green = w8_load(col[1] + 8 * b), blue = w8_load(col[2] + 8 * b);
#define ADD(much, of) (red += w8_times_by(much, (of)[0]), green += w8_times_by(much, (of)[1]), blue += w8_times_by(much, (of)[2]))
    // Its middle, and its ribs.
    const w8i off = w8_size(py), by_middle = off < near_middle, by_rib = kind == PALM ? w8(0) : at.rib < near_rib;
    if (w8_some(by_middle | by_rib)) {
      w8i line = w8_ease(2 * w8_least(w8_greatest(W8(23406) - w8_steep(off, middle), w8(0)), W8(16383)));
      if (kind != PALM) {
        const w8i rib = w8_shifted(w8_times(kind == MONSTERA ? w8_shifted(at.rib, 3) : w8_shifted(at.rib, 1), vein), 3);
        line = w8_greatest(line, w8_by(w8_ease(2 * w8_least(w8_greatest(W8(20025) - rib, w8(0)), W8(16383))), 0.55f));
      }
      const w8i pale = w8_times(much, w8_by(line, 0.7f));
      much -= pale;
      ADD(pale, air->pale);
    }
    // Light through it, where nothing is in the way.
    const int16_t *restrict above = on->sun[0] + i / 4, *restrict below = on->sun[1] + i / 4;
#define SUN(k) (above[k] + ((below[k] - above[k]) * on->between >> 15))
    const int sun0 = SUN(0), sun1 = SUN(1), sun2 = SUN(2);
#undef SUN
    if (sun0 > 15606 || sun1 > 15606 || sun2 > 15606) {
      const w8i through = w8_times(much, w8_by(w8_ease(w8_part(w8_ramps(sun0, sun1, sun2), 15606, 6502)), 0.42f));
      much -= through;
      ADD(through, air->through);
    }
    // One half of it is turned to the light more than the other; between the
    // ribs it swells.
    const w8i upper = py > w8(0);
    const w8i lit = w8_pick(upper, w8(leaf->lit[0]), w8(leaf->lit[1])) + (kind == PALM ? w8_times(at.rib, W8(P14(0.12f))) : -w8_times(at.rib, W8(P14(0.12f))));
    const w8i swell = kind == PALM ? w8_ease(w8_part(at.rib, 3277, 13107)) : 32767 - w8_ease(w8_part(at.rib, 0, 13107));
    const w8i shine = w8_times(much, w8_times(swell, w8_pick(upper, w8(leaf->shine[0]), w8(leaf->shine[1]))));
    ADD(shine, air->sun);
    ADD(w8_times(much - shine, lit), leaf->green);
#undef ADD
    w8_keep(col[0] + 8 * b, red), w8_keep(col[1] + 8 * b, green), w8_keep(col[2] + 8 * b, blue);
  }
}

// Its shade on what is behind it. It is soft, and for a leaf whose cuts are far
// enough apart it is worked out at every other point, and between those lies
// halfway.
INLINE void shade_on(const int kind, const int apart, const struct shapes *restrict shapes, const struct on_row *restrict on, float x, float y, float step, int16_t *restrict left, uint8_t *restrict met) {
  const struct leaf *restrict leaf = on->leaf;
  const struct way way = over(leaf, x + step * 8 * on->shade_from, y, step * apart, leaf->off[0], leaf->off[1]);
  const w8i dark = w8(leaf->shade);
  const int moved = (int)(leaf->off[0] * 16384.0f);
#define SHADE(i) ({ \
    const w8i px_ = X_AT(way, i), py_ = Y_AT(way, px_, i); \
    w8_times(w8_ease(w8_part(w8_less(W8(655), leaf_at(kind, 1, shapes, px_, py_).outside), 0, 1638)) & ON_IT(px_, moved), dark); })
#define LAY(b, much) ({ const w8i there_ = w8_load(left + 8 * (b)); w8_keep(left + 8 * (b), there_ - w8_times(there_, much)), met[b] = 1; })
  if (apart == 1) {
    for (int b = on->shade_from, i = 0; b < on->shade_to; b++, i += 8) {
      if (!w8_some(w8_load(left + 8 * b))) continue;
      const w8i much = SHADE(i);
      if (w8_some(much)) LAY(b, much);
    }
    return;
  }
  w8i next = w8(0);
  int have = -1;
  for (int b = on->shade_from, i = 0; b < on->shade_to; b += 2, i += 8) {
    // (The last block may have none beside it.)
    const int both = b + 1 < on->shade_to;
    if (!w8_some(w8_load(left + 8 * b) | (both ? w8_load(left + 8 * b + 8) : w8(0)))) continue;
    const w8i here = have == i ? next : SHADE(i);
    next = SHADE(i + 8), have = i + 8;
    if (!w8_some(here | next)) continue;
    const struct pairs much = w8_finer(here, next);
    LAY(b, much.a);
    if (both) LAY(b + 1, much.b);
  }
#undef SHADE
#undef LAY
}

#define EACH(name, kind) \
  static __attribute__((noinline)) void name##_on(const struct shapes *restrict shapes, const struct air *restrict air, const struct on_row *restrict on, float x, float y, float step, int16_t *restrict left, int16_t *const restrict col[3], uint8_t *restrict met) { leaf_on(kind, shapes, air, on, x, y, step, left, col, met); } \
  static __attribute__((noinline)) void name##_shade(const struct shapes *restrict shapes, const struct on_row *restrict on, float x, float y, float step, int16_t *restrict left, uint8_t *restrict met) { shade_on(kind, 1, shapes, on, x, y, step, left, met); }
#define SOFT(name, kind) \
  static __attribute__((noinline)) void name##_soft(const struct shapes *restrict shapes, const struct on_row *restrict on, float x, float y, float step, int16_t *restrict left, uint8_t *restrict met) { shade_on(kind, 2, shapes, on, x, y, step, left, met); }
EACH(monstera, MONSTERA)
EACH(palm, PALM)
EACH(banana, BANANA)
SOFT(monstera, MONSTERA)
SOFT(banana, BANANA)
#undef EACH
#undef SOFT

// The house in one row: how far on it is from one bar to the next, and how
// far from the middle, in parts of 400, both at the first point and on from
// there; how far on from one arch to the next in the middle; how much green
// there is far behind it; and its colors: in the shade, and how much more in
// the light, its iron, and that green.
struct house { struct even bar, aside; int32_t arch, much; int16_t dim[3], more[3], iron[3], green[3]; };

// `n` points of it, whole eights: `day` is how bright it is at every eighth
// point, `glass` how clear each point's pane is, and `far` the noise that green
// is made of, at every fourth. It leaves eight of red, of green, and of blue
// by turns.
void sonora_conservatory_house(const struct house *restrict house, const int16_t *restrict day, const int16_t *restrict glass, const int16_t *restrict far, int n, int16_t *restrict out) {
  const w8i bar_by = w8_even_by(house->bar), aside_by = w8_even_by(house->aside);
  for (int i = 0; i < n; i += 8, day++, far += 2, out += 24) {
    const w8i bright = w8_ramp(day[0], day[1]), clear = bright + w8_times(32767 - bright, w8_load(glass + i));
    w8i of[3];
    for (int c = 0; c < 3; c++) of[c] = w8(house->dim[c]) + w8_times_by(clear, house->more[c]);
    const w8i aside = w8_even(house->aside, aside_by, i);
    const w8i bar = w8_size(w8_even(house->bar, bar_by, i)), arch = w8_size(w8(house->arch) + 2 * w8_by(w8_squared(aside), 0.8461538f));
    if (w8_some((bar < W8(2185)) | (arch < W8(2143)))) {
      const w8i line = w8_by(32767 - w8_ease(w8_least(w8_part(bar, 993, 1192), w8_part(arch, 1260, 882))), 0.55f);
      for (int c = 0; c < 3; c++) of[c] += w8_times(w8(house->iron[c]) - of[c], line);
    }
    if (house->much && (far[0] > 13655 || far[1] > 13655 || far[2] > 13655)) {
      const w8i much = w8_times_by(w8_ease(w8_part(w8_ramps(far[0], far[1], far[2]), 13655, 6502)), (int16_t)house->much);
      for (int c = 0; c < 3; c++) of[c] += w8_times(w8(house->green[c]) - of[c], much);
    }
    for (int c = 0; c < 3; c++) w8_keep(out + 8 * c, of[c]);
  }
}

// `n` points, whole eights. `house` has their light where nothing is in front
// of it, and `plain`, if there is one, the same as it is shown; `room` is for
// five numbers of each and a byte for every eight.
void sonora_conservatory(const uint8_t *restrict shown, const struct bound *restrict bound, const struct shapes *restrict shapes, const struct air *restrict air, const struct on_row *restrict leaves, int many, const struct mote *restrict motes, int many_motes, const int16_t *restrict house, const uint8_t *restrict plain, float x, float y, float step, int n, int16_t *restrict room, uint8_t *restrict rgba) {
  int16_t *restrict left = room, *restrict light = room + n;
  int16_t *const col[3] = {room + 2 * n, room + 3 * n, room + 4 * n};
  // Which blocks a leaf or its shade has come into.
  uint8_t *restrict met = (uint8_t *)(room + 5 * n);
  for (int i = 0; i < n; i += 8) w8_keep(left + i, W8(32767));
  memset(col[0], 0, 6 * (size_t)n + (size_t)n / 8);
  if (many_motes) memset(light, 0, 2 * (size_t)n);
  // From the nearest leaf to the farthest.
  for (int k = 0; k < many; k++) {
    const struct on_row *restrict on = leaves + k;
    switch (on->leaf->kind) {
      case MONSTERA: monstera_on(shapes, air, on, x, y, step, left, col, met), monstera_soft(shapes, on, x, y, step, left, met); break;
      case PALM: palm_on(shapes, air, on, x, y, step, left, col, met), palm_shade(shapes, on, x, y, step, left, met); break;
      default:
        banana_on(shapes, air, on, x, y, step, left, col, met);
        if (on->leaf->long_ > 200) banana_soft(shapes, on, x, y, step, left, met); else banana_shade(shapes, on, x, y, step, left, met);
    }
  }
  // (And which have motes in them.)
  for (int k = 0; k < many_motes; k++) light[motes[k].at] += motes[k].much, met[motes[k].at / 8] |= 2;
  for (int i = 0; i < n; i += 8) {
    const int from = air->shafts[i / 8], to = air->shafts[i / 8 + 1], lit = from > 14955 || to > 14955;
    if (plain && !lit && !(met[i / 8] & 1)) {
      memcpy(rgba + 4 * i, plain + 4 * i, 32);
      continue;
    }
    w8i of[3];
    __builtin_prefetch(house + 3 * i + 96);
    for (int c = 0; c < 3; c++) of[c] = w8_load(house + 3 * i + 8 * c);
    if (met[i / 8] & 1) {
      const w8i there = w8_load(left + i);
      for (int c = 0; c < 3; c++) of[c] = w8_load(col[c] + i) + w8_times(of[c], there);
    }
    // Shafts of the sun.
    w8i spark = w8(0);
    if (lit) {
      const w8i shaft = w8_times_by(w8_ease(w8_part(w8_ramp(from, to), 14955, 7803)), (int16_t)air->down), much = w8_by(shaft, 0.3f);
      for (int c = 0; c < 3; c++) of[c] += w8_times(w8(air->sun[c]) - of[c], much);
      if (met[i / 8] & 2) spark = w8_times(w8_load(light + i), shaft);
    }
    if (air->hush) {
      const w8i much = w8_load(air->hush + i);
      for (int c = 0; c < 3; c++) of[c] += w8_times(w8(air->ground[c]) - of[c], much);
    }
    w8_put(shown, bound, of, (const w8i[3]){spark, spark, spark}, rgba + 4 * i);
  }
}
