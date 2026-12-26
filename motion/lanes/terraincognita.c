// SPDX-License-Identifier: AGPL-3.0-only

// The rows of terraincognita's globe (../src/pictures/terraincognita.rs says
// how they are laid out).
//
// A place on it is two whole numbers: how far east, of which 65536 go round,
// and how far north, of which 32768 make a quarter of a round. Light is in
// 16384ths, and what there is of anything in 32768ths.

#include "eights.h"

// The strips of the map, each 100 degrees from north to south: which row of it
// is the first; how far down the equator is, in 128ths of a row, and how much
// less a step north is, in whole ones and parts of one; and the farthest north
// and south there is of it.
enum { NAMES, COAST, HILLS, WOODS };
struct strip { int16_t top, equator, whole, part, north, south; };
// The map at one size: its rows have one more point than comes round, and
// there is one more of them above and below.
struct sheet { const uint8_t *px; int32_t stride; };
#define SIZES 6

// What there may be about a place.
enum { NAMED = 1, COASTAL = 2, SEA = 4, LAND = 8, SANDS = 16, RIVERS = 32, THINGS = 64 };

struct globe {
  // How far it is turned, and the cosine and sine of how far it is tipped.
  float turned, tip_x, tip_y;
  struct strip strips[4];
  struct sheet sheets[SIZES];
  const uint32_t *corners;
  // What there may be about each of 256 by 256 places, and which part of the
  // world it is in (255 where it is more than one).
  const uint8_t *tiles, *parts;
  // By how much land the map has at a place: how much of the color there is
  // by the coast is left, the lines along the shore, how much of it is land,
  // and the line of the coast. By how much of a name there is: how much of
  // what it is over is kept, and its ink.
  const int16_t *coast, *letters;
  // Short waves: three times the sine, and how much ink there is of one.
  const int16_t *sway, *waves;
  // The rows of hills and woods: how many of them go round, where the first
  // is, and how far apart the grains of sand are. What is in each place of
  // each row, and how a hill and a tree are drawn. Where the grains are, and
  // how much there is of one.
  const int16_t *rows, *things, *drawn, *grains, *grain;
  // Paper, sea, and ink; the sea by a coast; a river; a tree; the tropics; the
  // letters; a flag and a serpent; how much the varnish takes; and the parts
  // of the world.
  int16_t paper[3], sea[3], ink[3], near[3], river[3], tree[3], tropic[3], letter[3], flag[3], serpent[3], tea[3];
  int16_t washes[6][3];
};
#define ACROSS 292

#define STEP static __attribute__((noinline)) void

// How the globe lies: how far east and north each point of a row is; how far
// apart two meridians are there; how much light falls on it, and how much is
// thrown back; and how much of a name shows, which is less at the edge.
enum { EAST, NORTH, APART, LIT, GLARE, SHOWS, LIES };
// What is painted so softly that it is not worked out at every point.
enum { WATER = LIES, EARTH, VARNISH, SOFT };

// A number times another that need not be less than one.
struct by { w8i whole, part; };
INLINE struct by by(float x) { const float whole = s_floor(x + 0.5f); return (struct by){w8((int)whole), w8((int)((x - whole) * 32768.0f))}; }
INLINE w8i w8_by_any(w8i v, struct by by) { return v * by.whole + w8_times(v, by.part); }

STEP lie_at(const struct globe *restrict g, float x, float y, float step, int n, int16_t *const restrict to[LIES]) {
  const w4f first = w4(x) + (w4f){0.0f, 1.0f, 2.0f, 3.0f} * step;
  for (int i = 0; i < n; i += 4) {
    const w4f ux = first + (float)i * step;
    const w4f z = w4_sqrt(w4_max(1.0f - y * y - ux * ux, w4(0.0f)));
    const w4f wx = ux * 0.98f - y * 0.199f, wy = ux * -0.199f - y * 0.98f;
    const w4f up = wy * g->tip_x + z * g->tip_y, out = w4_sqrt(w4_max(1.0f - up * up, w4(0.0f)));
    w4_keep_round((uint16_t *)to[EAST] + i, (w4_atan2(wx, z * g->tip_x - wy * g->tip_y) * (1.0f / TAU) + g->turned) * 65536.0f);
    w4_keep_part(to[NORTH] + i, w4_atan2(up, out) * (4.0f / TAU));
    w4_keep_part(to[APART] + i, out * w4_max(z, w4(0.15f)));
    const w4f light = (ux * -0.45f + y * -0.55f + z * 0.7f) * (1.0f / 0.99749687f);
    const w4f p = w4_max(light, w4(0.0f)), p2 = p * p, p4 = p2 * p2, p8 = p4 * p4;
    const w4f glare = p8 * p8 * p8 * p2 * 0.42f, rim = 1.0f - 0.32f * w4_smoothstep(w4(0.24f), w4(0.0f), z);
    w4_keep_part(to[LIT] + i, (0.8f + 0.26f * w4_smoothstep(w4(-0.1f), w4(0.9f), light)) * (1.0f - glare) * rim * 0.5f);
    w4_keep_part(to[GLARE] + i, glare * rim * 0.5f);
    w4_keep_part(to[SHOWS] + i, w4_smoothstep(w4(0.12f), w4(0.34f), z));
  }
}

// `fbm3` at places on the globe, `per` cells of its grid to a radian.
STEP soft_at(const uint32_t *restrict corners, const int16_t *restrict east, const int16_t *restrict north, float per, float on, int n, int16_t *restrict to) {
  const struct easing ease = w8_easing();
  // (Each size is twice as fine as the last and turned, as `fbm3` has it.)
  float ax = 1.0f, ay = 0.0f, cx = on, cy = on;
  const float e = per * (TAU / 65536.0f) * 256.0f, s = e / 2.0f;
  static const float much[3] = {0.5f / 0.875f, 0.25f / 0.875f, 0.125f / 0.875f};
  for (int k = 0; k < 3; k++) {
    const struct by xe = by(ax * e), xn = by(-ay * s), ye = by(ay * e), yn = by(ax * s);
    const w8i x0 = w8((int)(cx * 256.0f)), y0 = w8((int)(cy * 256.0f));
    for (int i = 0; i < n; i += 8) {
      const w8i a = w8_load(east + i), b = w8_load(north + i);
      const w8i v = w8_times_by(w8_noise(corners, ease, (w8u)(w8_by_any(a, xe) + w8_by_any(b, xn) + x0), (w8u)(w8_by_any(a, ye) + w8_by_any(b, yn) + y0)), P15(much[k]));
      w8_keep(to + i, k ? w8_load(to + i) + v : v);
    }
    const float was = ax, went = cx;
    ax = 1.6f * ax - 1.2f * ay, ay = 1.2f * was + 1.6f * ay;
    cx = 1.6f * cx - 1.2f * cy + 11.3f, cy = 1.2f * went + 1.6f * cy + 11.3f;
  }
}

// All of that at every fourth point of a row, `n` of them, one number after
// another of each.
void sonora_globe_lies(const struct globe *restrict g, float x, float y, float step, int n, int16_t *restrict lies) {
  int16_t *to[LIES];
  for (int k = 0; k < LIES; k++) to[k] = lies + k * n;
  lie_at(g, x, y, 4.0f * step, n, to);
  soft_at(g->corners, to[EAST], to[NORTH], 7.0f, 0.0f, n, lies + WATER * n);
  if (g->tiles) soft_at(g->corners, to[EAST], to[NORTH], 11.0f, 4.0f, n, lies + EARTH * n);
  soft_at(g->corners, to[EAST], to[NORTH], 4.0f, 9.0f, n, lies + VARNISH * n);
}

// --- the map ----------------------------------------------------------------------

// What a strip of the map has at eight places, at one of its sizes.
INLINE w8i map_at(const struct globe *restrict g, int strip, int size, w8i east, w8i north) {
  const struct strip *s = g->strips + strip;
  const struct sheet *sheet = g->sheets + size;
  const w8i at = w8_least(w8_greatest(north, w8(s->south)), w8(s->north));
  const w8u down = (w8u)(w8(s->equator) - at * w8(s->whole) - w8_times_by(at, s->part) + w8(64 << size));
  const w8u over = (w8u)((east ^ W8(-32768)) - w8(16 << size));
  const char *p[8];
  w8_places(sheet->px, w8_and_wide(w8_product((down >> (7 + size)) + (uint16_t)(s->top >> size), (w8u)w8(sheet->stride)), over >> (5 + size)), p);
  return w8_among_bytes(p, sheet->stride, w8_low((over << (11 - size)) >> 8), (w8i)((down << (9 - size)) >> 1));
}

// Which size of the map to read, and how much of the next smaller one, by how
// far apart every fourth point is on the globe: a size on which one point is
// no more than one of the map's from the next.
struct soft { int size, on; };
INLINE struct soft how_soft(int east, int north, int whole, int part) {
  const float x = s_abs((float)east) * (1.0f / 128.0f), y = s_abs((float)north) * ((whole + part / 32768.0f) / 512.0f);
  const float far = s_max(x, y);
  if (!(far > 1.0f)) return (struct soft){0, 0};
  const float lod = s_min(s_log2(far), SIZES - 1.01f);
  const int size = (int)lod;
  return (struct soft){size, (int)((lod - size) * 32767.0f)};
}
#define MAP(strip) ({ \
  const struct soft soft_ = how_soft(east_by, north_by, g->strips[strip].whole, g->strips[strip].part); \
  w8i of_ = map_at(g, strip, soft_.size, east, north); \
  if (soft_.on > 600) of_ = w8_mix(of_, map_at(g, strip, soft_.size + 1, east, north), w8(soft_.on)); \
  of_; })

// What a table of bytes has for `n` places on the globe.
STEP tiles_at(const uint8_t *restrict table, const int16_t *restrict east, const int16_t *restrict north, int n, uint8_t *restrict to) {
  for (int i = 0; i < n; i += 8) {
    const w8u x = (w8u)(w8_load(east + i) ^ W8(-32768)), y = (w8u)(w8_load(north + i) ^ W8(-32768));
    uint32_t at[4];
    w8_apart((w8i)((y & 0xff00) | x >> 8), at);
    for (int k = 0; k < 4; k++) to[i + 2 * k] = table[at[k] & 0xffff], to[i + 2 * k + 1] = table[at[k] >> 16];
  }
}

// Which part of the world a place is in, by degrees east and north.
int sonora_globe_part(float e, float n) {
  if (e < -30.0f) return n < 7.6f || (n < 12.7f && e > -77.4f) ? 0 : 1;
  if (e > -20.0f && e < 52.0f && n < 37.5f && (!(n > 12.6f) || e < 32.5f + 0.615f * s_max(30.0f - n, 0.0f)) && (n < 35.7f || (e > 0.4f && e < 11.4f)) && !(n > 33.4f && e > 11.5f)) return 2;
  if (n > 34.6f && (n < 41.2f ? e < 26.4f : n < 43.2f ? e < 29.0f : n < 47.0f ? e < 48.0f : e < 60.0f)) return 3;
  return (n < 0.0f && e > 130.0f) || n < -10.5f ? 4 : 5;
}

// --- a row ------------------------------------------------------------------------

// How two fields of noise differ, whose crossings are the cracks in the
// varnish.
STEP cracks_at(const uint32_t *restrict corners, const int16_t *restrict east, const int16_t *restrict north, int n, int16_t *restrict to) {
  const struct easing ease = w8_easing();
  for (int i = 0; i < n; i += 8) {
    const w8i a = w8_load(east + i), b = w8_load(north + i);
#define CELLS(per) (per * TAU / 256.0f)
    const w8i first = w8_noise(corners, ease, (w8u)(a + w8_by(a, CELLS(55.0f) - 1.0f)), (w8u)w8_by(b, CELLS(55.0f) / 2.0f));
    const w8i second = w8_noise(corners, ease, (w8u)(2 * a + w8_by(a, CELLS(71.0f) - 2.0f) + 768), (w8u)(w8_by(b, CELLS(71.0f) / 2.0f) + 768));
    w8_keep(to + i, first - second);
  }
}

// The first four of eight numbers, or the last, with more room.
#ifdef __ARM_NEON
#define w4_wide(v, last) ((w4i)vmovl_s16((last) ? vget_high_s16(Q16(v)) : vget_low_s16(Q16(v))))
#else
#define w4_wide(v, last) ((w4i){(v)[4 * (last)], (v)[4 * (last) + 1], (v)[4 * (last) + 2], (v)[4 * (last) + 3]})
#endif

// Eight numbers, of which every fourth is known.
INLINE w8i w8_spread(const int16_t *at) {
#ifdef __ARM_NEON
  const int16x4_t m = vld1_dup_s16(at + 1);
  const w8i a = (w8i)vcombine_s16(vld1_dup_s16(at), m), b = (w8i)vcombine_s16(m, vld1_dup_s16(at + 2));
#else
  const w8i a = {at[0], at[0], at[0], at[0], at[1], at[1], at[1], at[1]}, b = {at[1], at[1], at[1], at[1], at[2], at[2], at[2], at[2]};
#endif
  return a + w8_times(b - a, (w8i){0, 8192, 16384, 24576, 0, 8192, 16384, 24576});
}
// The same if every other one is.
INLINE w8i w8_doubled(const int16_t *at) {
  const w8i a = w8_load(at);
  return w8_by_turns(a, a + ((w8_load(at + 1) - a) >> 1)).a;
}

INLINE w8i w8_size(w8i v) { return w8_greatest(v, w8_less(w8(0), v)); }
// Color laid over color, so much of it.
#define LAY(col, of, much) ({ const w8i much_ = (much); for (int c_ = 0; c_ < 3; c_++) col[c_] += w8_times(w8((of)[c_]) - col[c_], much_); })

struct globe_row {
  // The rows above and below at every fourth point, `every` of them, and how
  // far this one is between.
  const int16_t *above, *below;
  int32_t every, between;
  // Which eights of the row the globe is in, and up to which it is so near its
  // edge that all is worked out at each point.
  int32_t from, edge, to;
  // Where the first point is and how far apart they are, of the globe's size.
  float x, y, step;
  // What is laid over it all toward the words, if anything is.
  const int16_t *words;
  // What there is out at sea that the row crosses.
  const struct beast *beasts;
  int32_t beasts_many;
};

// A ship or a serpent. Its own size is a little less than a degree.
struct beast {
  // Where it is, how much of its size a step east and a step north are, and
  // how far it may go from there: west, east, south, and north.
  float east, north, by_east, by_north, west_to, east_to, south_to, north_to;
  // How far it has gone down on the waves, and how it leans.
  float down, lean_x, lean_y;
  // How far the flag has blown; or how far down each hoop is.
  float blown[3];
  int32_t serpent, from, to;
};

// Eight parts of one, from two rows of four fractions.
INLINE w8i w8_parts(w4f a, w4f b) {
  int16_t to[8] __attribute__((aligned(16)));
  w4_keep_part(to, a), w4_keep_part(to + 4, b);
  return w8_load(to);
}
INLINE w4f w4_far(w4f x, w4f y) { return w4_sqrt(x * x + y * y); }
// How far four places are from a line from a to b.
INLINE w4f from_line(w4f x, w4f y, float ax, float ay, float bx, float by) {
  const float dx = bx - ax, dy = by - ay;
  const w4f qx = x - ax, qy = y - ay, k = w4_min(w4_max((qx * dx + qy * dy) * (1.0f / (dx * dx + dy * dy)), w4(0.0f)), w4(1.0f));
  return w4_far(qx - k * dx, qy - k * dy);
}
#define INSIDE(d) w4_smoothstep(w4(0.05f), w4(-0.05f), d)

struct beast_ink { w4f body, sail, line, flag; };
INLINE struct beast_ink beast_at(const struct beast *restrict b, w4f east, w4f north) {
  const w4i here = (east >= b->west_to) & (east < b->east_to) & (north >= b->south_to) & (north < b->north_to);
  w4f x = east * b->by_east, y = north * b->by_north + b->down;
  struct beast_ink ink;
  if (b->serpent) {
    // Three hoops of it out of the water, its neck and head, and its eye.
    w4f back = w4(99.0f);
    for (int k = 0; k < 3; k++) {
      const w4f dx = x + (1.5f - 1.25f * k), dy = y - b->blown[k];
      back = w4_min(back, w4_abs(w4_far(dx, dy) - (0.62f - 0.1f * k)) - (0.19f - 0.03f * k));
    }
    back = w4_min(back, from_line(x, y, -2.4f, 0.1f, -2.75f, -1.2f) - 0.2f);
    back = w4_min(back, from_line(x, y, -2.75f, -1.2f, -3.4f, -1.05f) - 0.17f);
    back = w4_max(back, y);
    ink.body = INSIDE(back);
    ink.sail = w4_smoothstep(w4(0.1f), w4(0.02f), w4_abs(back));
    ink.line = w4_smoothstep(w4(0.08f), w4(0.02f), w4_far(x + 2.95f, y + 1.22f));
    ink.flag = 0.6f * w4_smoothstep(w4(0.08f), w4(0.02f), w4_abs(y - 0.12f - 0.06f * w4_sin(x * 6.0f))) * w4_one(w4_abs(x + 0.9f) <= 2.4f);
  } else {
    const w4f tx = b->lean_x * x - b->lean_y * y;
    y = b->lean_y * x + b->lean_x * y, x = tx;
    const w4f hull = w4_max(w4_max(-y, y - 0.62f), w4_abs(x + 0.06f * y) - 1.5f + 0.75f * y);
    const w4f mast = w4_min(w4_max(w4_abs(x + 0.55f) - 0.05f, w4_abs(y + 1.05f) - 1.1f), w4_max(w4_abs(x - 0.5f) - 0.05f, w4_abs(y + 1.2f) - 1.25f));
    const w4f sail = w4_min(w4_max(w4_abs(x + 0.45f - 0.16f * w4_cos(y * 1.6f + 1.5f)) - 0.46f, w4_abs(y + 1.15f) - 0.62f), w4_max(w4_abs(x - 0.62f - 0.18f * w4_cos(y * 1.4f + 1.8f)) - 0.52f, w4_abs(y + 1.35f) - 0.78f));
    ink.body = INSIDE(w4_min(hull, mast));
    ink.sail = INSIDE(sail);
    ink.line = w4_smoothstep(w4(0.1f), w4(0.02f), w4_abs(sail));
    ink.flag = INSIDE(w4_max(w4_abs(y + 2.32f - 0.1f * w4_sin(x * 5.0f - b->blown[0])) - 0.16f, w4_abs(x - 0.95f) - 0.42f));
  }
  const w4f all = w4_one(here);
  return (struct beast_ink){ink.body * all, ink.sail * all, ink.line * all, ink.flag * all};
}


// The hills, woods, and sands of eight places.
INLINE void things_at(const struct globe *restrict g, int what, w8i east, w8i north, w8i dry, w8i keep, w8i earth[3]) {
  const w8i up = w8_by(north, 60.0f * TAU / 4.0f / 128.0f), row = (up >> 8) + 96;
  const struct fours of = w8_four_from(g->rows, row);
  if (what & THINGS) {
    const w8l at = w8_product((w8u)(east ^ W8(-32768)), (w8u)of.a);
    const w8i thing = w8_from(g->things, row * W8(ACROSS) + (w8i)((w8u)((w8i)w8_bits_of(at, 16) + of.b) >> 7));
    const w8i any = thing != 0;
    if (w8_some(any)) {
      const w8i tree = thing < 0, x = (((w8i)w8_bits_of(at, 14) + 4 * of.b) & 511) - 256, y = 214 - 2 * (up & 255);
      const w8i qx = w8_pick(tree, (x - (thing >> 7 & 127) + 41) >> 2, w8_times(2 * x, thing)), qy = w8_pick(tree, (y - (thing & 127) + 41) >> 2, w8_times(2 * y, thing));
#define IN(v) w8_least(w8_greatest((v) + 64, w8(0)), W8(127))
      const w8i ink = w8_from(g->drawn, (IN(qy) << 7) + IN(qx) + (tree & 16384)) & any;
#undef IN
      const w8i first = w8_times((ink & 255) << 7, keep), dark = w8_times((w8i)((w8u)ink >> 8) << 7, keep);
      for (int c = 0; c < 3; c++) earth[c] += w8_times(w8_pick(tree, w8(g->tree[c]), w8(g->paper[c])) - earth[c], first);
      LAY(earth, g->ink, dark);
    }
  }
  if (w8_some(dry)) {
    const w8i x = 2 * (east + w8_times(east, of.c)), y = 2 * north + w8_by(north, 176.0f * TAU / 4.0f / 128.0f - 2.0f);
    const w8i grain = w8_from(g->grains, (w8i)(((w8u)y & 0xff00) | (w8u)x >> 8));
    const w8i dx = ((x & 255) - (grain & 255)) << 7, dy = ((y & 255) - (w8i)((w8u)grain >> 8)) << 7;
    const w8i ink = w8_from(g->grain, w8_least(w8_more(w8_times(dx, dx), w8_times(dy, dy)), W8(1023))) & dry & (grain != 0);
    LAY(earth, g->ink, w8_times(ink, keep));
  }
}

void sonora_globe(const uint8_t *restrict shown, const struct bound *restrict bound, const struct globe *restrict g, const struct globe_row *restrict r, uint8_t *restrict rgba) {
  const int every = r->every, from = 8 * r->from, near = 8 * (r->edge - r->from), many = 8 * (r->to - r->from);
  int16_t each[SOFT][every] __attribute__((aligned(16))), edge[SOFT][near + 8] __attribute__((aligned(16)));
  int16_t cracks[2 * every + 8] __attribute__((aligned(16))), edge_cracks[near + 8] __attribute__((aligned(16)));
  uint8_t about[2 * every], edge_about[near + 8];
  // At every fourth point, between the rows where it is known.
  const w8i between = w8(r->between), whole = w8(32767);
  for (int k = 0; k < SOFT; k++) {
    if (k == EARTH && !g->tiles) continue;
    const int16_t *above = r->above + k * every, *below = r->below + k * every;
    for (int i = 0; i < every; i += 8) { const w8i a = w8_load(above + i); w8_keep(each[k] + i, a + w8_times(w8_load(below + i) - a, between)); }
  }
  if (g->tiles) tiles_at(g->tiles, each[EAST], each[NORTH], every, about);
  // At every point by the edge.
  if (near) {
    int16_t *const at[LIES] = {edge[EAST], edge[NORTH], edge[APART], edge[LIT], edge[GLARE], edge[SHOWS]};
    lie_at(g, r->x + (float)from * r->step, r->y, r->step, near, at);
    soft_at(g->corners, edge[EAST], edge[NORTH], 7.0f, 0.0f, near, edge[WATER]);
    if (g->tiles) soft_at(g->corners, edge[EAST], edge[NORTH], 11.0f, 4.0f, near, edge[EARTH]);
    soft_at(g->corners, edge[EAST], edge[NORTH], 4.0f, 9.0f, near, edge[VARNISH]);
    cracks_at(g->corners, edge[EAST], edge[NORTH], near, edge_cracks);
    if (g->tiles) tiles_at(g->tiles, edge[EAST], edge[NORTH], near, edge_about);
  }
  // The cracks at every other point.
  {
    int16_t two[2][2 * every] __attribute__((aligned(16)));
    const int first = (2 * r->edge) & ~7, last = 2 * r->to + 1;
    for (int k = 0; k < 2; k++) for (int s = first; s < last; s += 8) {
      const w8i a = w8_load(each[k] + s);
      const struct pairs both = w8_by_turns(a, a + ((w8_load(each[k] + s + 1) - a) >> 1));
      w8_keep(two[k] + 2 * s, both.a), w8_keep(two[k] + 2 * s + 8, both.b);
    }
    cracks_at(g->corners, two[0] + 2 * first, two[1] + 2 * first, (2 * (last - first) + 7) & ~7, cracks + 2 * first);
  }
  const struct easing ease = w8_easing();
  for (int i = from; i < from + many; i += 8, rgba += 32) {
    const int by_edge = i < from + near, s = i / 4, e = i - from;
#define HERE(k) (by_edge ? w8_load(edge[k] + e) : w8_spread(each[k] + s))
    const w8i east = HERE(EAST), north = HERE(NORTH);
    int what = SEA, east_by = 0, north_by = 0;
    if (g->tiles) {
      if (by_edge) {
        what = 0;
        for (int k = 0; k < 8; k++) what |= edge_about[e + k];
        east_by = 4 * (int16_t)(edge[EAST][e + 5] - edge[EAST][e + 4]), north_by = 4 * (edge[NORTH][e + 5] - edge[NORTH][e + 4]);
      } else {
        what = about[s] | about[s + 1] | about[s + 2];
        east_by = (int16_t)(each[EAST][s + 2] - each[EAST][s]) / 2, north_by = (each[NORTH][s + 2] - each[NORTH][s]) / 2;
      }
    }
    // Where there is a name, what is under it is kept from showing.
    w8i keep = whole, letters = w8(0);
    if (what & NAMED) {
      const struct pairs two = w8_two_from(g->letters, MAP(NAMES) >> 5);
      keep = two.a, letters = by_edge ? w8_times(two.b, w8_load(edge[SHOWS] + e)) : two.b;
    }
    // How far from a coast it is.
    struct fours coast = {W8(P15(0.034135f)), w8(0), what & SEA ? w8(0) : whole, w8(0)};
    if (what & COASTAL) coast = w8_four_from(g->coast, MAP(COAST) >> 4);
    w8i col[3];
    if (what & SEA) {
      // Thin blue on old paper, ruled with short waves, and with lines along
      // the coasts.
      const w8i pale = w8_by(HERE(WATER), 0.34f * 32768.0f / ALL_NOISE) + W8(P15(0.34f)), by_coast = w8_by(coast.a, 0.42f);
      for (int c = 0; c < 3; c++) col[c] = w8(g->sea[c]) + w8_times_by(pale, (int16_t)(g->paper[c] - g->sea[c]));
      LAY(col, g->near, by_coast);
      w8i ink = coast.b;
      const w8i turn = north * W8(260) + w8_from(g->sway, (w8i)((w8u)(east * W8(60)) >> 6));
      if (w8_some(w8_size(turn - W8(16384)) < W8(5630))) {
        const w8i there = w8_noise(g->corners, ease, (w8u)w8_by(east, 38.0f * TAU / 256.0f), (w8u)(north + w8_by(north, 90.0f * TAU / 512.0f - 1.0f)));
        const w8i wave = w8_from(g->waves, (w8i)((w8u)turn >> 6)) & (there >= W8((int16_t)(ALL_NOISE / 2.0f)));
        ink = ink + wave - w8_times(ink, wave);
      }
      LAY(col, g->ink, w8_times(ink, keep));
    }
    if (what & LAND) {
      // Washed in, more strongly along its edges.
      w8i earth[3];
      const w8i much = 2 * w8_times(w8_by(coast.a, 0.46f) + W8(P15(0.4f)), w8_by(HERE(EARTH), 0.17f * 32768.0f / ALL_NOISE) + W8(P15(0.41f)));
      const int part = g->parts[(((uint16_t)north[4] ^ 0x8000) & 0xff00) | ((uint16_t)east[4] ^ 0x8000) >> 8];
      if (part < 6 && !by_edge) {
        for (int c = 0; c < 3; c++) earth[c] = w8(g->paper[c]) + w8_times_by(much, (int16_t)(g->washes[part][c] - g->paper[c]));
      } else {
        int16_t wash[3][8] __attribute__((aligned(16)));
        for (int k = 0; k < 8; k++) { const int of = sonora_globe_part((float)east[k] * (180.0f / 32768.0f), (float)north[k] * (90.0f / 32768.0f)); for (int c = 0; c < 3; c++) wash[c][k] = g->washes[of][c]; }
        for (int c = 0; c < 3; c++) earth[c] = w8(g->paper[c]) + w8_times(w8_load(wash[c]) - w8(g->paper[c]), much);
      }
      const w8i dry = what & SANDS ? MAP(HILLS) < W8((int16_t)(0.26f * ALL_NOISE)) : w8(0);
      if (what & (THINGS | SANDS)) things_at(g, what, east, north, dry, keep, earth);
      if (what & RIVERS) {
        const w8i river = w8_ease(w8_part(MAP(WOODS), (1.0f - 2.3f / 22.8f) * ALL_NOISE, ALL_NOISE / 22.8f));
        LAY(earth, g->river, w8_times(w8_by(river, 0.9f), keep));
      }
      for (int c = 0; c < 3; c++) col[c] = what & SEA ? w8_mix(col[c], earth[c], coast.c) : earth[c];
    }
    if (what & COASTAL) LAY(col, g->ink, coast.d);
    for (int k = 0; k < r->beasts_many; k++) {
      const struct beast *b = r->beasts + k;
      if (i < b->from || i >= b->to) continue;
      const w8i de = east - w8((int)b->east), dn = north - w8((int)b->north);
      const struct beast_ink one = beast_at(b, w4_number(w4_wide(de, 0)), w4_number(w4_wide(dn, 0))), two = beast_at(b, w4_number(w4_wide(de, 1)), w4_number(w4_wide(dn, 1)));
      LAY(col, b->serpent ? g->serpent : g->ink, w8_parts(one.body, two.body));
      LAY(col, b->serpent ? g->ink : g->paper, w8_parts(one.sail, two.sail));
      LAY(col, g->ink, w8_parts(one.line, two.line));
      LAY(col, b->serpent ? g->ink : g->flag, w8_parts(one.flag, two.flag));
    }
    // Meridians and parallels; the tropics, in red; and the line itself, ruled
    // off in light and dark.
    const w8i away = w8_least(w8_times(w8_size(east * W8(24)), HERE(APART)), w8_size(north * W8(12)));
    if (w8_some(away < W8(345))) LAY(col, g->ink, w8_times(w8_by(w8_ease(w8_part(-away, -345, 241)), 0.28f), keep));
    const w8i far = w8_size(north), tropic = w8_size(far - W8(8532));
    if (w8_some(tropic < W8(29))) LAY(col, g->tropic, w8_times(w8_by(w8_ease(w8_part(-tropic, -29, 17)), 0.55f), keep) & ((east * W8(90) ^ W8(-32768)) >= W8((int16_t)(0.36f * 65536.0f - 32768.0f))));
    if (w8_some(far < W8(95))) {
      const w8i band = w8_times(w8_by(w8_ease(w8_part(-far, -95, 40)), 0.8f), keep), light = east * W8(72) < 0;
      for (int c = 0; c < 3; c++) col[c] += w8_times(w8_pick(light, w8(g->paper[c]), w8(g->ink[c])) - col[c], band);
    }
    if (what & NAMED) LAY(col, g->letter, letters);
    // Varnish, gone the color of tea, and cracked; and the light.
    const w8i apart = w8_size(by_edge ? w8_load(edge_cracks + e) : w8_doubled(cracks + i / 2));
    const w8i crack = w8_by(w8_ease(w8_part(-apart, -0.03f * ALL_NOISE, 0.03f * ALL_NOISE)), 0.06f);
    const w8i lit = w8_times(HERE(LIT), whole - crack), varnish = w8_by(HERE(VARNISH), 0.46f * 32768.0f / ALL_NOISE) + W8(P15(0.3f)), glare = HERE(GLARE);
    for (int c = 0; c < 3; c++) col[c] = 2 * w8_times(col[c], lit - w8_times(lit, w8_times_by(varnish, g->tea[c]))) + glare;
    if (r->words) LAY(col, g->paper, w8_load(r->words + i));
    const w8i none[3] = {w8(0), w8(0), w8(0)};
    w8_put(shown, bound, col, none, rgba);
  }
}
