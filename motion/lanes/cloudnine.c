// SPDX-License-Identifier: AGPL-3.0-only

// What cloudnine works out of its banks of cloud ahead, and its rows
// (../src/pictures/cloudnine.rs says how they are laid out).

#include "ahead.h"

// --- ahead -------------------------------------------------------------------------

// A billow: where its middle is, how large it is times itself, and one over how
// large.
struct billow { float x, y, square, over; };

// An edge heaped up of billows. A bank has three: its own, and two of smaller heads
// lower down its face. The places of the grid are so many times as large in it as in
// the bank, and so much further up; its first column is so far from the first billow
// there is, and the next so much further on; and it is so ragged.
struct edge { const struct billow *billows; float from, on, times, up, ragged; };

// What a bank is made of, and how much higher up in it each row of the grid is than
// the last (less than nothing).
struct heads { struct places ragged[2]; struct edge edge[3]; float on; };

// How far below an edge four places are, and which way the billow there faces.
struct face { w4f below, x, y; };
INLINE struct face face_of(const struct billow *restrict billow, const struct billow *last, w4f x, w4f y) {
  w4f top = w4(-1e3f), sum = w4(0.0f), sx = sum, sy = sum;
  for (; billow <= last; billow++) {
    const w4f dx = x - billow->x, dy = y - billow->y, across = dx * dx, rise = billow->square - across;
    top = w4_max(top, w4_pick(rise > 0.0f, w4_sqrt(rise) + billow->y, w4(-1e3f)));
    const w4f much = w4_exp((across + dy * dy) * (-3.6f * billow->over * billow->over)), part = much * billow->over;
    sum += much, sx += part * dx, sy += part * dy;
  }
  const w4f over = w4_over(w4_max(sum, w4(1e-4f)));
  return (struct face){top - y, sx * over, sy * over};
}

// Eased, from one number to one over so many more.
INLINE w4f eased_from(w4f x, float from, float over) {
  const w4f t = w4_part((x - from) * over);
  return t * t * (3.0f - 2.0f * t);
}
// The first four of eight, or the last, as fractions.
INLINE w4f fractions(w8i x, int last) {
#ifdef __ARM_NEON
  return (w4f)vcvtq_f32_s32(vmovl_s16(last ? vget_high_s16(Q16(x)) : vget_low_s16(Q16(x))));
#else
  return last ? (w4f){x[4], x[5], x[6], x[7]} : (w4f){x[0], x[1], x[2], x[3]};
#endif
}
// Eight places of four numbers each.
INLINE void keep_four(int16_t *restrict to, w8i a, w8i b, w8i c, w8i d) {
#ifdef __ARM_NEON
  vst4q_s16(to, ((int16x8x4_t){{Q16(a), Q16(b), Q16(c), Q16(d)}}));
#else
  for (int i = 0; i < 8; i++) to[4 * i] = a[i], to[4 * i + 1] = b[i], to[4 * i + 2] = c[i], to[4 * i + 3] = d[i];
#endif
}

// A place's first number is how far below the bank's edge it is, in 32768ths, no
// further than FOOT, and past that how much there is of the mist at its foot.
#define FOOT 0.25f
#define MIST 0.4f

// A bank at `wide` columns, whole eights, of `high` rows of its grid, each column so
// much further up (65536ths). For each place there are four numbers: the one above,
// which way it faces (8192ths), and how much of the light is left it so far below
// the edge (32768ths).
void sonora_cloudnine_bank(const int16_t *restrict pairs, const struct heads *restrict of, int64_t column, int64_t row, int wide, int high, const int16_t *restrict waves, int16_t *restrict out) {
  struct at ragged[2];
  begin(ragged, of->ragged, 2, column, row);
  for (int y = 0; y < high; y++, next_row(ragged, of->ragged, 2)) {
    const float up = of->on * (float)(row + y);
    for (int i = 0; i < wide; i += 8, out += 32) {
      const w8i wave = w8_load(waves + i);
      w8i by[2];
      for (int k = 0; k < 2; k++) by[k] = w8_noise_ahead(pairs, eight_at(&ragged[k], 0, i), moved(eight_at(&ragged[k], 1, i), wave, 5 * 256, wave, 0));
      w4f made[4][2];
      for (int half = 0; half < 2; half++) {
        const w4f v = fractions(wave, half) * (1.0f / 65536.0f) + up;
        const w4f bx = fractions(by[0], half) * (1.0f / 32767.0f) - 0.5f, by_ = fractions(by[1], half) * (1.0f / 32767.0f) - 0.5f;
        struct face face[3];
        for (int e = 0; e < 3; e++) {
          const struct edge *edge = &of->edge[e];
          const float from = edge->from + edge->on * (float)(i + 4 * half), most = 0.5f * edge->ragged;
          // (A billow reaches no further than to the second one from it.)
          const struct billow *first = edge->billows + (int)(from - most) - 2, *last = edge->billows + (int)(from + 3.0f * edge->on + most) + 2;
          const w4f x = from + edge->on * (w4f){0.0f, 1.0f, 2.0f, 3.0f};
          face[e] = face_of(first, last, x + edge->ragged * bx, (v + edge->up) * edge->times + edge->ragged * by_);
        }
        // How much of a place is one of the smaller heads'.
        const w4f second = eased_from(face[1].below, -0.05f, 1.0f / 0.17f), third = eased_from(face[2].below, -0.05f, 1.0f / 0.17f);
#define OF(own, scale, more) ({ const w4f a_ = face[0].own, b_ = a_ + (face[1].own * (scale) - a_) * second; b_ + (face[2].own * (more) - b_) * third; })
        const w4f below = OF(below, 1.0f / 2.3f, 1.0f / 1.9f), in = face[0].below;
        made[1][half] = OF(x, 0.85f, 0.85f) + 0.5f * bx;
        made[2][half] = OF(y, 0.85f, 0.85f) + 0.5f * by_;
#undef OF
        made[0][half] = w4_min(w4_max(in, w4(-0.3f)), w4(FOOT)) + MIST * eased_from(in, 0.7f, 1.0f / 1.2f);
        made[3][half] = 1.0f - 0.45f * eased_from(below, 0.0f, 1.0f / 0.75f);
      }
      keep_four(out, w8_fixed(made[0][0], made[0][1], 15), w8_fixed(made[1][0], made[1][1], 13), w8_fixed(made[2][0], made[2][1], 13), w8_fixed(made[3][0], made[3][1], 15));
    }
  }
}

// --- the rows ----------------------------------------------------------------------

// A bank, and how the points of a frame lie over its grid, whose rows lie one after
// another in a ring: where the first place in sight is in it, how far one row is from
// the next, and after how many places it begins again. A column of it is swayed so
// far down, from the one that is the least so on; there the screen's first row is at
// such a row of the grid, and the next so much further on (all in 65536ths of one).
// The first point is `past` its column. For every sixteen points, and as many more as
// make whole eights of these, there is the first row of the screen that has any of the
// bank, and the first from which on it covers them; `top` is the first that has any at
// all. `edge` is how far either side of nothing the bank's edge goes over, and `by`
// and `part` what makes a part of one of that. `mist` is how much mist there is at
// the foot, at the most, and the colors have in them already what there is of it
// everywhere: where a head is dark, how much more where it is rose, where it is
// pale, and that of the mist.
struct bank {
  const int16_t *cells;
  const int32_t *sways;
  const int16_t *begins, *covers;
  int32_t first, wide, round, at, on, top;
  int16_t past, edge, by, part, mist, dark[4], rose[4], pale[4], foot[4], unused;
};

// The sky at this height, and how much warmer it is by the sun at the most; the high
// cloud, its color, and how much there is of it at the most; the sun's own color, and
// that of the light it throws over everything. `sun` has at every eighth point, from
// some before the first on, how much there is of its glow and of that light, and
// which way it lies from there, and `past` is how far the first point is past the
// first of these. `from` is where the first point is from the sun, across and down.
struct sky {
  struct spot high;
  const int16_t (*sun)[4];
  float from[2], step;
  int16_t past, most, plain[4], warmer[4], cloud[4], disc[4], spark[4];
};

enum { BANKS = 7 };

// A row as it is worked out: the sun's numbers at every eighth point, a bank's
// between the places of its grid, its light and how far below its edge it is for every
// column (each `wide` numbers), and the light at every point.
struct work { int16_t (*sun)[4], *cells, *made, *col; int wide, n; };

// A place of a bank's ring.
INLINE const int16_t *cell(const struct bank *restrict bank, int row, int column) {
  const int at = bank->first + row * bank->wide + column;
  return bank->cells + 4 * (at < bank->round ? at : at - bank->round);
}

// What a row has of a bank at its columns from one to another, each as far between
// two columns of the grid as the first point is.
#ifdef __ARM_NEON
INLINE int16x4_t one_of(const struct bank *restrict bank, int32_t at, int c) {
  const int32_t place = at + bank->sways[c];
  const int16x4_t above = vld1_s16(cell(bank, place >> 16, c)), below = vld1_s16(cell(bank, (place >> 16) + 1, c));
  return vadd_s16(above, vqrdmulh_n_s16(vsub_s16(below, above), (int16_t)(place >> 1 & 0x7fff)));
}
// Four columns, each its own part of the way from what it has to what it has further
// down.
INLINE int16x8x2_t further(int16x8x2_t from, int16x8x2_t to, int16x4_t part) {
  const int16x8_t a = vsubq_s16(to.val[0], from.val[0]), b = vsubq_s16(to.val[1], from.val[1]);
  return (int16x8x2_t){{vcombine_s16(vqrdmulh_lane_s16(vget_low_s16(a), part, 0), vqrdmulh_lane_s16(vget_high_s16(a), part, 1)),
                        vcombine_s16(vqrdmulh_lane_s16(vget_low_s16(b), part, 2), vqrdmulh_lane_s16(vget_high_s16(b), part, 3))}};
}
INLINE int16x8x2_t four_from(const int16_t *of) { return (int16x8x2_t){{vld1q_s16(of), vld1q_s16(of + 8)}}; }
#endif
INLINE void go_along(const struct bank *restrict bank, int row, int from, int to, int16_t *restrict out) {
  const int32_t at = bank->at + bank->on * row, *sways = bank->sways;
#ifdef __ARM_NEON
  // Four columns at a time, which have the same two rows of the grid, or three, where
  // the sway takes them past one.
  int16x4_t before = one_of(bank, at, from);
  int c = from + 1, was = -2;
  const int16_t *rows[3] = {0};
  for (out += 4 * from; c + 3 <= to + 1; c += 4, out += 16) {
    const int first = (at + sways[c]) >> 16, last = (at + sways[c + 3]) >> 16, here = first < last ? first : last, apart = first + last - 2 * here;
    int16x8x2_t of;
    if (apart < 2) {
      if (here != was) {
        // (The one before or after them is most often there already.)
        const int16_t *upper = rows[0], *lower = rows[1];
        rows[0] = here == was + 1 ? lower : cell(bank, here, c), rows[1] = here == was - 1 ? upper : cell(bank, here + 1, c), was = here;
      }
      __builtin_prefetch(rows[0] + 64), __builtin_prefetch(rows[1] + 64);
      const int32x4_t places = vaddq_s32(vld1q_s32(sways + c), vdupq_n_s32(at - (here << 16)));
      const int16x8x2_t upper = four_from(rows[0]), lower = four_from(rows[1]);
      const int16x8x2_t down = further(upper, lower, vqshrn_n_s32(places, 1));
      of = (int16x8x2_t){{vaddq_s16(upper.val[0], down.val[0]), vaddq_s16(upper.val[1], down.val[1])}};
      if (apart) {
        const int16x4_t past = vmax_s16(vqshrn_n_s32(vsubq_s32(places, vdupq_n_s32(65536)), 1), vdup_n_s16(0));
        const int16x8x2_t more = further(lower, four_from(cell(bank, here + 2, c)), past);
        of.val[0] = vaddq_s16(of.val[0], more.val[0]), of.val[1] = vaddq_s16(of.val[1], more.val[1]);
      }
      rows[0] += 16, rows[1] += 16;
    } else {
      was = -2;
      of = (int16x8x2_t){{vcombine_s16(one_of(bank, at, c), one_of(bank, at, c + 1)), vcombine_s16(one_of(bank, at, c + 2), one_of(bank, at, c + 3))}};
    }
    const int16x8_t left = vcombine_s16(before, vget_low_s16(of.val[0])), left_on = vextq_s16(of.val[0], of.val[1], 4);
    vst1q_s16(out, vaddq_s16(left, vqrdmulhq_n_s16(vsubq_s16(of.val[0], left), bank->past)));
    vst1q_s16(out + 8, vaddq_s16(left_on, vqrdmulhq_n_s16(vsubq_s16(of.val[1], left_on), bank->past)));
    before = vget_high_s16(of.val[1]);
  }
  for (; c <= to + 1; c++, out += 4) {
    const int16x4_t here = one_of(bank, at, c);
    vst1_s16(out, vadd_s16(before, vqrdmulh_n_s16(vsub_s16(here, before), bank->past)));
    before = here;
  }
#else
  int16_t before[4] = {0};
  for (int c = from; c <= to + 1; c++) {
    const int32_t place = at + sways[c];
    const int16_t *above = cell(bank, place >> 16, c), *below = cell(bank, (place >> 16) + 1, c);
    for (int n = 0; n < 4; n++) {
      const int16_t here = (int16_t)(above[n] + (((below[n] - above[n]) * (place >> 1 & 0x7fff) + 16384) >> 15));
      if (c > from) out[4 * (c - 1) + n] = (int16_t)(before[n] + (((here - before[n]) * bank->past + 16384) >> 15));
      before[n] = here;
    }
  }
#endif
}

// Whether eight places so far apart are close by the sun, where what there is of it is
// not even between one eighth point and the next.
INLINE int close_by(const float from[2], float apart) { return from[1] > -30.0f && from[1] < 30.0f && from[0] > -30.0f - 8.0f * apart && from[0] < 30.0f; }
// So many of them from one on, across.
INLINE void eight_from(float x, float apart, w4f out[2]) {
  out[0] = x + apart * (w4f){0.0f, 1.0f, 2.0f, 3.0f}, out[1] = out[0] + 4.0f * apart;
}
// Which way the sun lies from them.
INLINE void toward_near(const float from[2], float apart, w8i toward[2]) {
  w4f at[2], out[2][2];
  eight_from(from[0], apart, at);
  for (int half = 0; half < 2; half++) {
    const w4f dx = 0.001f - at[half], dy = w4(from[1] + 0.001f), tx = dx * w4_inversesqrt(dx * dx + dy * dy), over = 0.62f * w4_inversesqrt(tx * tx + 1.0f);
    out[0][half] = tx * over, out[1][half] = over;
  }
  toward[0] = w8_fixed(out[0][0], out[0][1], 15), toward[1] = w8_fixed(out[1][0], out[1][1], 15);
}
// How much of the sun itself there is.
INLINE w8i disc_of(const float from[2], float apart) {
  w4f at[2];
  eight_from(from[0], apart, at);
  for (int half = 0; half < 2; half++) at[half] = eased_from(w4_sqrt(at[half] * at[half] + from[1] * from[1]), 29.0f, -0.5f);
  return w8_fixed(at[0], at[1], 15);
}
// One of the sun's numbers at eight places from an eighth point on, each a point or
// two from the next.
INLINE w8i of_the_sun(const int16_t (*restrict sun)[4], int number, int twice) {
  if (twice) return w8_ramps(sun[0][number], sun[1][number], sun[2][number]);
  return w8_ramp(sun[0][number], sun[1][number]);
}
// The light it throws over everything, which the bound leaves alone.
INLINE void throw_light(w8i much, const int16_t *restrict spark, w8i col[3]) {
  for (int n = 0; n < 3; n++) col[n] += w8_times_by(much, spark[n]);
}

#define P13(x) ((int16_t)((x) * 8192.0f + 0.5f))

// What the last point of a run is between: its last column, and one as much further on
// as that is from the one before.
INLINE void go_on(int16_t *restrict made, int wide) {
  for (int n = 0; n < 3; n++) made[n * wide] = (int16_t)(2 * made[n * wide - 1] - made[n * wide - 2]);
}

// The light of a bank at its columns from one to before another, whole eights, and
// how far below its edge they are.
INLINE void shade(const struct bank *restrict bank, const struct bound *restrict bound, const struct sky *restrict sky, const struct work *restrict work, int from, int to, int twice) {
  const w4h dark = w4_halves(bank->dark), rose = w4_halves(bank->rose), pale = w4_halves(bank->pale), foot = w4_halves(bank->foot);
  const float apart = sky->step * (float)(1 + twice);
  int16_t *restrict made = work->made + from;
  const int wide = work->wide;
  for (int c = from; c < to; c += 8, made += 8) {
    const int16_t (*sun)[4] = (const int16_t (*)[4])work->sun + c / (twice ? 4 : 8);
    const float at[2] = {sky->from[0] + apart * (float)c, sky->from[1]};
    w8i toward[2];
    if (RARE(close_by(at, apart))) toward_near(at, apart, toward);
    else toward[0] = of_the_sun(sun, 2, twice), toward[1] = of_the_sun(sun, 3, twice);
#ifdef __ARM_NEON
    const int16x8x4_t all = vld4q_s16(work->cells + 4 * c);
    const w8i below = (w8i)all.val[0], x = (w8i)all.val[1], y = (w8i)all.val[2], left = (w8i)all.val[3];
#else
    const int16_t *all = work->cells + 4 * c;
    const w8i below = EIGHT(all[4 * i]), x = EIGHT(all[4 * i + 1]), y = EIGHT(all[4 * i + 2]), left = EIGHT(all[4 * i + 3]);
#endif
    // Lit from the sun: its side of each head is pale, the other rose, and the
    // hollows lilac.
    const w8i faces = w8(P13(0.52f)) + w8_times(x, toward[0]) + w8_times(y, toward[1]);
    const w8i lit = w8_times(w8_least(w8_greatest(faces, w8(0)), w8(8192)), left);
    const w8i much = w8_ease(w8_part(lit, P13(0.05f), P13(0.37f))), more = w8_ease(w8_part(lit, P13(0.36f), P13(0.46f)));
    w8i col[3];
#define OF(n) col[n] = w8_all(dark, n) + w8_times_of(much, rose, n), col[n] += w8_times(w8_all(pale, n) - col[n], more);
    OF(0) OF(1) OF(2)
#undef OF
    const w8i mist = w8_greatest(below - w8(P15(FOOT)), w8(0));
    if (w8_some(mist)) {
      const w8i part = w8_times_by(2 * mist, bank->mist);
#define OF(n) col[n] += w8_times(w8_all(foot, n) - col[n], part);
      OF(0) OF(1) OF(2)
#undef OF
    }
    w8_bounded(bound, col);
    throw_light(of_the_sun(sun, 1, twice), sky->spark, col);
    for (int n = 0; n < 3; n++) w8_keep(made + n * wide, col[n]);
    w8_keep(made + 3 * wide, below);
  }
  go_on(made, wide);
  made[3 * wide] = work->cells[4 * to];
}

// The light of the sky at eight places, so far apart, of which there is so much high
// cloud.
INLINE void sky_of(const struct sky *restrict sky, const struct bound *restrict bound, w8i glow, w8i spark, w8i cloud, int close, const float from[2], float apart, w8i col[3]) {
  const w8i disc = close ? disc_of(from, apart) : w8(0);
  for (int n = 0; n < 3; n++) {
    col[n] = w8(sky->plain[n]) + w8_times_by(glow, sky->warmer[n]);
    if (close) col[n] += w8_times(w8(sky->disc[n]) - col[n], disc);
    if (sky->most > 0) col[n] += w8_times(w8(sky->cloud[n]) - col[n], cloud);
  }
  w8_bounded(bound, col);
  throw_light(spark, sky->spark, col);
}
// The same for every column of a run of sixteens of points, or for every point.
INLINE void open_sky(const struct sky *restrict sky, const struct bound *restrict bound, const struct work *restrict work, int from, int to, int twice) {
  const int16_t (*sun)[4] = (const int16_t (*)[4])work->sun + 2 * from;
  int16_t *restrict made = work->made + (twice ? 8 : 16) * from;
  const float nowhere[2] = {0.0f, 0.0f};
  for (int i = from; i < to; i++) {
    const int clouded = sky->most > 0 && some(&sky->high, i * RUN, twice);
    w8u high[2] = {{0}, {0}};
    if (clouded) { if (twice) high[0] = read_half(&sky->high, i * RUN); else read_one(&sky->high, i * RUN, 0, high); }
    for (int k = 0; k < 2 - twice; k++, sun += 1 + twice, made += 8) {
      w8i col[3];
      sky_of(sky, bound, of_the_sun(sun, 0, twice), of_the_sun(sun, 1, twice), w8_times_by((w8i)(high[k] >> 1), sky->most), 0, nowhere, 0.0f, col);
      for (int n = 0; n < 3; n++) w8_keep(made + n * work->wide, col[n]);
    }
  }
  go_on(made, work->wide);
}
// And for sixteen points close by the sun, every one of them.
INLINE void sky_by_the_sun(const struct sky *restrict sky, const struct bound *restrict bound, const struct work *restrict work, int i, int twice) {
  const int16_t (*sun)[4] = (const int16_t (*)[4])work->sun + 2 * i;
  w8u high[2] = {{0}, {0}};
  if (sky->most > 0 && some(&sky->high, i * RUN, twice)) read_one(&sky->high, i * RUN, twice, high);
  for (int k = 0; k < 2; k++) {
    const float at[2] = {sky->from[0] + sky->step * (float)(i * RUN + 8 * k), sky->from[1]};
    w8i col[3];
    sky_of(sky, bound, of_the_sun(sun + k, 0, 0), of_the_sun(sun + k, 1, 0), w8_times_by((w8i)(high[k] >> 1), sky->most), 1, at, sky->step, col);
    for (int n = 0; n < 3; n++) w8_keep(work->col + n * work->n + i * RUN + 8 * k, col[n]);
  }
}

// Sixteen points of the row's light.
INLINE void keep_points(const struct work *restrict work, int i, int n, struct pairs of) {
  w8_keep(work->col + n * work->n + i, of.a), w8_keep(work->col + n * work->n + i + 8, of.b);
}
// What was worked out for the columns of sixteen points, for each of them: all there is
// of them, or with an edge so far below which each is.
INLINE void lay(const struct work *restrict work, const struct bank *restrict bank, int i, int over, int twice) {
  const int wide = work->wide;
  const int16_t *made = work->made + (twice ? 8 : 16) * i;
#define SPREAD(n) (twice ? w8_spread(made + (n) * wide) : (struct pairs){w8_load(made + (n) * wide), w8_load(made + (n) * wide + 8)})
  if (!over) {
    for (int n = 0; n < 3; n++) keep_points(work, i * RUN, n, SPREAD(n));
    return;
  }
  const struct pairs below = SPREAD(3);
  const w8i edge = w8(bank->edge), all = w8(2 * bank->edge);
  const w8i on = w8_least(w8_greatest(below.a + edge, w8(0)), all), on_next = w8_least(w8_greatest(below.b + edge, w8(0)), all);
  const w8i body = w8_ease(on * bank->by + w8_times_by(on, bank->part)), body_next = w8_ease(on_next * bank->by + w8_times_by(on_next, bank->part));
  for (int n = 0; n < 3; n++) {
    const struct pairs of = SPREAD(n);
    const int16_t *was = work->col + n * work->n + i * RUN;
    const w8i a = w8_load(was), next = w8_load(was + 8);
    keep_points(work, i * RUN, n, (struct pairs){a + w8_times(of.a - a, body), next + w8_times(of.b - next, body_next)});
  }
#undef SPREAD
}

// `n` points of a row, whole sixteens. There is `room` for what is worked out: eleven
// numbers for every point and eighty more, four for every eighth and for one more, and
// two for every sixteenth, of which there are whole eights.
INLINE void row_of(const uint8_t *restrict shown, const struct bound *restrict bound, const struct bank *restrict banks, const struct sky *restrict sky, int row, int twice, int n, int16_t *restrict room, uint8_t *restrict rgba) {
  const int runs = n / RUN, many = twice ? 8 : 16, wide = n + 10;
  const struct work work = {(int16_t (*)[4])room, room + 4 * (n / 8 + 1), room + 4 * (n / 8 + 1) + 4 * wide, room + 4 * (n / 8 + 1) + 8 * wide, wide, n};
  int16_t *restrict behind = work.col + 3 * n, *restrict part = behind + (runs + 7) / 8 * 8;
  // What there is at every sixteen points: the nearest bank that covers them, if one
  // does, and those before it that are there in part, a bit for each.
  for (int i = 0; i < (runs + 7) / 8 * 8; i++) behind[i] = i < runs ? BANKS : 0, part[i] = 0;
  int open = 1, farthest = BANKS;
  for (int b = BANKS - 1; b >= 0 && open; b--) {
    if (row < banks[b].top) continue;
    w8i left = w8(0);
    for (int i = 0; i < runs; i += 8) {
      const w8i was = w8_load(behind + i), unseen = was == w8(BANKS), here = unseen & ~(w8_load(banks[b].begins + i) > w8(row)), all = here & ~(w8_load(banks[b].covers + i) > w8(row));
      w8_keep(behind + i, w8_pick(all, w8(b), was)), w8_keep(part + i, w8_load(part + i) | (here & ~all & w8(1 << b)));
      left |= unseen & ~all;
    }
    open = w8_some(left), farthest = b;
  }
#ifdef __ARM_NEON
  int16x4_t here = vld1_s16(sky->sun[0]);
  for (int i = 0; i <= 2 * runs; i++) {
    const int16x4_t next = vld1_s16(sky->sun[i + 1]);
    vst1_s16(work.sun[i], vadd_s16(here, vqrdmulh_n_s16(vsub_s16(next, here), sky->past)));
    here = next;
  }
#else
  for (int i = 0; i <= 2 * runs; i++) for (int k = 0; k < 4; k++) work.sun[i][k] = (int16_t)(sky->sun[i][k] + (((sky->sun[i + 1][k] - sky->sun[i][k]) * sky->past + 16384) >> 15));
#endif
  // The sky, and then from the farthest on each bank, where it is seen: from one that
  // shows it to before one that doesn't.
  for (int b = open ? -1 : farthest; b < BANKS; b = b < 0 ? farthest : b + 1) {
    const int is = b < 0 ? BANKS : b;
#define SEEN(i) (behind[i] == is || (b >= 0 && part[i] >> b & 1))
    for (int from = 0, to; from < runs; from = to + 1) {
      for (to = from; to < runs && SEEN(to); to++) {}
      if (to == from) continue;
      if (b < 0) open_sky(sky, bound, &work, from, to, twice);
      else go_along(&banks[b], row, from * many, to * many, work.cells), shade(&banks[b], bound, sky, &work, from * many, to * many, twice);
      for (int i = from; i < to; i++) {
        const float at[2] = {sky->from[0] + sky->step * (float)(i * RUN), sky->from[1]};
        if (b < 0 && RARE(close_by(at, 2.0f * sky->step))) sky_by_the_sun(sky, bound, &work, i, twice);
        else lay(&work, &banks[is % BANKS], i, behind[i] != is, twice);
      }
    }
#undef SEEN
  }
  for (int i = 0; i < n; i += 8, rgba += 32) w8_show(shown, w8_load(work.col + i), w8_load(work.col + n + i), w8_load(work.col + 2 * n + i), rgba);
}

void sonora_cloudnine(const uint8_t *restrict shown, const struct bound *restrict bound, const struct bank *restrict banks, const struct sky *restrict sky, int row, int twice, int n, int16_t *restrict room, uint8_t *restrict rgba) {
  if (twice) row_of(shown, bound, banks, sky, row, 1, n, room, rgba);
  else row_of(shown, bound, banks, sky, row, 0, n, room, rgba);
}
