// SPDX-License-Identifier: AGPL-3.0-only

// Fresh Tracks, eight points at a time: the snow, the firs on it, and those
// who draw their tracks down it (../src/eights/freshtracks.rs).
//
// All but the tracks goes by beneath the screen and never changes, so each of
// its rows is drawn once, and kept as it is shown. The snow is soft: its color
// is worked out at places eight pixels apart, and only how the wind has combed
// it at every second pixel. Where a fir or its shadow comes into eight pixels,
// they are worked out as light, and what is kept besides is how the snow is
// shown there by itself, and how much of it is seen. So a track can be laid
// over the snow afterward: what is shown is taken back to light, and changed
// by as much as the snow has changed, and as much of that as is seen.

#include "day.h"
#include "spread.h"

#define ALL(x) ((int16_t)((x) * ALL_NOISE + 0.5f))
static const w8i eighths = {0, 4096, 8192, 12288, 16384, 20480, 24576, 28672};

#ifdef __ARM_NEON
INLINE w4h w8_first(w8i v) { return (w4h)vget_low_s16(Q16(v)); }
INLINE w4h w8_last(w8i v) { return (w4h)vget_high_s16(Q16(v)); }
INLINE void keep_bytes(uint8_t *restrict to, w8i part) { vst1_u8(to, vqshrun_n_s16(Q16(part), 7)); }
INLINE w8i of_bytes(const uint8_t *restrict of) { return (w8i)vshll_n_u8(vld1_u8(of), 7); }
#else
INLINE w4h w8_first(w8i v) { return (w4h){v[0], v[1], v[2], v[3]}; }
INLINE w4h w8_last(w8i v) { return (w4h){v[4], v[5], v[6], v[7]}; }
INLINE void keep_bytes(uint8_t *restrict to, w8i part) { for (int i = 0; i < 8; i++) to[i] = (uint8_t)(part[i] < 0 ? 0 : part[i] >> 7); }
INLINE w8i of_bytes(const uint8_t *restrict of) { return EIGHT((int16_t)(of[i] << 7)); }
#endif

// Rows of light, `many` of each color.
INLINE w8v3 light_at(const int16_t *restrict light, int many, int i) { return (w8v3){w8_load(light + i), w8_load(light + many + i), w8_load(light + 2 * many + i)}; }
INLINE void keep_light(int16_t *restrict light, int many, int i, w8v3 c) { w8_keep(light + i, c.x), w8_keep(light + many + i, c.y), w8_keep(light + 2 * many + i, c.z); }
INLINE w8v3 lay(w8v3 c, w4h color, w8i k) { return (w8v3){c.x + w8_times(w8_all(color, 0) - c.x, k), c.y + w8_times(w8_all(color, 1) - c.y, k), c.z + w8_times(w8_all(color, 2) - c.z, k)}; }
INLINE w8v3 lay_white(w8v3 c, w8i k) { return (w8v3){c.x + w8_times(w8(FULL) - c.x, k), c.y + w8_times(w8(FULL) - c.y, k), c.z + w8_times(w8(FULL) - c.z, k)}; }
// How far away something is that is so far across and down, to within a
// hundredth.
INLINE w8i far_off(w8i x, w8i y) {
  x = w8_far(x), y = w8_far(y);
  const w8i more = w8_greatest(x, y), less = w8_least(x, y);
  return w8_greatest(w8_by(more, 0.99f) + w8_by(less, 0.1969f), w8_by(more, 0.8394f) + w8_by(less, 0.5609f));
}

// --- the snow -----------------------------------------------------------------------

// Its color in the shade, and how far it is from there to the light; where
// the wind has combed it, and how much of that there is at the most; and what
// pales it toward the right.
struct tints { int16_t shade[4], lighter[4], combed[4], pale[4], most; };

// A row of places, given how much of the sun each has, how high it is (which
// goes with it as it is), and how pale the picture is there. Sixteen numbers
// to a place: its light and how high it is, and how much more there is of
// that where it is combed the most; and both again as they are shown.
void sonora_freshtracks_ground(const struct day *restrict day, const struct tints *restrict t, const int16_t *restrict sun, const int16_t *restrict high, const int16_t *restrict pale, int wide, int16_t *restrict out) {
  const struct day_pieces pieces = day_pieces(day);
  const w4h shade = w4_halves(t->shade), lighter = w4_halves(t->lighter), combed = w4_halves(t->combed), paler = w4_halves(t->pale);
  const w8i none = w8(0), most = w8(t->most);
  for (int i = 0; i < wide; i += 8) {
    const w8i lit = w8_load(sun + i), k = w8_load(pale + i);
    const w8v3 c = {w8_all(shade, 0) + w8_times_of(lit, lighter, 0), w8_all(shade, 1) + w8_times_of(lit, lighter, 1), w8_all(shade, 2) + w8_times_of(lit, lighter, 2)}, to = lay(c, combed, most);
    const w8v3 from = day_shown(day, &pieces, lay(c, paler, k)), on = day_shown(day, &pieces, lay(to, paler, k));
    w4h all[4][8];
    w8_keep_fours(all[0], (w8f){c.x, c.y, c.z, w8_load(high + i)}), w8_keep_fours(all[1], (w8f){to.x - c.x, to.y - c.y, to.z - c.z, none});
    w8_keep_fours(all[2], (w8f){from.x, from.y, from.z, none}), w8_keep_fours(all[3], (w8f){on.x - from.x, on.y - from.y, on.z - from.z, none});
    for (int k_ = 0; k_ < 8; k_++) for (int of = 0; of < 4; of++) memcpy(out + 16 * (i + k_) + 4 * of, &all[of][k_], 8);
  }
}

// A row of pixels between two rows of places, `part` of the way, and where
// it is in the noise the wind goes by, for every second pixel: along that, in
// which it goes quickly, and aside.
struct snow { const int16_t *rows[2]; const uint32_t *corners; struct even along, aside; int32_t part; };

// Eight pixels are shown at once, or else (`which` counts those) their light
// is left for a fir or a shadow, and how they are shown is kept by itself.
void sonora_freshtracks_snow(const struct day *restrict day, const struct snow *restrict s, const uint8_t *restrict which, int many, int16_t *restrict light, uint8_t *restrict bare, uint8_t *restrict rgba) {
  const struct easing ease = w8_easing();
  const struct day_pieces pieces = day_pieces(day);
  const w8i along_by = w8_even_by(s->along), aside_by = w8_even_by(s->aside), part = w8(s->part);
  const int eights = many / 8;
  int16_t combed[many / 2 + 16];
  for (int k = 0; k <= eights; k += 2) {
    const int16_t *restrict above = s->rows[0] + 16 * k + 3, *restrict below = s->rows[1] + 16 * k + 3;
    const int high = above[0] + ((below[0] - above[0]) * s->part >> 15), next = above[32] + ((below[32] - above[32]) * s->part >> 15);
    const w8i aside = w8_even(s->aside, aside_by, 4 * k) + w8(high) + w8_times_by(eighths, (int16_t)(next - high));
    w8_keep(combed + 4 * k, w8_ease(w8_part(w8_noise(s->corners, ease, (w8u)w8_even(s->along, along_by, 4 * k), (w8u)aside), ALL(0.52f), ALL(0.28f))));
  }
  W8_WRITTEN(combed);
  int had = -1;
  w8i next = w8(0);
  for (int k = 0; k < eights; k++) {
    const int from = 16 * k + (which[k] ? 0 : 8);
#define PLACE(n) ({ const w8i a_ = w8_load(s->rows[0] + (n)), b_ = w8_load(s->rows[1] + (n)); a_ + w8_times(b_ - a_, part); })
    const w8i here = had == from ? next : PLACE(from);
    next = PLACE(from + 16), had = from + 16;
#undef PLACE
    const w4h base = w8_first(here), way = w8_first(next - here), more = w8_last(w8_middle(here, next));
    const w8i comb = w8_halfway(combed + 4 * k);
#define ONE(of) (w8_all(base, of) + w8_times_of(eighths, way, of) + w8_times_of(comb, more, of))
    const w8v3 c = {ONE(0), ONE(1), ONE(2)};
#undef ONE
    if (which[k]) {
#define ONE(v) (w8i)(day_curve(&pieces, v) >> 1)
      const w8i r = ONE(c.x), g = ONE(c.y), b = ONE(c.z);
#undef ONE
      EIGHT_PIXELS(r - 64, g - 64, b - 64, 7, bare + 32 * (which[k] - 1));
      keep_light(light, many, 8 * k, c);
    } else {
      EIGHT_PIXELS(c.x, c.y, c.z, 7, rgba + 32 * k);
    }
  }
}

// --- the firs -------------------------------------------------------------------------

// All lengths of a shadow are in 256ths of one of Sonora's units, and those of
// a fir in 512ths.
#define DUSK 256.0f
#define FIR 512.0f

// What goes evenly along a row, all of them alike: how much more it is at each
// of eight pixels, and at the next eight.
struct pace { int16_t by[8]; int32_t eight; };
INLINE w8i paced(int32_t at, const struct pace *restrict pace, int k) { return w8((int32_t)((uint32_t)at + (uint32_t)pace->eight * (uint32_t)k) >> 16) + w8_load(pace->by); }

// A row of a fir's shadow: the pixels it may come into; how far the first
// pixel of all is along it and across it, how wide it is there, and where in
// the teeth its boughs give it, all in 65536ths; and how long it is. And what
// all of them have alike.
struct shadow { int32_t from, to, along, across, wide, teeth; int16_t longest; };
struct shadows { struct pace along, across, wide, teeth; int16_t color[4]; };

// It is laid over the light, and what is seen of the snow there is less.
void sonora_freshtracks_shadow(const struct shadow *restrict s, const struct shadows *restrict all, int many, int16_t *restrict light, int16_t *restrict seen) {
  const w4h color = w4_halves(all->color);
  for (int k = s->from >> 3; 8 * k < s->to; k++) {
    const w8i along = paced(s->along, &all->along, k), across = paced(s->across, &all->across, k), wide = paced(s->wide, &all->wide, k);
    const w8i edge = w8_far(across) - w8_times(wide, w8_more(w8_by(w8_sine(paced(s->teeth, &all->teeth, k)), 0.14f), W8(P15(0.86f))));
    const w8i out = w8_greatest(edge, w8_greatest(-along, along - w8(s->longest)));
    // (3.2 of them are 819, and 40 times that is all but full.)
    const w8i much = w8_by(w8_ease(40 * w8_least(w8_greatest(W8((int16_t)(1.6f * DUSK + 0.5f)) - out, w8(0)), W8(819))), 0.52f);
    keep_light(light, many, 8 * k, lay(light_at(light, many, 8 * k), color, much));
    const w8i left = w8_load(seen + 8 * k);
    w8_keep(seen + 8 * k, left - w8_times(left, much));
  }
}

// How far eight points are from the tip of a fir, `down` the same for all, and
// which way each is, as parts of one: within one unit of it, less than that.
struct about { w8i far, x, y; };
#ifdef __ARM_NEON
INLINE struct about about_tip(w8i across, int down) {
  const int32x4_t dd = vdupq_n_s32(down * down);
  const int16x4_t d = vdup_n_s16((int16_t)down);
#define HALF(v) ({ \
    const float32x4_t square_ = vcvtq_f32_s32(vmlal_s16(dd, v, v)); \
    float32x4_t over_ = vrsqrteq_f32(square_); \
    over_ = vmulq_f32(over_, vrsqrtsq_f32(vmulq_f32(square_, over_), over_)); \
    const int16x4_t part_ = vqmovn_s32(vcvtq_n_s32_f32(vminq_f32(over_, vdupq_n_f32(1.0f / FIR)), 24)); \
    (struct half){vmovn_s32(vcvtq_s32_f32(vmulq_f32(square_, over_))), vqrshrn_n_s32(vmull_s16(v, part_), 9), vqrshrn_n_s32(vmull_s16(d, part_), 9)}; })
  struct half { int16x4_t far, x, y; };
  const struct half a = HALF(vget_low_s16(Q16(across))), b = HALF(vget_high_s16(Q16(across)));
#undef HALF
  return (struct about){(w8i)vcombine_s16(a.far, b.far), (w8i)vcombine_s16(a.x, b.x), (w8i)vcombine_s16(a.y, b.y)};
}
#else
INLINE struct about about_tip(w8i across, int down) {
  struct about out;
  for (int i = 0; i < 8; i++) {
    const float far = __builtin_sqrtf((float)(across[i] * across[i] + down * down)), over = far < FIR ? 1.0f / FIR : 1.0f / far;
    const int part = s_bounded((int)(over * 16777216.0f));
    out.far[i] = (int16_t)far, out.x[i] = s_bounded((across[i] * part + 256) >> 9), out.y[i] = s_bounded((down * part + 256) >> 9);
  }
  return out;
}
#endif

// Which way that is as an angle, of which 65536 are once round.
INLINE w8i angle_of(w8i x, w8i y) {
  const w8i across = w8_far(x), down = w8_far(y), least = w8_least(across, down), square = w8_times(least, least);
  const w8i part = w8_times(least, W8(10446) + w8_times(square, W8(1515) + w8_by(square, 1516.0f / 32768.0f)));
  const w8i steep = down > across, eighth = (part ^ steep) - steep + (W8(16384) & steep);
  const w8i left = x >> 15, half = (eighth ^ left) - left + (W8(-32768) & left), up = y >> 15;
  return (half ^ up) - up;
}

// A row of a fir: the pixels it comes into; how far the first pixel of all is
// across from its tip, and where in the noise that gives it its snow, both in
// 65536ths, and how far down from there the row is, and where in the noise;
// and of its three rounds of boughs, the widest first, how wide each is at the
// least and how much more at the most, and how it is turned. And what all of
// them have alike: their green, and how much more of it is in the sun.
struct fir { int32_t from, to, across, noise, down; int16_t aside, least[3], more[3], turn[3]; };
struct firs { struct pace across, noise; const uint32_t *corners; int16_t green[4], sunny[4]; };

// It is laid over the light; and what is seen of the snow, and of what
// glitters there, is less.
void sonora_freshtracks_fir(const struct fir *restrict f, const struct firs *restrict all, int many, int16_t *restrict light, int16_t *restrict seen, int16_t *restrict clear) {
  const w4h green = w4_halves(all->green), sunny = w4_halves(all->sunny);
  const struct easing ease = w8_easing();
  const w8i none = w8(0), full = W8(32767);
  for (int k = f->from >> 3; 8 * k < f->to; k++) {
    const struct about at = about_tip(paced(f->across, &all->across, k), f->down);
    const w8i angle = angle_of(at.x, at.y);
    w8i left = full, lit = none;
    // From the smallest, which is on top.
    for (int n = 2; n >= 0; n--) {
      // How far out the boughs go this way: by half of so many times the
      // angle, of which only the size of the cosine counts.
      const w8i turned = angle * (int16_t)(11 - 2 * n) + w8(f->turn[n]), square = w8_times(turned, turned);
      const w8i cosine = full - 2 * w8_times(square, W8(20076) - w8_by(square, 3704.0f / 32768.0f));
      const w8i out = at.far - w8(f->least[n]) - w8_times_by(cosine, f->more[n]);
      // (1.6 units are 819, and 2.2 are 1126.)
      const w8i in = w8_ease(40 * w8_least(w8_greatest(W8(410) - out, none), W8(819)));
      const w8i dim = w8_by(w8_ease(29 * w8_least(w8_greatest(out + W8(1126), none), W8(1126))), 0.2f);
      const w8i here = w8_times(left, in);
      lit += here - w8_times(here, dim), left -= here;
    }
    if (!w8_some(lit)) continue;
    const w8i sun = -w8_by(at.x, 0.79f) - w8_by(at.y, 0.61f);
    const w8i snow = w8_noise(all->corners, ease, (w8u)paced(f->noise, &all->noise, k), (w8u)w8(f->aside));
    const w8i white = w8_ease(w8_part(w8_more(snow, w8_by(sun, 0.28f) + W8(ALL(0.1f))), ALL(0.35f), ALL(0.27f)));
    const w8v3 look = lay_white((w8v3){w8_all(green, 0) + w8_times_of(sun, sunny, 0), w8_all(green, 1) + w8_times_of(sun, sunny, 1), w8_all(green, 2) + w8_times_of(sun, sunny, 2)}, white), was = light_at(light, many, 8 * k);
    keep_light(light, many, 8 * k, (w8v3){w8_times(was.x, left) + w8_times(look.x, lit), w8_times(was.y, left) + w8_times(look.y, lit), w8_times(was.z, left) + w8_times(look.z, lit)});
    w8_keep(seen + 8 * k, w8_times(w8_load(seen + 8 * k), left)), w8_keep(clear + 8 * k, w8_times(w8_load(clear + 8 * k), left));
  }
}

// What pales the picture toward the right: how much at each pixel, and that
// over what it leaves; and the color.
struct pale { const int16_t *much, *over; int16_t color[4]; };

// The pixels there is light for, and how much of the snow is seen there, in
// bytes.
void sonora_freshtracks_shown(const struct day *restrict day, const struct pale *restrict pale, const uint8_t *restrict which, int many, int16_t *restrict light, const int16_t *restrict seen, uint8_t *restrict bytes, uint8_t *restrict rgba) {
  const w4h color = w4_halves(pale->color);
  uint8_t some[many / 8];
  for (int k = 0; 8 * k < many; k++) {
    some[k] = which[k] > 0;
    if (!some[k]) continue;
    w8i left = w8_load(seen + 8 * k);
    w8v3 c = light_at(light, many, 8 * k);
    if (pale->much[8 * k + 7] > 0) {
      const w8i much = w8_load(pale->much + 8 * k);
      c = lay(c, color, much), left -= w8_times(left, much);
    }
    keep_bytes(bytes + 8 * (which[k] - 1), left);
    keep_light(light, many, 8 * k, day_bounded(day, c));
  }
  W8_WRITTEN(light);
  const int16_t *const rows[3] = {light, light + many, light + 2 * many};
  day_show(day, rows, some, 1, many, rgba);
}

// --- the tracks -----------------------------------------------------------------------

// How a line goes over a row: the eights it comes into, with what hangs in the
// air beside it; how far the first pixel of them is from its middle, and how
// much farther each next eight is, in 65536ths of a 512th of a unit; how much
// is left of it; and how much there is in the air, which is less than nothing
// if that is to the left.
struct line { int32_t off, eight; int16_t from, to, left, thrown; };

// Where one who draws a line is, from the first pixel of the first row on; how
// the rows follow each other, and the pixels, of which there are so many
// eights; and the two waves of the line, the second of which is alike for all:
// where in each the first row is, how far on each next is, and the sine and
// cosine of four times that; how wide the first is, and how much it slopes.
struct course { float x, at, row, pixel; struct { float turn, bends, on[2]; } waves[2]; float wide, slopes; int32_t eights; };

// Four rows' sines, and cosines, of an angle that goes on evenly.
struct wave { w4f sin, cos; const float *on; };
INLINE void wave_on(struct wave *restrict w) {
  const w4f sin = w->sin * w->on[1] + w->cos * w->on[0];
  w->cos = w->cos * w->on[1] - w->sin * w->on[0], w->sin = sin;
}

// The rows down to where they are; and how many that is. There is room for
// whole fours.
int sonora_freshtracks_lines(const struct course *restrict c, int rows, struct line *restrict out) {
  if (c->at <= 0.0f) return 0;
  if (c->at < (float)rows * c->row) rows = (int)(c->at / c->row) + 1;
  const w4f none = w4(0.0f), far = w4(9.0f);
  const float eight = 8.0f * c->pixel, eights = 1.0f / eight, later = w4_exp(w4(c->row * (4.0f / 26.0f)))[0];
#define WAVE(k) ({ const w4f at_ = c->waves[k].turn + c->waves[k].bends * (w4f){0.0f, 1.0f, 2.0f, 3.0f}; (struct wave){w4_sin(at_), w4_cos(at_), c->waves[k].on}; })
  struct wave a = WAVE(0), b = WAVE(1);
#undef WAVE
  w4f age = c->at - c->row * (w4f){0.0f, 1.0f, 2.0f, 3.0f};
  w4f thrown = 0.85f * w4_exp(age * (-1.0f / 26.0f));
  for (int n = 0; n < rows; n += 4) {
    const w4f off = c->wide * a.sin + 34.0f * b.sin, middle = c->x + off, slope = c->slopes * a.cos + 0.16f * b.cos;
    const w4f square = 1.0f + slope * slope, over = w4_inversesqrt(square), longer = square * over;
    // Close behind, what has been thrown up hangs in the air, on the outside
    // of a bend.
    const w4i air = thrown > 0.012f, left_side = off <= -0.001f;
    const w4f side = w4_pick(left_side, w4(-5.0f), w4(5.0f)), reach = (w4f)((w4i)w4(19.0f) & air);
    const w4f from = w4_max(w4_floor((middle - w4_max(far, reach - side) * longer) * eights), none), to = w4_min(w4_floor((middle + w4_max(far, reach + side) * longer) * eights) + 1.0f, w4((float)c->eights));
    const w4f left = w4_smoothstep(w4(760.0f), w4(300.0f), age), each = eight * over * (512.0f * 65536.0f);
    const w4i some = (age > none) & (left > none) & (from < to), much = w4_whole(w4_min(thrown, w4(1.0f)) * 32767.0f) & air;
    const w4i of[4] = {
      w4_whole((from * eight - middle) * over * (512.0f * 65536.0f)) & some, w4_whole(each) & some,
      (w4_whole(from) + (w4_whole(to) << 16)) & some, (w4_whole(left * 32767.0f) + (((much ^ left_side) - left_side) << 16)) & some,
    };
#ifdef __ARM_NEON
    vst4q_s32((int32_t *)(out + n), (int32x4x4_t){{(int32x4_t)of[0], (int32x4_t)of[1], (int32x4_t)of[2], (int32x4_t)of[3]}});
#else
    for (int i = 0; i < 4; i++) for (int k = 0; k < 4; k++) memcpy((char *)(out + n + i) + 4 * k, &of[k][i], 4);
#endif
    wave_on(&a), wave_on(&b), age -= 4.0f * c->row, thrown *= later;
  }
  return rows;
}

// Someone, seen from straight above, in 512ths of a unit: the eights they come
// into; how far across from them the first pixel of those is, as in a line;
// which way they are turned; and the colors of their shadow, skis, poles,
// jacket, and hat.
struct person { int32_t across, eight; int16_t from, to, cos, sin, colors[5][4]; };

// What a row has of one who draws a line, from one eight to another: the line,
// and the one who draws it, so far down from them, or neither.
struct skier { const struct line *line; const struct person *person; int32_t down, from, to; };

// What is kept of a row beside how it is shown: which of its eights have a fir
// or a shadow in them, counted from one; and of those, how much of the snow is
// seen, and how it is shown by itself.
struct under { const uint8_t *which, *seen, *bare; };

// The way back from what is shown: the pieces of the curve the other way
// round, light in 16384ths by bytes; and how much more dark there was before
// the bound took some, for every 32 of 16384.
struct back { const uint8_t *low, *high, *rise; const int16_t *more; };

// What all tracks have alike: where the first pixel of a row is in the noise
// in their hollows; and the colors of their grooves and hollows. And of what
// hangs in the air, where that is in noise of three sizes, and how much
// farther on in each next row. (`by` is `w8_even_by` of the one before.)
struct tracks {
  const uint32_t *corners;
  struct even noise, air[3][2];
  int32_t next[3][2];
  int16_t by[8], air_by[3][2][8], groove[4], hollow[4];
};

#ifdef __ARM_NEON
INLINE w8v3 light_of(const struct day_pieces *restrict of, const uint8_t *restrict rgba) {
  const uint8x8x4_t all = vld4_u8(rgba);
#define ONE(v) ({ const uint8x8_t at_ = vshr_n_u8(v, 3); (w8i)vmlal_u8(vaddw_u8(vshll_n_u8(day_high(of->high, at_), 8), day_low(of->low, at_)), day_rise(of->rise, at_), vand_u8(v, vdup_n_u8(7))); })
  return (w8v3){ONE(all.val[0]), ONE(all.val[1]), ONE(all.val[2])};
#undef ONE
}
INLINE struct day_pieces back_pieces(const struct back *restrict b) {
  return (struct day_pieces){{vld1q_u8(b->low), vld1q_u8(b->low + 16)}, {vld1q_u8(b->high), vld1q_u8(b->high + 16)}, {vld1q_u8(b->rise), vld1q_u8(b->rise + 16)}};
}
#else
INLINE w8v3 light_of(const struct day_pieces *restrict of, const uint8_t *restrict rgba) {
#define ONE(c) EIGHT((int16_t)(of->low[rgba[4 * i + c] >> 3] + (of->high[rgba[4 * i + c] >> 3] << 8) + of->rise[rgba[4 * i + c] >> 3] * (rgba[4 * i + c] & 7)))
  return (w8v3){ONE(0), ONE(1), ONE(2)};
#undef ONE
}
INLINE struct day_pieces back_pieces(const struct back *restrict b) { return (struct day_pieces){b->low, b->high, b->rise}; }
#endif

#define PART512(x) ((int16_t)((x) * 512.0f + ((x) < 0 ? -0.5f : 0.5f)))
INLINE w8i off_at(const struct line *restrict l, w8i by, int k) { return w8((int32_t)((uint32_t)l->off + (uint32_t)l->eight * (uint32_t)(k - l->from)) >> 16) + by; }
INLINE w8i off_by(int32_t eight) { return w8_times_by(eighths, (int16_t)((eight + 32768) >> 16)); }

// Two thin blue grooves with the snow thrown up beside them; `down` is where
// the row is in the noise. (All of these work on the light of the eights from
// `first` on, so many pixels.)
static void draw_track(const struct tracks *restrict t, const struct line *restrict l, int down, int first, int many, int16_t *restrict light) {
  const struct easing ease = w8_easing();
  const w8i by = off_by(l->eight), noise_by = w8_load(t->by);
  const w4h blue = w4_halves(t->groove), pale = w4_halves(t->hollow);
  const int16_t grooves = (int16_t)(l->left * 24576 >> 15), thrown = (int16_t)(l->left * 19661 >> 15), hollows = (int16_t)(l->left * 11141 >> 15);
  for (int k = l->from; k < l->to; k++) {
    const w8i off = off_at(l, by, k), out = w8_far(off);
    if (!w8_some(out < W8(PART512(9.0f)))) continue;
    const w8i groove = w8_ease(w8_part(W8(PART512(1.35f)) - w8_far(out - W8(PART512(2.4f))), 0, PART512(0.9f)));
    const w8i beside = w8_ease(w8_part(W8(PART512(3.2f)) - w8_far(off + W8(PART512(5.2f))), 0, PART512(2.6f)));
    const w8i hollow = w8_ease(w8_part(W8(PART512(9.0f)) - out, 0, PART512(6.0f)));
    const w8i rough = w8_ease(w8_part(w8_noise(t->corners, ease, (w8u)w8_even(t->noise, noise_by, 8 * k), (w8u)w8(down)), ALL(0.3f), ALL(0.4f)));
    const int at = 8 * (k - first);
    w8v3 c = lay(light_at(light, many, at), blue, w8_times_by(groove, grooves));
    c = lay(lay_white(c, w8_times_by(beside, thrown)), pale, w8_times_by(w8_times(hollow, rough), hollows));
    keep_light(light, many, at, c);
  }
}

// What hangs in the air close behind, in a row so far down the screen.
static void draw_air(const struct tracks *restrict t, const struct line *restrict l, int row, int first, int many, int16_t *restrict light) {
  const struct easing ease = w8_easing();
  const w8i by = off_by(l->eight), aside = w8(l->thrown < 0 ? PART512(-5.0f) : PART512(5.0f));
  const int16_t thrown = (int16_t)(l->thrown < 0 ? -l->thrown : l->thrown);
  struct even at_[3][2];
  for (int n = 0; n < 3; n++) for (int i = 0; i < 2; i++) at_[n][i] = (struct even){(int32_t)((uint32_t)t->air[n][i].at + (uint32_t)t->next[n][i] * (uint32_t)row), t->air[n][i].on};
  for (int k = l->from; k < l->to; k++) {
    const w8i near = w8_ease(w8_part(W8(PART512(19.0f)) - w8_far(off_at(l, by, k) - aside), 0, PART512(19.0f)));
    if (!w8_some(near)) continue;
#define ONE(n) w8_noise(t->corners, ease, (w8u)w8_even(at_[n][0], w8_load(t->air_by[n][0]), 8 * k), (w8u)w8_even(at_[n][1], w8_load(t->air_by[n][1]), 8 * k))
    const w8i thick = w8_ease(w8_part(w8_by(ONE(0), 4.0f / 7.0f) + w8_by(ONE(1), 2.0f / 7.0f) + w8_by(ONE(2), 1.0f / 7.0f), ALL(0.25f), ALL(0.45f)));
#undef ONE
    const int at = 8 * (k - first);
    keep_light(light, many, at, lay_white(light_at(light, many, at), w8_times(w8_times_by(near, thrown), thick)));
  }
}

static void draw_person(const struct person *restrict p, int down, int first, int many, int16_t *restrict light) {
  const w8i by = off_by(p->eight), none = w8(0);
  const w4h shade = w4_halves(p->colors[0]), ski = w4_halves(p->colors[1]), pole = w4_halves(p->colors[2]), jacket = w4_halves(p->colors[3]), hat = w4_halves(p->colors[4]);
  // How much there is of something at so far past its edge, which goes over
  // 1.2 units.
#define EDGED(past) w8_ease(w8_part(W8(PART512(0.6f)) - (past), 0, PART512(1.2f)))
  const int turned_x = (-p->sin * down + 16384) >> 15, turned_y = (p->cos * down + 16384) >> 15;
  const int low = down - PART512(7.0f);
  for (int k = p->from; k < p->to; k++) {
    const int at = 8 * (k - first);
    const w8i across = w8((int32_t)((uint32_t)p->across + (uint32_t)p->eight * (uint32_t)(k - p->from)) >> 16) + by, aside = across - W8(PART512(9.0f));
    const w8i x = w8_times_by(across, p->cos) + w8(turned_x), y = w8_times_by(across, p->sin) + w8(turned_y), sx = w8_far(x), sy = w8_far(y);
    w8v3 c = light_at(light, many, at);
    const w8i long_ = w8_by(aside, 0.79f * 0.42f) + w8((int)(0.61f * 0.42f * (float)low)), wide = w8_by(aside, -0.61f) + w8((int)(0.79f * (float)low));
    c = lay(c, shade, w8_by(w8_ease(w8_part(W8(PART512(5.6f)) - far_off(long_, wide), 0, PART512(2.8f))), 0.62f));
    c = lay(c, ski, EDGED(far_off(sx - W8(PART512(2.4f)), w8_greatest(sy - W8(PART512(12.0f)), none)) - W8(PART512(1.1f))));
    c = lay(c, pole, EDGED(far_off(sx - W8(PART512(8.5f)) - w8_by(y, 0.12f), w8_greatest(w8_far(y + W8(PART512(1.0f))) - W8(PART512(6.0f)), none)) - W8(PART512(0.6f))));
    const w8i chest = far_off(w8_by(x, 0.72f), y + w8_by(y, 0.15f)) - W8(PART512(4.8f)), arms = far_off(w8_greatest(sx - W8(PART512(6.6f)), none), y - W8(PART512(2.4f))) - W8(PART512(1.8f));
    const w8i body = EDGED(w8_least(chest, arms)), dim = w8_by(w8_ease(w8_part(x, PART512(-3.0f), PART512(7.0f))), 0.12f);
#define ONE(v, of) v + w8_times(w8_all(jacket, of) - w8_times_of(dim, jacket, of) - v, body)
    c = (w8v3){ONE(c.x, 0), ONE(c.y, 1), ONE(c.z, 2)};
#undef ONE
    const w8i top = far_off(x, y - W8(PART512(1.0f)));
    c = lay_white(lay(c, hat, EDGED(top - W8(PART512(3.0f)))), w8_by(w8_ease(w8_part(W8(PART512(1.4f)) - top, 0, PART512(1.0f))), 0.9f));
    keep_light(light, many, at, c);
  }
#undef EDGED
}

// The eights from one to another, in which there are some of the skiers and
// nobody else. Under a fir or its shadow, what is shown there changes by as
// much as the light of the snow has, of which `seen` is what comes through.
static void draw_run(const struct day *restrict day, const struct back *restrict back, const struct pale *restrict pale, const struct tracks *restrict tracks, const struct under *restrict under, const struct skier *restrict skiers, unsigned who, int row, int down, int from, int to, uint8_t *restrict rgba) {
  const int many = 8 * (to - from);
  const w4h color = w4_halves(pale->color);
  const w8i full = w8(FULL);
  int16_t light[3 * many], snow[3 * many];
  uint8_t all[to - from];
  int some = 0;
  {
    const struct day_pieces pieces = back_pieces(back);
    for (int k = from; k < to; k++) {
      const int at = 8 * (k - from), which = under->which ? under->which[k] : 0;
      all[k - from] = 1;
      w8v3 c = light_of(&pieces, which ? under->bare + 32 * (which - 1) : rgba + 32 * k);
      if (which) {
        some = 1, keep_light(snow, many, at, c);
      } else if (pale->much[8 * k + 7] > 0) {
        const w8i over = w8_load(pale->over + 8 * k);
        c.x += w8_times(c.x - w8_all(color, 0), over), c.y += w8_times(c.y - w8_all(color, 1), over), c.z += w8_times(c.z - w8_all(color, 2), over);
      }
      keep_light(light, many, at, c);
    }
  }
  for (; who; who &= who - 1) {
    const struct skier *restrict one = skiers + __builtin_ctz(who);
    if (one->line) {
      draw_track(tracks, one->line, down, from, many, light);
      if (one->line->thrown) draw_air(tracks, one->line, row, from, many, light);
    }
    if (one->person) draw_person(one->person, one->down, from, many, light);
  }
  if (some) {
    const struct day_pieces pieces = back_pieces(back);
    for (int k = from; k < to; k++) {
      const int at = 8 * (k - from), which = under->which[k];
      if (!which) continue;
      const w8v3 c = light_at(light, many, at), was = light_at(snow, many, at), shown = light_of(&pieces, rgba + 32 * k);
      const w8i seen = of_bytes(under->seen + 8 * (which - 1));
      const w8i r = full - shown.x, g = full - shown.y, b = full - shown.z, dark = w8_by(r, 0.2126f) + w8_by(g, 0.7152f) + w8_by(b, 0.0722f), more = w8_from(back->more, w8_greatest(dark, w8(0)) >> 5);
#define ONE(v, of) full - v - w8_times(v, more) + w8_times(c.of - was.of, seen)
      keep_light(light, many, at, day_bounded(day, (w8v3){ONE(r, x), ONE(g, y), ONE(b, z)}));
#undef ONE
    }
  }
  for (int k = from; k < to; k++) {
    const int at = 8 * (k - from);
    if (some && under->which[k]) continue;
    w8v3 c = light_at(light, many, at);
    if (pale->much[8 * k + 7] > 0) c = lay(c, color, w8_load(pale->much + 8 * k));
    keep_light(light, many, at, day_bounded(day, c));
  }
  W8_WRITTEN(light);
  const int16_t *const rows[3] = {light, light + many, light + 2 * many};
  day_show(day, rows, all, 1, many, rgba + 32 * from);
}

// The skiers in a row, and their tracks, over what is shown there: those of
// which `rest` has a bit. The ones that come into the same eights are drawn
// together, the first of them first. The row is so far down the screen, and so
// far in the noise that is in all tracks.
void sonora_freshtracks_over(const struct day *restrict day, const struct back *restrict back, const struct pale *restrict pale, const struct tracks *restrict tracks, const struct under *restrict under, const struct skier *restrict skiers, unsigned rest, int row, int down, uint8_t *restrict rgba) {
  while (rest) {
    const int i = __builtin_ctz(rest);
    unsigned who = 1u << i, had;
    int low = skiers[i].from, high = skiers[i].to;
    do {
      had = who;
      for (unsigned more = rest & ~who; more; more &= more - 1) {
        const struct skier *restrict one = skiers + __builtin_ctz(more);
        if (one->from < high && one->to > low) who |= more & -more, low = one->from < low ? one->from : low, high = one->to > high ? one->to : high;
      }
    } while (who != had);
    draw_run(day, back, pale, tracks, under, skiers, who, row, down, low, high, rgba);
    rest &= ~who;
  }
}

// What a track does to the pixels it comes into, which has only to be laid
// over them as long as it is by itself: for each eight how much more there is
// of each color with all of the track there; and twice as much as there is
// with half of it, less both.
INLINE int8_t in_byte(int v) { return (int8_t)(v < -128 ? -128 : v > 127 ? 127 : v); }
void sonora_freshtracks_worn(const uint8_t *restrict none, const uint8_t *restrict half, const uint8_t *restrict whole, int eights, int8_t *restrict out) {
  for (int k = 0; k < eights; k++, none += 32, half += 32, whole += 32, out += 48) {
    for (int of = 0; of < 3; of++) for (int i = 0; i < 8; i++) {
      const int a = none[4 * i + of], b = half[4 * i + of], c = whole[4 * i + of];
      out[8 * of + i] = in_byte(c - a), out[24 + 8 * of + i] = in_byte(2 * b - a - c);
    }
  }
}

// That much of it: a curve through nothing, half, and all.
void sonora_freshtracks_wear(const int8_t *restrict track, int left, int eights, uint8_t *restrict rgba) {
  const int16_t much = (int16_t)left, bent = (int16_t)(2 * left * (32767 - left) >> 15);
  for (int k = 0; k < eights; k++, rgba += 32, track += 48) {
#ifdef __ARM_NEON
    uint8x8x4_t all = vld4_u8(rgba);
#define ONE(of) all.val[of] = vqmovun_s16((int16x8_t)vaddw_u8((uint16x8_t)vrshrq_n_s16(vaddq_s16(vqrdmulhq_n_s16(vshll_n_s8(vld1_s8(track + 8 * of), 7), much), vqrdmulhq_n_s16(vshll_n_s8(vld1_s8(track + 24 + 8 * of), 7), bent)), 7), all.val[of]))
    ONE(0), ONE(1), ONE(2);
#undef ONE
    vst4_u8(rgba, all);
#else
    for (int of = 0; of < 3; of++) for (int i = 0; i < 8; i++) {
      const int v = rgba[4 * i + of] + ((((track[8 * of + i] * 128 * much + 16384) >> 15) + ((track[24 + 8 * of + i] * 128 * bent + 16384) >> 15) + 64) >> 7);
      rgba[4 * i + of] = (uint8_t)(v < 0 ? 0 : v > 255 ? 255 : v);
    }
#endif
  }
}
