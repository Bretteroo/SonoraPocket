// SPDX-License-Identifier: AGPL-3.0-only

// The rows of loxodrome (../src/pictures/loxodrome.rs says how they are laid
// out).

#include "eights.h"

struct loxodrome {
  // The first pole, from the row's first point, across and down; the second;
  // how far apart points are, and one over how far apart the poles are.
  float ax, ay, bx, by, step, over;
  // How far the two sets of lines have turned, in windings.
  float u, v;
  // The point from which on the angle has come round, and from which to which
  // there is anything of the light of either pole.
  int32_t round, near[2][2];
  // How far the light has run along each, and whether a line that is counted
  // even is odd.
  uint16_t run_u, run_v;
  int32_t odd;
  // The dark, the poles' own light, and the inks: three along one set and
  // three along the other, the last of the one being the first of the other.
  float ground[3], first[3], second[3], ink[5][3];
};

// How many windings a radian round makes, and one of the logarithm.
#define M 13.0f
#define N 8.0f
#define U_ROUND (M / TAU)
#define U_OUT (2.4f * 0.42f * M / TAU)
#define V_ROUND (N / TAU)
#define V_OUT (-2.4f * 0.95f * N / TAU)
// How wide a winding is where a unit is one of the screen's: TAU / (M *
// sqrt(1 + 2.4 * 2.4 * 0.42 * 0.42)), and that of the other set to it.
#define U_WIDE 0.340382f
#define V_WIDE 0.926816f
// How far off a line a point is is told in 512ths of how wide the line is, and
// the shape of one is known at 32 places to that, up to so many. Past the
// last of `CORE` there is nothing but the glow about it.
#define WIDTHS 256.0f
#define SHAPES 1024
#define CORE (3 * 512)

// What is soft, at every eighth point of a row: how wide a winding is, the
// ground's light, and the inks. Of the first two it has the number there, how
// much more it is at the next, and how much it bends between them; of the
// inks the first two.
#define SOFT 24
#ifdef __ARM_NEON
INLINE w4h w4_low(w4i x) { return (w4h)vmovn_s32((int32x4_t)x); }
INLINE w4h w8_first(w8i x) { return (w4h)vget_low_s16(Q16(x)); }
INLINE w4h w8_last(w8i x) { return (w4h)vget_high_s16(Q16(x)); }
// Four numbers for each of four places in a row of them, one after another.
INLINE void w4_keep_across(int16_t *to, int apart, w4h a, w4h b, w4h c, w4h d) {
  const int16x4x4_t all = {{(int16x4_t)a, (int16x4_t)b, (int16x4_t)c, (int16x4_t)d}};
  vst4_lane_s16(to, all, 0), vst4_lane_s16(to + apart, all, 1), vst4_lane_s16(to + 2 * apart, all, 2), vst4_lane_s16(to + 3 * apart, all, 3);
}
#else
INLINE w4h w4_low(w4i x) { return (w4h){(int16_t)x[0], (int16_t)x[1], (int16_t)x[2], (int16_t)x[3]}; }
INLINE w4h w8_first(w8i x) { return (w4h){x[0], x[1], x[2], x[3]}; }
INLINE w4h w8_last(w8i x) { return (w4h){x[4], x[5], x[6], x[7]}; }
INLINE void w4_keep_across(int16_t *to, int apart, w4h a, w4h b, w4h c, w4h d) {
  for (int i = 0; i < 4; i++, to += apart) to[0] = a[i], to[1] = b[i], to[2] = c[i], to[3] = d[i];
}
#endif
void sonora_loxodrome_soft(const struct loxodrome *restrict s, int nodes, int16_t (*restrict soft)[SOFT]) {
  int16_t kept[10][nodes + 12];
  for (int i = 0; i < nodes + 3; i += 4) {
    const w4f at = (float)(8 * (i - 1)) + (w4f){0, 8, 16, 24};
    const w4f ax = s->ax + at * s->step, bx = s->bx + at * s->step;
    const w4f aa = ax * ax + s->ay * s->ay, bb = bx * bx + s->by * s->by;
    const w4f ra = w4_sqrt(aa), rb = w4_sqrt(bb), size = ra * rb * s->over;
    const w4f wide = 0.5f + 1.1f * w4_smoothstep(w4(20.0f), w4(150.0f), size);
    const w4f near = w4_exp(ra * (-1.0f / 17.0f)), far = w4_exp(rb * (-1.0f / 17.0f));
    const w4f out = 0.5f * w4_log(aa * w4_over(bb)), half = out * w4_over(1.0f + w4_abs(out));
    const w4f low = w4_least(1.0f + half, w4(1.0f)), high = w4_greatest(half, w4(0.0f));
    w4f all[10] = {w4_least(size * w4_over(wide) * (U_WIDE * WIDTHS), w4(32000.0f))};
    for (int c = 0; c < 3; c++) {
      all[1 + c] = s->ground[c] + s->first[c] * near + s->second[c] * far;
      all[4 + c] = s->ink[0][c] + (s->ink[1][c] - s->ink[0][c]) * low + (s->ink[2][c] - s->ink[1][c]) * high;
      all[7 + c] = s->ink[2][c] + (s->ink[3][c] - s->ink[2][c]) * low + (s->ink[4][c] - s->ink[3][c]) * high;
    }
    for (int k = 0; k < 10; k++) w4_keep_round((uint16_t *)kept[k] + i, all[k]);
  }
  for (int i = 0; i < nodes; i += 4) {
    // (The inks go in what is left of the first four: three beside the
    // ground, one after it, and the rest at the end with how much more each
    // is at the next.)
#define AT(k, on) w4_halves(kept[k] + i + 1 + (on))
#define MORE(k) (AT(k, 1) - AT(k, 0))
#define BEND(k) ((AT(k, 0) - AT(k, -1) - (AT(k, 2) - AT(k, 1))) >> 2)
    for (int k = 0; k < 4; k++) w4_keep_across(soft[i] + 4 * k, SOFT, AT(k, 0), MORE(k), BEND(k), AT(4 + k, 0));
    w4_keep_across(soft[i] + 16, SOFT, AT(8, 0), AT(9, 0), MORE(4), MORE(5));
    w4_keep_across(soft[i] + 20, SOFT, MORE(6), MORE(7), MORE(8), MORE(9));
#undef AT
#undef MORE
#undef BEND
  }
}

// Where the windings are at every eighth point: for each set the part of one,
// how much more of one it is at each point after that, and how much it bends;
// and the same of the windings in 256ths, by which they are counted. In what
// is left there is how far along the light that runs is.
#define WINDS 16
struct winds { w8i part, which; };
INLINE struct winds w8_winds(w4h part, w4h which) {
  const w8i on = {0, 1, 2, 3, 4, 5, 6, 7}, bent = {0, 7, 12, 15, 16, 15, 12, 7};
  const w8i ramp = {0, 4096, 8192, 12288, 16384, 20480, 24576, 28672}, bump = {0, 3584, 6144, 7680, 8192, 7680, 6144, 3584};
  const w8i at = w8_all(part, 0) + on * w8_all(part, 1) + bent * w8_all(part, 2);
  const w8i all = w8_all(which, 0) + w8_times_of(ramp, which, 1) + w8_times_of(bump, which, 2);
  return (struct winds){at, (all - (w8i)((w8u)at >> 8)) >> 8};
}

// One of sixteen numbers, the lower and the upper byte of each apart.
struct few { uint8_t low[16], high[16]; };
#ifdef __ARM_NEON
struct few_kept { uint8x8x2_t low, high; };
INLINE struct few_kept w8_few(const struct few *few) { return (struct few_kept){{{vld1_u8(few->low), vld1_u8(few->low + 8)}}, {{vld1_u8(few->high), vld1_u8(few->high + 8)}}}; }
INLINE w8i w8_of_few(struct few_kept few, w8i at) {
  const uint8x8_t n = vmovn_u16((uint16x8_t)at);
  const uint8x8x2_t both = vzip_u8(vtbl2_u8(few.low, n), vtbl2_u8(few.high, n));
  return (w8i)vcombine_u8(both.val[0], both.val[1]);
}
#else
#define few_kept few
INLINE struct few w8_few(const struct few *few) { return *few; }
INLINE w8i w8_of_few(struct few few, w8i at) { w8i out; for (int i = 0; i < 8; i++) out[i] = (int16_t)(few.low[at[i] & 15] | few.high[at[i] & 15] << 8); return out; }
#endif

// `upper` and `lower` are the soft rows above and below, `down` how far down
// from the one to the other this is. `shape` has, by how far off a line a
// point is, how much of the line there is and how much of the glow about it.
// `run` has how light a line is by how far along the light that runs there it
// is, and `begins` where that begins on each line.
void sonora_loxodrome(const uint8_t *restrict shown, const struct bound *restrict bound, const struct loxodrome *restrict s, const int16_t (*restrict upper)[SOFT], const int16_t (*restrict lower)[SOFT], int16_t down, const int16_t *restrict shape, const int16_t *restrict run, const struct few *restrict begins, int n, uint8_t *restrict rgba) {
  const int nodes = (n / 8 + 3) / 4 * 4;
  int32_t u_[nodes + 8], v_[nodes + 8], run_[nodes + 8];
  int16_t winds[nodes][WINDS] __attribute__((aligned(16)));
  for (int i = 0; i < nodes + 3; i += 4) {
    const w4f at = (float)(8 * (i - 1)) + (w4f){0, 8, 16, 24};
    const w4f ax = s->ax + at * s->step, bx = s->bx + at * s->step;
    const w4f aa = ax * ax + s->ay * s->ay, bb = bx * bx + s->by * s->by;
    const w4f out = 0.5f * w4_log(aa * w4_over(bb));
    const w4f angle = w4_atan2(s->ay * bx - ax * s->by, ax * bx + s->ay * s->by) + w4_one(at >= (float)s->round) * TAU;
    const w4i u = w4_whole((U_ROUND * angle + U_OUT * out + s->u) * 65536.0f), v = w4_whole((V_ROUND * angle + V_OUT * out + s->v) * 65536.0f);
    const w4i run = w4_whole(0.16f * 65536.0f * out);
    memcpy(u_ + i, &u, 16), memcpy(v_ + i, &v, 16), memcpy(run_ + i, &run, 16);
  }
  for (int i = 0; i < nodes; i += 4) {
#define AT(of, on) ({ w4i at_; memcpy(&at_, of + i + 1 + (on), 16); at_; })
#define MORE(of) (AT(of, 1) - AT(of, 0))
#define BEND(of) (AT(of, 0) - AT(of, -1) - (AT(of, 2) - AT(of, 1)))
    const w4i du = MORE(u_), dv = MORE(v_), bu = BEND(u_), bv = BEND(v_);
    w4_keep_across(winds[i], WINDS, w4_low(AT(u_, 0)), w4_low(du >> 3), w4_low(bu >> 8), w4_low(AT(run_, 0)));
    w4_keep_across(winds[i] + 4, WINDS, w4_low((AT(u_, 0) >> 8) + 128), w4_low(du >> 8), w4_low(bu >> 10), w4_low(MORE(run_)));
    w4_keep_across(winds[i] + 8, WINDS, w4_low(AT(v_, 0)), w4_low(dv >> 3), w4_low(bv >> 8), w4_low(BEND(run_) >> 2));
    w4_keep_across(winds[i] + 12, WINDS, w4_low((AT(v_, 0) >> 8) + 128), w4_low(dv >> 8), w4_low(bv >> 10), w4_low(AT(v_, 0)));
#undef AT
#undef MORE
#undef BEND
  }
  const w8i ramp = {0, 4096, 8192, 12288, 16384, 20480, 24576, 28672}, bump = {0, 3584, 6144, 7680, 8192, 7680, 6144, 3584};
  const w8i points = {0, 1, 2, 3, 4, 5, 6, 7}, none = w8(0);
  const struct few_kept begins_u = w8_few(begins), begins_v = w8_few(begins + 1);
  const int16_t v_wide = P15(V_WIDE);
  const w8i dark[3] = {w8((int)(s->ground[0] + 0.5f)), w8((int)(s->ground[1] + 0.5f)), w8((int)(s->ground[2] + 0.5f))};
  for (int i = 0, j = 0; i < n; i += 8, j++, upper++, lower++) {
    // Which number is which is set down where they are laid out.
    w8i soft[3];
    for (int k = 0; k < 3; k++) soft[k] = w8_load(*upper + 8 * k), soft[k] += w8_times_by(w8_load(*lower + 8 * k) - soft[k], down);
    const w4h a = w8_first(soft[0]), b = w8_last(soft[0]), c = w8_first(soft[1]), d = w8_last(soft[1]), e = w8_first(soft[2]), f = w8_last(soft[2]);
#define BENT(of) (w8_all(of, 0) + w8_times_of(ramp, of, 1) + w8_times_of(bump, of, 2))
    const w8i width = w8_all(a, 0) + w8_times_of(ramp, a, 1);
    const int lit = (i + 8 > s->near[0][0] && i < s->near[0][1]) || (i + 8 > s->near[1][0] && i < s->near[1][1]);
    const w8i ground[3] = {lit ? BENT(b) : dark[0], lit ? BENT(c) : dark[1], lit ? BENT(d) : dark[2]};
    const w8i one[3] = {w8_all(a, 3) + w8_times_of(ramp, e, 2), w8_all(b, 3) + w8_times_of(ramp, e, 3), w8_all(c, 3) + w8_times_of(ramp, f, 0)};
    const w8i two[3] = {w8_all(d, 3) + w8_times_of(ramp, f, 1), w8_all(e, 0) + w8_times_of(ramp, f, 2), w8_all(e, 1) + w8_times_of(ramp, f, 3)};
#undef BENT
    const w8i of_u = w8_load(winds[j]), of_v = w8_load(winds[j] + 8);
    const w4h its[4] = {w8_first(of_u), w8_last(of_u), w8_first(of_v), w8_last(of_v)};
    const struct winds u = w8_winds(its[0], its[1]), v = w8_winds(its[2], its[3]);
    const w8i runs = w8_all(its[0], 3) + w8_times_of(ramp, its[1], 3) + w8_times_of(bump, its[2], 3);
    const w8i half = W8(-32768), fu = u.part ^ half, fv = v.part ^ half;
    const w8i xu = w8_times(w8_greatest(fu, w8_less(none, fu)), width), xv = w8_times_by(w8_times(w8_greatest(fv, w8_less(none, fv)), width), v_wide);
    // Of the one set there are thirteen lines, and of the other eight.
    const w8i which_u = u.which - 13 * ((5 * u.which) >> 6);
    const w8i lit_u = w8_from(run, (w8i)((w8u)(runs + w8_of_few(begins_u, which_u) - w8((int16_t)s->run_u)) >> 5));
    const w8i lit_v = w8_from(run, (w8i)((w8u)(runs + w8_of_few(begins_v, v.which & 7) - w8((int16_t)s->run_v)) >> 5));
    // How much there is of each line here, and of the glow about it.
    const struct pairs su = w8_two_from(shape, w8_least(xu >> 4, W8(SHAPES - 1))), sv = w8_two_from(shape, w8_least(xv >> 4, W8(SHAPES - 1)));
    const w8i on_u = xu < W8(CORE), on_v = xv < W8(CORE);
    const int cores = w8_some(on_u | on_v);
    w8i core_u = su.a, core_v = sv.a, spark_u = none, spark_v = none;
    if (cores && w8_some((on_u & (xv < W8(5 * 512))) | (on_v & (xu < W8(5 * 512))))) {
      // The one passes under the other, and the other under the one, by turns.
      const w8i over = (((u.which + v.which + w8(s->odd)) ^ (points + w8(i) >= w8(s->round))) & 1) > 0;
      core_u = w8_times(core_u, w8_ease(w8_part(xv, 1229, 1331)) | (over & 32767)), core_v = w8_times(core_v, w8_ease(w8_part(xu, 1229, 1331)) | (~over & 32767));
    }
    w8i much_u = w8_times(lit_u, core_u + su.b) - w8_by(su.b, 0.0168f), much_v = w8_times(lit_v, core_v + sv.b) - w8_by(sv.b, 0.0168f);
    if (cores) spark_u = w8_times(core_u, w8_by(lit_u, 0.705882f) - W8(2198)), spark_v = w8_times(core_v, w8_by(lit_v, 0.705882f) - W8(2198));
    // Near a pole the lines come too close to be told apart, and there is
    // none.
    if ((*upper)[0] < 3000 || upper[0][0] + upper[0][1] < 3000) {
      const w8i seen_u = w8_ease(w8_part(width, (int)(4.0f * WIDTHS), (int)(14.0f * WIDTHS)));
      const w8i seen_v = w8_ease(w8_part(w8_times_by(width, v_wide), (int)(4.0f * WIDTHS), (int)(14.0f * WIDTHS)));
      much_u = w8_times(much_u, seen_u), spark_u = w8_times(spark_u, seen_u), much_v = w8_times(much_v, seen_v), spark_v = w8_times(spark_v, seen_v);
    }
    w8i col[3], light[3] = {none, none, none};
    for (int k = 0; k < 3; k++) col[k] = ground[k] + w8_times(one[k], much_u) + w8_times(two[k], much_v);
    if (cores) for (int k = 0; k < 3; k++) light[k] = w8_times(one[k], spark_u) + w8_times(two[k], spark_v);
    w8_put(shown, bound, col, light, rgba + 4 * i);
  }
}
