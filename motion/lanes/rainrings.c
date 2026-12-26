// SPDX-License-Identifier: AGPL-3.0-only

// The rows of rainrings (../src/pictures/rainrings.rs says how they are laid
// out). How the water leans is told in 8192ths, light in 16384ths, places in
// noise and in the sky in 256ths, and angles in 65536ths of a round.

#include "eights.h"

// --- the sky ----------------------------------------------------------------------

struct line { struct even x, y; };
// Where a row of it is in the noises that its clouds are made of, and the
// colors: what is behind them, the clouds, the deep, and the two others.
struct sky { struct line bent[2], cloud[3], other[3]; int16_t colors[5][4]; };

// Four bytes for each of eight places.
INLINE void w8_keep_bytes(const w8b of[4], uint8_t *restrict out) {
#ifdef __ARM_NEON
  vst4_u8(out, (uint8x8x4_t){{(uint8x8_t)of[0], (uint8x8_t)of[1], (uint8x8_t)of[2], (uint8x8_t)of[3]}});
#else
  for (int k = 0; k < 8; k++) for (int c = 0; c < 4; c++) out[4 * k + c] = of[c][k];
#endif
}

// A row of the sky, four bytes to a place: its light, and how that is shown,
// in halves of a step past the 128th, as no sky of these colors is darker.
// `rosy` is how much of the fourth color there may be.
void sonora_rainrings_sky(const uint32_t *restrict corners, const uint8_t *restrict table, const struct bound *restrict bound, const struct sky *restrict s, const int16_t *restrict rosy, int n, uint8_t *restrict light, uint8_t *restrict shown) {
  const struct easing ease = w8_easing();
  for (int i = 0; i < n; i += 8) {
#define ALONG(e) ((w8u)w8_even(e, w8_even_by(e), i))
#define NOISE(l, dx, dy) w8_noise(corners, ease, ALONG((l).x) + (w8u)(dx), ALONG((l).y) + (w8u)(dy))
#define THREE(a, b, c) (w8_by(a, 4.0f / 7) + w8_by(b, 2.0f / 7) + w8_by(c, 1.0f / 7))
    // The clouds are bent by .7 of two noises: that is so many 256ths.
    const float bend = 0.7f * 256.0f / ALL_NOISE;
    const w8i a = NOISE(s->bent[0], w8(0), w8(0)), b = NOISE(s->bent[1], w8(0), w8(0));
    const w8i one = NOISE(s->cloud[0], w8_by(a, bend), w8_by(b, bend));
    const w8i two = NOISE(s->cloud[1], w8_by(a, 1.6f * bend) - w8_by(b, 1.2f * bend), w8_by(a, 1.2f * bend) + w8_by(b, 1.6f * bend));
    const w8i three = NOISE(s->cloud[2], w8_by(a, 1.12f * bend) - w8_by(b, 3.84f * bend), w8_by(a, 3.84f * bend) + w8_by(b, 1.12f * bend));
    const w8i cloud = THREE(one, two, three), other = THREE(NOISE(s->other[0], w8(0), w8(0)), NOISE(s->other[1], w8(0), w8(0)), NOISE(s->other[2], w8(0), w8(0)));
#define EASED(x, from, to) w8_ease(w8_part(x, (int)((from) * ALL_NOISE), (int)(((to) - (from)) * ALL_NOISE)))
    const w8i much[4] = {
      EASED(cloud, 0.3f, 0.66f), w8_by(32767 - EASED(cloud, 0.24f, 0.44f), 0.8f),
      w8_times(EASED(cloud, 0.34f, 0.6f), w8_load(rosy + i)), w8_by(EASED(other, 0.46f, 0.7f), 0.55f),
    };
#undef EASED
#undef THREE
#undef NOISE
#undef ALONG
    w8i col[3];
    w8b of[4] = {{0}}, as_shown[4] = {{0}};
    for (int c = 0; c < 3; c++) {
      col[c] = w8(s->colors[0][c]);
      for (int k = 0; k < 4; k++) col[c] = w8_mix(col[c], w8(s->colors[k + 1][c]), much[k]);
      // (A byte of it is a 257th of all light.)
      of[c] = w8_low((w8u)w8_least((col[c] + (col[c] >> 8) + 32) >> 6, w8(255)));
    }
    w8_in_steps(table, bound, 1, col, 0);
    for (int c = 0; c < 3; c++) as_shown[c] = w8_low((w8u)(w8_greatest(col[c] - W8(16384 - 32), w8(0)) >> 6));
    w8_keep_bytes(of, light + 4 * i), w8_keep_bytes(as_shown, shown + 4 * i);
  }
}

// What it has at eight places, between the four of its own about each. (There
// are 128 of those to a row of it.)
INLINE void w8_sky(const uint8_t *restrict sky, w8i x, w8i y, w8i col[3]) {
#ifdef __ARM_NEON
  const uint16x8_t px = (uint16x8_t)x, py = (uint16x8_t)y;
  uint32_t at[4];
  w8_apart((w8i)vsliq_n_u16(vshrq_n_u16(px, 8), vshrq_n_u16(py, 8), 7), at);
  const uint8_t *p[8];
  for (int i = 0; i < 4; i++) p[2 * i] = sky + 4 * (at[i] & 0xffff), p[2 * i + 1] = sky + 4 * (at[i] >> 16);
#define BOTH(on) ({ \
  const uint8x16x2_t a_ = vuzpq_u8(vcombine_u8(vld1_u8(p[0] + on), vld1_u8(p[1] + on)), vcombine_u8(vld1_u8(p[2] + on), vld1_u8(p[3] + on))); \
  const uint8x16x2_t b_ = vuzpq_u8(vcombine_u8(vld1_u8(p[4] + on), vld1_u8(p[5] + on)), vcombine_u8(vld1_u8(p[6] + on), vld1_u8(p[7] + on))); \
  const uint8x16x2_t rb_ = vuzpq_u8(a_.val[0], b_.val[0]); \
  (uint8x16x3_t){{rb_.val[0], vuzpq_u8(a_.val[1], b_.val[1]).val[0], rb_.val[1]}}; })
  const uint8x16x3_t upper = BOTH(0), lower = BOTH(512);
#undef BOTH
  const uint8x8_t right = vmovn_u16(px), left = vmvn_u8(right);
  const w8i down = (w8i)vshrq_n_u16(vshlq_n_u16(py, 8), 1);
  for (int c = 0; c < 3; c++) {
    const uint8x16x2_t side = vuzpq_u8(upper.val[c], lower.val[c]);
    const w8i above = (w8i)vshrq_n_u16(vmlal_u8(vmull_u8(vget_low_u8(side.val[0]), left), vget_low_u8(side.val[1]), right), 2);
    const w8i below = (w8i)vshrq_n_u16(vmlal_u8(vmull_u8(vget_high_u8(side.val[0]), left), vget_high_u8(side.val[1]), right), 2);
    col[c] = w8_mix(above, below, down);
  }
#else
  for (int i = 0; i < 8; i++) {
    const uint8_t *p = sky + 4 * ((uint16_t)y[i] >> 8 << 7 | (uint16_t)x[i] >> 8);
    const int right = x[i] & 255, left = 255 - right, down = (y[i] & 255) << 7;
    for (int c = 0; c < 3; c++) {
      const int above = (p[c] * left + p[c + 4] * right) >> 2, below = (p[c + 512] * left + p[c + 516] * right) >> 2;
      col[c][i] = (int16_t)(above + ((2 * (below - above) * down + 32768) >> 16));
    }
  }
#endif
}

// --- the water ----------------------------------------------------------------------

// The sky, how far apart its places are (as what a lean is taken times to be
// so many of their 256ths), the last of them each way, and two colors: that of
// deep water, and what lies over all where a list is.
struct water { const uint8_t *sky; int16_t apart, last[2], none; int16_t deep[4], over[4]; };

// Its light at eight places that lean so.
INLINE void w8_water(const struct water *restrict w, w8i x, w8i y, w8i lean_x, w8i lean_y, w8i col[3]) {
  const w8i none = w8(0);
  w8_sky(w->sky, w8_least(w8_greatest(w8_more(x, w8_times_by(lean_x, w->apart)), none), w8(w->last[0])), w8_least(w8_greatest(w8_more(y, w8_times_by(lean_y, w->apart)), none), w8(w->last[1])), col);
  // Where it leans to us it shows deeper water, .95 of how far that is; where
  // it leans to the light, the light, 1.35 of that. (This is half of that.)
  const w8i to = w8_by(lean_x, 0.405f) + w8_by(lean_y, 0.54f), us = to > none;
  const w8i much = w8_greatest(w8_pick(us, w8_least(w8_lift(w8_by(to, 0.7037037f), 3), W8(P15(0.8))), w8_lift(-to, 3)), none);
  for (int c = 0; c < 3; c++) col[c] = w8_mix(col[c], w8_pick(us, w8(w->deep[c]), W8(FULL)), much);
}
// How much darker that is than any light, where it leans to us most.
INLINE w8i w8_dark(w8i lean_x, w8i lean_y) {
  const w8i to = w8_by(lean_x, 0.6f) + w8_by(lean_y, 0.8f);
  return w8_ease(w8_part(to, 2294, 3850));
}

// The same as it is shown, for what leans little: the sky as that is shown,
// deep water in 128ths of a step, how much of that, and of white, there is for
// what leans one way and the other, and what lies over all where a list is and
// how much of that there is. (The fourth of those that say how much is for
// w8_for_green.)
struct seen { const uint8_t *sky; int16_t apart, last[2], none; int16_t deep[4], deeper[4], lighter[4], over[4], covers[4]; };

// How much of something there is, and a little more or less by how much green
// there is already: for .78 of all, no more.
INLINE w8i w8_for_green(w8i much, w8i green, w8i more) { return much + w8_times(much, w8_times(w8_lift(green - W8(25459), 2), more)); }

// What eight places are shown as, in 128ths of a step.
INLINE void w8_seen(const struct seen *restrict w, w8i x, w8i y, w8i lean_x, w8i lean_y, w8i col[3]) {
  const w8i none = w8(0);
  w8_sky(w->sky, w8_least(w8_greatest(w8_more(x, w8_times_by(lean_x, w->apart)), none), w8(w->last[0])), w8_least(w8_greatest(w8_more(y, w8_times_by(lean_y, w->apart)), none), w8(w->last[1])), col);
  for (int c = 0; c < 3; c++) col[c] += W8(16384) + (col[c] >> 8);
  const w8i to = w8_by(lean_x, 0.405f) + w8_by(lean_y, 0.54f), us = to > none;
  const w8i much = w8_for_green(w8_lift(w8_absolute(to), 3), col[1], w8_pick(us, w8(w->deeper[3]), w8(w->lighter[3])));
  for (int c = 0; c < 3; c++) col[c] = w8_mix(col[c], w8_pick(us, w8(w->deep[c]), W8(32640)), w8_times(much, w8_pick(us, w8(w->deeper[c]), w8(w->lighter[c]))));
}

// How it leans in the wind at each of a row of places: three small waves,
// `calm` being the noise that says where there is less of them.
void sonora_rainrings_wind(const int16_t *restrict calm, const struct even wave[3], int n, int16_t *restrict lean_x, int16_t *restrict lean_y) {
  for (int i = 0; i < n; i += 8) {
    const w8i much = W8(P15(0.35)) + w8_by(w8_ease(w8_part(w8_load(calm + i), 9753, 13006)), 0.65f);
    w8i of[3];
    for (int k = 0; k < 3; k++) of[k] = w8_cosine(w8_even(wave[k], w8_even_by(wave[k]), i));
    // (Eight times as much, so that nothing is lost on the way.)
#define SUM(a, b, c) ((w8_times(w8_by(of[0], 4 * (a)) + w8_by(of[1], 4 * (b)) + w8_by(of[2], 4 * (c)), much) + 4) >> 3)
    w8_keep(lean_x + i, SUM(0.36f * 0.062f, 0.3f * -0.038f, 0.17f * 0.117f));
    w8_keep(lean_y + i, SUM(0.36f * 0.031f, 0.3f * 0.071f, 0.17f * -0.052f));
#undef SUM
  }
}

// How still water is shown at each of a row of places, in 128ths of a step of
// 255: a row for each color. `much` is how much of what lies over it there is.
void sonora_rainrings_still(const uint8_t *restrict shown, const struct bound *restrict bound, const struct water *restrict w, struct even x, int16_t y, const int16_t *restrict lean_x, const int16_t *restrict lean_y, const int16_t *restrict much, int n, int16_t *restrict out) {
  for (int i = 0; i < n; i += 8) {
    w8i col[3];
    w8_water(w, w8_even(x, w8_even_by(x), i), w8(y), w8_load(lean_x + i), w8_load(lean_y + i), col);
    for (int c = 0; c < 3; c++) col[c] = w8_mix(col[c], w8(w->over[c]), w8_load(much + i));
    w8_in_steps(shown, bound, 1, col, 0);
    for (int c = 0; c < 3; c++) w8_keep(out + c * n + i, col[c]);
  }
}

// --- rings ----------------------------------------------------------------------------

// A drop's rings by how far a point is from the front of them, in eighths of
// one of Sonora's: `wave` times what is in `much` at every eighth of those.
void sonora_rainrings_waves(const int16_t *restrict wave, const int16_t *restrict much, int n, int16_t *restrict out) {
  for (int i = 0; i < n; i += 8) w8_keep(out + i, w8_times(w8_load(wave + i), w8_eighth(much, i / 8)));
}

// How far a drop's front is from it; how near a point has to be for how far
// it is to be worked out by itself; where in those tables the front is, and
// the last place in them. `far` is taken times how far across and down a point
// is, as parts of so many of Sonora's, and `near` times which way it is.
struct ring { const int16_t *far, *near; float front; int close, begins; int16_t last, down; struct even across; };

// How far some points are from a drop: how far across, and the square of how
// far down.
#define FAR(across, yy) (w4_sqrt((across) * (across) + (yy)))

// What a drop's rings do to those eights of a row that are not near it. `ends`
// has four numbers for each, from the first of them on: which place in the
// table it begins at, in quarters, how much further on the next one does, and
// its bend.
static __attribute__((noinline)) void ring_far(const struct ring *restrict r, const int16_t (*restrict ends)[4], int from, int to, int16_t *restrict lean_x, int16_t *restrict lean_y) {
  const w8i by = w8_even_by(r->across), last = w8(r->last), none = w8(0), eighths = w8_eighths, bow = w8_bow;
  const w4h down = {r->down, 0, 0, 0};
  uint32_t across = (uint32_t)r->across.at + (uint32_t)r->across.on * (uint32_t)(8 * from);
  lean_x += 8 * from, lean_y += 8 * from;
  for (int e = from; e < to; e++, ends++, lean_x += 8, lean_y += 8, across += 8 * (uint32_t)r->across.on) {
    const w4h end = w4_halves(*ends);
    const w8i place = (w8_all(end, 0) + w8_times_of(eighths, end, 1) + w8_times_of(bow, end, 2)) >> 2;
    const w8i much = w8_from(r->far, w8_least(w8_greatest(place, none), last));
    w8_keep(lean_x, w8_more(w8_load(lean_x), w8_times(much, w8((int)across >> 16) + by)));
    w8_keep(lean_y, w8_more(w8_load(lean_y), w8_times_of(much, down, 0)));
  }
}
// And to those that are.
static __attribute__((noinline)) void ring_near(const struct ring *restrict r, float x, float y, float step, int from, int to, int16_t *restrict lean_x, int16_t *restrict lean_y) {
  const w4f four = {0, 1, 2, 3}, yy = {y * y + 1e-4f, y * y + 1e-4f, y * y + 1e-4f, y * y + 1e-4f};
  for (int i = 8 * from; i < 8 * to; i += 8) {
    const w4f a = x + step * ((float)i + four), b = a + 4 * step, p2 = a * a + yy, q2 = b * b + yy, p = w4_inversesqrt(p2), q = w4_inversesqrt(q2);
    const w8i place = (w8_fixed(p2 * p - r->front, q2 * q - r->front, 5) + w8((int16_t)r->begins)) >> 2;
    const w8i much = w8_from(r->near, w8_least(w8_greatest(place, w8(0)), w8(r->last)));
    w8_keep(lean_x + i, w8_more(w8_load(lean_x + i), w8_times(much, w8_fixed(a * p, b * q, 15))));
    w8_keep(lean_y + i, w8_more(w8_load(lean_y + i), w8_times(much, w8_fixed(y * p, y * q, 15))));
  }
}

// Adds to how the water leans what a drop's rings do to so many eights of a
// row, the first point of which is x from it across, and y down.
void sonora_rainrings_ring(const struct ring *restrict r, float x, float y, float step, int from, int to, int16_t *restrict lean_x, int16_t *restrict lean_y) {
  const float apart = 8 * step, yy = y * y + 1e-4f;
  const w4f four = {0, 1, 2, 3};
  int16_t off[to - from + 16], ends[to - from + 8][4];
  // How far past the front every eighth point is, in 32nds.
  for (int k = 0; k < to - from + 3; k += 8) {
    const w4f a = x + apart * ((float)(from - 1 + k) + four), b = a + 4 * apart;
    w8_keep(off + k, w8_fixed(FAR(a, yy) - r->front, FAR(b, yy) - r->front, 5));
  }
  const w8i begins = w8((int16_t)r->begins);
  for (int k = 0; k < to - from; k += 8) {
    const w8i before = w8_load(off + k), here = w8_load(off + k + 1), next = w8_load(off + k + 2), after = w8_load(off + k + 3), way = next - here;
    w8_keep_four(ends[k], here + begins, way, ((here - before) - (after - next)) >> 2, w8(0));
  }
  // Those that are near it are all together.
  int a = from, b = to;
  while (a < to && off[a - from + 1] >= r->close && off[a - from + 2] >= r->close) a++;
  while (b > a && off[b - from] >= r->close && off[b - from + 1] >= r->close) b--;
  if (a > from) ring_far(r, (const int16_t (*)[4])ends, from, a, lean_x, lean_y);
  if (b > a) ring_near(r, x, y, step, a, b, lean_x, lean_y);
  if (to > b) ring_far(r, (const int16_t (*)[4])ends + (b - from), b, to, lean_x, lean_y);
}
#undef FAR

// The most of each four.
INLINE void w8_most_of_fours(w8i x, int16_t two[2]) {
#ifdef __ARM_NEON
  const int16x4_t of = vpmax_s16(vget_low_s16(Q16(x)), vget_high_s16(Q16(x))), most = vpmax_s16(of, of);
  vst1_lane_s16(two, most, 0), vst1_lane_s16(two + 1, most, 1);
#else
  for (int k = 0; k < 2; k++) { two[k] = x[4 * k]; for (int i = 1; i < 4; i++) if (x[4 * k + i] > two[k]) two[k] = x[4 * k + i]; }
#endif
}

// --- a row ------------------------------------------------------------------------------

// A row of every other point has six parts, each as long as the row but the
// last: how it is shown in the three colors, in 128ths of a step, how the water
// leans across and down, and the most that it leans in each four.

// How it leans in the wind, from what that is at every eighth point.
void sonora_rainrings_lean(const int16_t *restrict soft, int places, int n, int16_t *restrict lean_x, int16_t *restrict lean_y) {
  for (int i = 0; i < n; i += 8) w8_keep(lean_x + i, w8_of_fourths(soft, i / 4)), w8_keep(lean_y + i, w8_of_fourths(soft + places, i / 4));
}

// The rest of such a row, once it is known how the water leans. In those eights
// that `kind` doesn't mark it is still.
void sonora_rainrings_halves(const struct seen *restrict w, const uint8_t *restrict kind, const int16_t *restrict soft, int places, struct even x, int16_t y, const int16_t *restrict much, int from, int n, int16_t *restrict out) {
  const w8i x_by = w8_even_by(x);
  const int16_t *lean_x = out + 3 * n, *lean_y = out + 4 * n;
  for (int e = 0; e < n / 8; e++) {
    const int i = 8 * e;
    int16_t *most = out + 5 * n + 2 * e;
    if (!kind[e]) {
      for (int c = 0; c < 3; c++) w8_keep(out + c * n + i, w8_of_fourths(soft + (2 + c) * places, 2 * e));
      most[0] = most[1] = 0;
      continue;
    }
    const w8i lx = w8_load(lean_x + i), ly = w8_load(lean_y + i);
    w8i col[3];
    w8_seen(w, w8_even(x, x_by, i), w8(y), lx, ly, col);
    if (i + 8 > from) {
      const w8i there = w8_for_green(w8_load(much + i), col[1], w8(w->covers[3]));
      for (int c = 0; c < 3; c++) col[c] = w8_mix(col[c], w8(w->over[c]), w8_times_by(there, w->covers[c]));
    }
    for (int c = 0; c < 3; c++) w8_keep(out + c * n + i, col[c]);
    w8_most_of_fours(w8_greatest(w8_absolute(lx), w8_absolute(ly)), most);
  }
}

// Marks those of n eights where water leans more than so much in either of two
// rows of that. Whether there are any.
int sonora_rainrings_strong(const int16_t *restrict a, const int16_t *restrict b, int16_t strong, int n, uint8_t *restrict kind) {
  w8i any = w8(0);
  for (int e = 0; e < n; e += 8) {
    const w8i yes = w8_greatest(w8_load(a + e), w8_load(b + e)) > w8(strong);
    const w8b of = w8_low((w8u)yes & 1);
    memcpy(kind + e, &of, 8);
    any |= yes;
  }
  return w8_some(any);
}

// Which eights of a row drops have their rings in: on both sides of each, or
// all through it. Sixteen drops are told by how far across and down they are,
// and where their rings begin and end; the row by its first point, how far
// apart its points are, and how many eights there are. Two stretches come out
// for each, the first eight of them and the one after the last.
void sonora_rainrings_stretches(const float drops[4][16], float x, float y, float step, int eights, uint8_t out[16][4]) {
  const float by = 0.125f / step;
  const w4f none = {0}, last = (float)eights + none;
  for (int i = 0; i < 16; i += 4) {
    w4f at, down, from, to;
    memcpy(&at, drops[0] + i, 16), memcpy(&down, drops[1] + i, 16), memcpy(&from, drops[2] + i, 16), memcpy(&to, drops[3] + i, 16);
    down -= y, down *= down, at = (at - x) * by;
    const w4f room = to * to - down, hole = w4_sqrt(w4_max(from * from - down, none)) * by, wide = w4_sqrt(w4_max(room, none)) * by;
    // (A point is good for half of the way to the next on either side, and
    // rather one eight too many than one too few.)
    const w4i a = w4_whole(w4_min(w4_max(at - wide - 0.0625f, none), last)), b = w4_whole(w4_min(w4_max(at - hole + 1.1875f, none), last));
    const w4i c = w4_whole(w4_min(w4_max(at + hole - 0.0625f, none), last)), d = w4_whole(w4_min(w4_max(at + wide + 1.1875f, none), last));
    const w4i some = room > none, one = b >= c;
    const w4i ends[4] = {a & some, ((one & d) | (~one & b)) & some, c & some & ~one, d & some & ~one};
    for (int k = 0; k < 4; k++) for (int e = 0; e < 4; e++) out[i + k][e] = (uint8_t)ends[e][k];
  }
}

// The last thing done to eight of them: what lies over all, and less light by
// how dark it is.
INLINE void w8_shown(const uint8_t *restrict shown, const struct bound *restrict bound, const struct water *restrict w, const int16_t *restrict much, w8i col[3], w8i dark, uint8_t *restrict rgba) {
  if (much) for (int c = 0; c < 3; c++) col[c] = w8_mix(col[c], w8(w->over[c]), w8_load(much));
  const w8i light[3] = {w8_by(dark, -0.06f), w8_by(dark, -0.04f), w8_by(dark, -0.025f)};
  w8_in_steps(shown, bound, 1, col, light);
  w8_put_bytes(col, rgba);
}

// Eight points from a row that is given at every other one, from the one before
// the first of them on.
INLINE w8i w8_from_half(w8i row) {
#ifdef __ARM_NEON
  const int16x4_t a = vget_low_s16(Q16(row)), b = vget_high_s16(Q16(row)), here = vext_s16(a, b, 1);
  const int16x4_t near = vhadd_s16(here, vext_s16(a, b, 2)), far = vhadd_s16(a, vext_s16(a, b, 3));
  const int16x4x2_t both = vzip_s16(here, vqadd_s16(near, vshr_n_s16(vsub_s16(near, far), 3)));
  return (w8i)vcombine_s16(both.val[0], both.val[1]);
#else
  w8i out;
  for (int i = 0; i < 4; i++) {
    const int near = (row[i + 1] + row[i + 2]) >> 1, far = (row[i] + row[i + 3]) >> 1;
    out[2 * i] = row[i + 1], out[2 * i + 1] = s_bounded(near + ((near - far) >> 3));
  }
  return out;
#endif
}

// Shows those eights of a row that `kind` marks, from how the water leans in
// the one or the four rows of every other point that sonora8_from_halves has.
// What is marked with a 2 has something on it: its light goes to `col`, with
// how dark it is beside it.
void sonora_rainrings_row(const uint8_t *restrict shown, const struct bound *restrict bound, const struct water *restrict w, const uint8_t *restrict kind, const int16_t *const of[4], int many, struct even x, int16_t y, const int16_t *restrict much, int from, int n, int16_t *restrict col, uint8_t *restrict rgba) {
  const w8i x_by = w8_even_by(x);
  for (int i = 0; i < n; i += 8) {
    if (!kind[i / 8]) continue;
    w8i lean[2];
    for (int c = 0; c < 2; c++) {
      const int at = (3 + c) * many + 3 + i / 2;
      lean[c] = w8_from_half(of[1] ? w8_midway(w8_load(of[0] + at), w8_load(of[1] + at), w8_load(of[2] + at), w8_load(of[3] + at)) : w8_load(of[0] + at));
    }
    const w8i dark = w8_dark(lean[0], lean[1]);
    w8i light[3];
    w8_water(w, w8_even(x, x_by, i), w8(y), lean[0], lean[1], light);
    if (kind[i / 8] == 1) {
      w8_shown(shown, bound, w, i + 8 > from ? much + i : 0, light, dark, rgba + 4 * i);
    } else {
      for (int c = 0; c < 3; c++) w8_keep(col + c * n + i, light[c]);
      w8_keep(col + 3 * n + i, dark);
    }
  }
}

// Shows those that had something on them.
void sonora_rainrings_last(const uint8_t *restrict shown, const struct bound *restrict bound, const struct water *restrict w, const uint8_t *restrict kind, const int16_t *restrict much, int from, int n, const int16_t *restrict col, uint8_t *restrict rgba) {
  for (int i = 0; i < n; i += 8) {
    if (kind[i / 8] < 2) continue;
    w8i of[3] = {w8_load(col + i), w8_load(col + n + i), w8_load(col + 2 * n + i)};
    w8_shown(shown, bound, w, i + 8 > from ? much + i : 0, of, w8_load(col + 3 * n + i), rgba + 4 * i);
  }
}

// --- petals -------------------------------------------------------------------------------

// Where the first point of a row is on a petal, across and along it, and how
// much more each after that, in 8192ths of its size; that size, as a part of
// 16 of Sonora's; how far off its shadow is, and which way the light comes.
struct petal { struct even x, y; int16_t size, shadow[2], light[2], none; };
// What there is at 512 places along any: the color and how wide it is there,
// that alone, and one over how far a place is from where the veins begin.
struct shape { const int16_t *look, *wide, *over; };

// How far inside a petal a point is, or how far outside.
INLINE w8i w8_petal(w8i across, w8i y, w8i wide) {
  const w8i nick = y - W8(5161) - w8_times(w8_ease(w8_part(across, 0, 2130)), W8(2458));
  return w8_greatest(w8_greatest(w8_by(w8_less(across, wide), 0.8f), nick), W8(-8192) - y);
}
// Which of those places it is at.
INLINE w8i w8_place(w8i y) { return w8_greatest(w8_more(W8(16384), w8_lift(y, 1)), w8(0)) >> 6; }

// Lays one over so many eights of a row's light.
void sonora_rainrings_petal(const struct petal *restrict p, const struct shape *restrict shape, int from, int to, int n, int16_t *restrict col) {
  const w8i x_by = w8_even_by(p->x), y_by = w8_even_by(p->y);
  for (int i = 8 * from; i < 8 * to; i += 8) {
    const w8i x = w8_even(p->x, x_by, i), y = w8_even(p->y, y_by, i), at = w8_place(y);
    const struct fours look = w8_four_from(shape->look, at);
    // (In 512ths of one of Sonora's.)
    const w8i d = w8_times_by(w8_petal(w8_absolute(x), y, look.d), p->size);
    const w8i sx = x - w8(p->shadow[0]), sy = y - w8(p->shadow[1]);
    const w8i under = w8_times_by(w8_petal(w8_absolute(sx), sy, w8_from(shape->wide, w8_place(sy))), p->size);
    const w8i shade = w8_by(w8_times(w8_ease(w8_part(W8(1792) - under, 0, 3328)), w8_ease(w8_part(d, -205, 614))), 0.15f);
    const w8i in = w8_ease(w8_part(W8(307) - d, 0, 614)), rim = w8_by(w8_ease(w8_part(W8(666) - w8_absolute(d + W8(461)), 0, 563)), 0.55f);
    // Veins fan out from the narrow end, thirty waves to a radian.
    const w8i q = 3 * w8_times(w8_lift(x, 1), w8_from(shape->over, at)), q2 = w8_lift(w8_times(q, q), 1);
    const w8i angle = w8_times(q, W8(32692) - w8_times(q2, W8(19920) - w8_by(q2, 0.391113f)));
    const w8i vein = w8_cosine(19 * angle + w8_by(angle, 0.0986f));
    const w8i bright = W8(P14(0.985)) + w8_by(vein, 0.02f) + w8_by(w8_times_by(x, p->light[0]) + w8_times_by(y, p->light[1]), 0.1182f);
    const w8i color[3] = {look.a, look.b, look.c};
    for (int c = 0; c < 3; c++) {
      w8i of = w8_load(col + c * n + i);
      of -= w8_times(of, shade);
      of = w8_mix(of, w8_lift(w8_times(color[c], bright), 1), in);
      w8_keep(col + c * n + i, w8_mix(of, W8(FULL), rim));
    }
  }
}
