// SPDX-License-Identifier: AGPL-3.0-only

// The threads of Fiber Optic (../src/pictures/fiberoptic.rs says how they are
// cut into pieces). Eight rows of the screen are painted at once, as three
// rows of light for each, one for each color, in 16384ths.
//
// Which rows a piece is in never changes, and neither does how far across it
// is while its fan is seen flat on: that is told in 32768ths of the fan's own
// size. A fan that has turned shows all of this narrower, and the breath of the
// room moves it a little.

#include "eights.h"

#define FANS 12
// How far the rows of light go on past the screen, on either side.
#define MARGIN 40
// Threads are painted a row at a time, but where they go almost straight
// across, and there a column at a time. From a quarter of a point down for each
// across on the one goes over into the other, and at an eighth it has. For each
// down that is from 4 points across to 8, here in 256ths.
#define STEEP 1024
#define LEVEL 2048

// Eight pieces of the first kind. Of the upper and of the lower end of each:
// how far across from the foot it is, how far down from there, in 16384ths of
// the fan's size, how many points it goes across there for each down, in
// 256ths, and how much light it leaks. Then how far the middle of it is off the
// straight line across, what part of the way down it a row is, its first row
// and how many there are, a byte each, and whose it is.
struct steep { w8i across[2], down[2], lean[2], much[2], bow, on, rows, whose; };
// Eight of the other kind, from left to right as they are seen flat on, or from
// right to left. The rows of both ends and how far the middle is off the
// straight line down are in 256ths of a row; and `lean` is the most points it
// goes across anywhere for one down.
struct level { w8i across[2], down[2], row[2], much[2], bow, lean, whose, none; };
// Those of eight rows and one fan begin at `from`, and `reach` is how far
// across the ones of each eight are, the least and the most.
struct cut { const void *of; const int16_t (*reach)[2]; const int32_t *from; };

// A fan as it is now: where the foot is, in 2 to the 19ths of a point from
// where a row of light begins; how many points wide it is seen; how much it is
// spread, bent, and pushed aside by the breath; which side of it is nearer; how
// flat it is seen; how much of its light there is, and how much less on the far
// side; and between how far across it can be seen at all.
struct fan { int32_t foot; int16_t wide, spread, bend, push, side, flat, shown, less, least, most; };
// The end of a thread: where it is, in 32nds of a point (across, from where a
// row of light begins), and the colors of its glow and of its spark.
struct end { int32_t across, down; int16_t glow[4], spark[4]; };

#define PHASES 32
#define NARROWS 8
#define WIDES 12
#define BROADS 14
#define GLOWS 96
// How much light a thread gives the points about it, by where it passes
// between two of them, and by how many it goes across for each down: four
// points, from one before it on; eight, from three before; or sixteen, from
// seven before (where it is told in eighths). That of the glow of an end, by how
// many quarters of a row it is away, and where it is between two points, in
// quarters, in how many eights of points that is; and that of its spark, across
// and down. Then, for threads that are painted a column at a time, how much
// light there is by how many 16ths of a row a point is off, how many rows that
// reaches, how far across a thread may go for four points and for eight, and
// how far the glow of an end reaches.
struct tables {
  int16_t narrow[NARROWS][PHASES][4], wide[WIDES][PHASES][8], broad[BROADS][8][16];
  int16_t glow[GLOWS][4][48], across[PHASES][8], down[4 * PHASES];
  uint8_t glows[GLOWS], off[32];
  float reach;
  int32_t narrows, wides, far;
};

// Eight numbers with room for more, and a part of each, told in 2 to the 31sts.
struct wides { w4i a, b; };
#ifdef __ARM_NEON
INLINE struct wides wides_of(w8i v, int16_t by) { return (struct wides){(w4i)vmull_n_s16(vget_low_s16(Q16(v)), by), (w4i)vmull_n_s16(vget_high_s16(Q16(v)), by)}; }
INLINE w8i wides_part(struct wides v) { return (w8i)vcombine_s16(vshrn_n_s32((int32x4_t)v.a, 15), vshrn_n_s32((int32x4_t)v.b, 15)); }
INLINE struct wides wides_and(struct wides v, w8i a, w8i b) { return (struct wides){(w4i)vmlal_s16((int32x4_t)v.a, vget_low_s16(Q16(a)), vget_low_s16(Q16(b))), (w4i)vmlal_s16((int32x4_t)v.b, vget_high_s16(Q16(a)), vget_high_s16(Q16(b)))}; }
INLINE struct wides wides_less(struct wides v, w8i a, int16_t by) { return (struct wides){(w4i)vmlsl_n_s16((int32x4_t)v.a, vget_low_s16(Q16(a)), by), (w4i)vmlsl_n_s16((int32x4_t)v.b, vget_high_s16(Q16(a)), by)}; }
// (The part is told in 32768ths.)
INLINE struct wides wides_times(struct wides v, w8i part) { return (struct wides){(w4i)vqrdmulhq_s32((int32x4_t)v.a, vshll_n_s16(vget_low_s16(Q16(part)), 16)), (w4i)vqrdmulhq_s32((int32x4_t)v.b, vshll_n_s16(vget_high_s16(Q16(part)), 16))}; }
INLINE uint32_t wides_which(w4i a, w4i b) { return w8_which((w8i)vcombine_s16(vmovn_s32((int32x4_t)a), vmovn_s32((int32x4_t)b))); }
#else
INLINE struct wides wides_of(w8i v, int16_t by) { return (struct wides){{v[0] * by, v[1] * by, v[2] * by, v[3] * by}, {v[4] * by, v[5] * by, v[6] * by, v[7] * by}}; }
INLINE w8i wides_part(struct wides v) { return EIGHT((int16_t)((i < 4 ? v.a[i] : v.b[i - 4]) >> 15)); }
INLINE struct wides wides_and(struct wides v, w8i a, w8i b) { for (int i = 0; i < 4; i++) v.a[i] += a[i] * b[i], v.b[i] += a[i + 4] * b[i + 4]; return v; }
INLINE struct wides wides_less(struct wides v, w8i a, int16_t by) { for (int i = 0; i < 4; i++) v.a[i] -= a[i] * by, v.b[i] -= a[i + 4] * by; return v; }
INLINE struct wides wides_times(struct wides v, w8i part) { for (int i = 0; i < 4; i++) v.a[i] = (int32_t)((v.a[i] * (int64_t)part[i] + 16384) >> 15), v.b[i] = (int32_t)((v.b[i] * (int64_t)part[i + 4] + 16384) >> 15); return v; }
INLINE uint32_t wides_which(w4i a, w4i b) { uint32_t bits = 0; for (int i = 0; i < 8; i++) bits |= (uint32_t)((i < 4 ? a[i] : b[i - 4]) & 1) << i; return bits; }
#endif
INLINE struct wides wides_more(struct wides a, struct wides b) { return (struct wides){a.a + b.a, a.b + b.b}; }
INLINE struct wides wides_from(struct wides a, struct wides b) { return (struct wides){a.a - b.a, a.b - b.b}; }

// Where eight places on a fan are across the screen now, in 2 to the 19ths of
// a point.
INLINE struct wides placed(const struct fan *f, w8i across, w8i down) {
  const struct wides flat = wides_of(across, f->wide);
  const w8i at = wides_part(flat), more = w8(0) - w8_times_by(down, f->spread) - w8_times_by(at, f->bend), square = 2 * w8_times(down, down);
  const struct wides aside = wides_less(wides_and(flat, at, more), square, f->push);
  const w4i foot = {f->foot, f->foot, f->foot, f->foot};
  return (struct wides){aside.a + foot, aside.b + foot};
}

// How much light eight places give now, by how much would leak there.
INLINE w8i lit(const struct fan *f, w8i across, w8i much) {
  return w8_times(much, w8(f->shown) + w8_times_by(w8_lift(w8_times_by(across, f->side), 4), f->less));
}

#define PLACE(x) ((int32_t)(x) * (1 << 19))
INLINE w4i w4_same(int32_t v) { return (w4i){v, v, v, v}; }
// Which of eight pieces can be seen: those that aren't wholly to one side.
INLINE uint32_t seen(struct wides a, struct wides b, int wide) {
  const w4i first = w4_same(PLACE(MARGIN - 4)), last = w4_same(PLACE(MARGIN + 4 + wide));
  return wides_which(~((a.a < first & b.a < first) | (a.a > last & b.a > last)), ~((a.b < first & b.b < first) | (a.b > last & b.b > last)));
}

// --- one row after another ------------------------------------------------------------

#ifdef __ARM_NEON
typedef int16x4_t four;
INLINE four four_of(const int16_t *v) { return vld1_s16(v); }
INLINE four four_times(four v, int16_t by) { return vqrdmulh_n_s16(v, by); }
INLINE four four_more(four a, four b) { return vadd_s16(a, b); }
#define ADD_FOUR(at, much, color, c) vst1_s16(at, vqadd_s16(vld1_s16(at), vqrdmulh_lane_s16(much, color, c)))
#define w8_times_four(v, color, c) ((w8i)vqrdmulhq_lane_s16(Q16(v), color, c))
#else
typedef struct { int16_t of[4]; } four;
INLINE four four_of(const int16_t *v) { four x; memcpy(&x, v, 8); return x; }
INLINE four four_times(four v, int16_t by) { for (int i = 0; i < 4; i++) v.of[i] = s_bounded((v.of[i] * by + 16384) >> 15); return v; }
INLINE four four_more(four a, four b) { for (int i = 0; i < 4; i++) a.of[i] = (int16_t)(a.of[i] + b.of[i]); return a; }
#define ADD_FOUR(at, much, color, c) for (int i_ = 0; i_ < 4; i_++) (at)[i_] = s_bounded((at)[i_] + s_bounded(((much).of[i_] * (color).of[c] + 16384) >> 15))
#define w8_times_four(v, color, c) w8_times_by(v, (color).of[c])
#endif

INLINE void add_eight(int16_t *at, int apart, w8i much, four color) {
  int16_t *const next = at + apart, *const last = next + apart;
  const w8i a = w8_load(at), b = w8_load(next), c = w8_load(last);
  const w8i r = w8_times_four(much, color, 0), g = w8_times_four(much, color, 1), k = w8_times_four(much, color, 2);
  w8_keep(at, w8_more(a, r)), w8_keep(next, w8_more(b, g)), w8_keep(last, w8_more(c, k));
}

// Where a piece passes in the first of its rows, how much further in the next,
// and how much more than that in each one after; and what color it has there.
struct stroke { int32_t at, on, bend; four color, more; };
#define PHASE(x) ((x) >> 14 & (PHASES - 1))

#ifdef __ARM_NEON
// (All three colors are read before any is written, or this processor waits.)
INLINE void strokes_narrow(const int16_t of[PHASES][4], int16_t *light, int apart, struct stroke s, int rows) {
  const int on = 2 * apart;
  do {
    const four much = four_of(of[PHASE(s.at)]);
    int16_t *from = light + (s.at >> 19) - 1, *to = from;
    four a, b, c;
    __asm__("vld1.16 {%P0}, [%3], %4\n\tvld1.16 {%P1}, [%3], %4\n\tvld1.16 {%P2}, [%3]" : "=&w"(a), "=&w"(b), "=&w"(c), "+r"(from) : "r"(on), "m"(*(const int16_t (*)[3 * 600])to));
    const four r = vqrdmulh_lane_s16(much, s.color, 0), g = vqrdmulh_lane_s16(much, s.color, 1), k = vqrdmulh_lane_s16(much, s.color, 2);
    s.at += s.on, s.on += s.bend, light += 3 * apart;
    a = vqadd_s16(a, r), b = vqadd_s16(b, g), c = vqadd_s16(c, k);
    s.color = four_more(s.color, s.more);
    __asm__("vst1.16 {%P2}, [%0], %5\n\tvst1.16 {%P3}, [%0], %5\n\tvst1.16 {%P4}, [%0]" : "+r"(to), "=m"(*(int16_t (*)[3 * 600])to) : "w"(a), "w"(b), "w"(c), "r"(on));
  } while (--rows);
}
#else
INLINE void strokes_narrow(const int16_t of[PHASES][4], int16_t *light, int apart, struct stroke s, int rows) {
  do {
    const four much = four_of(of[PHASE(s.at)]);
    int16_t *at = light + (s.at >> 19) - 1;
    ADD_FOUR(at, much, s.color, 0);
    at += apart;
    ADD_FOUR(at, much, s.color, 1);
    at += apart;
    ADD_FOUR(at, much, s.color, 2);
    s.at += s.on, s.on += s.bend, s.color = four_more(s.color, s.more), light += 3 * apart;
  } while (--rows);
}
#endif
INLINE void strokes_wide(const int16_t of[PHASES][8], int16_t *light, int apart, struct stroke s, int rows) {
  do {
    add_eight(light + (s.at >> 19) - 3, apart, w8_load(of[PHASE(s.at)]), s.color);
    s.at += s.on, s.on += s.bend, s.color = four_more(s.color, s.more), light += 3 * apart;
  } while (--rows);
}
INLINE void strokes_broad(const int16_t of[8][16], int16_t *light, int apart, struct stroke s, int rows) {
  do {
    const int16_t *much = of[s.at >> 16 & 7];
    int16_t *at = light + (s.at >> 19) - 7;
    add_eight(at, apart, w8_load(much), s.color), add_eight(at + 8, apart, w8_load(much + 8), s.color);
    s.at += s.on, s.on += s.bend, s.color = four_more(s.color, s.more), light += 3 * apart;
  } while (--rows);
}

// How much of its light a piece still has that is painted by rows, by how many
// points it goes across for each down.
INLINE w8i by_rows(w8i goes) {
  const w8i part = w8_part(goes, STEEP, LEVEL - STEEP);
  return W8(32767) - part - w8_times(w8_by(part, 0.667f), W8(32767) - part);
}

static void paint_steep(const struct tables *t, const struct fan *f, const struct steep *e, const int16_t *colors, int wide, int apart, int16_t *light) {
  const struct wides a = placed(f, e->across[0], e->down[0]), b = placed(f, e->across[1], e->down[1]);
  uint32_t which = seen(a, b, wide);
  if (!which) return;
  const w8i lean = w8_times_by(e->lean[0], f->flat), after = w8_times_by(e->lean[1], f->flat);
  const w8i from = w8_times(lit(f, e->across[0], e->much[0]), by_rows(lean)), to = w8_times(lit(f, e->across[1], e->much[1]), by_rows(after));
  which &= w8_which((w8_greatest(from, to) > W8(16)) & (e->rows != 0));
  if (!which) return;
  // Down it the way across goes as a parabola does, by what it is off the
  // straight line in the middle.
  const w8i on = e->on, square = w8_times(on, on);
  const struct wides way = wides_from(b, a), bow = wides_of(e->bow, f->wide), turn = wides_times(bow, square);
  const struct wides twice = wides_more(bow, bow), whole = wides_more(twice, twice), once = wides_times(whole, on - square);
  const struct wides first = wides_more(wides_times(way, on), once);
  int32_t at[8] __attribute__((aligned(16))), ons[8] __attribute__((aligned(16))), turns[8] __attribute__((aligned(16)));
  memcpy(at, &a, 32), memcpy(ons, &first, 32), memcpy(turns, &turn, 32);
  // Which of them keep to where there is light to paint on.
  const w4i least = w4_same(PLACE(8)), most = w4_same(PLACE(apart - 12));
  const uint32_t inside = wides_which(a.a > least & b.a > least & a.a < most & b.a < most, a.b > least & b.b > least & a.b < most & b.b < most);
  int16_t much[8] __attribute__((aligned(16))), more[8] __attribute__((aligned(16))), rows[8] __attribute__((aligned(16))), whose[8] __attribute__((aligned(16))), goes[8] __attribute__((aligned(16)));
  w8_keep(much, from), w8_keep(more, w8_times(to - from, on)), w8_keep(rows, e->rows), w8_keep(whose, e->whose);
  w8_keep(goes, (w8i)(((w8u)lean + (w8u)after) >> 1));
  for (; which; which &= which - 1) {
    const int i = __builtin_ctz(which), many = rows[i] & 255, across = goes[i];
    const four color = four_of(colors + 4 * whose[i]);
    struct stroke s = {at[i], ons[i], -8 * turns[i], four_times(color, much[i]), four_times(color, more[i])};
    int16_t *to = light + 3 * apart * (rows[i] >> 8);
    const int broad = across < 640 ? 0 : across >= 640 + 128 * (BROADS - 1) ? BROADS - 1 : (across - 640) >> 7;
    if (!(inside >> i & 1)) {
      for (int k = 0; k < many; k++, to += 3 * apart) {
        if (s.at > PLACE(8) && s.at < PLACE(apart - 12)) strokes_broad(t->broad[broad], to, apart, s, 1);
        s.at += s.on, s.on += s.bend, s.color = four_more(s.color, s.more);
      }
    } else if (across < t->narrows) strokes_narrow(t->narrow[across >> 5], to, apart, s, many);
    else if (across < t->wides) strokes_wide(t->wide[across < 256 ? 0 : across >= 256 + 64 * (WIDES - 1) ? WIDES - 1 : (across - 256) >> 6], to, apart, s, many);
    else strokes_broad(t->broad[broad], to, apart, s, many);
  }
}

// --- one column after another ----------------------------------------------------------

// How much light there is at eight points, by how many 4096ths of a row each is
// off, and by how much there would be at the most, in 255ths of either.
#ifdef __ARM_NEON
typedef uint8x8x4_t offs;
INLINE offs offs_of(const uint8_t *of) { return (offs){{vld1_u8(of), vld1_u8(of + 8), vld1_u8(of + 16), vld1_u8(of + 24)}}; }
INLINE w8i about(offs of, w8i off, w8b gave) {
  const uint8x8_t at = vrshrn_n_u16(vreinterpretq_u16_s16(vabsq_s16(Q16(off))), 8);
  return (w8i)vshrq_n_u16(vmull_u8(vtbl4_u8(of, at), (uint8x8_t)gave), 1);
}
#else
typedef const uint8_t *offs;
INLINE offs offs_of(const uint8_t *of) { return of; }
INLINE w8i about(offs of, w8i off, w8b gave) {
  return EIGHT(({ const int at_ = ((off[i] < 0 ? -off[i] : off[i]) + 128) >> 8; (int16_t)(((at_ < 32 ? of[at_] : 0) * gave[i]) >> 1); }));
}
#endif

// From x, y to one more, all of it a parabola whose middle is so far off the
// straight line.
struct bowl { float x, y, to, down, bow, much, less; };
static void columns(const struct tables *t, int16_t *light, int apart, struct bowl b, four color) {
  if (b.to < b.x) b = (struct bowl){b.to, b.down, b.x, b.y, b.bow, b.less, b.much};
  const float ahead = s_greatest(s_ceil(b.x), 0.0f), behind = s_least(s_ceil(b.to), (float)(apart - 8));
  if (ahead >= behind) return;
  const int first = (int)ahead, last = (int)behind;
  const float over = 1.0f / (b.to - b.x), way = b.down - b.y, gives = (b.less - b.much) * over;
  // How the slope changes from each column to the next. (Where it does so by
  // more than this, no more than a column is level enough to be seen.)
  const float bends = s_greatest(s_least(-8.0f * b.bow * over * over, 2.0f), -2.0f);
  const w8i steps = {0, 1, 2, 3, 4, 5, 6, 7}, squares = {0, 1, 4, 9, 16, 25, 36, 49};
  // (What runs over in it is past the end.)
  const w8i brighter = steps * (int16_t)s_greatest(s_least(gives, 32767.0f), -32767.0f);
  const offs of = offs_of(t->off);
  for (int i = first; i < last; i += 8) {
    const float u = ((float)i - b.x) * over, y = b.y + u * (way + 4.0f * b.bow * (1.0f - u)), slope = over * (way + 4.0f * b.bow * (1.0f - 2.0f * u));
    // How much of the light there is painted here, by how steep it is.
    const w8i slopes = w8((int)(slope * 2048.0f)) + steps * (int16_t)(bends * 2048.0f);
    w8i gave = w8_lift(w8_greatest(W8(512) - w8_absolute(slopes), w8(0)), 7);
    if (last - i < 8) gave &= steps < w8(last - i);
    if (!w8_some(gave != 0)) continue;
    const float end = y + 7.0f * slope + 24.5f * bends, dip = 6.125f * bends;
    int upper = (int)s_ceil(s_least(y, end) - s_greatest(dip, 0.0f) - t->reach), lower = (int)s_floor(s_greatest(y, end) - s_least(dip, 0.0f) + t->reach);
    if (upper < 0) upper = 0;
    if (lower > 7) lower = 7;
    if (upper > lower) continue;
    const w8b bytes = w8_low((w8u)w8_times(gave, w8_greatest(w8((int)(b.much + ((float)i - b.x) * gives)) + brighter, w8(0))) >> 7);
    // (How far a point is off it, by how much it goes down there. What runs over
    // here comes round again, as none is sixteen rows away.)
    const float mean = slope + 3.5f * bends, scale = 4096.0f * (1.0f - s_least(mean * mean, 0.1f) * 0.48f);
    w8i at = w8((int)((y - (float)upper) * scale)) + steps * (int16_t)(slope * scale) + squares * (int16_t)(s_greatest(s_least(0.5f * bends * scale, 660.0f), -660.0f));
    const w8i row = w8((int)scale);
    int16_t *to = light + 3 * apart * upper + i;
    for (int n = lower - upper; n >= 0; n--, to += 3 * apart, at -= row) add_eight(to, apart, about(of, at, bytes), color);
  }
}

static void paint_level(const struct tables *t, const struct fan *f, const struct level *e, const int16_t *colors, int wide, int apart, int16_t *light) {
  uint32_t which = w8_which(w8_times_by(e->lean, f->flat) > W8(STEEP));
  if (!which) return;
  const struct wides a = placed(f, e->across[0], e->down[0]), b = placed(f, e->across[1], e->down[1]);
  which &= seen(a, b, wide);
  if (!which) return;
  int32_t from[8] __attribute__((aligned(16))), to[8] __attribute__((aligned(16)));
  memcpy(from, &a, 32), memcpy(to, &b, 32);
  int16_t much[8] __attribute__((aligned(16))), less[8] __attribute__((aligned(16)));
  w8_keep(much, lit(f, e->across[0], e->much[0])), w8_keep(less, lit(f, e->across[1], e->much[1]));
  const int16_t *top = (const int16_t *)&e->row[0], *bottom = (const int16_t *)&e->row[1], *bow = (const int16_t *)&e->bow, *whose = (const int16_t *)&e->whose;
  const float point = 1.0f / PLACE(1), row = 1.0f / 256;
  for (; which; which &= which - 1) {
    const int i = __builtin_ctz(which);
    const struct bowl b = {(float)from[i] * point, (float)top[i] * row, (float)to[i] * point, (float)bottom[i] * row, (float)bow[i] * row, much[i], less[i]};
    columns(t, light, apart, b, four_of(colors + 4 * whose[i]));
  }
}

// --- the ends -------------------------------------------------------------------------

static void paint_glow(const struct tables *t, const struct end *end, int band, int apart, int16_t *light) {
  const int across = (end->across + 4) >> 3, down = (end->down + 4) >> 3, first = (across >> 2) - t->far + 1;
  if (first < 0 || first + 48 > apart) return;
  const four color = four_of(end->glow);
  for (int row = 0; row < 8; row++) {
    const int by = 4 * (8 * band + row) - down, n = by < 0 ? -by : by;
    if (n >= GLOWS) continue;
    const int16_t *of = t->glow[n][across & 3];
    int16_t *to = light + 3 * apart * row + first;
    for (int k = 0; k < t->glows[n]; k++) add_eight(to + 8 * k, apart, w8_load(of + 8 * k), color);
  }
}

// Eight rows of the screen: `light` is three times as many of `apart` numbers,
// all of them nothing. `which` are the ends whose glow comes into them.
void sonora_fiberoptic_paint(const struct tables *t, const struct fan *fans, const struct cut *steep, const struct cut *level, const int16_t *colors, const struct end *ends, const uint16_t *which, int32_t many, int32_t band, int32_t wide, int16_t *light) {
  const int apart = wide + 2 * MARGIN;
  for (int n = 0; n < FANS; n++) {
    const struct fan *f = fans + n;
    if (!f->shown) continue;
    const int list = FANS * band + n;
    for (int i = steep->from[list]; i < steep->from[list + 1]; i++)
      if (steep->reach[i][1] >= f->least && steep->reach[i][0] <= f->most) paint_steep(t, f, (const struct steep *)steep->of + i, colors, wide, apart, light);
    for (int i = level->from[list]; i < level->from[list + 1]; i++)
      if (level->reach[i][1] >= f->least && level->reach[i][0] <= f->most) paint_level(t, f, (const struct level *)level->of + i, colors, wide, apart, light);
  }
  for (int i = 0; i < many; i++) paint_glow(t, ends + which[i], band, apart, light);
}

// --- a row as it is shown ----------------------------------------------------------------

// The sparks in a row of the screen, in three rows of their own: `marks` says
// which eights of points there are any in.
static void sparks_of(const struct tables *t, const struct end *ends, const uint16_t *which, int many, int row, int apart, int16_t *sparks, uint8_t *marks) {
  for (int i = 0; i < many; i++) {
    const struct end *end = ends + which[i];
    const int by = 32 * row - end->down, off = by < 0 ? -by : by, first = (end->across >> 5) - 3;
    if (off >= 4 * PHASES || first < 0 || first + 8 > apart) continue;
    add_eight(sparks + first, apart, w8_load(t->across[end->across & 31]), four_times(four_of(end->spark), t->down[off]));
    marks[first >> 3] = marks[(first + 7) >> 3] = 1;
  }
}

// Row `row` of the screen. The ground: how much of its light there is at every
// eighth point, and how that alone is shown there, in 128ths of a step, a row
// each. `sparks` and `marks` are left dark for the next row.
void sonora_fiberoptic_show(const uint8_t *shown, const struct bound *bound, const struct tables *t, const int16_t *ground, int32_t known, const int16_t *dark, const int16_t *glow, const int16_t *light, const struct end *ends, const uint16_t *which, int32_t some, int32_t row, int32_t many, int16_t *sparks, uint8_t *marks, uint8_t *rgba) {
  const int apart = many + 2 * MARGIN;
  const w4h glows = w4_halves(glow);
  const w8i none = {0};
  sparks_of(t, ends, which, some, row, apart, sparks, marks);
  light += 3 * apart * (row & 7) + MARGIN;
  for (int i = 0; i < many; i += 8, light += 8) {
    w8i col[3] = {w8_load(light), w8_load(light + apart), w8_load(light + 2 * apart)};
    const int marked = marks[(i + MARGIN) >> 3];
    if (!marked && !w8_some((col[0] | col[1] | col[2]) != 0)) {
      const w8i even[3] = {w8_eighth(ground + known, i / 8), w8_eighth(ground + 2 * known, i / 8), w8_eighth(ground + 3 * known, i / 8)};
      w8_put_bytes(even, rgba + 4 * i);
      continue;
    }
    const w8i k = w8_eighth(ground, i / 8);
    col[0] = w8_more(col[0], w8(dark[0]) + w8_times_of(k, glows, 0)), col[1] = w8_more(col[1], w8(dark[1]) + w8_times_of(k, glows, 1)), col[2] = w8_more(col[2], w8(dark[2]) + w8_times_of(k, glows, 2));
    w8i spark[3] = {none, none, none};
    if (marked) for (int c = 0; c < 3; c++) spark[c] = w8_load(sparks + c * apart + MARGIN + i);
    w8_put(shown, bound, col, spark, rgba + 4 * i);
  }
  for (int i = 0; i < apart / 8; i++) if (marks[i]) for (int c = marks[i] = 0; c < 3; c++) w8_keep(sparks + c * apart + 8 * i, none);
}
