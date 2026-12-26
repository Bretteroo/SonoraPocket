// SPDX-License-Identifier: AGPL-3.0-only

// The rows of chiffon (../src/pictures/chiffon.rs says how they are laid out).
// Angles are told in 65536ths of a round, how far a point is from the middle
// of a veil in 64ths of one of Sonora's, and how steep a veil stands so that
// 4096 is as steep as it may be to catch any light.

#include "eights.h"

// A wave that is near enough to the sine for the weave: a quarter of it.
INLINE w8i w8_wave(w8i angle) { return w8_times(angle, W8(32767) - w8_absolute(angle)); }

// What a veil is by how far along it a point is alone: where its middle is and
// half how wide it is, one over that, how much its finest folds stand out, and
// where each of its three folds begins.
#define ALONG 8
#ifdef __ARM_NEON
INLINE void w8_turned(w8i e[8]) {
  int16x8x2_t a = vtrnq_s16(Q16(e[0]), Q16(e[1])), b = vtrnq_s16(Q16(e[2]), Q16(e[3])), c = vtrnq_s16(Q16(e[4]), Q16(e[5])), d = vtrnq_s16(Q16(e[6]), Q16(e[7]));
#define PAIR(x, y, n) vtrnq_s32(vreinterpretq_s32_s16(x.val[n]), vreinterpretq_s32_s16(y.val[n]))
  const int32x4x2_t p = PAIR(a, b, 0), q = PAIR(a, b, 1), r = PAIR(c, d, 0), s = PAIR(c, d, 1);
#undef PAIR
#define HALVES(x, y, n, part) (w8i)vcombine_s32(vget_##part##_s32(x.val[n]), vget_##part##_s32(y.val[n]))
  e[0] = HALVES(p, r, 0, low), e[1] = HALVES(q, s, 0, low), e[2] = HALVES(p, r, 1, low), e[3] = HALVES(q, s, 1, low);
  e[4] = HALVES(p, r, 0, high), e[5] = HALVES(q, s, 0, high), e[6] = HALVES(p, r, 1, high), e[7] = HALVES(q, s, 1, high);
#undef HALVES
}
#else
INLINE void w8_turned(w8i e[8]) {
  w8i of[8];
  for (int i = 0; i < 8; i++) for (int k = 0; k < 8; k++) of[i][k] = e[k][i];
  memcpy(e, of, sizeof of);
}
#endif

// What is kept of a veil at every eighth point of a row: how far that is from
// its middle, half how wide it is there, how steep its broadest folds stand,
// how much it would shine, how far from the middle to the edge it is (in
// 4096ths), where the two finer folds begin, and how much the finest stand
// out. (Where in those a point is would go round too quickly to be kept.)
enum { OFF, HALF, BROAD, SHINE, ACROSS, SECOND, THIRD, FINEST, KEPT };

// `x` is how far along the veil each of these is, in places of `along`, of
// which there are `places`, and `y`, `down` how far across it and how much
// more each time. `sun` is how much of the sun's light comes to each.
void sonora_chiffon_nodes(const int16_t (*restrict along)[ALONG], int places, struct even x, float y, float down, const int16_t *restrict sun, int n, int apart, int16_t *restrict out) {
  for (int i = 0; i < n; i += 8) {
    w8i e[8];
    for (int k = 0; k < 8; k++) {
      const int32_t at = (int32_t)((uint32_t)x.at + (uint32_t)x.on * (uint32_t)(i + k));
      const int place = at < 0 ? 0 : at >> 16 > places - 2 ? places - 2 : at >> 16;
      const w8i here = w8_load(along[place]);
      e[k] = here + w8_times_by(w8_load(along[place + 1]) - here, (int16_t)(at >> 1 & 32767));
    }
    w8_turned(e);
    const w4f to = y + down * ((float)i + (w4f){0, 1, 2, 3});
    const w8i off = w8_less(w8_fixed(to, to + 4.0f * down, 6), e[0]);
    const w8i across = w8_times(w8_more(off, off), e[2]);
    const w8i first = e[4] + 7 * across + w8_by(across, 0.894113f);
#define KEEP(what, v) w8_keep(out + (what) * apart + i, v)
    KEEP(OFF, off), KEEP(HALF, e[1]);
    KEEP(BROAD, w8_by(w8_cosine(first), 0.395833f));
    KEEP(SHINE, w8_times(W8(P14(0.45)) + w8_by(w8_cosine(first - W8(9083)), 0.55f), W8(P15(0.504)) + w8_by(w8_load(sun + i), 0.336f)));
    KEEP(ACROSS, across), KEEP(SECOND, e[5]), KEEP(THIRD, e[6]), KEEP(FINEST, e[3]);
#undef KEEP
  }
}

// What there is for every other one of eight, and halfway between those: of
// numbers that may come round, as angles do.
INLINE w8i w8_halves(const int16_t *v) {
#ifdef __ARM_NEON
  const int16x4_t here = vld1_s16(v);
  const int16x4x2_t both = vzip_s16(here, vsra_n_s16(here, vsub_s16(vld1_s16(v + 1), here), 1));
  return (w8i)vcombine_s16(both.val[0], both.val[1]);
#else
  return EIGHT((int16_t)(v[i / 2] + (i % 2 ? (int16_t)(v[i / 2 + 1] - v[i / 2]) >> 1 : 0)));
#endif
}

// How a veil is folded in a row, `down` of the way between two that are kept:
// at every fourth point, how steep it stands and how much there is of it to
// look through, which are put down in twos. `ridged` says of every eight
// points whether any of them may catch the light. There are `n` places in a
// row of what is kept, and the last four of those are not asked for.
void sonora_chiffon_folds(const int16_t *restrict upper, const int16_t *restrict lower, int16_t down, int n, int16_t (*restrict folds)[4], uint8_t *restrict ridged) {
  int16_t kept[5][n + 8];
  static const uint8_t which[5] = {BROAD, ACROSS, SECOND, THIRD, FINEST};
  for (int k = 0; k < 5; k++) w8_rows_between(upper + which[k] * n, lower + which[k] * n, down, n, kept[k]), w8_keep(kept[k] + n, w8(0));
  w8i was = w8(0);
  for (int e = 0; e < n; e += 4) {
    if (e + 8 <= n) {
      // Where the veil is nowhere near, nothing of this is asked for. (The
      // eight points before the first of these ask for it, too, and it may be
      // twenty of Sonora's nearer there.)
      const w8i above = w8_load(upper + HALF * n + e) - w8_absolute(w8_load(upper + OFF * n + e)), below = w8_load(lower + HALF * n + e) - w8_absolute(w8_load(lower + OFF * n + e));
      if (!w8_some(w8_greatest(above, below) > W8(-1300))) {
        if (e) memset(ridged + e - 4, 1, 4);
        was = w8(0);
        continue;
      }
    }
    const w8i across = w8_halves(kept[1] + e);
    const w8i second = w8_halves(kept[2] + e) + 18 * across + w8_by(across, 0.589417f), third = w8_halves(kept[3] + e) + 38 * across + w8_by(across, 0.197213f);
    const w8i steep = w8_halves(kept[0] + e) + w8_by(w8_cosine(second), 0.354167f) + w8_times(w8_cosine(third), w8_halves(kept[4] + e));
    const w8i thick = W8(P15(0.34)) + w8_by(w8_ease(w8_part(w8_absolute(steep), 2048, 11605)), 0.66f);
#ifdef __ARM_NEON
    const int32x4x2_t twos = vzipq_s32((int32x4_t)steep, (int32x4_t)thick);
    vst1q_s16(folds[e], (int16x8_t)twos.val[0]), vst1q_s16(folds[e + 2], (int16x8_t)twos.val[1]);
    const w8i one = (w8i)vextq_s16(Q16(was), Q16(steep), 1), two = (w8i)vextq_s16(Q16(was), Q16(steep), 2);
#else
    for (int i = 0; i < 4; i++) folds[e + i][0] = steep[2 * i], folds[e + i][1] = steep[2 * i + 1], folds[e + i][2] = thick[2 * i], folds[e + i][3] = thick[2 * i + 1];
    const w8i one = {was[1], was[2], was[3], was[4], was[5], was[6], was[7], steep[0]}, two = {was[2], was[3], was[4], was[5], was[6], was[7], steep[0], steep[1]};
#endif
    if (e) {
      // (Every other one of these is about eight points, from its own on.)
      const w8i flat = (w8_least(w8_least(was, one), two) < W8(4098)) & (w8_greatest(w8_greatest(was, one), two) > W8(-4098));
      const w8b of = w8_low((w8u)w8_sides(flat, flat).a);
      memcpy(ridged + e - 4, &of, 4);
    }
    was = steep;
  }
}

// What of a veil there is in a row: at every eighth point, how far from its
// middle that is, half how wide it is, and how much it shines, `down` of the
// way from one kept row to the next; and of every eight points whether they
// are on it (1), about its edge (2), or neither.
void sonora_chiffon_edges(const int16_t *restrict upper, const int16_t *restrict lower, int n, int16_t down, int16_t *restrict out, uint8_t *restrict on) {
  static const uint8_t which[3] = {OFF, HALF, SHINE};
  for (int k = 0; k < 3; k++) w8_rows_between(upper + which[k] * n, lower + which[k] * n, down, n, out + k * n);
  const int16_t *off = out, *half = out + n;
  for (int i = 0; i + 8 < n; i += 8) {
    const w8i in = w8_load(half + i) - w8_absolute(w8_load(off + i)), next = w8_load(half + i + 1) - w8_absolute(w8_load(off + i + 1));
    const w8i most = w8_greatest(in, next) > W8(-83), least = w8_least(in, next) > W8(282);
    // (Two less one, where all of it is well inside.)
    const w8b state = w8_low((w8u)((most & 2) + (most & least)));
    memcpy(on + i, &state, 8);
  }
}

// One veil: the color it takes away, that of its shine, and where in its weave
// the row is.
struct veil { int16_t takes[4], light[4]; struct even x, y; };
// And what of it there is in the row, with the row's own light, and what
// shines of all the veils.
struct cloth { const int16_t (*folds[2])[4]; const uint8_t *ridged[2]; const int16_t *off, *half, *shine; const uint8_t *on; int16_t *col, *all; int n; };

// What two rows of folds have at eight points, halfway from the one to the
// other: how steep, and how much there is to look through.
INLINE struct pairs w8_folds(const int16_t *upper, const int16_t *lower) {
  const w8i part = {0, 8192, 16384, 24576, 0, 8192, 16384, 24576};
#ifdef __ARM_NEON
  const int16x8_t at = vhaddq_s16(vld1q_s16(upper), vld1q_s16(lower));
  const int16x4_t a = vget_low_s16(at), b = vget_high_s16(at);
#define FROM(p, q, r, s) ({ const int16x4_t middle_ = vdup_lane_s16(p, q); const w8i here_ = (w8i)vcombine_s16(vdup_lane_s16(p, (q) - 1), middle_); here_ + w8_times((w8i)vcombine_s16(middle_, vdup_lane_s16(r, s)) - here_, part); })
  return (struct pairs){FROM(a, 1, b, 0), FROM(a, 3, b, 2)};
#undef FROM
#else
  int16_t at[8];
  for (int k = 0; k < 8; k++) at[k] = (int16_t)((upper[k] + lower[k]) >> 1);
#define FROM(p, q, r) ({ const w8i here_ = {at[p], at[p], at[p], at[p], at[q], at[q], at[q], at[q]}, next_ = {at[q], at[q], at[q], at[q], at[r], at[r], at[r], at[r]}; here_ + w8_times(next_ - here_, part); })
  return (struct pairs){FROM(0, 1, 4), FROM(2, 3, 6)};
#undef FROM
#endif
}
// How much light it catches, as steep as that.
INLINE w8i w8_flat(w8i steep) { return W8(32767) - w8_ease(w8_absolute(w8_lift(steep, 3))); }

// Eight points about the edge of a veil.
static __attribute__((noinline)) void edge(const struct veil *restrict s, const struct cloth *restrict c, int e) {
  const int i = 8 * e;
  const w8i weave = w8_times(2 * w8_wave(w8_even(s->x, w8_even_by(s->x), i)), 2 * w8_wave(w8_even(s->y, w8_even_by(s->y), i)));
  const struct pairs fold = w8_folds(c->folds[0][e], c->folds[1][e]);
  const int16_t *off = c->off;
  // (Its edges bend a little between two places. Before the first there is
  // none, so there it is taken to bend as it does next.)
  const int before = e ? off[e - 1] : 3 * (off[0] - off[1]) + off[2];
  const w8i a = w8_eighth(off, e) + w8_times_by(w8_bow, (int16_t)((off[e] + off[e + 1] - before - off[e + 2]) >> 2));
  const w8i d = w8_eighth(c->half, e) - w8_absolute(a);
  const w8i in = w8_ease(w8_part(d, -51, 102)), hem = w8_ease(w8_part(W8(154) - w8_absolute(d - W8(115)), 0, 122));
  const w8i much = w8_times(w8_more(w8_times(fold.b, W8(P15(0.684)) + w8_by(weave, 0.144f)), w8_by(hem, 0.3f)), in);
  const w8i lit = w8_times(w8_times(w8_flat(fold.a), w8_eighth(c->shine, e)), in);
  for (int k = 0; k < 3; k++) {
    w8i of = w8_load(c->col + k * c->n + i);
    of -= w8_times(of, w8_times_by(much, s->takes[k]));
    w8_keep(c->col + k * c->n + i, of + w8_times(w8(s->light[k]) - of, lit));
  }
  w8_keep(c->all + i, w8_load(c->all + i) + (lit >> 2));
}

// Those from one on that are all on it, and how far they go.
static __attribute__((noinline)) int inner(const struct veil *restrict s, const struct cloth *restrict c, int e) {
  const w8i whole = W8(32767), plain = W8(P15(0.684)), woven = W8(P15(0.576));
  w8i x = w8_even(s->x, w8_even_by(s->x), 8 * e), y = w8_even(s->y, w8_even_by(s->y), 8 * e);
  const w8i x_on = w8((int)(8 * (uint32_t)s->x.on + 32768) >> 16), y_on = w8((int)(8 * (uint32_t)s->y.on + 32768) >> 16);
  const w4h takes = w4_halves(s->takes), light = w4_halves(s->light);
  const int16_t (*upper)[4] = c->folds[0], (*lower)[4] = c->folds[1];
  const int next = 2 * c->n;
  int16_t *col = c->col + 8 * e;
  for (; c->on[e] == 1; e++, col += 8) {
    // (The waves are a quarter of what they are: the rest is in `woven`.)
    const w8i weave = w8_times(w8_times(x, whole - w8_absolute(x)), w8_times(y, whole - w8_absolute(y)));
    x += x_on, y += y_on;
    const struct pairs fold = w8_folds(upper[e], lower[e]);
    const w8i much = w8_times(fold.b, plain + w8_times(weave, woven));
    int16_t *to[3] = {col, (int16_t *)((char *)col + next), (int16_t *)((char *)col + 2 * next)};
    w8i r = w8_load(to[0]), g = w8_load(to[1]), b = w8_load(to[2]);
    r -= w8_times(r, w8_times_of(much, takes, 0)), g -= w8_times(g, w8_times_of(much, takes, 1)), b -= w8_times(b, w8_times_of(much, takes, 2));
    if (c->ridged[0][e] | c->ridged[1][e]) {
      const w8i steep = w8_absolute(w8_lift(fold.a, 3)), square = w8_times(steep, steep);
      const w8i lit = w8_times(whole - square - 2 * w8_times(square, whole - steep), w8_eighth(c->shine, e));
      r += w8_times(w8_all(light, 0) - r, lit), g += w8_times(w8_all(light, 1) - g, lit), b += w8_times(w8_all(light, 2) - b, lit);
      w8_keep(c->all + 8 * e, w8_load(c->all + 8 * e) + (lit >> 2));
    }
    w8_keep(to[0], r), w8_keep(to[1], g), w8_keep(to[2], b);
  }
  return e;
}

// Lays a veil over a row's light, and adds to `all` what shines. (After the
// last eight points of a row, `on` says that there are none.)
void sonora_chiffon_veil(const struct veil *restrict s, const struct cloth *restrict c) {
  for (int e = 0; e < c->n / 8; e++) {
    if (c->on[e] == 1) e = inner(s, c, e);
    if (c->on[e] == 2) edge(s, c, e);
  }
}

// The light behind all of them, between two colors by how much of the sun
// there is, given at every eighth point.
void sonora_chiffon_ground(const int16_t cold[3], const int16_t warm[3], const int16_t *restrict sun, int n, int16_t *restrict col) {
  for (int i = 0; i < n; i += 8) {
    const w8i much = w8_eighth(sun, i / 8);
    for (int c = 0; c < 3; c++) w8_keep(col + c * n + i, w8(cold[c]) + w8_times_by(much, (int16_t)(warm[c] - cold[c])));
  }
}

// `bright` is how much of what shines goes to white, at every eighth point.
// From `from` on there is `much` of `over` laid over the row, if there is any.
void sonora_chiffon(const uint8_t *restrict shown, const struct bound *restrict bound, const int16_t *restrict light, const int16_t *restrict all, const int16_t *restrict bright, const int16_t over[3], const int16_t *restrict much, int from, int n, uint8_t *restrict rgba) {
  const w8i none[3] = {w8(0), w8(0), w8(0)};
  for (int i = 0; i < n; i += 8) {
    w8i col[3] = {w8_load(light + i), w8_load(light + n + i), w8_load(light + 2 * n + i)};
    const w8i shine = w8_times(w8_load(all + i), w8_eighth(bright, i / 8));
    for (int c = 0; c < 3; c++) col[c] += w8_times(W8(FULL) - col[c], shine);
    if (i >= from) for (int c = 0; c < 3; c++) col[c] = w8_mix(col[c], w8(over[c]), w8_load(much + i));
    w8_put(shown, bound, col, none, rgba + 4 * i);
  }
}
