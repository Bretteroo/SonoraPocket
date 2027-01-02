// SPDX-License-Identifier: AGPL-3.0-only

// The threads of Fiber Optic (../src/pictures/fiberoptic.rs says how they are
// cut into pieces). Eight rows of the screen are painted at once, as three
// rows of light for each, one for each color, in 16384ths.
//
// A thread is a parabola in the measure of its fan: s along it, it is c s across
// from the foot and sag s^2 - S s down from there, S and c being the sine and the
// cosine of the angle it is let go at. A nudge turns it by so much for all of
// its length, k: then it is (c - k S s) s across, and as if it sagged by k c
// less. A fan that has turned shows all of this narrower, and the breath of the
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

// Eight pieces that go through all eight rows, well below the tops of their
// threads. Of the upper and of the lower end of each: how far across it is at
// rest, how much light it leaks there, and how much farther across a nudge takes
// it, for all it may bend it and for the square of that. Then how far the middle
// is off the straight line, how many points it goes across for one down, and
// whose it is. `kind` is nothing where there is none, has ENDS in it where the
// thread may end in these rows, says in how many of them it is still in the
// socket, and is less than nothing on the way up from the foot.
struct far { w8i across[2], much[2], aside[2], more[2], bow, lean, kind, whose; };
#define ENDS 2
#define WITHIN(kind) ((kind) >> 2 & 7)
// A thread, for where it is near its top and where it passes is worked out in
// every row: the sine and the cosine of the angle it is let go at, and how much
// more light it leaks for each part of the way along it. A piece of this kind is
// told as the number of its thread, and whether it is on the way up in the lowest
// bit.
struct thread { float sine, cosine, more; };
// Eight that go across, from left to right as they are seen flat on, or from
// right to left, and as they are at rest: how far across both ends are and
// their rows, those in 256ths; how much light they leak; how far aside and how
// far down a nudge takes them, for all it may bend them; how far the middle is
// off the straight line down, and what a nudge adds to that; and the most points
// it goes across anywhere for one down.
struct level { w8i across[2], row[2], much[2], aside[2], falls[2], bow, bows, lean, whose; };
// Those of eight rows and one fan begin at `from`, and `reach` is how far
// across the ones of each eight are, the least and the most.
struct cut { const void *of; const int16_t (*reach)[2]; const int32_t *from; };

// A fan as it is now: where the foot is, in 2 to the 19ths of a point from
// where a row of light begins; how many points wide it is seen; how much it is
// spread, bent, and pushed aside by the breath; which side of it is nearer; how
// flat it is seen; how much of its light there is, and how much less on the far
// side; between how far across it can be seen at all; and how far down a 256th
// of a row is, in 2 to the 29ths of its size. Then the same once more in points
// and rows, as fractions: where the foot is, how much the fan's threads sag and
// what one over its size is, how many points wide it is seen, the breath, how
// flat it is seen, and where along a thread its light comes out of the socket.
struct fan {
  int32_t foot;
  int16_t wide, spread, bend, push, side, flat, shown, less, least, most, down;
  float across, row, sag, over, points, spreads, bends, flatness, socket[2];
};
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
INLINE uint32_t wides_which(w4i a, w4i b) { return w8_which((w8i)vcombine_s16(vmovn_s32((int32x4_t)a), vmovn_s32((int32x4_t)b))); }
#else
INLINE struct wides wides_of(w8i v, int16_t by) { return (struct wides){{v[0] * by, v[1] * by, v[2] * by, v[3] * by}, {v[4] * by, v[5] * by, v[6] * by, v[7] * by}}; }
INLINE w8i wides_part(struct wides v) { return EIGHT((int16_t)((i < 4 ? v.a[i] : v.b[i - 4]) >> 15)); }
INLINE struct wides wides_and(struct wides v, w8i a, w8i b) { for (int i = 0; i < 4; i++) v.a[i] += a[i] * b[i], v.b[i] += a[i + 4] * b[i + 4]; return v; }
INLINE struct wides wides_less(struct wides v, w8i a, int16_t by) { for (int i = 0; i < 4; i++) v.a[i] -= a[i] * by, v.b[i] -= a[i + 4] * by; return v; }
INLINE uint32_t wides_which(w4i a, w4i b) { uint32_t bits = 0; for (int i = 0; i < 8; i++) bits |= (uint32_t)((i < 4 ? a[i] : b[i - 4]) & 1) << i; return bits; }
#endif

// Where eight places on a fan are across the screen now, in 2 to the 19ths of
// a point.
INLINE struct wides placed(const struct fan *f, w8i across, w8i down) {
  const struct wides flat = wides_of(across, f->wide);
  const w8i at = wides_part(flat), more = w8(0) - w8_times_by(down, f->spread) - w8_times_by(at, f->bend), square = 2 * w8_times(down, down);
  const struct wides aside = wides_less(wides_and(flat, at, more), square, f->push);
  const w4i foot = {f->foot, f->foot, f->foot, f->foot};
  return (struct wides){aside.a + foot, aside.b + foot};
}

// The same for places that are all in one row: what the breath does there.
struct there { w8i less; w4i foot; };
INLINE struct there there_of(const struct fan *f, int row) {
  const int down = (int)s_greatest(s_least(((float)row - f->row) * f->over * 16384.0f, 32000.0f), -32000.0f);
  const int32_t foot = f->foot - (down * down >> 14) * f->push;
  return (struct there){w8(-((down * f->spread + 16384) >> 15)), {foot, foot, foot, foot}};
}
INLINE struct wides placed_there(const struct fan *f, w8i across, const struct there *o) {
  const struct wides flat = wides_of(across, f->wide);
  const w8i at = wides_part(flat);
  const struct wides aside = wides_and(flat, at, o->less - w8_times_by(at, f->bend));
  return (struct wides){aside.a + o->foot, aside.b + o->foot};
}

// How much light eight places give now, by how much would leak there.
INLINE w8i lit(const struct fan *f, w8i across, w8i much) {
  return w8_times(much, w8(f->shown) + w8_times_by(w8_lift(w8_times_by(across, f->side), 4), f->less));
}

#define PLACE(x) ((int32_t)(x) * (1 << 19))
INLINE int s_least_of(int a, int b) { return a < b ? a : b; }
INLINE int s_most_of(int a, int b) { return a < b ? b : a; }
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

// The light of a thread that goes so many 256ths of a point across for each down,
// one or more, in eight points and in sixteen.
INLINE const int16_t (*wide_for(const struct tables *t, int across))[8] { return t->wide[across < 256 ? 0 : across >= 256 + 64 * (WIDES - 1) ? WIDES - 1 : (across - 256) >> 6]; }
INLINE const int16_t (*broad_for(const struct tables *t, int across))[16] { return t->broad[across < 640 ? 0 : across >= 640 + 128 * (BROADS - 1) ? BROADS - 1 : (across - 640) >> 7]; }

// How much of its light a piece still has that is painted by rows, by how many
// points it goes across for each down.
INLINE w8i by_rows(w8i goes) {
  const w8i part = w8_part(goes, STEEP, LEVEL - STEEP);
  return W8(32767) - part - w8_times(w8_by(part, 0.667f), W8(32767) - part);
}

// Four fractions with so many bits after the point; and how far eight threads are
// bent now, which is said beside the color of each, in 2 to the 18ths.
#ifdef __ARM_NEON
#define whole_of(v, bits) ((w4i)vcvtq_n_s32_f32((float32x4_t)(v), bits))
INLINE w8i bends_of(const int16_t *colors, const int16_t *whose) {
  int16x8_t v = vdupq_n_s16(0);
  v = vld1q_lane_s16(colors + 4 * whose[0] + 3, v, 0), v = vld1q_lane_s16(colors + 4 * whose[1] + 3, v, 1), v = vld1q_lane_s16(colors + 4 * whose[2] + 3, v, 2), v = vld1q_lane_s16(colors + 4 * whose[3] + 3, v, 3);
  v = vld1q_lane_s16(colors + 4 * whose[4] + 3, v, 4), v = vld1q_lane_s16(colors + 4 * whose[5] + 3, v, 5), v = vld1q_lane_s16(colors + 4 * whose[6] + 3, v, 6), v = vld1q_lane_s16(colors + 4 * whose[7] + 3, v, 7);
  return (w8i)v;
}
#else
#define whole_of(v, bits) w4_whole((v) * w4((float)(1 << (bits))))
INLINE w8i bends_of(const int16_t *colors, const int16_t *whose) { return EIGHT(colors[4 * whose[i] + 3]); }
#endif

// Where each of eight pieces passes in the first row, how much farther in the
// next, and how much less than that in each one after; how much light it gives
// there, and how much more in each; and how many points it goes across for one
// down.
struct ready { int32_t at[8], on[8], turn[8]; int16_t much[8], more[8], goes[8]; } __attribute__((aligned(16)));

static void paint_far(const struct tables *t, const struct fan *f, const struct far *e, const struct there *there, const int16_t *colors, const int16_t *ends, int band, int wide, int apart, int16_t *light) {
  const int16_t *whose = (const int16_t *)&e->whose, *kind = (const int16_t *)&e->kind;
  const w8i bends = bends_of(colors, whose);
  const w8i upper = e->across[0] + w8_times(e->aside[0] + w8_times(e->more[0], bends), bends), lower = e->across[1] + w8_times(e->aside[1] + w8_times(e->more[1], bends), bends);
  const struct wides a = placed_there(f, upper, there), b = placed_there(f, lower, there + 1);
  uint32_t which = seen(a, b, wide);
  if (!which) return;
  const w8i from = lit(f, upper, e->much[0]), to = lit(f, lower, e->much[1]);
  which &= w8_which((w8_greatest(from, to) > W8(16)) & (e->kind != 0));
  if (!which) return;
  // Down it the way across goes as a parabola does, by what it is off the
  // straight line in the middle; and each row is an eighth of the way.
  const struct wides bow = wides_of(e->bow, f->wide);
  const struct wides on = {((b.a - a.a) >> 3) + (bow.a >> 1) - (bow.a >> 4), ((b.b - a.b) >> 3) + (bow.b >> 1) - (bow.b >> 4)}, turn = {bow.a >> 3, bow.b >> 3};
  struct ready r;
  memcpy(r.at, &a, 32), memcpy(r.on, &on, 32), memcpy(r.turn, &turn, 32);
  w8_keep(r.much, from), w8_keep(r.more, (to - from) >> 3), w8_keep(r.goes, w8_times_by(e->lean, f->flat));
  // Which of them keep to where there is light to paint on.
  const w4i least = w4_same(PLACE(8)), most = w4_same(PLACE(apart - 12));
  const uint32_t inside = wides_which((a.a > least) & (b.a > least) & (a.a < most) & (b.a < most), (a.b > least) & (b.b > least) & (a.b < most) & (b.b < most));
  for (; which; which &= which - 1) {
    const int i = __builtin_ctz(which), across = r.goes[i];
    int many = 8, skip = 0;
    if (kind[i] & INT16_MAX & ~1) {
      if (kind[i] < 0) many -= WITHIN(kind[i]);
      else skip = WITHIN(kind[i]);
      if (kind[i] & ENDS) {
        // The row its thread ends in, and whether that is past its top: then all
        // of its way up is there, and otherwise none of a way down.
        const int end = ends[whose[i]], past = end & 1;
        if (kind[i] < 0) skip = past ? 0 : s_most_of(((end + 31) >> 5) - 8 * band, 0);
        else many = past ? s_least_of((end >> 5) - 8 * band + 1, 8) : 0;
      }
      if (skip >= many) continue;
    }
    const four color = four_of(colors + 4 * whose[i]);
    struct stroke s = {r.at[i], r.on[i], -r.turn[i], four_times(color, r.much[i]), four_times(color, r.more[i])};
    int16_t *to = light;
    for (; skip; skip--, many--, to += 3 * apart) s.at += s.on, s.on += s.bend, s.color = four_more(s.color, s.more);
    if (!(inside >> i & 1)) {
      for (int k = 0; k < many; k++, to += 3 * apart) {
        if (s.at > PLACE(8) && s.at < PLACE(apart - 12)) strokes_broad(t->broad[0], to, apart, s, 1);
        s.at += s.on, s.on += s.bend, s.color = four_more(s.color, s.more);
      }
    } else if (across < t->narrows) strokes_narrow(t->narrow[across >> 5], to, apart, s, many);
    else if (across < t->wides) strokes_wide(wide_for(t, across), to, apart, s, many);
    else strokes_broad(broad_for(t, across), to, apart, s, many);
  }
}

// What the threads of a fan share in each of eight rows: how many points that is
// below the foot, where they would pass if they went straight up, and how much
// the breath spreads them there.
struct rows { w4f down[2], at[2], spread[2]; };
INLINE struct rows rows_of(const struct fan *f, int band) {
  const w4f first = w4((float)(8 * band) - f->row) + (w4f){0, 1, 2, 3}, next = first + W4_CONST(4.0f), bends = w4_read(&f->bends), spreads = w4_read(&f->spreads), at = w4_read(&f->across);
  return (struct rows){{first, next}, {at - first * first * bends, at - next * next * bends}, {W4_CONST(1.0f) - first * spreads, W4_CONST(1.0f) - next * spreads}};
}

// One thread in eight rows, on the way up or on the way down. `color` is its
// color and how far it is bent, and `end` the row its end is in.
static void paint_near(const struct tables *t, const struct fan *f, const struct rows *o, const struct thread *h, const int16_t *color, int end, int up, int band, int wide, int apart, int16_t *light) {
  // Which of the rows it may be in: on the way up those below its end, if that
  // is not past its top; on the way down those above it, if it is.
  uint32_t which = 255;
  if (up) {
    const int from = end & 1 ? 0 : ((end + 31) >> 5) - 8 * band;
    if (from > 7) return;
    if (from > 0) which = 255 << from & 255;
  } else {
    const int last = (end >> 5) - 8 * band;
    if (!(end & 1) || last < 0) return;
    if (last < 7) which = (2 << last) - 1;
  }
  // As it is bent now: how much its way across is turned for all of its length,
  // and how much it sags.
  const float bend = (float)color[3] * (1.0f / 262144.0f), sag = f->sag - bend * h->cosine;
  const w4f sine = w4_read(&h->sine), cosine = w4_read(&h->cosine), more = w4_read(&h->more), square = sine * sine, half = w4(0.5f / sag), rise = w4(4.0f * sag * f->over), turned = sine * w4(bend);
  const w4f wides = w4_read(&f->points), bends = w4_read(&f->bends), flat = w4_read(&f->flatness), out = w4_read(f->socket), in = w4_read(f->socket + 1);
  const w4f first = w4(MARGIN - 8), last = w4((float)(MARGIN + 8 + wide)), none = W4_CONST(0.0f), all = W4_CONST(1.0f);
  const w4i sign = {INT32_MIN, INT32_MIN, INT32_MIN, INT32_MIN}, side = up ? sign : (w4i)none;
  w4f at[2], across[2], goes[2], much[2];
  w4i there[2];
  for (int k = 0; k < 2; k++) {
    // How far it is from its top, by the square of that; and how far along the
    // thread that is.
    const w4f off = square + rise * o->down[k], some = w4_greatest(off, W4_CONST(1e-6f)), over = w4_inversesqrt(some);
    const w4f s = (sine + (w4f)((w4i)(some * over) ^ side)) * half, aside = turned * s, way = cosine - aside;
    across[k] = way * s;
    const w4f points = across[k] * wides, shows = w4_least(w4_greatest(s * out - in, none), all);
    at[k] = o->at[k] + points * (o->spread[k] - points * bends);
    goes[k] = (way - aside) * over * flat;
    much[k] = (W4_CONST(0.35f) + more * s) * shows * shows * (W4_CONST(3.0f) - shows - shows);
    there[k] = (off > none) & (at[k] > first) & (at[k] < last);
  }
  which &= wides_which(there[0], there[1]);
  if (!which) return;
  const w8i lean = w8_absolute(w8_fixed(goes[0], goes[1], 8)), gives = w8_times(lit(f, w8_fixed(across[0], across[1], 15), w8_fixed(much[0], much[1], 15)), by_rows(lean));
  which &= w8_which(gives > W8(16));
  if (!which) return;
  int32_t places[8] __attribute__((aligned(16)));
  int16_t give[8] __attribute__((aligned(16))), leans[8] __attribute__((aligned(16)));
  const w4i places_[2] = {whole_of(at[0], 19), whole_of(at[1], 19)};
  memcpy(places, places_, 32), w8_keep(give, gives), w8_keep(leans, lean);
  const four own = four_of(color);
  for (; which; which &= which - 1) {
    const int i = __builtin_ctz(which), lies = leans[i];
    const struct stroke s = {places[i], 0, 0, four_times(own, give[i]), own};
    int16_t *to = light + 3 * apart * i;
    if (lies < t->narrows) strokes_narrow(t->narrow[lies >> 5], to, apart, s, 1);
    else if (lies < t->wides) strokes_wide(wide_for(t, lies), to, apart, s, 1);
    else strokes_broad(broad_for(t, lies), to, apart, s, 1);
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
  float ahead = s_greatest(s_ceil(b.x), 0.0f), behind = s_least(s_ceil(b.to), (float)(apart - 8));
  if (ahead >= behind) return;
  const float over = 1.0f / (b.to - b.x), way = b.down - b.y, gives = (b.less - b.much) * over;
  // Its slope goes evenly from the one end to the other, and it is painted here
  // only where that is less than a quarter, and where it isn't so far above or
  // below these rows that they have no light of it.
  const float begins = over * (way + 4.0f * b.bow), turns = -8.0f * b.bow * over * over;
  if (turns > 1e-5f) {
    const float one = 1.0f / turns, level = b.x - begins * one, top = b.y - 0.5f * begins * begins * one;
    const float outer = s_least(0.0625f * one, 2.0f * (7.0f + t->reach - top)) * one, inner = -2.0f * (t->reach + top) * one;
    if (outer <= 0.0f) return;
    const float off = s_sqrt(outer), in = s_sqrt(inner);
    ahead = s_greatest(ahead, s_ceil(level - off)), behind = s_least(behind, s_ceil(level + off));
    if (b.x >= level) ahead = s_greatest(ahead, s_floor(level + in));
    else if (b.to <= level) behind = s_least(behind, s_ceil(level - in) + 1.0f);
    if (ahead >= behind) return;
  }
  const int first = (int)ahead, last = (int)behind;
  // (Where the slope changes by more than this from each column to the next, no
  // more than one is level enough to be seen.)
  const float bends = s_greatest(s_least(turns, 2.0f), -2.0f);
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

static void paint_level(const struct tables *t, const struct fan *f, const struct level *e, const int16_t *colors, int band, int wide, int apart, int16_t *light) {
  uint32_t which = w8_which(w8_times_by(e->lean, f->flat) > W8(STEEP));
  if (!which) return;
  const int16_t *whose = (const int16_t *)&e->whose;
  const w8i bends = bends_of(colors, whose);
  const w8i top = e->row[0] + w8_times(e->falls[0], bends), bottom = e->row[1] + w8_times(e->falls[1], bends), bow = e->bow + w8_times(e->bows, bends);
  // (Each is listed wherever a nudge may take it, and most of the time some of
  // them have no light in these rows.)
  const w8i none = w8(0), goes = w8((int)(t->reach * 256.0f) + 1);
  which &= w8_which((w8_least(top, bottom) + w8_least(bow, none) < goes + W8(7 * 256)) & (w8_greatest(top, bottom) + w8_greatest(bow, none) > none - goes));
  if (!which) return;
  const w8i base = w8((int)s_greatest(s_least(((float)(8 * band) - f->row) * f->over * 16384.0f, 32000.0f), -32000.0f));
  const w8i left = e->across[0] + w8_times(e->aside[0], bends), right = e->across[1] + w8_times(e->aside[1], bends);
  const struct wides a = placed(f, left, w8_more(base, w8_times_by(top, f->down))), b = placed(f, right, w8_more(base, w8_times_by(bottom, f->down)));
  which &= seen(a, b, wide);
  if (!which) return;
  int32_t from[8] __attribute__((aligned(16))), to[8] __attribute__((aligned(16)));
  memcpy(from, &a, 32), memcpy(to, &b, 32);
  int16_t much[8] __attribute__((aligned(16))), less[8] __attribute__((aligned(16))), tops[8] __attribute__((aligned(16))), bottoms[8] __attribute__((aligned(16))), bows[8] __attribute__((aligned(16)));
  w8_keep(much, lit(f, left, e->much[0])), w8_keep(less, lit(f, right, e->much[1]));
  w8_keep(tops, top), w8_keep(bottoms, bottom), w8_keep(bows, bow);
  const float point = 1.0f / PLACE(1), row = 1.0f / 256;
  for (; which; which &= which - 1) {
    const int i = __builtin_ctz(which);
    const struct bowl b = {(float)from[i] * point, (float)tops[i] * row, (float)to[i] * point, (float)bottoms[i] * row, (float)bows[i] * row, much[i], less[i]};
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
// all of them nothing. Beside each thread's color is how far it is bent, and
// `rows` says in which row it ends, in 32nds, the last bit being whether that is
// past its top. `which` are the ends whose glow comes into these rows.
void sonora_fiberoptic_paint(const struct tables *t, const struct fan *fans, const struct cut *far, const struct cut *near, const struct cut *level, const struct thread *threads, const int16_t *colors, const int16_t *rows, const struct end *ends, const uint16_t *which, int32_t many, int32_t band, int32_t wide, int16_t *light) {
  const int apart = wide + 2 * MARGIN;
  for (int n = 0; n < FANS; n++) {
    const struct fan *f = fans + n;
    if (!f->shown) continue;
    const int list = FANS * band + n;
    const struct there there[2] = {there_of(f, 8 * band), there_of(f, 8 * band + 8)};
    for (int i = far->from[list]; i < far->from[list + 1]; i++)
      if (far->reach[i][1] >= f->least && far->reach[i][0] <= f->most) paint_far(t, f, (const struct far *)far->of + i, there, colors, rows, band, wide, apart, light);
    if (near->from[list] < near->from[list + 1]) {
      const struct rows eight = rows_of(f, band);
      const uint16_t *of = near->of;
      for (int i = near->from[list]; i < near->from[list + 1]; i++)
        if (near->reach[i][1] >= f->least && near->reach[i][0] <= f->most) paint_near(t, f, &eight, threads + (of[i] >> 1), colors + 4 * (of[i] >> 1), rows[of[i] >> 1], of[i] & 1, band, wide, apart, light);
    }
    for (int i = level->from[list]; i < level->from[list + 1]; i++)
      if (level->reach[i][1] >= f->least && level->reach[i][0] <= f->most) paint_level(t, f, (const struct level *)level->of + i, colors, band, wide, apart, light);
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
