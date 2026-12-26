// SPDX-License-Identifier: AGPL-3.0-only

// Murmuration, eight points at a time: the sky, the birds in it, the land, the
// water that has all of it upside down, and the reeds before it
// (../src/eights/murmuration.rs).
//
// The sky is soft. It is worked out at places eight pixels apart, in rows
// further apart than the pixels' own, and goes from there to the pixels as it
// is shown (spread.h); the water does so from every fourth pixel. What is
// painted over them is first painted as bytes, how much of it there is at each
// pixel, and marks the eights it comes into: the birds all at once, each
// whole, and the rest row by row. Birds before the sky are laid over it as
// both are shown. All else takes a longer way: it begins as light between the
// same places, has each thing laid over that, and is shown at the end (day.h).

#include "day.h"
#include "spread.h"

// What there is in eight pixels, a bit for each.
enum { BIRDS = 1, LAND = 2, SUN = 4, JETTY = 8, REEDS = 16, NEARER = 32 };

// Eight bytes as parts of one, of which 255 is all but a 256th of it; and
// eight parts of one as bytes, where those are more than what is there.
#ifdef __ARM_NEON
INLINE w8i w8_of_bytes(const uint8_t *restrict of) { return (w8i)vshll_n_u8(vld1_u8(of), 7); }
INLINE void w8_keep_most(uint8_t *restrict to, w8i part) { vst1_u8(to, vmax_u8(vld1_u8(to), vqrshrun_n_s16(Q16(part), 7))); }
#else
INLINE w8i w8_of_bytes(const uint8_t *restrict of) { return EIGHT((int16_t)(of[i] << 7)); }
INLINE void w8_keep_most(uint8_t *restrict to, w8i part) { for (int i = 0; i < 8; i++) { const int v = (part[i] + 64) >> 7; if (v > to[i]) to[i] = (uint8_t)(v > 255 ? 255 : v); } }
#endif

static const w8i eighths = {0, 4096, 8192, 12288, 16384, 20480, 24576, 28672};
// Between what is so at every eighth pixel, `of` being that of this eight.
INLINE w8i w8_on_from(const int16_t *restrict of) { return w8(of[0]) + w8_times_by(eighths, (int16_t)(of[1] - of[0])); }
INLINE w8v3 lay(w8v3 c, w4h color, w8i k) { return (w8v3){c.x + w8_times(w8_all(color, 0) - c.x, k), c.y + w8_times(w8_all(color, 1) - c.y, k), c.z + w8_times(w8_all(color, 2) - c.z, k)}; }
#define ALL(x) ((int16_t)((x) * ALL_NOISE + 0.5f))

// --- the sky ------------------------------------------------------------------------

// A row of places: the color the sky has at that height, how far it is from
// there to the light about the sun, and the colors of the two layers of
// cloud, of the higher of which there is so much.
struct sky { int16_t base[4], warm[4], low[4], high[4], much; };

// How much the two layers cover, by how much cloud there is.
INLINE struct pairs clouds_over(w8i cloud, int16_t much) {
  return (struct pairs){w8_by(w8_ease(w8_part(cloud, ALL(0.48f), ALL(0.18f))), 0.62f), w8_times_by(w8_ease(w8_part(cloud, ALL(0.62f), ALL(0.18f))), much)};
}

// Reds first, `wide` of them, and then greens and blues.
void sonora_murmuration_sky(const struct sky *restrict sky, const int16_t *restrict glow, const int16_t *restrict clouds, int wide, int16_t *restrict out) {
  const w4h base = w4_halves(sky->base), warm = w4_halves(sky->warm), low = w4_halves(sky->low), high = w4_halves(sky->high);
  for (int i = 0; i < wide; i += 8) {
    const w8i g = w8_load(glow + i);
    const struct pairs over = clouds_over(w8_load(clouds + i), sky->much);
    const w8v3 c = {w8_all(base, 0) + w8_times_of(g, warm, 0), w8_all(base, 1) + w8_times_of(g, warm, 1), w8_all(base, 2) + w8_times_of(g, warm, 2)}, to = lay(lay(c, low, over.a), high, over.b);
    w8_keep(out + i, to.x), w8_keep(out + wide + i, to.y), w8_keep(out + 2 * wide + i, to.z);
  }
}

// So many rows of places, `wide` in each, with a company's smoke added: how
// much of it there is across, times how much down.
void sonora_murmuration_smoke(const int16_t *restrict across, int many, const int16_t *restrict down, int rows, int wide, int16_t *restrict smoke) {
  for (int k = 0; k < rows; k++, smoke += wide) for (int i = 0; i < many; i += 8) w8_keep(smoke + i, w8_more(w8_load(smoke + i), w8_times_by(w8_load(across + i), down[k])));
}

// A row of places as the pixels need it: its light with the smoke in it, four
// numbers to a place, the last of them the clouds; and how it is shown, with
// the haze over it, if there is any: how much across, and how much in this row.
// And if there are birds before it (`laid`), what ink is shown as there, and
// four times how far off the straight way to that it is halfway: four numbers
// to a place each.
struct over { const int16_t *smoke, *haze; int16_t row, ink[4], pale[4]; };

void sonora_murmuration_places(const struct day *restrict day, const struct over *restrict over, const int16_t *restrict light, const int16_t *restrict clouds, int wide, int16_t *restrict fours, int16_t *restrict shown, int16_t *restrict laid) {
  const struct day_pieces pieces = day_pieces(day);
  const w4h ink = w4_halves(over->ink), pale = w4_halves(over->pale);
  const w8v3 inks = {w8_all(ink, 0), w8_all(ink, 1), w8_all(ink, 2)};
  w8v3 end = day_shown(day, &pieces, inks);
  for (int i = 0; i < wide; i += 8) {
    // (Where six companies are over each other it is as thick as it gets.)
    w8v3 c = lay((w8v3){w8_load(light + i), w8_load(light + wide + i), w8_load(light + 2 * wide + i)}, ink, w8_least(w8_load(over->smoke + i), W8(P15(0.3f))));
    w8_keep_fours((w4h *)(fours + 4 * i), (w8f){c.x, c.y, c.z, w8_load(clouds + i)});
    const w8i haze = over->haze ? w8_times_by(w8_load(over->haze + i), over->row) : w8(0);
    if (over->haze) c = lay(c, pale, haze);
    const w8v3 from = day_shown(day, &pieces, c);
    w8_keep(shown + i, from.x), w8_keep(shown + wide + i, from.y), w8_keep(shown + 2 * wide + i, from.z);
    if (!laid) continue;
    w8v3 to = inks;
    if (over->haze) to = lay(to, pale, haze), end = day_shown(day, &pieces, to);
    const w8v3 half = day_shown(day, &pieces, (w8v3){w8_middle(c.x, to.x), w8_middle(c.y, to.y), w8_middle(c.z, to.z)});
#define BOW(of) 2 * (half.of - from.of + half.of - end.of)
    w8_keep_fours((w4h *)(laid + 4 * i), (w8f){end.x, end.y, end.z, w8(0)}), w8_keep_fours((w4h *)(laid + 4 * (wide + i)), (w8f){BOW(x), BOW(y), BOW(z), w8(0)});
#undef BOW
  }
}

// The pixels of a row between two of places, `part` of the way, that nothing
// but birds is painted over; `laid` is for the nearer of the two. All begin
// with the place of the first pixel.
struct soft { const int16_t *shown[2], *laid; int32_t part, wide; const uint8_t *birds; };

void sonora_murmuration_soft(const struct soft *restrict s, const uint8_t *restrict flags, int many, uint8_t *restrict rgba) {
  // (There is one place more than eights of pixels, and what is after that is
  // not used.)
  const int places = (many / 8 + 9) & ~7;
  int16_t line[3][places + 1];
  for (int of = 0; of < 3; of++) between(s->shown[0] + of * s->wide, s->shown[1] + of * s->wide, s->part, places, line[of]), line[of][places] = 0;
  for (int n = 0; n < many / 8; n += 8) {
    w8i r[8], g[8], b[8];
    SPREAD(line[0] + n, 8, r), SPREAD(line[1] + n, 8, g), SPREAD(line[2] + n, 8, b);
    for (int i = 0; i < 8 && n + i < many / 8; i++) {
      const int flag = flags[n + i];
      if (!flag) {
        EIGHT_PIXELS(r[i], g[i], b[i], 7, rgba + 32 * (n + i));
      } else if (flag == BIRDS) {
        const int16_t *const at = s->laid + 4 * (n + i);
        const w4h end = h4_middle(w4_halves(at), w4_halves(at + 4)), bow = h4_middle(w4_halves(at + 4 * s->wide), w4_halves(at + 4 * s->wide + 4));
        const w8i k = w8_of_bytes(s->birds + 8 * (n + i)), left = W8(32767) - k;
#define ONE(from, of) (from + w8_times(w8_all(end, of) - from + w8_times_of(left, bow, of), k))
        EIGHT_PIXELS(ONE(r[i], 0), ONE(g[i], 1), ONE(b[i], 2), 7, rgba + 32 * (n + i));
#undef ONE
      }
    }
  }
}

// A row of places as light, four numbers to each: between two rows of them;
// or as the water has them, from the `first` place of a row on and `part` of
// the way to the next, `row` rows down, less `by` for each step of the stir,
// both in 65536ths.
void sonora_murmuration_between(const int16_t *restrict above, const int16_t *restrict below, int part, int many, int16_t *restrict line) { between(above, below, part, 4 * many, line); }

// How many steps higher the water shows what is in it, at every eighth pixel:
// so many times the sine of an angle, of which 65536 are once round.
void sonora_murmuration_stir(const struct even *restrict at, int16_t by, int many, int16_t *restrict stir) {
  const w8i on = w8_even_by(*at);
  for (int k = 0; k < many; k += 8) w8_keep(stir + k, w8_times_by(w8_sine(w8_even(*at, on, k)), by));
}

struct mirror { const int16_t *places; int32_t wide, high, first, part, row, by; };
void sonora_murmuration_mirror(const struct mirror *restrict m, const int16_t *restrict stir, int many, int16_t *restrict line) {
  for (int k = 0; k < many; k++) {
    int row = m->row - stir[k] * m->by;
    row = row < 0 ? 0 : row > (m->high - 2) << 16 ? (m->high - 2) << 16 : row;
    const int16_t *restrict above = m->places + 4 * ((row >> 16) * m->wide + m->first + k), *restrict below = above + 4 * m->wide;
    const w4h a = w4_halves(above), b = w4_halves(below);
    const w4h over = a + h4_times_by(w4_halves(above + 4) - a, (int16_t)m->part), under = b + h4_times_by(w4_halves(below + 4) - b, (int16_t)m->part);
    const w4h out = over + h4_times_by(under - over, (int16_t)((row & 0xffff) >> 1));
    memcpy(line + 4 * k, &out, 8);
  }
}

// --- the birds ------------------------------------------------------------------------

// A length is so many steps here, of which there are 1024 to the 0.9 of one of
// Sonora's units that the edge of a bird goes over, from where there is
// nothing of it to where there is all.
#define STEPS (1024.0f / 0.9f)
#define SOFT_EDGE ((int16_t)(0.55f * STEPS + 0.5f))

// Eight birds of a company, as they always are: three angles, what each is at
// the beginning and how much more half a second later, of which 65536 times
// 65536 are once round; where each is in its company, in 4096ths of a place;
// how large; and which way it is turned of itself.
struct eight { uint32_t at[3][8], on[3][8]; int16_t x[8], y[8], wide[8], cos[8], sin[8]; };

// A company: where its middle is, in 256ths of a step, how its places are
// turned and how far apart they are, in quarters of a step, where its middle
// is in the wave of dark that goes through them all, and its birds: the first
// eight, and how many there are.
struct company { int32_t x, y; int16_t cos, sin, wave, none; int32_t first, many; };
// The time in half seconds, and in 65536ths of one; which way they all go;
// and how much further on in the wave each quarter of a step across and down
// is, whole ones and 32768ths.
struct flying { int32_t time, part; int16_t cos, sin, across[2], down[2]; };
// Where they are now: each one's middle, in 256ths of a step; which way it is
// turned, how large its body is, and how far its wings go to either side just
// now; and how dark it is, and how far from its middle it goes, across and
// down.
struct flown { int32_t x[8], y[8]; int16_t way[8][4], size[8][4]; };

INLINE w8i flown_angle(const struct eight *restrict of, int n, const struct flying *restrict f) {
#ifdef __ARM_NEON
#define FOUR(i) ({ const uint32x4_t on_ = vld1q_u32(of->on[n] + i); vshrn_n_u32(vmlaq_n_u32(vmlaq_n_u32(vld1q_u32(of->at[n] + i), on_, (uint32_t)f->time), vshrq_n_u32(on_, 16), (uint32_t)f->part), 16); })
  return (w8i)vcombine_u16(FOUR(0), FOUR(4));
#undef FOUR
#else
  return EIGHT((int16_t)((of->at[n][i] + of->on[n][i] * (uint32_t)f->time + (of->on[n][i] >> 16) * (uint32_t)f->part) >> 16));
#endif
}
INLINE void flown_places(int32_t *restrict to, w8i v, int from) {
#ifdef __ARM_NEON
  vst1q_s32(to, vaddq_s32(vdupq_n_s32(from), vshll_n_s16(vget_low_s16(Q16(v)), 10))), vst1q_s32(to + 4, vaddq_s32(vdupq_n_s32(from), vshll_n_s16(vget_high_s16(Q16(v)), 10)));
#else
  for (int i = 0; i < 8; i++) to[i] = from + v[i] * 1024;
#endif
}

INLINE void fly(const struct flying *restrict f, const struct company *restrict c, const struct eight *restrict of, struct flown *restrict out) {
  const w8i first = w8_sine(flown_angle(of, 0, f)), second = w8_sine(flown_angle(of, 1, f)), flap = w8_far(w8_sine(flown_angle(of, 2, f)));
  // Each hangs about its place a little.
  const w8i across = w8_load(of->x) + w8_by(first, 0.05f), down = w8_load(of->y) + w8_by(second, 0.05f);
  const w8i x = w8_times_by(across, c->cos) - w8_times_by(down, c->sin), y = w8_times_by(across, c->sin) + w8_times_by(down, c->cos);
  flown_places(out->x, x, c->x), flown_places(out->y, y, c->y);
  // They bank together, and a darkness goes through the whole flock like wind
  // over barley.
  const w8i bank = w8_sine(w8(c->wave) + x * w8(f->across[0]) + w8_times_by(x, f->across[1]) + y * w8(f->down[0]) + w8_times_by(y, f->down[1]));
  const w8i usual = w8_load(of->wide), wide = usual + w8_times(usual, w8_by(bank, 0.2f)), wing = wide + w8_by(wide, 0.2f) + w8_times(2 * wide + (wide >> 1), flap);
  // (Where one is darkest 0.88 of what is behind it is hidden.)
  const w8i dark = W8(P15(0.87f * 0.88f)) + w8_by(bank, 0.13f * 0.88f);
  const w8i own_cos = w8_load(of->cos), own_sin = w8_load(of->sin);
  // (One that flies straight along or down may come out a hair above the most
  // there is.)
  const w8i cos = w8_less(w8_times_by(own_cos, f->cos), w8_times_by(own_sin, f->sin)), sin = w8_more(w8_times_by(own_cos, f->sin), w8_times_by(own_sin, f->cos));
  // Its body goes this far fore and aft, and its wings, swept back a little,
  // this far to the sides.
  const w8i along = 2 * wide + w8_by(wide, 0.3f) + W8(SOFT_EDGE), aside = wing + W8(SOFT_EDGE), c_ = w8_far(cos), s_ = w8_far(sin);
  const w8i reach_x = w8_times(c_, along) + w8_times(s_, aside) + W8(2), reach_y = w8_times(s_, along) + w8_times(c_, aside) + W8(2);
  w8_keep_fours((w4h *)out->way, (w8f){cos, sin, wide, wing});
  w8_keep_fours((w4h *)out->size, (w8f){dark, reach_x, reach_y, w8(0)});
}

// What they are painted into: so many rows of pixels, bytes and flags, of
// which the first ones show the sky and the rest the water. In 256ths of a
// step: where the first pixel is and how far apart they are, in the sky's rows
// how far down the first is and how far apart those are, and how far down each
// of the water's is and where its first pixel is. How many there are to one of
// those, of pixels and of rows of both kinds, by 65536 times 65536; and how
// many steps higher each row of the water shows what is in it, at every
// eighth pixel.
struct mask {
  uint8_t *much, *flags;
  int32_t wide, eights, many, sky, water;
  int32_t left, step, over, top, down, over_down, over_water;
  const int32_t *levels, *lefts;
  const int16_t *stir;
  int32_t places;
};

// Pixels of a row that are in an eight nothing was in yet have nothing in them.
INLINE void mask_touch(const struct mask *restrict m, int row, int eight) {
  uint8_t *const flag = m->flags + row * m->eights + eight;
  if (*flag) return;
  *flag = BIRDS;
  memset(m->much + row * m->wide + 8 * eight, 0, 8);
}

// How much of a bird there is, by how far a point is from its middle, fore and
// aft and to the sides.
INLINE w8i of_bird(w8i fore, w8i side, w4h way, int16_t dark) {
  side = w8_far(side);
  const w8i wings = w8_greatest(w8_far(fore + w8_by(side, 0.4f)) - w8_times_of(W8(P15(0.8f)), way, 2), side - w8_all(way, 3));
  // (Its body is drawn out, and how far off its middle a point is comes out
  // within a hundredth.)
  const w8i along = w8_far(w8_by(fore, 0.434783f)), more = w8_greatest(along, side), less = w8_least(along, side);
  const w8i far = w8_greatest(w8_by(more, 0.99f) + w8_by(less, 0.1969f), w8_by(more, 0.8394f) + w8_by(less, 0.5609f));
  const w8i d = w8_least(wings, far - w8_all(way, 2));
  return w8_times_by(w8_ease(w8_least(w8_greatest(W8(SOFT_EDGE) - d, w8(0)), W8(1023)) << 5), dark);
}

INLINE void paint_bird(const struct mask *restrict m, w8i on, int32_t at_x, int32_t at_y, const int16_t *restrict way_, const int16_t *restrict size) {
  const w4h way = w4_halves(way_);
  const int cos = way_[0], sin = way_[1], reach = size[1] * 256, deep = size[2] * 256;
  // Where it is in the sky, all of its rows alike.
  int from = (int)((int64_t)(at_y - deep - m->top) * m->over_down >> 32) + 1, to = (int)((int64_t)(at_y + deep - m->top) * m->over_down >> 32);
  if (from < 0) from = 0;
  if (to >= m->sky) to = m->sky - 1;
  if (from <= to) {
    const int middle = at_x - m->left;
    int first = (int)((int64_t)(middle - reach) * m->over >> 32) + 1;
    const int last = (int)((int64_t)(middle + reach) * m->over >> 32);
    // (One that ends before the first pixel is in none of them.)
    if (last < 0) first = m->many;
    if (first < 0) first += -first & ~7;
    const int y = (m->top + from * m->down - at_y) >> 8, down = m->down >> 8;
    const w8i ahead_on = w8((-sin * down + 16384) >> 15), aside_on = w8((cos * down + 16384) >> 15);
    for (; first <= last && first < m->many; first += 8) {
      const w8i across = w8((first * m->step - middle) >> 8) + on;
      w8i fore = w8_times_of(across, way, 0) + w8((-sin * y + 16384) >> 15), side = w8_times_of(across, way, 1) + w8((cos * y + 16384) >> 15);
      const int until = first + 7 < last ? first + 7 : last, one = (first < 0 ? 0 : first) >> 3, two = (until < m->many ? until : m->many - 1) >> 3;
      for (int n = from; n <= to; n++, fore += ahead_on, side += aside_on) {
        mask_touch(m, n, one);
        if (two != one) mask_touch(m, n, two);
        w8_keep_most(m->much + n * m->wide + first, of_bird(fore, side, way, size[0]));
      }
    }
  }
  // And in the water, where every row has gone its own way, and may be higher
  // or lower by 1.2 units.
  const int stirred = deep + (int)(1.2f * STEPS * 256);
  from = (int)((int64_t)(m->levels[0] - at_y - stirred) * m->over_water >> 32), to = (int)((int64_t)(m->levels[0] - at_y + stirred) * m->over_water >> 32) + 1;
  if (from < 0) from = 0;
  if (to >= m->water) to = m->water - 1;
  for (int n = from; n <= to; n++) {
    const int middle = at_x - m->lefts[n], pixel = (int)((int64_t)middle * m->over >> 32), in = pixel < 0 ? 0 : pixel >= m->many ? m->many - 1 : pixel;
    const int16_t *const stir = m->stir + n * m->places + (in >> 3);
    const int y = ((m->levels[n] - at_y) >> 8) - stir[0] - ((stir[1] - stir[0]) * (in & 7) >> 3);
    if (y > size[2] || y < -size[2]) continue;
    int first = (int)((int64_t)(middle - reach) * m->over >> 32) + 1;
    const int last = (int)((int64_t)(middle + reach) * m->over >> 32);
    if (last < 0) continue;
    if (first < 0) first += -first & ~7;
    for (; first <= last && first < m->many; first += 8) {
      const w8i across = w8((first * m->step - middle) >> 8) + on;
      const int until = first + 7 < last ? first + 7 : last, one = (first < 0 ? 0 : first) >> 3, two = (until < m->many ? until : m->many - 1) >> 3;
      mask_touch(m, m->sky + n, one);
      if (two != one) mask_touch(m, m->sky + n, two);
      w8_keep_most(m->much + (m->sky + n) * m->wide + first, of_bird(w8_times_of(across, way, 0) + w8((-sin * y + 16384) >> 15), w8_times_of(across, way, 1) + w8((cos * y + 16384) >> 15), way, size[0]));
    }
  }
}

// All of them where they are now, painted; `heights` gets how far down the
// first is and the last.
void sonora_murmuration_fly(const struct flying *restrict f, const struct company *restrict all, int companies, const struct eight *restrict eights, const struct mask *restrict m, int32_t heights[2]) {
  const w8i ones = {0, 1, 2, 3, 4, 5, 6, 7}, on = ones * w8(m->step >> 8) + w8_times_by(ones << 7, (int16_t)(m->step & 255));
  heights[0] = INT32_MAX, heights[1] = INT32_MIN;
  for (const struct company *c = all; c < all + companies; c++) {
    for (int n = 0; n < c->many; n += 8) {
      struct flown now;
      fly(f, c, eights + c->first + n / 8, &now);
      for (int i = 0; i < 8 && n + i < c->many; i++) {
        if (now.y[i] < heights[0]) heights[0] = now.y[i];
        if (now.y[i] > heights[1]) heights[1] = now.y[i];
        paint_bird(m, on, now.x[i], now.y[i], now.way[i], now.size[i]);
      }
    }
  }
}

// --- the land -------------------------------------------------------------------------

// How much of the land there is in a row, `up` above where it ends: `high` is
// how high it stands at each pixel, and `tops` how high it does at the most in
// the eight from there on, all in 256ths of a unit.
void sonora_murmuration_land(const int16_t *restrict high, const int16_t *restrict tops, int up, const int16_t *restrict stir, int many, uint8_t *restrict row, uint8_t *restrict flags) {
  // (The water stirs it by 1.2 units at the most.)
  const int least = up - 180 - (stir ? 308 : 0);
  for (int i = 0; i < many; i += 8) {
    if (tops[i] < least) continue;
    const w8i here = stir ? w8(up) + w8_by(w8_on_from(stir + (i >> 3)), 256.0f / STEPS) : w8(up), much = w8_part(w8_load(high + i) - here, -179, 358) & (here >= W8(-6 * 256));
    w8_keep_most(row + i, w8_by(w8_ease(much), 0.92f));
    flags[i >> 3] |= LAND;
  }
}

// --- the reeds ------------------------------------------------------------------------

// A reed: where it stands, in 4096ths of a unit from the first pixel, and how
// far the wind has its tip over, which goes by the square a little; how much
// farther apart the pixels are there for it, so far over, and the same again;
// how tall it is, in 128ths of a unit, and whether it has a head; and how far
// its own place goes to either side of it, in 1024ths.
struct reed { int32_t at, over, more; int16_t lean, leans, tall, head, left, right; };
// A row of them: how far apart its pixels are, as a reed's place is given, and
// how many there are to one of those, by 65536 times 65536; how far up the row
// is, in 128ths; how much of the way over they are there; how wide they are to
// each side, in 1024ths; and how wide their heads are, by how far down from
// four units above the tip, for every eighth of a unit. A stem by itself is
// eight pixels of a table, if it is no wider: by how much it leans, for each
// 1024th, and how far its first pixel is on from the left of it, for each 64th.
struct reeds { const struct reed *all; int32_t many, step, over; const int16_t *heads; const uint8_t *stems; int32_t up; int16_t bent, wide, mark; };
// (Their stems lean, and so are cut a little wider than they are.)
#define REACH(wide) (((wide) + 717) * 21 / 4)

INLINE w8i of_reed(w8i d) { return w8_by(w8_ease(w8_part(w8(0) - d, -717, 1434)), 0.92f); }

// The table of stems so wide: 16 ways they lean, 64 places of each.
void sonora_murmuration_stems(int step, int wide, uint8_t *restrict out) {
  const w8i on = w8_times_by((w8i){0, 1, 2, 3, 4, 5, 6, 7} << 12, (int16_t)(2 * step));
  for (int lean = 0; lean < 16; lean++) for (int n = 0; n < 64; n++, out += 8) {
    const w8i across = w8((((2 * n + 1) * step >> 7) - REACH(wide)) >> 2) + on, v = across - w8_times_by(across, (int16_t)((lean - 8) << 10));
    for (int i = 0; i < 8; i++) out[i] = 0;
    w8_keep_most(out, of_reed(w8_far(v) - w8(wide)));
  }
}

void sonora_murmuration_reeds(const struct reeds *restrict r, int many, uint8_t *restrict row, uint8_t *restrict flags) {
  const w8i on = w8_times_by((w8i){0, 1, 2, 3, 4, 5, 6, 7} << 12, (int16_t)(2 * r->step)), wide = w8(r->wide);
  const int stem = REACH(r->wide), pixels = (int)((int64_t)(2 * stem) * r->over >> 32), up = r->up, bent = r->bent;
  for (const struct reed *b = r->all, *end = b + r->many; b < end; b++) {
    const int down = b->tall - up;
    if (down < -600) continue;
    const int middle = b->at + (((b->more * bent >> 15) + b->over) * bent >> 15), lean = ((b->leans * bent >> 15) + b->lean) * bent >> 15;
    int from, to;
    if (down >= (b->head ? 2136 : 90) && r->stems) {
      // Nothing but its stem.
      const int64_t at = (int64_t)(middle - stem) * r->over;
      from = (int)(at >> 32) + 1, to = from + pixels;
      if (from >= many || to < 0) continue;
      const int k = (lean + 8192 + 512) >> 10;
      const uint8_t *const of = r->stems + 8 * (64 * (k < 0 ? 0 : k > 15 ? 15 : k) + (int)(~(uint32_t)at >> 26));
#ifdef __ARM_NEON
      vst1_u8(row + from, vmax_u8(vld1_u8(row + from), vld1_u8(of)));
#else
      for (int i = 0; i < 8; i++) if (of[i] > row[from + i]) row[from + i] = of[i];
#endif
    } else {
      if (!b->head && down < -89) continue;
      const int head = b->head && down < 2136;
      from = (int)((int64_t)(middle - (head ? 25600 : stem)) * r->over >> 32) + 1, to = (int)((int64_t)(middle + (head ? 19200 : stem)) * r->over >> 32);
      if (from >= many || to < 0 || from > to) continue;
      const w8i tip = w8(-8 * down < -30000 ? -30000 : -8 * down);
      for (int first = from < 0 ? from + (-from & ~7) : from; first <= to && first < many; first += 8) {
        const w8i across = w8((first * r->step - middle) >> 2) + on, v = across - w8_times_by(across, (int16_t)lean);
        w8i d = w8_greatest(w8_far(v) - wide, tip);
        if (head) d = w8_least(d, w8_greatest(w8_far(v + w8(down * 819 >> 10)) - w8(r->heads[(down + 600) >> 4]), w8(8 * ((down < 768 ? 768 - down : down - 768) - 1280))));
        w8i much = of_reed(d);
        if (head) much &= (v >= w8(b->left)) & (v < w8(b->right));
        w8_keep_most(row + first, much);
      }
    }
    for (int k = (from < 0 ? 0 : from) >> 3, last = (to < many ? to : many - 1) >> 3; k <= last; k++) flags[k] |= (uint8_t)r->mark;
  }
}

// --- a row ----------------------------------------------------------------------------

// The sun, in a row that comes into it: where the first pixel is across from
// its middle and how far on each next one is, in 256ths of 512ths of a unit,
// and how far down the row is, in 512ths; its colors, of itself and under the
// clouds, of the higher of which there is so much; and how much smoke is
// before it at every eighth pixel.
struct sun { int32_t x, on, y; int16_t disk[4], low[4], high[4], much; const int16_t *smoke; };

INLINE w8v3 with_sun(const struct sun *restrict sun, const int16_t *restrict place, const int16_t *restrict stir, w4h ink, int i, w8v3 c) {
  const w8i across = w8((sun->x + sun->on * i) >> 8) + w8_times_by((w8i){0, 1, 2, 3, 4, 5, 6, 7} << 12, (int16_t)(sun->on >> 5));
  const w8i y = stir ? w8(sun->y) - w8_by(w8_on_from(stir + (i >> 3)), 512.0f / STEPS) : w8(sun->y);
  // (An eighth of a unit squared is one here, and all of it is out by 22.)
  const w8i in = w8_ease(w8_part(w8_less(W8(3528 + 336), w8_more(w8_times(across, across), w8_times(y, y))), 0, 672));
  const w8i cloud = w8(place[3]) + w8_times_by(eighths, (int16_t)(place[7] - place[3]));
  const struct pairs over = clouds_over(cloud, sun->much);
  const w4h disk = w4_halves(sun->disk);
  w8v3 to = lay(lay((w8v3){w8_all(disk, 0), w8_all(disk, 1), w8_all(disk, 2)}, w4_halves(sun->low), over.a), w4_halves(sun->high), over.b);
  to = lay(to, ink, w8_on_from(sun->smoke + (i >> 3)));
  return w8_mix3(c, to, in);
}

// Standing water, and the wind on it: the noise it goes by, a color all of it
// takes on where the wind is, and one it has near the land; and the sun's
// path, which is so many places from its middle, in 4096ths of its width, by
// how much there is of it that far out, squared, at 64 places to one.
struct water { const int16_t *field; struct even at; int16_t pale[4], deep[4], bright[4], kept; const int16_t *path; struct even x; int32_t from, to; };
// The haze in a row: how much at every eighth pixel, and how much of that.
struct haze { const int16_t *across; int16_t row, pale[4]; };

// The water at every fourth pixel, whole sixteens of them, from what is seen
// in it at every eighth (`line`): its light, how much of what is seen in it is
// in that, and how it is shown, each a row of so many.
void sonora_murmuration_water(const struct day *restrict day, const struct water *restrict w, const struct haze *restrict haze, const int16_t *restrict line, int wide, int16_t *restrict out) {
  const struct day_pieces pieces = day_pieces(day);
  const w4h deep = w4_halves(w->deep);
  const w8i by = w8_even_by(w->x);
  struct along at = w8_along(w->at, 0);
  for (int i = 0; i < wide; i += 16) {
    const w8f here = w8_fours_all((const w4h *)(line + 2 * i)), next = w8_fours_all((const w4h *)(line + 2 * i + 4));
    const struct pairs x = w8_by_turns(here.x, w8_middle(here.x, next.x)), y = w8_by_turns(here.y, w8_middle(here.y, next.y)), z = w8_by_turns(here.z, w8_middle(here.z, next.z));
    struct pairs hazy = {w8(0), w8(0)};
    if (haze->across) { const w8i k = w8_load(haze->across + i / 2); hazy = w8_by_turns(k, w8_middle(k, w8_load(haze->across + i / 2 + 1))); }
    for (int half = 0; half < 2; half++) {
      const int n = i + 8 * half;
      const w8i wind = w8_noise_along(w->field, &at);
      const w8i k = W8(P15(0.2f)) + w8_by(w8_ease(w8_part(wind, ALL(0.55f), ALL(0.3f))), 0.32f);
      w8i kept = w8_times_by(W8(32767) - k, w->kept);
      w8v3 c = lay(half ? (w8v3){x.b, y.b, z.b} : (w8v3){x.a, y.a, z.a}, w4_halves(w->pale), k);
      c = (w8v3){w8_times_by(c.x, w->kept) + w8_all(deep, 0), w8_times_by(c.y, w->kept) + w8_all(deep, 1), w8_times_by(c.z, w->kept) + w8_all(deep, 2)};
      if (n >= w->from && n < w->to) {
        const w8i across = w8_even(w->x, by, n), far = w8_least(w8_times(across, across) >> 3, W8(511));
        const w8i sun = w8_times(w8_from(w->path, far), w8_ease(w8_part(wind, ALL(0.45f), ALL(0.3f))));
        c = lay(c, w4_halves(w->bright), sun), kept -= w8_times(kept, sun);
      }
      w8_keep(out + n, c.x), w8_keep(out + wide + n, c.y), w8_keep(out + 2 * wide + n, c.z), w8_keep(out + 3 * wide + n, kept);
      if (haze->across) c = lay(c, w4_halves(haze->pale), w8_times_by(half ? hazy.b : hazy.a, haze->row));
      c = day_shown(day, &pieces, c);
      w8_keep(out + 4 * wide + n, c.x), w8_keep(out + 5 * wide + n, c.y), w8_keep(out + 6 * wide + n, c.z);
    }
  }
}

// The pixels of the water that nothing is painted over.
void sonora_murmuration_still(const int16_t *restrict water, int wide, const uint8_t *restrict flags, int many, uint8_t *restrict rgba) {
  const int16_t *restrict shown = water + 4 * wide;
  for (int n = 0; n < many; n += 32, shown += 8) {
    w8i r[4], g[4], b[4];
    SPREAD(shown, 4, r), SPREAD(shown + wide, 4, g), SPREAD(shown + 2 * wide, 4, b);
    for (int i = 0; i < 4 && n + 8 * i < many; i++) if (!flags[n / 8 + i]) EIGHT_PIXELS(r[i], g[i], b[i], 7, rgba + 4 * n + 32 * i);
  }
}

// All that is laid over the light of a row, `line` being that at every eighth
// pixel: the sun and the water where there are any, how much there is of all
// else, and what color each is.
struct colors { int16_t ink[4], land[4], wood[4], reeds[2][4]; };
struct painted {
  const int16_t *line, *stir, *water;
  int32_t wide;
  const uint8_t *birds, *much[4];
  const struct sun *sun;
  const struct colors *colors;
};

// The eights of a row that have any of what `which` says.
void sonora_murmuration_paint(const struct day *restrict day, const struct painted *restrict p, const struct haze *restrict haze, const uint8_t *restrict flags, int which, int many, uint8_t *restrict rgba) {
  int16_t red[many], green[many], blue[many];
  const w4h ink = w4_halves(p->colors->ink), pale = w4_halves(haze->pale);
  for (int n = 0; n < many; n += 32) {
    const int some = flags[n / 8] | flags[n / 8 + 1] | flags[n / 8 + 2] | flags[n / 8 + 3];
    if (!(some & which)) continue;
    w8i water[4][4];
    if (p->water) for (int of = 0; of < 4; of++) SPREAD(p->water + of * p->wide + n / 4, 4, water[of]);
    for (int i = n; i < n + 32 && i < many; i += 8) {
      const int flag = flags[i >> 3], at = (i - n) >> 3;
      if (!(flag & which)) continue;
      w8v3 c;
      if (p->water) c = (w8v3){water[0][at], water[1][at], water[2][at]};
      // What is seen in the water, or is behind the reeds.
      if (!p->water || flag & (SUN | BIRDS | LAND)) {
        const int16_t *const place = p->line + i / 2;
        const w4h here = w4_halves(place), on = w4_halves(place + 4) - here;
        const w8v3 sky = {w8_all(here, 0) + w8_times_of(eighths, on, 0), w8_all(here, 1) + w8_times_of(eighths, on, 1), w8_all(here, 2) + w8_times_of(eighths, on, 2)};
        w8v3 all = sky;
        if (flag & SUN) all = with_sun(p->sun, place, p->stir, ink, i, all);
        if (flag & BIRDS) all = lay(all, ink, w8_of_bytes(p->birds + i));
        if (flag & LAND) all = lay(all, w4_halves(p->colors->land), w8_of_bytes(p->much[0] + i));
        if (p->water) c = (w8v3){c.x + w8_times(all.x - sky.x, water[3][at]), c.y + w8_times(all.y - sky.y, water[3][at]), c.z + w8_times(all.z - sky.z, water[3][at])};
        else c = all;
      }
      if (flag & JETTY) c = lay(c, w4_halves(p->colors->wood), w8_of_bytes(p->much[1] + i));
      if (flag & REEDS) c = lay(c, w4_halves(p->colors->reeds[0]), w8_of_bytes(p->much[2] + i));
      if (flag & NEARER) c = lay(c, w4_halves(p->colors->reeds[1]), w8_of_bytes(p->much[3] + i));
      if (haze->across) c = lay(c, pale, w8_times_by(w8_on_from(haze->across + (i >> 3)), haze->row));
      c = day_bounded(day, c);
      w8_keep(red + i, c.x), w8_keep(green + i, c.y), w8_keep(blue + i, c.z);
    }
  }
  day_show(day, (const int16_t *const[3]){red, green, blue}, flags, which, many, rgba);
}
