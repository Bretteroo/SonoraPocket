// SPDX-License-Identifier: AGPL-3.0-only

// The rows of solarflare (../src/pictures/solarflare.rs says how they are
// laid out). How far out a point is comes in 64ths of one of Sonora's, and how
// far round in 65536ths of a turn. How far past the edge it is, and all that
// goes by that, is in 16ths.

#include "eights.h"

struct speck { uint16_t at; int16_t much; };

// An eruption: how far round it stands, how high it is now, by every quarter
// of one up its column where the middle of that is, how wide, how torn, and
// how soft its top; how strong it is; where its noises begin; and what of the
// row it takes.
struct eruption {
  const int16_t *column;
  int32_t at, top, tall, force, blast;
  float wide;
  uint16_t curl[2][2], tear[2], boil[4][2];
  int32_t from, to;
};

// The haze about one: how far round it is, how high its middle, how far it
// leans, one over how far it goes, and how much there is.
struct haze { float at, up, lean, over, much; };

// Something thrown: how far round its eruption stands, how far to one side of
// that and how high it is, which way it goes, how large it is and how long,
// and how bright. And what of the row it takes.
struct gob { float at, aside, up, way[2], round, back; int16_t hot[3], glow[3]; int32_t from, to; };

struct flare {
  // Where the noises of the face begin.
  uint16_t plume[3][2], one[2], two[2], three[2], lick[2];
  // By how hot it is, the face as it is shown where nothing else is: with
  // nothing over it, and where words lie on it. And what it is made of: what is
  // bound, and what goes past that.
  const uint32_t *face, *hushed;
  const int16_t *parts, *heat;
  // By how far round: how much of the corona there is and how far out it
  // goes, how high the grass of jets is, and the reach of that.
  const int16_t *rays, *fades;
  int32_t rays_from, rays_many;
  int16_t ground[3], near[3], far[3], jet[3];
  // How low it burns under words.
  int32_t low;
};

#define ARC (652 * 64)
// How hot the face can be, and an eruption, in what they are looked up by.
#define FACE_MOST 2047
#define HEAT_MOST 767
#define FADES_MOST 1535
#define COLUMN_MOST 1407

#define AT_ONCE 480
typedef int16_t line[AT_ONCE] __attribute__((aligned(16)));

#ifdef __ARM_NEON
INLINE w4f w4_of_whole(const uint16_t *v) { return (w4f)vcvtq_f32_u32(vmovl_u16(vld1_u16(v))); }
INLINE w4f w4_of_half(const int16_t *v) { return (w4f)vcvtq_f32_s32(vmovl_s16(vld1_s16(v))); }
INLINE w8i w8_size(w8i x) { return (w8i)vqabsq_s16(Q16(x)); }
#define w8_up(x, n) ((w8i)vqshlq_n_s16(Q16(x), n))
#else
INLINE w4f w4_of_whole(const uint16_t *v) { return (w4f){v[0], v[1], v[2], v[3]}; }
INLINE w4f w4_of_half(const int16_t *v) { return (w4f){v[0], v[1], v[2], v[3]}; }
INLINE w8i w8_size(w8i x) { return EIGHT(s_bounded(x[i] < 0 ? -x[i] : x[i])); }
#define w8_up(x, n) ({ const w8i up_ = (x); EIGHT(s_bounded((int)up_[i] * (1 << (n)))); })
#endif

// A ridge where noise is halfway: one there, and nothing at both ends of it.
INLINE w8i w8_ridge(w8i v) { return W8(32512) - 2 * w8_size(v - W8(16256)); }
INLINE w8u w8_on(w8i at, uint16_t from) { return (w8u)at + (w8u)w8((int16_t)from); }

// Three sizes of noise laid over each other, at places given in 1024ths. (Of
// the table there are two, one of them turned: a row runs down the noise, but
// each size is turned further than the one before.)
INLINE w8i w8_three(const uint32_t *restrict four, const uint32_t *restrict turned, struct easing ease, w8i x, w8i y, const uint16_t from[3][2]) {
  const w8i a = w8_noise(turned, ease, w8_on(y >> 2, from[0][1]), w8_on(x >> 2, from[0][0]));
  const w8i b = w8_noise(turned, ease, w8_on(w8_by(x, 0.3f) + w8_by(y, 0.4f), from[1][1]), w8_on(w8_by(x, 0.4f) - w8_by(y, 0.3f), from[1][0]));
  const w8i c = w8_noise(four, ease, w8_on(w8_by(x, 0.28f) - w8_by(y, 0.96f), from[2][0]), w8_on(w8_by(x, 0.96f) + w8_by(y, 0.28f), from[2][1]));
  return w8_by(a, 4.0f / 7.0f) + w8_by(b, 2.0f / 7.0f) + w8_by(c, 1.0f / 7.0f);
}

// How the face is stirred, and how much there is of the hazes, at places a few
// points apart.
void sonora_flare_stir(const uint32_t *restrict four, const uint32_t *restrict turned, const uint16_t *restrict far, const int16_t *restrict about, const uint16_t from[2][3][2], const struct haze *restrict hazes, int many, int n, int16_t *restrict x, int16_t *restrict y, int16_t *restrict haze) {
  const struct easing ease = w8_easing();
  for (int i = 0; i < n; i += 8) {
    const w8i half = (w8i)((w8u)w8_load((const int16_t *)far + i) >> 1);
    const w8i px = w8_by(w8_load(about + i), 0.772537f), py = w8_by(half, 0.386207f);
    w8_keep(x + i, w8_three(four, turned, ease, px, py, from[0]));
    w8_keep(y + i, w8_three(four, turned, ease, px, py, from[1]));
    for (int h = i; h < i + 8; h += 4) {
      const w4f r = (w4f){far[h], far[h + 1], far[h + 2], far[h + 3]} * (1.0f / 64.0f), a = (w4f){about[h], about[h + 1], about[h + 2], about[h + 3]} * (6.2831853f / 65536.0f);
      const w4f up = r - 652.0f, y = w4_max(up, w4(0.0f));
      w4f all = w4(0.0f);
      for (int k = 0; k < many; k++) {
        const struct haze *of = &hazes[k];
        const w4f dx = (a - of->at) * r - of->lean * y, dy = (y - of->up) * 0.9f;
        const w4f much = w4_max(1.0f - w4_sqrt(dx * dx + dy * dy) * of->over, w4(0.0f));
        all += much * much * of->much;
      }
      for (int k = 0; k < 4; k++) haze[h + k] = (int16_t)all[k];
    }
  }
}

// How hot the face is at eight points.
INLINE w8i face(const struct flare *restrict s, const uint32_t *restrict four, const uint32_t *restrict turned, struct easing ease, w8i a, w8i half, w8i wx, w8i wy) {
  const w8i plume = w8_three(four, turned, ease, w8_by(a, 0.662175f) + w8_times(wx, W8(1961)), w8_by(half, 0.331034f) + w8_times(wy, W8(1961)), s->plume);
  const w8i one = w8_ridge(w8_noise(turned, ease, w8_on(w8_by(half, 0.303448f) + w8_times(wy, W8(671)), s->one[1]), w8_on(w8_by(a, 0.606993f) + w8_times(wx, W8(671)), s->one[0])));
  const w8i two = w8_ridge(w8_noise(turned, ease, w8_on(w8_by(half, 0.703448f) + w8_times(wy, W8(877)), s->two[1]), w8_on(a + w8_by(a, 0.407121f) + w8_times(wx, W8(877)), s->two[0])));
  const w8i three = w8_ridge(w8_noise(turned, ease, w8_on(half + w8_by(half, 0.517241f) + w8_times(wy, W8(1290)), s->three[1]), w8_on(3 * a + w8_by(a, 0.034966f) + w8_times(wx, W8(1290)), s->three[0])));
  // (Half of it: there can be more than one.)
  const w8i web = w8_times(w8_times(one, one), W8(P15(0.225f)) + w8_by(two, 0.275f)) + w8_by(w8_times(w8_times(two, two), three), 0.175f);
  const w8i strong = w8_ease(w8_part(plume, 0.5f * ALL_NOISE, 0.22f * ALL_NOISE)), shade = w8_ease(w8_part(W8((int16_t)(0.42f * ALL_NOISE)) - plume, 0, 0.13f * ALL_NOISE));
  return W8(P14(0.27f)) + w8_by(web, 0.36f) + w8_times(strong, W8(P14(0.154f)) + w8_by(two, 0.143f)) - w8_by(shade, 0.065f);
}

// The corona over eight points, and the grass of jets: `over` is how far past
// the edge they are, and `fall` how much is left of what dies away in 40.
INLINE void corona(const struct flare *restrict s, w8i a, w8i over, w8i fall, w8i haze, w8i col[3], w8i hot[3]) {
  const w8i at = w8_least(w8_greatest((a >> 2) - w8(s->rays_from), w8(0)), w8(s->rays_many - 1));
  const struct fours ray = w8_four_from(s->rays, at);
  const w8i out = w8_greatest(over, w8(0));
  const w8i in_it = over > W8(-14 * 16);
  const w8i long_ = w8_from(s->fades, w8_least(w8_times(out, ray.b), W8(FADES_MOST))) & in_it, short_ = (w8_times(fall, ray.a) + haze) & in_it;
  for (int c = 0; c < 3; c++) col[c] += w8_times_by(short_, s->near[c]) + w8_times_by(long_, s->far[c]);
  const w8i low = (over > W8(-16)) & (over < W8(23 * 16));
  if (w8_some(low)) {
    // (All of it to a fifth of its height, and none at its top.)
    const w8i in = w8_ease(w8_up(w8_times(64 * w8_greatest(ray.c - over, w8(0)), ray.d), 3)) & low;
    for (int c = 0; c < 3; c++) hot[c] += w8_times_by(in, s->jet[c]);
  }
}

// An eruption over a stretch of a row.
static __attribute__((noinline)) void erupt(const struct flare *restrict s, const struct eruption *restrict e, const uint32_t *restrict four, const uint16_t *restrict far, const int16_t *restrict about, int from, int n, line col[3], line hot[3]) {
  const struct easing ease = w8_easing();
  const int first = (e->from > from ? e->from - from : 0) & ~7, last = e->to - from < n ? e->to - from : n;
  const w8i at = w8(e->at), top = w8(e->top), force = w8(e->force);
  const w8i most = w8((int)(e->tall * 1.35f) + 30 * 16);
  for (int i = first; i < last; i += 8) {
    const w8i half = (w8i)((w8u)w8_load((const int16_t *)far + i) >> 1), over = (half - W8(ARC / 2)) >> 1;
    // How far to one side of it, along the edge.
    const w8i aside = w8_least(w8_greatest(w8_load(about + i) - at, W8(-4095)), W8(4095));
    const w8i qx = w8_by(w8_times(8 * aside, half), 0.19634954f);
    const w8i in = (w8_size(qx) <= W8(210 * 16)) & (over <= most) & (over > W8(-14 * 16));
    if (!w8_some(in)) continue;
    const w8i y = w8_greatest(over, w8(0));
    const struct fours column = w8_four_from(e->column, w8_least(y >> 2, W8(COLUMN_MOST)));
    const w8i zx = qx - column.a;
    w8i heat = w8(0);
    // (Its noise comes to three quarters at the most, so there is nothing of
    // it past half its width again, but for how far it is pushed.)
    const w8i off = w8_size(zx), reach = w8_up(w8_times(8 * w8_least(w8_greatest(off - W8(18 * 16), w8(0)), W8(4095)), column.b), 5);
    if (w8_some((reach < W8(P14(1.42f))) & (y < top + W8(16 * 16)) & in)) {
      const w8i fx = w8_by(zx, 0.693333f), fy = w8_by(y, 0.472727f);
      const w8i curl = w8_noise(four, ease, w8_on(fx, e->curl[0][0]), w8_on(fy, e->curl[0][1])) - W8(16256);
      const w8i pushed = w8_size(zx + w8_times(w8_times(curl, W8(839)), column.c));
      const w8i body = w8_less(W8(FULL), w8_up(w8_times(8 * w8_least(pushed, W8(4095)), column.b), 5));
      if (w8_some((body > W8(P14(-0.42f))) & in)) {
        const w8i curl2 = w8_noise(four, ease, w8_on(fx, e->curl[1][0]), w8_on(fy, e->curl[1][1])) - W8(16256);
        const w8i lx = 3 * zx + w8_by(zx, 0.413333f) + w8_times(curl, W8(1961)), ly = y + w8_by(y, 0.6f) + w8_times(curl2, W8(1961)), mx = 2 * lx, my = 2 * ly;
        // (A fifth size would be finer than the screen: what it comes to on
        // the whole is added instead.)
        w8i boil = W8(524) + w8_by(w8_noise(four, ease, w8_on(lx >> 2, e->boil[0][0]), w8_on(ly >> 2, e->boil[0][1])), 16.0f / 31.0f);
        boil += w8_by(w8_noise(four, ease, w8_on(w8_by(lx, 0.4f) - w8_by(ly, 0.3f), e->boil[1][0]), w8_on(w8_by(lx, 0.3f) + w8_by(ly, 0.4f), e->boil[1][1])), 8.0f / 31.0f);
        boil += w8_by(w8_noise(four, ease, w8_on(w8_by(lx, 0.28f) - w8_by(ly, 0.96f), e->boil[2][0]), w8_on(w8_by(lx, 0.96f) + w8_by(ly, 0.28f), e->boil[2][1])), 4.0f / 31.0f);
        boil += w8_by(w8_noise(four, ease, w8_on(-w8_by(mx, 0.352f) - w8_by(my, 0.936f), e->boil[3][0]), w8_on(w8_by(mx, 0.936f) - w8_by(my, 0.352f), e->boil[3][1])), 2.0f / 31.0f);
        const w8i dens = w8_ease(w8_part(w8_more(body, w8_by(boil, 0.75f * 32768.0f / ALL_NOISE) - W8(P14(0.78f))), 0, 14746));
        const w8i below = w8_least(w8_greatest(top - y - w8_times(boil, W8(742)) + W8(368), w8(0)), W8(1200));
        const w8i there = w8_times(dens, w8_ease(4 * w8_least(w8_times(16 * below, column.d), W8(8191)))) & in;
        if (w8_some(there > W8(64))) {
          const w8i tear = w8_ridge(w8_noise(four, ease, w8_on(2 * zx - w8_by(zx, 0.222222f) + w8_times(curl, W8(671)), e->tear[0]), w8_on(w8_by(y, 0.470588f) + w8_times(curl2, W8(671)), e->tear[1])));
          const w8i much = W8(P14(0.4f)) + w8_by(boil, 0.375f * 32768.0f / ALL_NOISE) + w8_by(w8_times(tear, tear), 0.25f);
          heat = w8_times(w8_times(w8_times(much, there), W8(P14(1.408f)) - w8_by(column.c, 0.62f)), force);
        }
      }
    }
    if (e->blast > 0 && w8_some((y < W8(90 * 16)) & (w8_size(qx) < W8(190 * 16)))) {
      int16_t to[8];
      for (int h = 0; h < 2; h++) {
        const w4f ax = (w4f){qx[4 * h], qx[4 * h + 1], qx[4 * h + 2], qx[4 * h + 3]} * e->wide, ay = (w4f){over[4 * h], over[4 * h + 1], over[4 * h + 2], over[4 * h + 3]} * (1.0f / 240.0f);
        const w4f v = w4_exp(-w4_sqrt(ax * ax + ay * ay)) * (float)e->blast;
        for (int k = 0; k < 4; k++) to[4 * h + k] = (int16_t)v[k];
      }
      heat += w8_load(to);
    }
    const w8i up = w8_ease(w8_part(over, -224, 224));
    heat = w8_times(heat, up) & in;
    if (w8_some(heat > W8(P14(0.02f)))) {
      const w8i by = 2 * w8_least(heat >> 4, W8(HEAT_MOST));
      const struct fours a = w8_four_from(s->heat, by), b = w8_four_from(s->heat, by + 1);
      w8_keep(col[0] + i, w8_load(col[0] + i) + a.a), w8_keep(col[1] + i, w8_load(col[1] + i) + a.b), w8_keep(col[2] + i, w8_load(col[2] + i) + a.c);
      w8_keep(hot[0] + i, w8_more(w8_load(hot[0] + i), b.a)), w8_keep(hot[1] + i, w8_more(w8_load(hot[1] + i), b.b)), w8_keep(hot[2] + i, w8_more(w8_load(hot[2] + i), b.c));
    }
  }
}

// What eight points have of what is given for every fourth, above and below.
INLINE w8i w8_stirred(const int16_t *restrict above, const int16_t *restrict below, w8i down) {
  const w8i between = {0, 8192, 16384, 24576, 0, 8192, 16384, 24576};
#ifdef __ARM_NEON
  const int16x4_t a = vld1_s16(above), v = vadd_s16(a, vqrdmulh_s16(vsub_s16(vld1_s16(below), a), vget_low_s16(Q16(down))));
  const w8i one = (w8i)vcombine_s16(vdup_lane_s16(v, 0), vdup_lane_s16(v, 1)), other = (w8i)vcombine_s16(vdup_lane_s16(v, 1), vdup_lane_s16(v, 2));
#else
  const w8i v = w8_mix(w8_load(above), w8_load(below), down);
  const w8i one = {v[0], v[0], v[0], v[0], v[1], v[1], v[1], v[1]}, other = {v[1], v[1], v[1], v[1], v[2], v[2], v[2], v[2]};
#endif
  return w8_mix(one, other, between);
}

// What an eruption throws.
static __attribute__((noinline)) void thrown(const struct gob *restrict g, const uint16_t *restrict far, const int16_t *restrict about, int from, int n, line col[3], line hot[3]) {
  const int first = (g->from > from ? g->from - from : 0) & ~7, last = g->to - from < n ? g->to - from : n;
  const w4f ux = w4(g->way[0]), uy = w4(g->way[1]);
  for (int i = first; i < last; i += 8) {
    int16_t off[8], glow[8] __attribute__((aligned(16)));
    int some = 0;
    for (int h = 0; h < 8; h += 4) {
      const w4f r = w4_of_whole(far + i + h) * (1.0f / 64.0f), a = w4_of_half(about + i + h) * (6.2831853f / 65536.0f);
      const w4f ex = (a - g->at) * r - g->aside, ey = r - g->up;
      const w4f u = ex * ux + ey * uy, v = ey * ux - ex * uy;
      const w4f long_ = w4_least(w4(0.0f), u) * g->back + w4_max(u, w4(0.0f));
      const w4f far_off = w4_sqrt(long_ * long_ + v * v) - g->round;
      some |= w4_some(far_off < 19.0f);
      w4_keep_part(glow + h, w4_exp(w4_max(far_off, w4(0.0f)) * (-1.0f / 4.5f)));
      w4_keep_part(off + h, far_off * (1.0f / 32.0f));
    }
    if (!some) continue;
    const w8i much = w8_load(glow), at = w8_load(off);
    for (int c = 0; c < 3; c++) if (g->glow[c]) w8_keep(col[c] + i, w8_load(col[c] + i) + w8_times_by(much, g->glow[c]));
    if (w8_some(at < W8(1229))) {
      const w8i in = w8_ease(w8_part(W8(1229) - at, 0, 2458));
      for (int c = 0; c < 3; c++) w8_keep(hot[c] + i, w8_more(w8_load(hot[c] + i), w8_times_by(in, g->hot[c])));
    }
  }
}

// How hot the face is along a row: how far out and round its points are, how
// much hotter it is by its edge, how it is stirred above and below at every
// fourth point, and how far between them the row is.
void sonora_flare_face(const struct flare *restrict s, const uint32_t *restrict four, const uint32_t *restrict turned, const uint16_t *restrict far, const int16_t *restrict about, const int16_t *restrict edge, const int16_t *const restrict stir[4], int part, int n, int16_t *restrict heat) {
  const struct easing ease = w8_easing();
  const w8i down = w8(part);
  for (int i = 0; i < n; i += 8) {
    const w8i half = (w8i)((w8u)w8_load((const int16_t *)far + i) >> 1);
    w8i h = w8(0);
    if (w8_some(half < W8(ARC / 2 + 4 * 32))) h = face(s, four, turned, ease, w8_load(about + i), half, w8_stirred(stir[0] + i / 4, stir[1] + i / 4, down), w8_stirred(stir[2] + i / 4, stir[3] + i / 4, down)) + w8_load(edge + i);
    w8_keep(heat + i, h);
  }
}

// A row: how far out and round its points are, how hot the face is there, and
// what is left of what dies away in 40 past it; how much there is of the hazes
// above and below, at every fourth point, and how far between them the row is;
// and how low it burns under words, if it does anywhere.
void sonora_flare(const struct stage *restrict stage, const struct bound *restrict bound, const struct flare *restrict s, const uint32_t *restrict four, const uint16_t *restrict far, const int16_t *restrict about, const int16_t *restrict heat, const int16_t *restrict fall, const int16_t *const restrict haze[2], int part, const int16_t *restrict hush, const struct speck *restrict stars, int many_stars, const struct eruption *restrict eruptions, int many, const struct gob *restrict gobs, int many_gobs, int points, uint8_t *restrict rgba) {
  const struct easing ease = w8_easing();
  const w8i down = w8(part);
  for (int from = 0; from < points; from += AT_ONCE) {
    const int n = points - from < AT_ONCE ? points - from : AT_ONCE;
    line col[3], hot[3];
    // Which eights are shown as they are looked up, a byte for each.
    uint8_t done[AT_ONCE / 8] = {0};
    int outside = 0;
    for (int i = 0; i < n; i += 8) {
      const int j = from + i;
      const w8i half = (w8i)((w8u)w8_load((const int16_t *)far + j) >> 1), a = w8_load(about + j), over = (half - W8(ARC / 2)) >> 1;
      const int past = w8_some(over > W8(-14 * 16));
      w8i c[3] = {w8(s->ground[0]), w8(s->ground[1]), w8(s->ground[2])}, h[3] = {w8(0), w8(0), w8(0)};
      if (w8_some(over < W8(4 * 16))) {
        const w8i at = w8_least(w8_greatest(w8_load(heat + j) >> 4, w8(0)), W8(FACE_MOST));
        const int lowest = hush ? hush[j + 7] : 32767, same = !hush || (hush[j] == lowest && (lowest == 32767 || lowest == s->low));
        if (!past && same) {
          const uint32_t *shown = lowest == 32767 ? s->face : s->hushed;
          uint32_t of[4], *to = (uint32_t *)(rgba + 4 * j);
          w8_apart(at, of);
          for (int k = 0; k < 4; k++) to[2 * k] = shown[of[k] & 0xffff], to[2 * k + 1] = shown[of[k] >> 16];
          done[i / 8] = 1;
          continue;
        }
        const struct fours x = w8_four_from(s->parts, 2 * at), z = w8_four_from(s->parts, 2 * at + 1);
        const w8i parts[6] = {x.a, x.b, x.c, z.a, z.b, z.c};
        if (past) {
          // Where it ends, which flickers.
          const w8i lick = w8_noise(four, ease, w8_on((w8i)(5 * (w8u)a) + w8_by(a, 0.644930f), s->lick[0]), (w8u)w8((int16_t)s->lick[1])) - W8(16256);
          const w8i in = w8_ease(w8_part(w8_times(lick, W8(55)) - over, -19, 38));
          for (int k = 0; k < 3; k++) c[k] = w8_mix(c[k], parts[k], in), h[k] = w8_times(parts[3 + k], in);
        } else {
          for (int k = 0; k < 3; k++) c[k] = parts[k], h[k] = parts[3 + k];
        }
      }
      if (past) corona(s, a, over, w8_load(fall + j), w8_stirred(haze[0] + j / 4, haze[1] + j / 4, down), c, h), outside = 1;
      for (int k = 0; k < 3; k++) w8_keep(col[k] + i, c[k]), w8_keep(hot[k] + i, h[k]);
    }
    if (outside) {
      for (int k = 0; k < many; k++) erupt(s, &eruptions[k], four, far + from, about + from, from, n, col, hot);
      for (int k = 0; k < many_gobs; k++) thrown(&gobs[k], far + from, about + from, from, n, col, hot);
    }
    for (int i = 0; i < n; i += 8) {
      if (done[i / 8]) continue;
      w8i c[3] = {w8_load(col[0] + i), w8_load(col[1] + i), w8_load(col[2] + i)}, h[3] = {w8_load(hot[0] + i), w8_load(hot[1] + i), w8_load(hot[2] + i)};
      if (hush) {
        const w8i much = w8_load(hush + from + i), dim = W8(P15(0.5499f)) + w8_by(much, 0.45f);
        for (int k = 0; k < 3; k++) c[k] = w8_times(c[k], dim), h[k] = w8_times(h[k], much);
      }
      for (int k = 0; k < many_stars; k++) {
        const int at = stars[k].at - from - i;
        if (at < 0 || at > 7) continue;
        h[0][at] += (int16_t)(stars[k].much * 0.9f), h[1][at] += (int16_t)(stars[k].much * 0.85f), h[2][at] += (int16_t)(stars[k].much * 0.8f);
      }
      w8_put(stage->shown, bound, c, h, rgba + 4 * (from + i));
    }
  }
}
