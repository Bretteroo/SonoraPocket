// SPDX-License-Identifier: AGPL-3.0-only

// Koi Pond's rows, eight points at a time (../src/eights/koi.rs).
//
// A fish is worked out in terms of its own: how far along it a point is and
// how far across, in 8192ths of its length, its bending taken out. What goes
// by one of those alone, by one angle, or by where on a scale a point is, is
// looked up. Light is in 16384ths, and parts of one are in 32768ths.

#include "day.h"
#include "spread.h"

// --- what the rows are painted on ---------------------------------------------------

// A row. Of each eight points `flags` says whether a ring stirs them and
// whether anything is painted over the water there; only then there is light
// in `red`, `green`, and `blue`, and how much of it is ink. If a ring comes
// into the row, `across` and `down` are how far out of its place each is seen.
// `many` is how many points there are, in whole eights.
struct strip { int16_t *red, *green, *blue, *ink, *across, *down; uint8_t *flags, *net; int32_t many; };
enum { STIRRED = 1, PAINTED = 2 };

INLINE w8v3 strip_light(const struct strip *restrict s, int i) { return (w8v3){w8_load(s->red + i), w8_load(s->green + i), w8_load(s->blue + i)}; }
INLINE void strip_keep(const struct strip *restrict s, int i, w8v3 c) { w8_keep(s->red + i, c.x), w8_keep(s->green + i, c.y), w8_keep(s->blue + i, c.z); }

// Some of the way to a color, which is given by its three numbers.
INLINE w8v3 toward(w8v3 c, const int16_t *restrict to, w8i much) {
  const w4h v = w4_halves(to);
  return (w8v3){w8_mix(c.x, w8_all(v, 0), much), w8_mix(c.y, w8_all(v, 1), much), w8_mix(c.z, w8_all(v, 2), much)};
}

#ifdef __ARM_NEON
// a times b, so many bits down, as far as sixteen bits go.
#define w8_scaled(a, b, bits) ({ \
  const int16x8_t a_ = Q16(a), b_ = Q16(b); \
  (w8i)vcombine_s16(vqshrn_n_s32(vmull_s16(vget_low_s16(a_), vget_low_s16(b_)), bits), vqshrn_n_s32(vmull_s16(vget_high_s16(a_), vget_high_s16(b_)), bits)); })
// x times itself, and `more`, twelve bits down, as far as sixteen bits with no
// sign go.
INLINE w8i w8_squares(w8i x, int32_t more) {
  const int16x4_t low = vget_low_s16(Q16(x)), high = vget_high_s16(Q16(x));
  const int32x4_t on = vdupq_n_s32(more);
  return (w8i)vcombine_u16(vqshrun_n_s32(vmlal_s16(on, low, low), 12), vqshrun_n_s32(vmlal_s16(on, high, high), 12));
}
#else
#define w8_scaled(a, b, bits) ({ const w8i a_ = (a), b_ = (b); EIGHT(s_bounded((a_[i] * b_[i]) >> (bits))); })
INLINE w8i w8_squares(w8i x, int32_t more) {
  w8u out;
  for (int i = 0; i < 8; i++) { const int v = (x[i] * x[i] + more) >> 12; out[i] = (uint16_t)(v > 65535 ? 65535 : v); }
  return (w8i)out;
}
#endif

// What part of a way so wide x has gone, `by` being 32767 over that; and the
// same eased.
INLINE w8i w8_gone(w8i x, int wide, int by) { return w8_least(w8_greatest(x, w8(0)), w8(wide)) * (int16_t)by; }
INLINE w8i w8_eased_gone(w8i x, int wide, int by) { return w8_ease(w8_gone(x, wide, by)); }

#ifdef __ARM_NEON
#define w8_lane_half(v, n) ((n) < 4 ? vget_low_s16(Q16(v)) : vget_high_s16(Q16(v)))
// One of eight in all of them, what eight are taken times it, and the same of
// whole numbers.
#define w8_lane(v, n) ((w8i)vdupq_lane_s16(w8_lane_half(v, n), (n) & 3))
#define w8_times_lane8(a, v, n) ((w8i)vqrdmulhq_lane_s16(Q16(a), w8_lane_half(v, n), (n) & 3))
#define w8_mull_lane8(a, v, n) ((w8i)vmulq_lane_s16(Q16(a), w8_lane_half(v, n), (n) & 3))
INLINE w8i w8_plain_far(w8i v) { return (w8i)vabsq_s16(Q16(v)); }
// a less b, or nothing.
INLINE w8u w8_over(w8u a, w8u b) { return (w8u)vqsubq_u16((uint16x8_t)a, (uint16x8_t)b); }
// Half of what is left of a number when x is taken from it.
INLINE w8i w8_half_less(int from, w8i x) { return (w8i)vhsubq_u16(vdupq_n_u16((uint16_t)from), (uint16x8_t)x); }
// The 32nd part of each, as bytes; and bytes, as they are times so many, and
// halved.
INLINE void w8_keep_bytes(uint8_t *restrict to, w8i x) { vst1_u8(to, vqshrun_n_s16(Q16(x), 5)); }
INLINE w8i w8_by_byte(const uint8_t *restrict of, int by) { return (w8i)vmull_u8(vld1_u8(of), vdup_n_u8((uint8_t)by)); }
INLINE w8i w8_half_byte(const uint8_t *restrict of) { return (w8i)vmovl_u8(vshr_n_u8(vld1_u8(of), 1)); }
// Eight pixels out of numbers of 128ths, and those that have so many bytes
// more for all of the light there is, by 256ths.
INLINE void eight_shown(uint8_t *restrict rgba, w8i r, w8i g, w8i b) {
  vst4_u8(rgba, (uint8x8x4_t){{vqshrun_n_s16(Q16(r), 7), vqshrun_n_s16(Q16(g), 7), vqshrun_n_s16(Q16(b), 7), vdup_n_u8(255)}});
}
INLINE void w8_put_added(uint8_t *restrict rgba, const uint8_t *restrict net, w8i by, w8i r, w8i g, w8i b) {
  const uint8x8_t light = vld1_u8(net), all = vmovn_u16((uint16x8_t)by);
  vst4_u8(rgba, (uint8x8x4_t){{
    vaddhn_u16((uint16x8_t)r, vmull_u8(light, vdup_lane_u8(all, 4))), vaddhn_u16((uint16x8_t)g, vmull_u8(light, vdup_lane_u8(all, 5))), vaddhn_u16((uint16x8_t)b, vmull_u8(light, vdup_lane_u8(all, 6))), vdup_n_u8(255)}});
}
#else
#define w8_lane(v, n) w8((v)[n])
#define w8_times_lane8(a, v, n) w8_times_by(a, (v)[n])
#define w8_mull_lane8(a, v, n) ((a) * w8((v)[n]))
INLINE w8i w8_plain_far(w8i v) { return EIGHT((int16_t)(v[i] < 0 ? -v[i] : v[i])); }
INLINE w8u w8_over(w8u a, w8u b) { w8u out; for (int i = 0; i < 8; i++) out[i] = a[i] > b[i] ? a[i] - b[i] : 0; return out; }
INLINE w8i w8_half_less(int from, w8i x) { return EIGHT((int16_t)((from - (uint16_t)x[i]) >> 1)); }
INLINE void w8_keep_bytes(uint8_t *restrict to, w8i x) { for (int i = 0; i < 8; i++) { const int v = x[i] >> 5; to[i] = (uint8_t)(v < 0 ? 0 : v > 255 ? 255 : v); } }
INLINE w8i w8_by_byte(const uint8_t *restrict of, int by) { return EIGHT((int16_t)(of[i] * by)); }
INLINE w8i w8_half_byte(const uint8_t *restrict of) { return EIGHT((int16_t)(of[i] >> 1)); }
INLINE void eight_shown(uint8_t *restrict rgba, w8i r, w8i g, w8i b) {
  const w8i of[3] = {r, g, b};
  for (int i = 0; i < 8; i++) {
    for (int c = 0; c < 3; c++) rgba[4 * i + c] = (uint8_t)(of[c][i] < 0 ? 0 : of[c][i] >> 7);
    rgba[4 * i + 3] = 255;
  }
}
INLINE void w8_put_added(uint8_t *restrict rgba, const uint8_t *restrict net, w8i by, w8i r, w8i g, w8i b) {
  const w8u of[3] = {(w8u)r, (w8u)g, (w8u)b};
  for (int i = 0; i < 8; i++) {
    for (int c = 0; c < 3; c++) rgba[4 * i + c] = (uint8_t)((uint16_t)(of[c][i] + net[i] * (uint8_t)by[4 + c]) >> 8);
    rgba[4 * i + 3] = 255;
  }
}
#endif

// How far from a middle eight places are, in what their places are given in,
// and which way, in 65536ths of a turn.
struct round { w8i far, turn; };

// Two of eight numbers, none less than nothing, both made so much larger that
// the first is half of all there is or more.
#ifdef __ARM_NEON
INLINE void w8_enlarge(w8i *restrict a, w8i *restrict b) {
  const int16x8_t by = vsubq_s16(vclzq_s16(Q16(*a)), vdupq_n_s16(1));
  *a = (w8i)vshlq_s16(Q16(*a), by), *b = (w8i)vshlq_s16(Q16(*b), by);
}
#else
INLINE void w8_enlarge(w8i *restrict a, w8i *restrict b) {
  for (int i = 0; i < 8; i++) { const int by = __builtin_clz((unsigned)(*a)[i] | 1) - 17; (*a)[i] = (int16_t)((*a)[i] << by), (*b)[i] = (int16_t)((*b)[i] << by); }
}
#endif

INLINE struct round w8_round_a_middle(w8i x, w8i y) {
  const w8i across = w8_far(x), down = w8_far(y), least = w8_least(across, down), most = w8_greatest(w8_greatest(across, down), w8(1));
  w8i a = most, b = least;
  w8_enlarge(&a, &b);
  // Half of one over it: a curve that is near, and once nearer.
  const w8i z = w8_more(w8(32767) - a, w8(32767) - a);
  w8i over = w8_times(z, w8_by(z, 0.32322f) + W8(P15(0.1616112f))) + W8(P15(0.505056f));
  over += w8_times(over, 2 * (w8(16384) - w8_times(a, over)));
  const w8i half = w8_times(b, over), part = w8_more(half, half), square = w8_times(part, part);
  w8i turn = w8_times(part, W8(10428) + w8_times(square, W8(-3402) + w8_times(square, W8(1634) + w8_times(square, W8(-470)))));
  turn = w8_pick(down > across, w8(16384) - turn, turn);
  turn = w8_pick(x < w8(0), w8(-32768) - turn, turn);
  const w8i above = y >> 15;
  return (struct round){most + w8_times(most, w8_times(square, W8(P15(0.49699505f)) + w8_times(square, W8(P15(-0.10725825f)) + w8_by(square, 0.02447676f)))), (turn ^ above) - above};
}

// --- the surface --------------------------------------------------------------------

// How high a ring stands at 2048 places, evenly between every fourth of them.
void sonora_koi_high(const int16_t *restrict of, int16_t *restrict high) {
  for (int i = 0; i < 512; i += 8) {
    w8i four[4];
    SPREAD(of + i, 4, four);
    for (int k = 0; k < 4; k++) w8_keep(high + 4 * i + 8 * k, four[k]);
  }
}

// A ring on the surface, in a row: how far each point is from its middle, as
// 16384ths of how far out it goes; how high it stands by how far off that is,
// squared, at 2048 places; and which eights it comes into.
struct ring { struct even x; int32_t yy; int16_t y; const int16_t *high; int32_t from, to; };

void sonora_koi_ring(const struct ring *restrict ring, const struct strip *restrict s) {
  const w8i by = w8_even_by(ring->x), y = w8(ring->y);
  for (int i = ring->from; i < ring->to; i += 8) {
    const w8i x = w8_even(ring->x, by, i);
    const w8i high = w8_from(ring->high, (w8i)((w8u)w8_squares(x, ring->yy) >> 5));
    s->flags[i >> 3] |= STIRRED;
    w8_keep(s->across + i, w8_load(s->across + i) + w8_times(x, high)), w8_keep(s->down + i, w8_load(s->down + i) + w8_times(y, high));
  }
}

// Two nets of light, read out of noise at a row of places, led about by two
// softer fields: `warp` has each of these at the corners the row goes
// between. What comes out is how far each is from halfway, 14956 being all
// the way.
struct nets { const uint32_t *corners; const int16_t *warp[2]; struct even warp_at[2], at[2][2]; };

// The places where a net is read, off by how much a field leads it about, in
// 256ths.
#define LED(field, by) w8_by(field, 1.6f * (by) / ALL_NOISE)

void sonora_koi_nets(const struct nets *restrict nets, int places, int16_t *restrict one, int16_t *restrict two) {
  const struct easing ease = w8_easing();
  const w8i by[4] = {w8_even_by(nets->at[0][0]), w8_even_by(nets->at[0][1]), w8_even_by(nets->at[1][0]), w8_even_by(nets->at[1][1])};
  struct along warp[2] = {w8_along(nets->warp_at[0], 0), w8_along(nets->warp_at[1], 0)};
  for (int i = 0; i < places; i += 8) {
    const w8i u = w8_noise_along(nets->warp[0], &warp[0]), v = w8_noise_along(nets->warp[1], &warp[1]);
    const w8i a = w8_noise(nets->corners, ease, (w8u)(w8_even(nets->at[0][0], by[0], i) + LED(u, 512.0f)), (w8u)(w8_even(nets->at[0][1], by[1], i) + LED(v, 512.0f)));
    const w8i b = w8_noise(nets->corners, ease, (w8u)(w8_even(nets->at[1][0], by[2], i) + LED(u, 691.2f)), (w8u)(w8_even(nets->at[1][1], by[3], i) + LED(v, 691.2f)));
    w8_keep(one + i, w8_by(a - w8(16256), 0.92003f)), w8_keep(two + i, w8_by(b - w8(16256), 0.92003f));
  }
}

// A row of places as they are to be for straight lines between them to come
// nearest to what is there: without a twelfth of how much more the four about
// each are. `here` begins a place before the first.
void sonora_koi_settle(const int16_t *restrict above, const int16_t *restrict here, const int16_t *restrict below, int places, int16_t *restrict out) {
  for (int i = 0; i < places; i += 8) {
    const w8i it = w8_load(here + i + 1), beside = w8_middle(w8_load(here + i), w8_load(here + i + 2)), over = w8_middle(w8_load(above + i + 1), w8_load(below + i + 1));
    w8_keep(out + i, it - w8_by(w8_more(w8_less(beside, it), w8_less(over, it)), 1.0f / 6.0f));
  }
}

// A row of water. Its nets are given at places `apart` pixels from each other
// in the rows above it and below, `part` of the way from the one to the other;
// `slope` is how much of the way to the next place a ring takes one. For every
// sixteenth pixel there are how the water is shown there with no light on it,
// in 256ths of a byte, how deep it is, and how many bytes all of the light
// adds; and there are its colors where it isn't deep, and how far from those
// the others are.
struct water {
  const int16_t *one[2], *two[2];
  int32_t part, apart;
  int16_t slope;
  const int16_t *shown[2];
  int32_t shown_part;
  int16_t pale[4], deeper[4];
};

// A row between two, at eight places, and what a ring makes of it. (There is
// a place more on either side.)
INLINE w8i net_between(const int16_t *const rows[2], int i, w8i part) { return w8_mix(w8_load(rows[0] + i), w8_load(rows[1] + i), part); }
INLINE w8i net_stirred(const int16_t *const rows[2], const int16_t *restrict row, int i, w8i x, w8i y, int16_t slope) {
  const w8i across = w8_load(row + i + 1) - w8_load(row + i - 1), down = w8_load(rows[1] + i) - w8_load(rows[0] + i);
  return w8_load(row + i) + 2 * w8_times_by(w8_times(across, x) + 2 * w8_times(down, y), slope);
}

// All of the light there can be, in `net`.
#define ALL_LIGHT 245.76f

// Every so many of a row's numbers, eight of them, 32 times what they are.
INLINE w8i every(const int16_t *restrict of, int apart) {
#ifdef __ARM_NEON
  return (w8i)vqshlq_n_s16(apart == 4 ? vld4q_s16(of).val[0] : apart == 2 ? vld2q_s16(of).val[0] : vld1q_s16(of), 5);
#else
  return EIGHT(s_bounded(32 * of[i * apart]));
#endif
}

void sonora_koi_light(const struct water *restrict w, const struct strip *restrict s) {
  const int apart = w->apart, places = ((s->many - 1) / apart + 9) & ~7;
  const w8i part = w8(w->part);
  int16_t rows[2][places + 16], moved[2][places + 16];
  for (int i = 0; i < places; i += 8) w8_keep(rows[0] + 1 + i, net_between(w->one, i, part)), w8_keep(rows[1] + 1 + i, net_between(w->two, i, part));
  const int16_t *of[2] = {rows[0] + 1, rows[1] + 1};
  if (s->across) {
    for (int k = 0; k < 2; k++) rows[k][0] = rows[k][1], rows[k][places + 1] = rows[k][places];
    for (int i = 0; i < places; i += 8) {
      int stirred = 0;
      for (int k = i * apart >> 3, end = s->many >> 3; k < (i + 8) * apart >> 3 && k < end; k++) stirred |= s->flags[k];
      if (!(stirred & STIRRED)) { for (int k = 0; k < 2; k++) w8_keep(moved[k] + i, w8_load(rows[k] + 1 + i)); continue; }
      // (There are pixels at only the first of the last eight.)
      int16_t last[2][8 * apart];
      const int16_t *at[2] = {s->across + i * apart, s->down + i * apart};
      if ((i + 8) * apart > s->many) {
        memset(last, 0, sizeof last);
        for (int k = 0; k < 2; k++) { if (i * apart < s->many) memcpy(last[k], at[k], 2 * (size_t)(s->many - i * apart)); at[k] = last[k]; }
      }
      const w8i x = every(at[0], apart), y = every(at[1], apart);
      w8_keep(moved[0] + i, net_stirred(w->one, rows[0] + 1, i, x, y, w->slope));
      w8_keep(moved[1] + i, net_stirred(w->two, rows[1] + 1, i, x, y, w->slope));
    }
    of[0] = moved[0], of[1] = moved[1];
  }
  for (int k = 0; k < 2; k++) ((int16_t *)of[k])[places] = of[k][places - 1];
#define RUN(apart) \
  for (int n = 0; n < s->many; n += 8 * apart) { \
    w8i a[apart], b[apart]; \
    if (apart == 1) a[0] = w8_load(of[0] + n), b[0] = w8_load(of[1] + n); \
    else SPREAD(of[0] + n / apart, apart, a), SPREAD(of[1] + n / apart, apart, b); \
    for (int k = 0; k < apart && n + 8 * k < s->many; k++) { \
      /* (Where both are near halfway there is light: from .3 of all of it to .9, eased, and bent a little, as it is shown.) */ \
      const w8i net = w8_times(w8(14956) - w8_plain_far(a[k]), w8(14956) - w8_plain_far(b[k])); \
      const w8i x = w8_eight((w8i)w8_over((w8u)net, (w8u)w8(2048))); \
      const w8i light = w8_times(w8_times(x, x), w8_half_less(48497, x)); \
      w8_keep_bytes(s->net + n + 8 * k, light); \
    } \
  }
  if (apart == 4) RUN(4) else if (apart == 2) RUN(2) else RUN(1)
#undef RUN
}

// The water where nothing is painted over it, straight as it is shown, and as
// light where something will be.
void sonora_koi_water(const struct water *restrict w, const struct strip *restrict s, uint8_t *restrict rgba) {
  static const w8i ramp = {0, 2048, 4096, 6144, 8192, 10240, 12288, 14336};
  const w4h pale = w4_halves(w->pale), deeper = w4_halves(w->deeper);
  const w8i part = w8(w->shown_part);
  w8i next = w8_mix(w8_load(w->shown[0]), w8_load(w->shown[1]), part);
  for (int n = 0; n < s->many; n += 16) {
    const w8i here = next;
    next = w8_mix(w8_load(w->shown[0] + n / 2 + 8), w8_load(w->shown[1] + n / 2 + 8), part);
    const w8i on = next - here;
    for (int i = n; i < n + 16 && i < s->many; i += 8) {
      const int flag = s->flags[i >> 3], half = i & 8;
      const w8i way = half ? ramp + W8(16384) : ramp;
      const w8i red = w8_lane(here, 0) + w8_times_lane8(way, on, 0), green = w8_lane(here, 1) + w8_times_lane8(way, on, 1), blue = w8_lane(here, 2) + w8_times_lane8(way, on, 2);
      if (flag & PAINTED) {
        const w8i deep = w8_lane(here, 3) + w8_times_lane8(way, on, 3), light = (w8i)((w8u)w8_by_byte(s->net + i, 139) >> 4);
        strip_keep(s, i, (w8v3){w8_all(pale, 0) + light + w8_times_of(deep, deeper, 0), w8_all(pale, 1) + light + w8_times_of(deep, deeper, 1), w8_all(pale, 2) + light + w8_times_of(deep, deeper, 2)});
        w8_keep(s->ink + i, w8(0));
      } else if (flag & STIRRED) {
        // (Light comes from the upper left, and a ring catches it: `off` is
        // five times how far it is turned away, in 512ths.)
        const w8i across = w8_load(s->across + i), down = w8_load(s->down + i), off = 3 * across + 4 * down;
        const w8i light = w8_half_byte(s->net + i) - w8_by(off, 0.061255f) + w8_by(w8_greatest(-off, w8(0)), 0.09184f);
        eight_shown(rgba + 4 * i, w8_more((w8i)((w8u)red >> 1), w8_mull_lane8(light, here, 4)), w8_more((w8i)((w8u)green >> 1), w8_mull_lane8(light, here, 5)), w8_more((w8i)((w8u)blue >> 1), w8_mull_lane8(light, here, 6)));
      } else {
        w8_put_added(rgba + 4 * i, s->net + i, here, red, green, blue);
      }
    }
  }
}

// --- the fish -----------------------------------------------------------------------

// What all fish have in common, looked up. By how far along one a point is,
// from 1.5 lengths before its middle on, at 512 places to a length: how far
// its bending may take it to one side and half its width there (`shape`); 256
// over that width in its own terms, how many scales go round it, how much of
// the wet light it has along it, and how much of its scales (`skin`); and how
// much there is of the fin along its back (`ridge`). By how far round a fin a
// point is, from an eighth before it on, at 512 places to a fin, and by how
// far from the middle of the tail, at 8192 places to a turn: how far out it
// goes, and how the light comes through it there (`fins`, `tail`). By how far
// from the middle of a scale a point is, squared, at 256 places: the line
// round it, its crease, the light on its edge, and how much of the wet light
// it takes (`rims`). By where it is on a scale, 64 places along that and 32 to
// either side, and by which of the two that lie there is over the other
// (`scales`, of which slate has its own): what red, green, and blue are taken
// times, in 34816ths, and then the light on its edge, or less than nothing
// for its line. In the first the last six bits are how much of the wet light
// it takes, and the last of the second says that it is the scale before. And
// the angle whose sine is a number, at 512 places from -1 to 1.
struct body { const uint32_t *corners; const int16_t *shape, *skin, *ridge, *fins[2], *tail, *rims, *scales[2], *angles; };
#define SHAPES 1336

struct koi {
  struct even u, v;                      // of the row's first pixel, and on
  int16_t stir[4];                       // how far a ring takes u and v
  int16_t bending;                       // where in its bending it is, in 65536ths
  int16_t fine, fine_by;                 // how wide its edges are
  int16_t rows[2];                       // where its fins begin, in 65536ths of a turn
  int16_t boxes[2][4];                   // the middle of what each fin takes up, along it and across, and half of that
  int16_t lamp;                          // how much its side is turned to the light
  int16_t ripple, hair;                  // how the fin along its back and its whiskers stir
  int16_t kind, places[4];               // its markings: which, and where in noise
  int16_t inky;                          // whether they may be so dark that they are ink
  int16_t web[4], web_edge[4], whisker[4], paint[3][4];
  int16_t water[4], deep, deep_ink;      // the water's color, and how much of it is over it
};
enum { GOLD, SLATE, RED, RED_AND_BLACK };

// And what is looked up of this one. By how far along it a place is, as
// above: how far its bending has it to one side, and half its width. By how
// far across it is, 256 places to half of its width: how far round it, how
// much of the light it has there in 40960ths, and how much of the wet light.
// And the color of each scale, for every half of a row of them and every half
// of one round it, in 21760ths.
struct own { const int16_t *bends, *sides, *colors; };

#define LONG(x) ((int16_t)((x) * 8192.0f + ((x) < 0 ? -0.5f : 0.5f)))
#define TURNS(x) ((int16_t)((x) * 10430.378f + 0.5f))

// Where it is in its bending: how far that has it to one side at each place.
void sonora_koi_bends(const int16_t *restrict shape, int bending, int16_t *restrict out) {
  for (int i = 0; i < SHAPES; i += 8) {
    const w8i u = (w8i){0, 16, 32, 48, 64, 80, 96, 112} + w8(16 * i + 8 - 12288);
#ifdef __ARM_NEON
    int16x8x2_t of = vld2q_s16(shape + 2 * i);
    of.val[0] = Q16(w8_times((w8i)of.val[0], w8_sine(3 * u + w8_by(u, 0.437747f) + w8(bending))));
    vst2q_s16(out + 2 * i, of);
#else
    const w8i bent = w8_times((w8i){shape[2 * i], shape[2 * i + 2], shape[2 * i + 4], shape[2 * i + 6], shape[2 * i + 8], shape[2 * i + 10], shape[2 * i + 12], shape[2 * i + 14]}, w8_sine(3 * u + w8_by(u, 0.437747f) + w8(bending)));
    for (int k = 0; k < 8; k++) out[2 * (i + k)] = bent[k], out[2 * (i + k) + 1] = shape[2 * (i + k) + 1];
#endif
  }
}

// How it is lit across, `lamp` being how much its side is turned to the light:
// round, and wet.
void sonora_koi_sides(const int16_t *restrict angles, int lamp, int16_t *restrict out) {
  for (int i = 0; i < 512; i += 8) {
    const w8i v = (w8i){0, 128, 256, 384, 512, 640, 768, 896} + w8(128 * i + 64 - 32768), square = w8_times(v, v);
    const w8i lit = w8(P15(0.816f)) - w8_by(w8_times(square, square), 0.24f) + w8_times_by(v, (int16_t)(lamp * 104 / 1000));
    const w8i from_lamp = w8_least(w8_far((v >> 1) - w8(lamp * 21 / 100)), w8(6554)), out_ = 3 * from_lamp + (from_lamp >> 3), off = w8_times(out_, out_);
    w8i wet = w8(32767) - off + (w8_times(off, off) >> 1);
    for (int k = 0; k < 4; k++) wet = w8_times(wet, wet);
    for (int k = 0; k < 8; k++) out[4 * (i + k)] = angles[i + k], out[4 * (i + k) + 1] = lit[k], out[4 * (i + k) + 2] = wet[k], out[4 * (i + k) + 3] = 0;
  }
}

INLINE w8i fish_at(w8i u) { return w8_least(w8_greatest(u + W8(12288), w8(0)) >> 4, w8(SHAPES - 1)); }

// How far outside a fin eight places are, and how the light comes through it:
// (x, y) from where it grows, `from` where round that it begins, and `wide`
// how far round it goes.
INLINE void fish_fin(const int16_t *restrict table, w8i x, w8i y, int from, float wide, w8i *restrict off, w8i *restrict rays) {
  const struct round it = w8_round_a_middle(x, y);
  const w8i a = w8_times_by(w8_less(it.turn, w8(from)), P15(0.78539816f / wide));
  const struct pairs two = w8_two_from(table, w8_least(w8_greatest(a + w8(1024), w8(0)), w8(10239)) >> 4);
  const w8i beside = w8_times(w8_four(w8_greatest(-a, a - w8(8192))), it.far);
  const w8i d = w8_greatest(it.far - two.a, 2 * w8_times_by(beside, P15(0.5f * wide)));
  *rays = w8_pick(d < *off, two.b, *rays);
  *off = w8_least(d, *off);
}

// The same of all four fins under it and the tail, as one shape: (u, far) is
// how far along it a place is, and how far to either side. `low` and `high`
// are how far along it any of these is, and `near` how far off it matters.
INLINE void fish_fins(const struct body *restrict body, const struct koi *restrict f, w8i u, w8i far, int low, int high, int near, w8i *restrict off, w8i *restrict rays) {
  static const int16_t along[2] = {LONG(0.44f), LONG(-0.12f)}, across[2] = {LONG(0.15f), LONG(0.13f)};
  *off = w8(32767), *rays = w8(0);
  for (int k = 0; k < 2; k++) {
    const int16_t *restrict box = f->boxes[k];
    if (high < box[0] - box[2] - near || low > box[0] + box[2] + near) continue;
    if (!w8_some((w8_far(u - w8(box[0])) < w8(box[2] + near)) & (w8_far(far - w8(box[1])) < w8(box[3] + near)))) continue;
    fish_fin(body->fins[k], u - w8(along[k]), far - w8(across[k]), f->rows[k], k ? 0.8f : 1.24f, off, rays);
  }
  if (low < LONG(-0.8f) + near) {
    const w8i x = w8(LONG(-0.8f)) - u;
    if (!w8_some((w8_less(far - w8_by(w8_greatest(x, w8(0)), 0.58f), w8(near + near / 4)) < w8(0)) & (x < w8(LONG(0.63f) + near)))) return;
    const struct round it = w8_round_a_middle(x, far);
    // (Half of a turn is the least there is.)
    const struct pairs two = w8_two_from(body->tail, w8_least((w8i)((w8u)it.turn >> 1), w8(4095)) >> 2);
    const w8i on = w8_least(w8_greatest(it.turn - w8(TURNS(0.52f)), w8(-10400)), w8(10400));
    const w8i d = w8_greatest(it.far - two.a, w8_times(3 * on + w8_by(on, 0.14159f), it.far));
    *rays = w8_pick(d < *off, two.b, *rays);
    *off = w8_least(d, *off);
  }
}

// How far outside its body.
INLINE w8i fish_body(w8i u, w8i far, w8i half) { return w8_greatest(far - half, w8_greatest(u - w8(8192), w8(LONG(-0.9f)) - u)); }

// Its shadow at places in a row, as parts of one.
void sonora_koi_shade(const struct body *restrict body, const struct koi *restrict f, const struct own *restrict own, int many, int16_t *restrict out) {
  const w8i u_by = w8_even_by(f->u), v_by = w8_even_by(f->v);
  for (int i = 0; i < many; i += 8) {
    const w8i u = w8_even(f->u, u_by, i), side = w8_even(f->v, v_by, i), none = w8(0);
    if (!w8_some((w8_far(side) < w8(LONG(0.8f))) & (u > w8(LONG(-1.58f))) & (u < w8(LONG(1.12f))))) { w8_keep(out + i, none); continue; }
    const struct pairs shape = w8_two_from(own->bends, fish_at(u));
    const w8i far = w8_far(side - shape.a), in = fish_body(u, far, shape.b);
    w8i off, rays;
    const int first = (int32_t)((uint32_t)f->u.at + (uint32_t)f->u.on * (uint32_t)i) >> 16, last = first + (int)((int64_t)f->u.on * 7 >> 16);
    fish_fins(body, f, u, far, first < last ? first : last, first < last ? last : first, LONG(0.1f), &off, &rays);
    const w8i d = w8_least(in, w8_more(off, w8(LONG(0.02f))));
    w8_keep(out + i, w8_by(w8_ease(w8_part(w8_less(w8(LONG(0.1f)), d), 0, LONG(0.2f))), 0.2f));
  }
}

// A row under a shadow, which is given at places `apart` pixels from each
// other in the rows above it and below, `part` of the way from the one to the
// other: from the eight that begins at `from` on, for so many places, which
// are whole eights, and one more. A ring moves it by `stir` of a place for
// each of its own steps.
void sonora_koi_shadow(const struct strip *restrict s, const int16_t *restrict above, const int16_t *restrict below, int part, int apart, int from, int places, int16_t stir) {
  const int many = s->many;
  int16_t shade[places + 8];
  for (int i = 0; i < places; i += 8) {
    const w8i high = w8_load(above + i), low = w8_load(below + i);
    w8_keep(shade + i, w8_mix(high, low, w8(part)));
  }
  shade[places] = (int16_t)(above[places] + ((below[places] - above[places]) * part >> 15));
  if (s->across) {
    int16_t moved[places + 8];
    for (int n = 0; n <= places; n++) {
      const int i = from + n * apart;
      if (i < 0 || i >= many || !(s->flags[i >> 3] & STIRRED)) { moved[n] = shade[n]; continue; }
      const int side = shade[n < places ? n + 1 : n] - shade[n > 0 ? n - 1 : n], down = below[n] - above[n];
      const int v = shade[n] + ((side * s->across[i] + 2 * down * s->down[i]) * stir >> 16);
      moved[n] = (int16_t)(v < 0 ? 0 : v);
    }
    memcpy(shade, moved, 2 * (size_t)(places + 1));
  }
#define RUN(apart) \
  for (int n = 0; n < places; n += 8) { \
    if (!w8_some(w8_load(shade + n) | w8_load(shade + n + 1))) continue; \
    w8i dark[apart]; \
    if (apart == 1) dark[0] = w8_load(shade + n); else SPREAD(shade + n, apart, dark); \
    for (int k = 0; k < apart; k++) { \
      const int i = from + n * apart + 8 * k; \
      if (i < 0 || i >= many || !(s->flags[i >> 3] & PAINTED)) continue; \
      const w8v3 c = strip_light(s, i); \
      strip_keep(s, i, (w8v3){c.x - w8_times(c.x, dark[k]), c.y - w8_times(c.y, dark[k]), c.z - w8_times(c.z, dark[k])}); \
    } \
  }
  if (apart == 4) RUN(4) else if (apart == 2) RUN(2) else RUN(1)
#undef RUN
}

// The colors it is, at a place on it: red on white, red and black on white,
// gold, or slate blue with a netted back.
INLINE w8v3 fish_paint(const struct body *restrict body, const struct koi *restrict f, struct easing ease, w8i u, w8i v) {
  const w4h ground = w4_halves(f->paint[0]);
  const w8v3 plain = {w8_all(ground, 0), w8_all(ground, 1), w8_all(ground, 2)};
  if (f->kind == GOLD) return toward(plain, f->paint[1], w8_ease(w8_part(w8_far(v), LONG(0.08f), LONG(0.12f))));
  const w8i patch = w8_noise(body->corners, ease, (w8u)(w8_by(u, 2.1f / 32.0f) + w8(f->places[0])), (w8u)(w8_by(v, 3.0f / 32.0f) + w8(f->places[1])));
  if (f->kind == SLATE) return toward(plain, f->paint[1], w8_ease(w8_part(w8_far(v) + w8_by(patch - w8(16256), 0.05f * 8192.0f / ALL_NOISE), LONG(0.05f), LONG(0.14f))));
  const w4h red = w4_halves(f->paint[1]);
  const w8i on = patch >= w8(16256);
  w8v3 c = {w8_pick(on, w8_all(red, 0), plain.x), w8_pick(on, w8_all(red, 1), plain.y), w8_pick(on, w8_all(red, 2), plain.z)};
  if (f->kind == RED_AND_BLACK) {
    const w8i second = w8_noise(body->corners, ease, (w8u)(w8_by(u, 3.0f / 32.0f) + w8(f->places[2])), (w8u)w8_by(v, 4.2f / 32.0f));
    const w4h black = w4_halves(f->paint[2]);
    const w8i there = (second >= w8((int16_t)(0.63f * ALL_NOISE))) & (u <= w8(LONG(0.8f)));
    c = (w8v3){w8_pick(there, w8_all(black, 0), c.x), w8_pick(there, w8_all(black, 1), c.y), w8_pick(there, w8_all(black, 2), c.z)};
  }
  return c;
}

// The nostrils and the eyes, of which only a few points of a fish have
// anything: a ring of gold, a black pupil, and a glint, one each side.
static __attribute__((noinline)) void fish_eyes(const struct koi *restrict f, uint32_t which, w8i u, w8i v, w8v3 *restrict paint, w8i *restrict ink) {
  for (; which; which &= which - 1) {
    const int i = __builtin_ctz(which);
    const float x = (float)u[i] * (1.0f / 8192.0f), side = (float)(v[i] < 0 ? -v[i] : v[i]) * (1.0f / 8192.0f);
    float left = 1.0f, add[3] = {0.0f, 0.0f, 0.0f};
    const float nx = x - 0.9f, ny = side - 0.045f, nose = nx * nx + ny * ny;
    if (nose < 0.013f * 0.013f) left = 1.0f - 0.5f * s_smoothstep(0.013f, 0.006f, s_sqrt(nose));
    const float ex = x - 0.755f, ey = side - 0.139f, bx = ex * (1.0f / 1.12f), by = ey * (1.0f / 0.92f), ball = s_sqrt(bx * bx + by * by);
    if (ball < 0.048f) {
      left *= 1.0f - 0.38f * s_smoothstep(0.048f, 0.036f, ball);
      const float gold = s_smoothstep(0.036f, 0.03f, ball);
      const float px = (ex - 0.003f) * (1.0f / 1.1f), py = (ey - 0.003f) * (1.0f / 0.95f), pupil = s_smoothstep(0.0245f, 0.018f, s_sqrt(px * px + py * py));
      const float gx = ex + 0.006f, gy = ey - ((v[i] > 0) == (f->lamp > 0) ? 0.009f : -0.009f), glint = s_smoothstep(0.0105f, 0.005f, s_sqrt(gx * gx + gy * gy));
      left *= (1.0f - gold) * (1.0f - pupil) * (1.0f - glint);
      const float g = gold * (1.0f - pupil) * (1.0f - glint), p = pupil * (1.0f - glint);
      add[0] = 0.95f * g + 0.02f * p + glint, add[1] = 0.62f * g + 0.02f * p + glint, add[2] = 0.16f * g + 0.03f * p + glint;
      const int dark = (int)(p * 0.95f * 32767.0f);
      if (dark > (*ink)[i]) (*ink)[i] = (int16_t)dark;
    }
    if (left == 1.0f) continue;
    const float red = paint->x[i] * left + 16384.0f * add[0], green = paint->y[i] * left + 16384.0f * add[1], blue = paint->z[i] * left + 16384.0f * add[2];
    if (0.2126f * red + 0.7152f * green + 0.0722f * blue <= 0.12f * 16384.0f && (*ink)[i] < 16384) (*ink)[i] = 16384;
    paint->x[i] = (int16_t)red, paint->y[i] = (int16_t)green, paint->z[i] = (int16_t)blue;
  }
}

// Its scales alone, lit, where there is nothing else on it: each has one color,
// and its own shape is looked up.
INLINE w8v3 fish_scales(const struct body *restrict body, const struct koi *restrict f, const struct own *restrict own, w8i u, w8i round, struct fours skin, struct fours side, w8i *restrict ink) {
  // They lie in rows, in 1024ths of one along it, and 4096ths round it.
  // (Rings may have it a little off the table.)
  const w8i back = w8_least(w8_greatest(w8(LONG(0.6f)) - u, w8(0)), w8(LONG(1.4f))), along = 2 * back + w8_by(back, 0.232143f);
  const w8i on = ((round - ((along & 1024) << 1)) & 4095) - 2048;
  const struct fours scale = w8_four_from(body->scales[f->kind == SLATE], ((along & 1008) << 1) | ((on ^ (on >> 15)) >> 6));
  // Every second row is half of one farther round.
  const w8i half_row = along >> 9, odd = ((half_row >> 1) + ((scale.b << 15) >> 15)) & 1, which = (((round >> 11) - odd) | 1) + odd;
  const struct fours color = w8_four_from(own->colors, (half_row << 5) + which + w8(16));
  const w8i none = w8(0), light = w8_greatest(scale.d, none), line = light - scale.d;
  const w8i wet = w8_times(w8_times(side.c, skin.c), 130 * (scale.a & 63) + w8(8192)), lit = side.b - w8_times(side.b, wet), all = wet >> 1;
  *ink = line;
  w8v3 c = {w8_times(color.a, scale.a) + light, w8_times(color.b, scale.b) + light, w8_times(color.c, scale.c) + light};
  if (f->kind == SLATE) {
    static const int16_t net[4] = {P14(0.14f * 1.25f / 0.525f), P14(0.26f * 1.25f / 0.525f), P14(0.42f * 1.25f / 0.525f)};
    const w4h of = w4_halves(net);
    c.x += w8_times_of(line, of, 0), c.y += w8_times_of(line, of, 1), c.z += w8_times_of(line, of, 2);
  }
  return (w8v3){w8_times(c.x, lit) + all, w8_times(c.y, lit) + all, w8_times(c.z, lit) + all};
}

// Its skin at eight places on it, and how much of that is ink.
INLINE w8v3 fish_skin(const struct body *restrict body, const struct koi *restrict f, const struct own *restrict own, struct easing ease, w8i u, w8i v, w8i at, w8i half, int low, int high, w8i *restrict ink) {
  const w8i full = w8(FULL);
  const struct fours skin = w8_four_from(body->skin, at);
  // How far across it is, of half its width; and round it, so that the scales
  // close up at its sides.
  const w8i across = w8_scaled(v, skin.a, 6);
  const struct fours side = w8_four_from(own->sides, (w8i)((w8u)(across ^ W8(-32768)) >> 7));
  const w8i round = w8_times(side.a, skin.b);
  w8v3 c;
  if (low >= LONG(-0.78f) && high <= LONG(0.53f)) {
    c = fish_scales(body, f, own, u, round, skin, side, ink);
  } else {
    // Its scales are in rows, each laid over the one behind and rounded where
    // it ends: in 1024ths of one along it, and 4096ths round it.
    const w8i back = w8(LONG(0.6f)) - u, along = 2 * back + w8_by(back, 0.232143f);
    w8i row = along >> 10;
    const w8i odd = (row & 1) << 11, part = (along & 1023) << 5, on = round - odd;
    const w8i x = w8_by(part, 0.84f), beside = (on & 4095) - 2048, y = 8 * beside + w8_by(8 * beside, 0.06f);
    const w8i x_before = w8_more(x, w8(P15(0.84f))), beside_before = ((on + 2048) & 4095) - 2048, y_before = 8 * beside_before + w8_by(8 * beside_before, 0.06f);
    const w8i far_before = w8_more(w8_times(x_before, x_before), w8_times(y_before, y_before)), over = far_before < w8(32700);
    const w8i far = w8_pick(over, far_before, w8_times(x, x) + w8_times(y, y));
    row += over;
    // Its middle, whose color is that of all of it.
    const w8i middle = round - w8_pick(over, beside_before, beside);
    const w8i turn = w8_least(w8_greatest(w8_scaled(w8_by(middle, 0.59079f), skin.a, 10), w8(-15646)), w8(15646));
    const w8i u_middle = w8(LONG(0.5748f)) - row * (int16_t)459, v_middle = w8_times(w8_sine(turn), w8_greatest(half, w8(LONG(0.01f))));
    c = fish_paint(body, f, ease, w8_mix(u, u_middle, skin.d), w8_mix(v, v_middle, skin.d));
    const w8i whole = (u >= w8(LONG(-0.78f))) & (u <= w8(LONG(0.53f)));
    if (w8_some(whole)) {
      // (Looked up where that can be, or half of a scale may be another color
      // than the rest.)
      const w8i second = row & 1, which = (((round >> 11) - second) | 1) + second;
      const struct fours color = w8_four_from(own->colors, (((along >> 9) << 5) + which + w8(16)) & whole);
      c.x = w8_pick(whole, w8_by(color.a, 1.0f / 1.328125f), c.x), c.y = w8_pick(whole, w8_by(color.b, 1.0f / 1.328125f), c.y), c.z = w8_pick(whole, w8_by(color.c, 1.0f / 1.328125f), c.z);
    }
    const struct fours rim = w8_four_from(body->rims, (w8i)((w8u)far >> 7));
    const w8i line = w8_times(rim.a, skin.d), light = w8_times(rim.c, skin.d);
    *ink = w8_by(line, 0.525f);
    const w8i lift = w8(P15(0.05f)) - w8_times(rim.b, skin.d);
    c.x += w8_times(c.x, lift), c.y += w8_times(c.y, lift), c.z += w8_times(c.z, lift);
    if (f->kind == SLATE) {
      static const int16_t net[4] = {P14(0.14f), P14(0.26f), P14(0.42f)};
      c = toward(c, net, line);
    } else {
      // (Of the color as it was: that is a twentieth lighter here.)
      c.x -= w8_times(c.x, w8_by(line, 0.295238f)), c.y -= w8_times(c.y, w8_by(line, 0.371429f)), c.z -= w8_times(c.z, w8_by(line, 0.390476f));
    }
    c.x += w8_times(full - c.x, light), c.y += w8_times(full - c.y, light), c.z += w8_times(full - c.z, light);
    const w8i wet = w8_times(w8_times(side.c, skin.c), rim.d), lit = side.b - w8_times(side.b, wet), all = wet >> 1;
    c = (w8v3){w8_times(c.x + (c.x >> 2), lit) + all, w8_times(c.y + (c.y >> 2), lit) + all, w8_times(c.z + (c.z >> 2), lit) + all};
  }
  // Along the back a fin, folded down.
  if (low < LONG(0.3f) && high > LONG(-0.5f) && w8_some(w8_far(v) < w8(LONG(0.053f)))) {
    const w8i much = w8_from(body->ridge, at), folded = v - w8_times_by(w8_sine(11 * u + w8_by(u, 0.459156f) + w8(f->ripple)), 98);
    const w8i dark = w8_times(much, w8_by(w8_ease(w8_part(w8(180) - w8_far(folded - w8(147)), 0, 115)), 0.21f));
    c.x -= w8_times(c.x, dark), c.y -= w8_times(c.y, dark), c.z -= w8_times(c.z, dark);
    c = toward(c, f->web, w8_times(much, w8_by(w8_ease(w8_part(w8(139) - w8_far(folded), 0, 82)), 0.5525f)));
  }
  // The head: smooth, the cover of the gill behind the cheek, two nostrils,
  // and its eyes.
  if (high > LONG(0.5f)) {
    const w8i far_side = w8_far(v);
    if (low < LONG(0.7f)) {
      const w8i dx = w8_least(w8_greatest(u - w8(LONG(0.78f)), w8(-2700)), w8(2700)) * 12, dy = w8_least(far_side, w8(2700)) * 12;
      const w8i ring = w8_more(w8_times(dx, dx), w8_by(w8_times(dy, dy), 0.81f)), near = w8_far(ring - w8(P15(0.540225f)));
      const w8i cheek = w8_ease(w8_part(w8(2023) - near, 0, 1445)) & (u <= w8(LONG(0.7f))) & (far_side >= w8(LONG(0.055f)));
      const w8i dark = w8_by(cheek, 0.3f);
      c.x -= w8_times(c.x, dark), c.y -= w8_times(c.y, dark), c.z -= w8_times(c.z, dark);
    }
    if (high > LONG(0.7f) && low < LONG(0.915f)) {
      const w8i ball = (w8_far(u - w8(LONG(0.755f))) < w8(LONG(0.054f))) & (w8_far(far_side - w8(LONG(0.139f))) < w8(LONG(0.0445f)));
      const w8i nose = (w8_far(u - w8(LONG(0.9f))) < w8(LONG(0.013f))) & (w8_far(far_side - w8(LONG(0.045f))) < w8(LONG(0.013f)));
      if (w8_some(ball | nose)) fish_eyes(f, w8_which(ball | nose), u, v, &c, ink);
    }
  }
  if (f->inky) *ink = w8_greatest(*ink, (w8_by(c.x, 0.2126f) + w8_by(c.y, 0.7152f) + w8_by(c.z, 0.0722f) <= w8(P14(0.12f))) & w8(16384));
  return c;
}

// A fish in a row, in the eights from one on.
void sonora_koi_fish(const struct body *restrict body, const struct koi *restrict f, const struct own *restrict own, const struct strip *restrict s, int from, int to) {
  const struct easing ease = w8_easing();
  const w8i u_by = w8_even_by(f->u), v_by = w8_even_by(f->v), fine = w8(f->fine);
  const int edge = f->fine, edge_by = f->fine_by, spare = s->across ? LONG(0.062f) : 1, over = (int)((int64_t)f->u.on * 7 >> 16);
  for (int i = from; i < to; i += 8) {
    w8i u = w8_even(f->u, u_by, i), v = w8_even(f->v, v_by, i);
    if (s->flags[i >> 3] & STIRRED) {
      const w8i x = w8_load(s->across + i), y = w8_load(s->down + i);
      const w4h stir = w4_halves(f->stir);
      u += w8_times_of(x, stir, 0) + w8_times_of(y, stir, 1), v += w8_times_of(x, stir, 2) + w8_times_of(y, stir, 3);
    }
    const w8i at = fish_at(u);
    const struct pairs shape = w8_two_from(own->bends, at);
    v -= shape.a;
    const w8i far = w8_far(v), in = fish_body(u, far, shape.b);
    // How far along it these are, a ring or none.
    const int first = (int32_t)((uint32_t)f->u.at + (uint32_t)f->u.on * (uint32_t)i) >> 16;
    const int low = (over < 0 ? first + over : first) - spare, high = (over < 0 ? first : first + over) + spare;
    const int haired = high > LONG(0.95f) && low < LONG(1.04f);
    if (!haired && !w8_some(in > -fine)) {
      // Nothing but its skin, and over that the water's color, the more the
      // deeper it swims.
      w8i ink;
      const w8v3 c = fish_skin(body, f, own, ease, u, v, at, shape.b, low, high, &ink);
      const w4h water = w4_halves(f->water);
      const w8i deep = w8(f->deep);
      strip_keep(s, i, (w8v3){c.x + w8_times(w8_all(water, 0) - c.x, deep), c.y + w8_times(w8_all(water, 1) - c.y, deep), c.z + w8_times(w8_all(water, 2) - c.z, deep)});
      w8_keep(s->ink + i, ink - w8_times_by(ink, f->deep_ink));
      continue;
    }
    const w8i there = (far <= w8(LONG(0.54f))) & (u > w8(LONG(-1.5f)));
    // The fins: thin, the water's color coming through them, with their rays.
    w8i off, rays, on = w8(0);
    fish_fins(body, f, u, far, low, high, 2 * edge, &off, &rays);
    off = w8_pick(there, off, w8(32767));
    const w8i inside = (in < fine) & there;
    const int finned = w8_some(off < 2 * fine), skinned = w8_some(inside);
    if (!(finned | skinned | haired)) continue;
    w8v3 c = strip_light(s, i);
    w8i ink = w8_load(s->ink + i);
    if (finned) {
      on = w8_eased_gone(w8_less(fine, off), 2 * edge, edge_by);
      const w8i much = w8_times(on, w8(P15(0.42f)) + w8_by(rays, 0.34f)), lit = w8_more(w8(P15(0.86f)), w8_by(rays, 0.14f));
      const w4h web = w4_halves(f->web);
      c.x += w8_times(w8_times_of(lit, web, 0) - c.x, much), c.y += w8_times(w8_times_of(lit, web, 1) - c.y, much), c.z += w8_times(w8_times_of(lit, web, 2) - c.z, much);
      // (From 1.6 of an edge's width to a fifth of it.)
      c = toward(c, f->web_edge, w8_eased_gone(w8(edge * 8 / 5) - w8_far(off), edge * 7 / 5, 32767 / (edge * 7 / 5)) >> 1);
    }
    if (skinned) {
      w8i dark;
      const w8v3 paint = fish_skin(body, f, own, ease, u, v, at, shape.b, low, high, &dark);
      const w8i much = w8_eased_gone(fine - in, 2 * edge, edge_by) & inside;
      c.x = w8_mix(c.x, paint.x, much), c.y = w8_mix(c.y, paint.y, much), c.z = w8_mix(c.z, paint.z, much);
      c = toward(c, f->water, w8_times_by(much, f->deep));
      const w8i mixed = w8_mix(ink, dark, much);
      ink = w8_pick(inside, mixed - w8_times(mixed, w8_times_by(much, f->deep_ink)), ink);
    }
    ink = w8_pick(in >= w8(LONG(0.02f)), ink - w8_times(ink, on), ink);
    // Two whiskers at the corners of its mouth.
    if (haired) {
      const w8i mx = u - w8(LONG(0.955f)), my = far - w8(LONG(0.06f));
      const w8i long_ = (mx >= w8(LONG(-0.005f))) & (mx <= w8(LONG(0.085f))) & (my >= w8(LONG(-0.01f)));
      // (Its curve is 3.78 times how far out it is, squared.)
      const w8i hair = w8_by(w8_far(my - w8_by(w8_times(mx * 32, mx), 0.4725f) - w8_by(mx, 0.35f) + w8(f->hair)), 1.0f / 1.3f);
      c = toward(c, f->whisker, w8_by(w8_eased_gone(w8(edge * 3 / 2) - hair, edge, 32767 / edge), 0.8f) & long_);
    }
    strip_keep(s, i, c);
    w8_keep(s->ink + i, ink);
  }
}

// --- the pads -----------------------------------------------------------------------

// A pad in a row: how far each point is from its middle, in 128ths, and which
// eights it and its shadow come into; how far out its rim is, and 262144 over
// that; and where its notch is, in 65536ths of a turn.
struct pad { struct even x; int16_t y, wide, over, cut; int16_t leaf[4]; int32_t shade[2], from, to; };

// How far outside it.
INLINE w8i pad_outside(const struct pad *restrict pad, struct round it, w8i turned) {
  const w8i a = w8_far(turned), wide = w8(pad->wide), on = w8_greatest(w8(TURNS(0.16f)) - a, w8(-10400));
  return w8_greatest(it.far - wide - w8_times(wide, w8_by(w8_sine(9 * a), 0.012f)), w8_times(3 * on + w8_by(on, 0.14159f), it.far));
}

void sonora_koi_pad(const struct pad *restrict pad, const struct strip *restrict s) {
  const w8i by = w8_even_by(pad->x), cut = w8(pad->cut), none = w8(0);
  const int first = pad->shade[0] < pad->shade[1] && pad->shade[0] < pad->from ? pad->shade[0] : pad->from, last = pad->shade[1] > pad->to ? pad->shade[1] : pad->to;
  for (int i = first; i < last; i += 8) {
    const w8i x = w8_even(pad->x, by, i), y = w8(pad->y);
    struct round it;
    w8i on = none, turned = none;
    if (i >= pad->from && i < pad->to) {
      it = w8_round_a_middle(x, y), turned = it.turn - cut;
      on = w8_ease(w8_part(w8_less(w8(90), pad_outside(pad, it, turned)), 0, 179));
    }
    const int leaf = w8_some(on > none), shaded = i >= pad->shade[0] && i < pad->shade[1] && w8_some(on < w8(32700));
    if (!(leaf | shaded)) continue;
    w8v3 c = strip_light(s, i);
    if (shaded) {
      const struct round under = w8_round_a_middle(x - w8(5 * 128), y - w8(9 * 128));
      const w8i dark = w8_by(w8_ease(w8_part(w8_less(w8(7 * 128), pad_outside(pad, under, under.turn - cut)), 0, 12 * 128)), 0.2f);
      c.x -= w8_times(c.x, dark), c.y -= w8_times(c.y, dark), c.z -= w8_times(c.z, dark);
    }
    if (leaf) {
      const w8i vein = w8_times(w8_ease(w8_part(w8(7864) - w8_far((13 * turned) ^ w8(-32768)), 0, 6554)), w8_ease(w8_part(it.far, 0, 9 * 128)));
      const w8i lamp = w8_scaled((x >> 1) + w8_by(y, 0.8f), w8(pad->over), 10);
      w8i lit = w8(P14(0.86f)) + w8_by(w8_scaled(it.far, w8(pad->over), 10), 0.1f);
      lit += w8_times(lit, w8_by(vein, 0.12f)), lit -= w8_times(lit, w8_by(lamp, 0.1f));
      const w4h of = w4_halves(pad->leaf);
      c.x = w8_mix(c.x, w8_times_of(lit, of, 0), on), c.y = w8_mix(c.y, w8_times_of(lit, of, 1), on), c.z = w8_mix(c.z, w8_times_of(lit, of, 2), on);
      const w8i ink = w8_load(s->ink + i);
      w8_keep(s->ink + i, ink - w8_times(ink, on));
    }
    strip_keep(s, i, c);
  }
}

// --- the last of it ------------------------------------------------------------------

// What is painted, as it is shown, the light the rings catch over it.
void sonora_koi_show(const struct day *restrict day, const struct strip *restrict s, uint8_t *restrict rgba) {
  const w8i full = w8(FULL), none = w8(0);
  for (int i = 0; i < s->many; i += 8) {
    const int flag = s->flags[i >> 3];
    if (!(flag & PAINTED)) continue;
    w8v3 c = strip_light(s, i);
    w8i spark = none;
    if (flag & STIRRED) {
      // (As it is over the water, in 16384ths: .16 of how far it is turned to
      // the light, and .25 of that where it is.)
      const w8i off = 3 * w8_load(s->across + i) + 4 * w8_load(s->down + i), light = off + (off >> 5), near = w8_greatest(-off, none);
      c.x -= light, c.y -= light, c.z -= light;
      spark = near + w8_by(near, 0.6f);
    }
    const w8i dark = w8_greatest(full - w8_by(c.x, 0.2126f) - w8_by(c.y, 0.7152f) - w8_by(c.z, 0.0722f), none);
    w8i taken = day_taken(day, w8_least(dark, full));
    taken -= w8_times(taken, w8_load(s->ink + i));
    c.x += w8_times(full - c.x, taken), c.y += w8_times(full - c.y, taken), c.z += w8_times(full - c.z, taken);
    if (flag & STIRRED) c.x += spark, c.y += spark, c.z += spark;
    strip_keep(s, i, c);
  }
  day_show(day, (const int16_t *const[3]){s->red, s->green, s->blue}, s->flags, PAINTED, s->many, rgba);
}
