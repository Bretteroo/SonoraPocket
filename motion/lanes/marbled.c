// SPDX-License-Identifier: AGPL-3.0-only

// The rows of marbled (../src/pictures/marbled.rs says how they are laid out).
// Four looks are taken at each point. Lengths are in units of the paper's own.

#include "eights.h"

// Where a row is while the paper swims a little: along a row that goes by one
// smooth step from one number to the next, for each cell of a wide grid.
struct swim {
  // How far through that step each point is, and the cell it is in.
  const int16_t *eased;
  const uint8_t *cell;
  // The first number, and half of what is more to the next one, in each cell,
  // in 1800ths.
  int16_t from[8], more[8];
};

struct marbled {
  // By how far down a place is: how far the comb's wave has it to one side
  // and how much more that is a unit further down, in 256ths; and the same of
  // where it is between the teeth of the comb that is drawn across, that come
  // round every 65536.
  const int16_t *waves;
  // The teeth of the three combs: how far they carry the paint that lies so
  // far on from one. (The number after the last is the first again.)
  const int16_t *across, *along, *rake;
  // The sine and then the cosine, by 2048ths of a turn; and the bands of
  // color, by 128ths of one, from BANDS_BEFORE nothing on, a byte of each.
  const int16_t *sines;
  const uint32_t *bands;
  const uint32_t *corners;
  // How much the paper took of each point (in 16384ths), and how pale it is
  // across, if that is not the same.
  const int16_t *paper, *pale;
  struct swim swim[2];
  // Where the points of the row are across, in 65536ths of twice the gap of
  // the first comb, in 256ths, and in 256ths of a cell of the noise.
  struct even teeth, place, cells;
  // How far down the row is: as a line of `waves`, in 64ths; in 65536ths of
  // the gap of the second comb; and in 100ths, from the middle.
  int32_t line, between, down;
  // How far each comb has been drawn: the first in 1900ths, the others in
  // 256ths; and how far the last has gone along since.
  int32_t drawn[3], gone;
  // Where in its turn the sine is by which the bands were laid.
  int32_t laid;
  // How pale all of the row is; the paper; and the least of each color there
  // is among the bands, and what 32640 more of it is.
  int32_t paler;
  int16_t light[3], least[3], more[3];
};
#define BANDS_BEFORE 10

// Where the four looks are, across and down.
static const float looks[4][2] = {{0.08f, 0.24f}, {-0.24f, 0.08f}, {0.24f, -0.08f}, {-0.08f, -0.24f}};

struct lines {
  // Of each point: how far the paper swims there; where it is across, by the
  // teeth of the first comb and in 256ths, between the teeth of the second,
  // and how far down; how far the wave has it aside; how much more of that and
  // of the first a look further down has; and how far it is past the middle
  // of its line of `waves`.
  int16_t *swim[2], *teeth, *place, *between, *down, *aside, *aside_on, *teeth_on, *past;
  // How far aside each look is when all is drawn, and how far down.
  int16_t *x[4], *y[4];
};
#define LINES 18

#define STEP static __attribute__((noinline)) void

STEP swim_at(const struct swim *restrict s, int n, int16_t *restrict to) {
  for (int i = 0; i < n;) {
    const int cell = s->cell[i] & 7;
    int end = i + 1;
    while (end < n && s->cell[end] == s->cell[i]) end++;
    const int16_t *eased = s->eased;
    const int16_t from = s->from[cell], more = s->more[cell];
    // (Those left of the first eight, or right of the last, by themselves.)
    for (; i < end && i % 8; i++) to[i] = (int16_t)(from + (eased[i] * more >> 14));
    for (; i + 8 <= end; i += 8) w8_keep(to + i, w8(from) + 2 * w8_times_by(w8_load(eased + i), more));
    for (; i < end; i++) to[i] = (int16_t)(from + (eased[i] * more >> 14));
  }
}

STEP places_at(const struct marbled *restrict m, int n, const struct lines *restrict l) {
  const w8i teeth_by = w8_even_by(m->teeth), place_by = w8_even_by(m->place);
  for (int i = 0; i < n; i += 8) {
    const w8i sx = w8_load(l->swim[0] + i), sy = w8_load(l->swim[1] + i);
    const w8i line = w8((int16_t)m->line) + w8_by(sy, 128.0f / 1800.0f);
    const struct fours wave = w8_four_from(m->waves, (w8i)((w8u)(line ^ W8(-32768)) >> 6));
    const w8i past = (line & 63) - 32;
    w8_keep(l->past + i, past);
    w8_keep(l->aside + i, wave.a), w8_keep(l->aside_on + i, wave.b);
    w8_keep(l->teeth + i, w8_even(m->teeth, teeth_by, i) + w8_by(sx, 65536.0f / 124.0f / 1800.0f) + wave.c), w8_keep(l->teeth_on + i, wave.d);
    w8_keep(l->place + i, w8_even(m->place, place_by, i) + w8_by(sx, 256.0f / 1800.0f) + w8((int16_t)m->gone));
    w8_keep(l->between + i, w8((int16_t)m->between) + 2 * sy - w8_by(sy, 2.0f - 65536.0f / 19.0f / 1800.0f));
    w8_keep(l->down + i, w8((int16_t)m->down) + w8_by(sy, 100.0f / 1800.0f));
  }
}

// How far a comb carries what lies at eight places between its teeth, each of
// which is 65536 over 2 to the `by` numbers of its table from the next.
#define COMB(table, at, by) ({ \
  const w8u at_ = (w8u)(at); \
  const struct pairs two_ = w8_pairs_from(table, (w8i)(at_ >> (by))); \
  w8_mix(two_.a, two_.b, (w8i)((at_ << (16 - (by))) >> 1)); })

// One look: the pair of combs drawn across in a wave, the fine one along, and
// the rake up and down.
STEP look_at(const struct marbled *restrict m, int k, int n, const struct lines *restrict l) {
  const float dx = looks[k][0], dy = looks[k][1];
  const w8i on = w8((int16_t)(dy * 128.0f)), teeth = w8((int16_t)(dx * 65536.0f / 124.0f)), aside = w8((int16_t)(dx * 256.0f)), between = w8((int16_t)(dy * 65536.0f / 19.0f)), down = w8((int16_t)(dy * 100.0f));
  for (int i = 0; i < n; i += 8) {
    const w8i past = (w8_load(l->past + i) + on) << 8;
    const w8i first = w8_times_by(COMB(m->across, w8_load(l->teeth + i) + teeth + w8_times(w8_load(l->teeth_on + i), past), 6), (int16_t)m->drawn[0]);
    const w8i second = w8_times_by(COMB(m->along, w8_load(l->between + i) + between + first + w8_by(first, 65536.0f / 19.0f / 1900.0f - 1.0f), 7), (int16_t)m->drawn[1]);
    const w8i x = w8_load(l->aside + i) + aside + w8_times(w8_load(l->aside_on + i), past) + second;
    const w8i third = w8_times_by(COMB(m->rake, w8_load(l->place + i) + x, 7), (int16_t)m->drawn[2]);
    w8_keep(l->x[k] + i, x);
    w8_keep(l->y[k] + i, w8_load(l->down + i) + down + w8_by(first, 100.0f / 1900.0f) + w8_by(third, 100.0f / 256.0f));
  }
}

// `noise` at eight places as w8_noise has it, and how much more it is a cell
// further across and further down, in 32768ths of two.
#ifdef __ARM_NEON
INLINE w8i sloping(const uint32_t *restrict four, struct easing ease, w8u x, w8u y, w8i *restrict across, w8i *restrict down) {
  uint32_t at[4];
  w8_apart((w8i)vsriq_n_u16((uint16x8_t)y, (uint16x8_t)x, 8), at);
#define TWO(i) vld1_lane_u32(four + (at[i] >> 16), vld1_dup_u32(four + (at[i] & 0xffff)), 1)
  const uint32x4_t p = vcombine_u32(TWO(0), TWO(1)), q = vcombine_u32(TWO(2), TWO(3));
#undef TWO
  const uint8x16_t part = vcombine_u8(vmovn_u16((uint16x8_t)x), vmovn_u16((uint16x8_t)y));
  const uint8x16_t step = vshrq_n_u8(part, 3), on = vandq_u8(part, vdupq_n_u8(7));
  const uint16x8_t ex = vmlal_u8(vshll_n_u8(w8_eased(ease.at, vget_low_u8(step)), 3), w8_easing_on(ease.on, vget_low_u8(step)), vget_low_u8(on));
  const uint16x8_t ey = vmlal_u8(vshll_n_u8(w8_eased(ease.at, vget_high_u8(step)), 3), w8_easing_on(ease.on, vget_high_u8(step)), vget_high_u8(on));
  const uint8x8_t ux = vrshrn_n_u16(ex, 3);
  const uint8x8x2_t twice = vzip_u8(ux, ux);
  const uint8x16x2_t side = vuzpq_u8((uint8x16_t)p, (uint8x16_t)q);
  const uint16x8_t a = vmlal_u8(vmull_u8(vget_low_u8(side.val[0]), vmvn_u8(twice.val[0])), vget_low_u8(side.val[1]), twice.val[0]);
  const uint16x8_t b = vmlal_u8(vmull_u8(vget_high_u8(side.val[0]), vmvn_u8(twice.val[1])), vget_high_u8(side.val[1]), twice.val[1]);
  const uint16x8x2_t row = vuzpq_u16(a, b), more = vuzpq_u16(vsubl_u8(vget_low_u8(side.val[1]), vget_low_u8(side.val[0])), vsubl_u8(vget_high_u8(side.val[1]), vget_high_u8(side.val[0])));
  const w8i above = (w8i)vshrq_n_u16(row.val[0], 1), below = (w8i)vshrq_n_u16(row.val[1], 1), eased_down = (w8i)vshlq_n_u16(ey, 4);
  // Four times the way there and the way back, times itself.
  const uint8x16_t back = vmvnq_u8(part);
  w8i steep_x = (w8i)vmull_u8(vget_low_u8(part), vget_low_u8(back)), steep_y = (w8i)vmull_u8(vget_high_u8(part), vget_high_u8(back));
  steep_x = w8_times(2 * steep_x, 2 * steep_x), steep_y = w8_times(2 * steep_y, 2 * steep_y);
  *across = w8_by(w8_times(w8_mix((w8i)more.val[0] << 7, (w8i)more.val[1] << 7, eased_down), steep_x), 0.9375f);
  *down = w8_by(w8_times(below - above, steep_y), 0.9375f);
  return w8_mix(above, below, eased_down);
}
#else
INLINE w8i sloping(const uint32_t *restrict four, struct easing ease, w8u x, w8u y, w8i *restrict across, w8i *restrict down) {
  for (int i = 0; i < 8; i++) {
    const uint32_t v = four[(y[i] & 0xff00) | x[i] >> 8];
    const float a = (float)(v & 255), b = (float)(v >> 8 & 255), c = (float)(v >> 16 & 255), d = (float)(v >> 24), fx = (float)(x[i] & 255) / 256.0f, fy = (float)(y[i] & 255) / 256.0f;
    const float ux = fx * fx * fx * (fx * (fx * 6.0f - 15.0f) + 10.0f), uy = fy * fy * fy * (fy * (fy * 6.0f - 15.0f) + 10.0f);
    const float dx = 30.0f * fx * fx * (1.0f - fx) * (1.0f - fx), dy = 30.0f * fy * fy * (1.0f - fy) * (1.0f - fy);
    (*across)[i] = (int16_t)(((b - a) + ((d - c) - (b - a)) * uy) * dx * (16384.0f / 255.0f));
    (*down)[i] = (int16_t)(((c + (d - c) * ux) - (a + (b - a) * ux)) * dy * (16384.0f / 255.0f));
  }
  return w8_noise(four, ease, x, y);
}
#endif

// The colors of the bands at eight places for each of the four looks, added.
#ifdef __ARM_NEON
INLINE void colors_of(const uint32_t *restrict bands, const w8i at_[4], w8i of[3]) {
  uint16x8_t a = vdupq_n_u16(0), b = a, c = a, d = a;
  for (int k = 0; k < 4; k++) {
    uint32_t at[4];
    w8_apart(at_[k], at);
#define TWO(i) (uint8x8_t)vld1_lane_u32(bands + (at[i] >> 16), vld1_dup_u32(bands + (at[i] & 0xffff)), 1)
    a = vaddw_u8(a, TWO(0)), b = vaddw_u8(b, TWO(1)), c = vaddw_u8(c, TWO(2)), d = vaddw_u8(d, TWO(3));
#undef TWO
  }
  const uint16x8x2_t x = vuzpq_u16(a, b), y = vuzpq_u16(c, d), red = vuzpq_u16(x.val[0], y.val[0]), green = vuzpq_u16(x.val[1], y.val[1]);
  of[0] = (w8i)red.val[0], of[1] = (w8i)green.val[0], of[2] = (w8i)red.val[1];
}
#else
INLINE void colors_of(const uint32_t *restrict bands, const w8i at[4], w8i of[3]) {
  for (int c = 0; c < 3; c++) for (int i = 0; i < 8; i++) of[c][i] = (int16_t)((bands[at[0][i]] >> 8 * c & 255) + (bands[at[1][i]] >> 8 * c & 255) + (bands[at[2][i]] >> 8 * c & 255) + (bands[at[3][i]] >> 8 * c & 255));
}
#endif

// Which band each look is in, by where one place between them is and how much
// more a unit further across and down makes there; and what comes of them.
STEP bands_at(const uint8_t *restrict shown, const struct bound *restrict bound, const struct marbled *restrict m, int n, const struct lines *restrict l, uint8_t *restrict rgba) {
  const struct easing ease = w8_easing();
  const w8i cells_by = w8_even_by(m->cells), none[3] = {w8(0), w8(0), w8(0)};
  for (int i = 0; i < n; i += 8) {
    w8i x[4], y[4], at[4], of[3], slope_x, slope_y;
    for (int k = 0; k < 4; k++) x[k] = w8_load(l->x[k] + i), y[k] = w8_load(l->y[k] + i);
    const w8i mx = (x[0] >> 2) + (x[1] >> 2) + (x[2] >> 2) + (x[3] >> 2), my = (y[0] >> 2) + (y[1] >> 2) + (y[2] >> 2) + (y[3] >> 2);
    const w8i cx = w8_even(m->cells, cells_by, i) + w8_by(w8_load(l->swim[0] + i), 7.68f / 1800.0f) + w8_by(mx, 0.03f), cy = w8_by(my, 0.0768f) + W8((int16_t)(140.0f * 7.68f));
    const w8i noise = sloping(m->corners, ease, (w8u)cx, (w8u)cy, &slope_x, &slope_y);
    // (A cell is 8533 256ths, of which .02 radians each unit is 27.16 turns.)
    const struct pairs bow = w8_two_from(m->sines, (w8i)((w8u)(cx * 27 + w8_by(cx, 0.1624f) + W8((int16_t)(2.0f * 10430.378f))) >> 5));
    const w8i laid = my + w8_by(bow.a, 700.0f / 32768.0f) + w8_by(noise, 500.0f / ALL_NOISE);
    const struct pairs wide = w8_two_from(m->sines, (w8i)((w8u)(laid * 4 + w8_by(laid, 0.48506f) + w8((int16_t)m->laid)) >> 5));
    const w8i band = w8_more(w8_by(laid, 1024.0f / 2100.0f) + w8_by(wide.a, 409.6f / 32768.0f), W8((int16_t)(140.0f * 1024.0f / 21.0f + BANDS_BEFORE * 1024.0f)));
    // How many 1024ths of a band a 100th further is, there.
    const w8i by = W8(P15(1024.0f / 2100.0f)) + w8_by(wide.b, 0.4f * 0.043f * 10.24f);
    const w8i by_x = w8_times(by, w8_by(bow.b, 0.14f * 100.0f / 256.0f) + w8_by(slope_x, 0.3f * 100.0f / 256.0f)), by_y = by + w8_times(by, w8_by(slope_y, 0.3f));
    for (int k = 0; k < 4; k++) at[k] = w8_greatest(w8_more(band, w8_times(x[k] - mx, by_x) + w8_times(y[k] - my, by_y)), w8(0)) >> 3;
    colors_of(m->bands, at, of);
    const w8i pale = m->pale ? w8_load(m->pale + i) + w8((int16_t)m->paler) : w8((int16_t)m->paler), paper = w8_load(m->paper + i);
    for (int c = 0; c < 3; c++) of[c] = 2 * w8_times(w8_mix(w8(m->least[c]) + w8_times_by(of[c] << 5, m->more[c]), w8(m->light[c]), pale), paper);
    w8_put(shown, bound, of, none, rgba + 4 * i);
  }
}

void sonora_marbled(const uint8_t *restrict shown, const struct bound *restrict bound, const struct marbled *restrict m, int n, uint8_t *restrict rgba) {
  int16_t all[LINES][n] __attribute__((aligned(16)));
  const struct lines l = {{all[0], all[1]}, all[2], all[3], all[4], all[5], all[6], all[7], all[8], all[9], {all[10], all[11], all[12], all[13]}, {all[14], all[15], all[16], all[17]}};
  for (int k = 0; k < 2; k++) swim_at(m->swim + k, n, l.swim[k]);
  places_at(m, n, &l);
  for (int k = 0; k < 4; k++) look_at(m, k, n, &l);
  bands_at(shown, bound, m, n, &l, rgba);
}
