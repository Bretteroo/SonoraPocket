// SPDX-License-Identifier: AGPL-3.0-only

// Night Blossoms, a row at a time and eight pixels at once: a sky with
// lanterns, a tree that is out of focus, one in front of it with its wood, and
// petals (../src/eights/nightblossoms.rs).
//
// All of it is laid together as it is shown, so that no light has to be bound
// and shown pixel by pixel. What is halfway between two lights isn't shown
// halfway between the two. But with 33 of a byte added to each, how it is
// shown is so nearly a sum of both that a weight for each does for all of
// them, by how much there is of the one in front.
//
// Every flower is the same one, turned, narrowed, and in a light of its own. So
// there is one picture of it, cut into cells, that has how far each is from its
// edge, and the shade between its petals. Its color goes by how far a pixel is
// from its middle: as they are shown, a flower's colors are a sum of that at
// its edge, of how far in the pixel is, of its heart, and of the shade.

#include "spread.h"

// Rows are in 64ths of a byte, and have so many of them more; and light that
// is to be laid over one is in 128ths.
#define MORE 2112

// Each step of a row is by itself, so that it has all the registers.
#define STEP static __attribute__((noinline)) void

typedef int8_t w8s __attribute__((vector_size(8)));
static const w8i ramp = {0, 1, 2, 3, 4, 5, 6, 7};

#ifdef __ARM_NEON
#define B8(v) ((uint8x8_t)(v))
#define U16(v) ((uint16x8_t)(v))
INLINE w8b b8(int x) { return (w8b)vdup_n_u8((uint8_t)x); }
INLINE w8b b8_load(const uint8_t *v) { return (w8b)vld1_u8(v); }
INLINE w8i w8_each(const int16_t *v) { return (w8i)vld1q_dup_s16(v); }
INLINE void b8_keep(uint8_t *v, w8b x) { vst1_u8(v, B8(x)); }
INLINE w8b b8_middle(w8b a, w8b b) { return (w8b)vrhadd_u8(B8(a), B8(b)); }
// Of sixteen bits, those after so many: held between nothing and 255 if they
// have a sign, rounded, or as they are.
#define b8_held(v, bits) ((w8b)vqrshrun_n_s16(Q16(v), bits))
#define b8_near(v, bits) ((w8b)vrshrn_n_u16(U16(v), bits))
#define b8_cut(v, bits) ((w8b)vshrn_n_u16(U16(v), bits))
#define b8_least(v, bits) ((w8b)vqshrn_n_u16(U16(v), bits))
// A sum and so many times one of four numbers. (It may come round meanwhile.)
#define w8_and_times_of(sum, a, v, n) ((w8i)vmlaq_lane_s16(Q16(sum), Q16(a), (int16x4_t)(v), n))
INLINE w8u w8_less_bytes(w8u sum, w8b a, w8b b) { return (w8u)vmlsl_u8(U16(sum), B8(a), B8(b)); }
INLINE w8i w8_signed(w8s a, w8s b, w8s c, w8s d) { return (w8i)vmlal_s8(vmull_s8((int8x8_t)a, (int8x8_t)b), (int8x8_t)c, (int8x8_t)d); }
// A sign for every pixel, and a byte as so many 256ths and as a part of one.
INLINE w8i w8_signs(w8b yes) { return (w8i)vmovl_s8((int8x8_t)yes); }
INLINE w8i w8_high(w8s v) { return (w8i)vshll_n_s8((int8x8_t)v, 8); }
INLINE w8i w8_whole_part(w8b v) { const uint16x8_t up = vshll_n_u8(B8(v), 7); return (w8i)vsraq_n_u16(up, up, 8); }
INLINE w8u w8_least_of(w8u a, w8u b) { return (w8u)vminq_u16(U16(a), U16(b)); }
// Half of how much more a is than b.
INLINE w8i w8_half_less(w8u a, w8u b) { return (w8i)vhsubq_u16(U16(a), U16(b)); }
INLINE w8u w8_put_in(w8u high, w8u low) { return (w8u)vsriq_n_u16(U16(high), U16(low), 9); }
INLINE w8i w8_and_half(w8i a, w8u b) { return (w8i)vsraq_n_u16((uint16x8_t)a, U16(b), 1); }
#else
#define EIGHT_BYTES(of) ({ w8b out_ = {0}; for (int i = 0; i < 8; i++) out_[i] = (uint8_t)(of); out_; })
#define EIGHT_WHOLE(of) ({ w8u out_ = {0}; for (int i = 0; i < 8; i++) out_[i] = (uint16_t)(of); out_; })
INLINE w8b b8(int x) { return EIGHT_BYTES(x); }
INLINE w8b b8_load(const uint8_t *v) { w8b x; memcpy(&x, v, 8); return x; }
INLINE w8i w8_each(const int16_t *v) { return w8(*v); }
INLINE void b8_keep(uint8_t *v, w8b x) { memcpy(v, &x, 8); }
INLINE w8b b8_middle(w8b a, w8b b) { return EIGHT_BYTES((a[i] + b[i] + 1) >> 1); }
INLINE int s_byte(int x) { return x < 0 ? 0 : x > 255 ? 255 : x; }
#define b8_held(v, bits) ({ const w8i v_ = (w8i)(v); EIGHT_BYTES(s_byte((v_[i] + (1 << (bits) >> 1)) >> (bits))); })
#define b8_near(v, bits) ({ const w8u v_ = (w8u)(v); EIGHT_BYTES((v_[i] + (1 << (bits) >> 1)) >> (bits)); })
#define b8_cut(v, bits) ({ const w8u v_ = (w8u)(v); EIGHT_BYTES(v_[i] >> (bits)); })
#define b8_least(v, bits) ({ const w8u v_ = (w8u)(v); EIGHT_BYTES(s_byte(v_[i] >> (bits))); })
#define w8_and_times_of(sum, a, v, n) ((sum) + (a) * w8((v)[n]))
INLINE w8u w8_less_bytes(w8u sum, w8b a, w8b b) { return EIGHT_WHOLE(sum[i] - a[i] * b[i]); }
INLINE w8i w8_signed(w8s a, w8s b, w8s c, w8s d) { return EIGHT((int16_t)(a[i] * b[i] + c[i] * d[i])); }
INLINE w8i w8_signs(w8b yes) { return EIGHT((int16_t)(int8_t)yes[i]); }
INLINE w8i w8_high(w8s v) { return EIGHT((int16_t)(v[i] * 256)); }
INLINE w8i w8_whole_part(w8b v) { return EIGHT((int16_t)((v[i] << 7) + (v[i] >> 1))); }
INLINE w8u w8_least_of(w8u a, w8u b) { return EIGHT_WHOLE(a[i] < b[i] ? a[i] : b[i]); }
INLINE w8i w8_half_less(w8u a, w8u b) { return EIGHT((int16_t)((a[i] - b[i]) >> 1)); }
INLINE w8u w8_put_in(w8u high, w8u low) { return EIGHT_WHOLE((high[i] & 0xff80) | low[i] >> 9); }
INLINE w8i w8_and_half(w8i a, w8u b) { return EIGHT((int16_t)(a[i] + (b[i] >> 1))); }
#endif
INLINE w8u w8_load_whole(const uint16_t *v) { return (w8u)w8_load((const int16_t *)v); }
INLINE void w8_keep_whole(uint16_t *v, w8u x) { w8_keep((int16_t *)v, (w8i)x); }
INLINE w8b b8_pick(w8b yes, w8b a, w8b b) { return (a & yes) | (b & ~yes); }
// What 32 bytes have at eight places.
#ifdef __ARM_NEON
INLINE w8b of_32(const uint8_t *restrict table, w8b at) { const uint8x16_t two[2] = {vld1q_u8(table), vld1q_u8(table + 16)}; return (w8b)w8_eased(two, B8(at)); }
#else
INLINE w8b of_32(const uint8_t *restrict table, w8b at) { return EIGHT_BYTES(table[at[i] & 31]); }
#endif
INLINE w4f fractions(const float *v) { w4f x; memcpy(&x, v, 16); return x; }
INLINE int s_bound(float x) { return x > 32767.0f ? 32767 : (int)x; }

// Which of eight pixels something is in, that has some from the `from`th on in
// the first eight it comes into, and some up to the `last`th in the last.
static const uint8_t masks[24] __attribute__((aligned(8))) = {0, 0, 0, 0, 0, 0, 0, 0, 255, 255, 255, 255, 255, 255, 255, 255};
INLINE w8b b8_from(int from) { return b8_load(masks + 8 - from); }
INLINE w8b b8_up_to(int last) { return b8_load(masks + 15 - last); }

// What a byte is by a table of 16 straight pieces: where each begins, and how
// much less it is at its end. And in eighths, by one of 32 that says how much
// more it is there, or less.
#ifdef __ARM_NEON
typedef struct { uint8x16_t at, on; } pieces;
INLINE pieces pieces_of(const uint8_t *v) { return (pieces){vld1q_u8(v), vld1q_u8(v + 16)}; }
// (GCC would have a table go through memory for `vtbl2_u8`.)
INLINE uint8x8_t of_16(uint8x16_t table, uint8x8_t at) {
  uint8x8_t v;
  __asm__("vtbl.8 %P0, {%e1, %f1}, %P2" : "=w"(v) : "w"(table), "w"(at));
  return v;
}
INLINE w8b by_pieces(pieces of, w8b v) {
  const uint8x8_t at = vshr_n_u8(B8(v), 4), on = vand_u8(B8(v), vdup_n_u8(15));
  return (w8b)vrshrn_n_u16(vmlsl_u8(vshll_n_u8(of_16(of.at, at), 4), of_16(of.on, at), on), 4);
}
typedef struct easing bends;
INLINE bends bends_of(const uint8_t *v) { return (bends){{vld1q_u8(v), vld1q_u8(v + 16)}, {vld1q_u8(v + 32), vld1q_u8(v + 48)}}; }
INLINE w8i by_bends(bends of, w8b v) {
  const uint8x8_t at = vshr_n_u8(B8(v), 3), on = vand_u8(B8(v), vdup_n_u8(7));
  return (w8i)vmlal_s8((int16x8_t)vshll_n_u8(w8_eased(of.at, at), 3), (int8x8_t)w8_easing_on(of.on, at), (int8x8_t)on);
}
#else
typedef const uint8_t *pieces, *bends;
INLINE pieces pieces_of(const uint8_t *v) { return v; }
INLINE bends bends_of(const uint8_t *v) { return v; }
INLINE w8b by_pieces(pieces of, w8b v) { return EIGHT_BYTES((16 * of[v[i] >> 4] - of[16 + (v[i] >> 4)] * (v[i] & 15) + 8) >> 4); }
INLINE w8i by_bends(bends of, w8b v) { return EIGHT((int16_t)(8 * of[v[i] >> 3] + (int8_t)of[32 + (v[i] >> 3)] * (v[i] & 7))); }
#endif

// The pixels of a row that something comes into, and which one it is.
struct piece { uint16_t which, from, to, none; };
// What goes evenly over the screen, in 65536ths: how much more it is at the
// next pixel and at the next row, and rounded, at each of eight pixels.
struct lies { int32_t pixel, row; int16_t by[8]; };
INLINE w8i lies_at(int32_t at, const struct lies *restrict l, int pixel, int row) { return w8((int32_t)((uint32_t)at + (uint32_t)l->pixel * (uint32_t)pixel + (uint32_t)l->row * (uint32_t)row) >> 16) + w8_load(l->by); }
INLINE w8i lies_eight(const struct lies *restrict l) { return w8((8 * (int64_t)l->pixel + 32768) >> 16); }

// --- flowers and petals, cut into cells ----------------------------------------------

// A cell of a picture: how deep within the edge its middle is, from where
// nothing is seen to where all is, which is 108; how much deeper it is a cell
// on, across and aside; and how much there is of the shade between two petals,
// in 64ths. A row has 128 of them. The picture has only one half, as the other
// is the same.
struct cell { int8_t deep, across, aside, shade; };

// Of eight pixels: twice how deep within the edge they are, and the shade.
struct within { w8b deep, shade; };
// Given how far each is across the picture, in 512ths of a cell, and aside from
// its middle, in 128ths. (One that isn't of it may be anywhere.)
INLINE struct within within_edge(const struct cell *restrict cells, int rows, w8u across, w8i aside_) {
  const w8u aside = (w8u)w8_far(aside_);
  const w8s x = (w8s)(b8_cut(across, 1) ^ b8(128)), y = (w8s)((w8_low(aside) << 1) ^ b8(128));
  uint32_t two[4];
  w8_apart((w8i)(w8_least_of(w8_put_in(aside, across), (w8u)w8(128 * rows - 1)) << 2), two);
  w8b of[4];
#ifdef __ARM_NEON
#define CELL(at) (const uint32_t *)((const uint8_t *)cells + (at))
#define FOUR(n) ({ \
    uint32x4_t v_ = vld1q_dup_u32(CELL(two[n] & 0xffff)); \
    v_ = vld1q_lane_u32(CELL(two[n] >> 16), v_, 1), v_ = vld1q_lane_u32(CELL(two[n + 1] & 0xffff), v_, 2); \
    vreinterpretq_u8_u32(vld1q_lane_u32(CELL(two[n + 1] >> 16), v_, 3)); })
  const uint8x16x2_t half = vuzpq_u8(FOUR(0), FOUR(2)), all = vuzpq_u8(half.val[0], half.val[1]);
#undef FOUR
#undef CELL
  of[0] = (w8b)vget_low_u8(all.val[0]), of[1] = (w8b)vget_high_u8(all.val[0]), of[2] = (w8b)vget_low_u8(all.val[1]), of[3] = (w8b)vget_high_u8(all.val[1]);
#else
  for (int i = 0; i < 8; i++) {
    const struct cell one = cells[(two[i / 2] >> 16 * (i & 1) & 0xffff) / 4];
    of[0][i] = (uint8_t)one.deep, of[1][i] = (uint8_t)one.across, of[2][i] = (uint8_t)one.aside, of[3][i] = (uint8_t)one.shade;
  }
#endif
  return (struct within){b8_held(w8_more(w8_signed((w8s)of[1], x, (w8s)of[2], y), w8_high((w8s)of[0])), 7), of[3]};
}
// How deep it has to be for anything to be seen, and for more than half.
#define SEEN 18
#define HALF 108

// How much is left of what is behind something, given how much of its own
// light it lacks.
INLINE w8b left_by(w8b lacks) { return b8_near(w8_bytes(lacks, b8_middle(lacks, b8(255))), 8); }

// --- what a tree's flowers leave ------------------------------------------------------

// The light of the ones in front at every pixel, as much as there is, all reds
// first; how far forward the one in front is; how much is left of what is
// behind them; and for each eight pixels, whether there are any (1), and
// whether nothing is left there (2).
struct laid { uint16_t *light, *top; uint8_t *left, *some; int many; };

INLINE void lay(const struct laid *restrict l, int k, w8b here, w8b most, w8u top, const w8u light[3], w8b left) {
  uint16_t *restrict to = l->light + 8 * k, *restrict tops = l->top + 8 * k;
  const int many = l->many;
  w8i yes = w8_signs(here);
  if (!l->some[k]) {
    l->some[k] = 1;
    for (int c = 0; c < 3; c++) w8_keep_whole(to + c * many, light[c] & (w8u)yes);
    b8_keep(l->left + 8 * k, left | ~here);
    w8_keep_whole(tops, top & (w8u)(yes & w8_signs(most)));
    return;
  }
  const w8u was = w8_load_whole(tops);
  yes &= (w8i)(top > was);
  for (int c = 0; c < 3; c++) w8_keep_whole(to + c * many, (w8u)w8_pick(yes, (w8i)light[c], (w8i)w8_load_whole(to + c * many)));
  b8_keep(l->left + 8 * k, b8_pick(w8_low((w8u)yes), left, b8_load(l->left + 8 * k)));
  w8_keep_whole(tops, (w8u)w8_pick(yes & w8_signs(most), (w8i)top, (w8i)was));
}

// Say where nothing is left.
STEP covered(const struct laid *restrict l) {
  for (int k = 0; 8 * k < l->many; k++) {
    if (!l->some[k]) continue;
#ifdef __ARM_NEON
    if (!vget_lane_u64(vreinterpret_u64_u8(vld1_u8(l->left + 8 * k)), 0)) l->some[k] = 2;
#else
    uint64_t left;
    memcpy(&left, l->left + 8 * k, 8);
    if (!left) l->some[k] = 2;
#endif
  }
}

// Lay them over eight pixels: all reds, greens, and blues.
INLINE void over(const struct laid *restrict l, int k, w8i of[3]) {
  const uint16_t *restrict light = l->light + 8 * k;
  if (l->some[k] == 2) {
    for (int c = 0; c < 3; c++) of[c] = (w8i)(w8_load_whole(light + c * l->many) >> 1);
    return;
  }
  const w8i left = w8_whole_part(b8_load(l->left + 8 * k));
  for (int c = 0; c < 3; c++) of[c] = w8_and_half(w8_times(of[c], left), w8_load_whole(light + c * l->many));
}

// --- the near tree ----------------------------------------------------------------------

// A flower's light, in 128ths of a byte: at its edge; how much more it is for
// each 127th of the way in, and of its heart, and in each 64th of the shade; and
// at the end of a thread.
struct tone { uint16_t edge[4], gold[4]; int16_t inward[4], heart[4], shade[4]; };
// A flower: how it lies, how far forward it is, and its threads, from the
// uppermost down, in pixels and rows from its middle: how far one reaches, how
// far a place is from one, given how far across and down, and which of them to
// begin with for each 32nd of the way down. The two that are where the threads
// begin and end are each only half there, on their own `side`. Its heart is in
// no row further than that from its middle.
struct thread { float x, y, side; };
struct bloom {
  struct lies across, aside;
  float reach[2], square[3], turned[2], tall, often, heart;
  struct thread threads[16];
  uint8_t first[32];
  uint16_t top;
};
// Where it stands now: where the first pixel of the first row is in it, and its
// middle; its light; and how much lighter it is with each pixel to the right,
// in 65536ths, and where it is as light as it says.
struct stand { int32_t at[2]; float x, y; struct tone tone; int16_t lighter, middle; };

// Light with so much more of it across. (It is shown with 19 of a byte added,
// and not 33, when it is a power of what it is.)
INLINE w8u lighter_by(w8u light, w8i by) { return light + (w8u)w8_times(w8_half_less(light, (w8u)w8(19 * 128)), by); }

STEP threads(const struct bloom *restrict b, const struct stand *restrict s, float down, const uint8_t *restrict soft, const struct laid *restrict l) {
  const int many = l->many;
  for (int i = b->first[(int)((down + b->tall) * b->often)]; i < 16 && b->threads[i].y < down + b->reach[1]; i++) {
    const struct thread *restrict t = b->threads + i;
    const float dy = down - t->y, x = s->x + t->x, end = x + b->reach[0];
    if (dy >= b->reach[1]) continue;
    const int from = (int)(x - b->reach[0] + 1.0f);
    for (int p = from > 0 ? from : 0; p < many && (float)p < end; p++) {
      const float dx = (float)p - x, off = dx * (dx * b->square[0] + dy * b->square[1]) + dy * dy * b->square[2];
      if (off >= 1.0f || l->top[p] != b->top) continue;
      if (t->side != 0.0f && (((float)p - s->x) * b->turned[0] + down * b->turned[1]) * t->side < 0.0f) continue;
      const int much = soft[(int)(off * 64.0f)];
      for (int c = 0; c < 3; c++) {
        uint16_t *restrict to = l->light + c * many + p;
        *to = (uint16_t)(*to + (((int)s->tone.gold[c] - (int)*to) * much >> 8));
      }
    }
  }
}

// What is looked up of flowers: how much of its own light one lacks by how deep
// within its edge a pixel is; how far in it is, and how much there is of its
// heart, by how far from the middle; and of a thread's end, in 256ths, by 64ths.
struct looks_of { const uint8_t *edge, *inward, *heart, *thread; };

STEP blossoms(const struct cell *restrict cells, const struct bloom *restrict blooms, const struct stand *restrict stands, const struct looks_of *restrict looks, const struct piece *restrict piece, const struct piece *restrict end, int row, const struct laid *restrict l) {
  const pieces edge = pieces_of(looks->edge), inward = pieces_of(looks->inward);
  for (; piece < end; piece++) {
    if (piece->from >= piece->to) continue;
    const struct bloom *restrict b = blooms + piece->which;
    const struct stand *restrict s = stands + piece->which;
    const int first = piece->from >> 3, last = (piece->to - 1) >> 3, lighter = s->lighter;
    const float down = (float)row - s->y, far = __builtin_fabsf(down);
    const int by_the_heart = far < b->heart;
    const w8i across_on = lies_eight(&b->across), aside_on = lies_eight(&b->aside);
    const w4h own = w4_halves((const int16_t *)s->tone.edge), by_inward = w4_halves(s->tone.inward), by_heart = w4_halves(s->tone.heart), by_shade = w4_halves(s->tone.shade);
    const w8u top = (w8u)w8(b->top);
    w8i across = lies_at(s->at[0], &b->across, 8 * first, row), aside = lies_at(s->at[1], &b->aside, 8 * first, row);
    w8b here = b8_from(piece->from & 7);
    for (int k = first;; k++, across += across_on, aside += aside_on) {
      if (k == last) here &= b8_up_to((piece->to - 1) & 7);
      const struct within in = within_edge(cells, 48, (w8u)across, aside);
      // How far from the middle, both times itself: 16404 is at 1.
      const w8i x = across - W8(24576), y = aside << 2, from = w8_more(w8_times(x, x), w8_times(y, y));
      const w8i inside = (w8i)w8_wide(by_pieces(inward, b8_least(from, 6))), shade = (w8i)w8_wide(in.shade);
      w8i light[3] = {w8_all_of(own, 0), w8_all_of(own, 1), w8_all_of(own, 2)};
      light[0] = w8_and_times_of(light[0], inside, by_inward, 0), light[1] = w8_and_times_of(light[1], inside, by_inward, 1), light[2] = w8_and_times_of(light[2], inside, by_inward, 2);
      light[0] = w8_and_times_of(light[0], shade, by_shade, 0), light[1] = w8_and_times_of(light[1], shade, by_shade, 1), light[2] = w8_and_times_of(light[2], shade, by_shade, 2);
      if (by_the_heart) {
        const w8i heart = (w8i)w8_wide(by_pieces(pieces_of(looks->heart), b8_least(from, 2)));
        light[0] = w8_and_times_of(light[0], heart, by_heart, 0), light[1] = w8_and_times_of(light[1], heart, by_heart, 1), light[2] = w8_and_times_of(light[2], heart, by_heart, 2);
      }
      if (RARE(lighter)) {
        const w8i by = (ramp + w8(8 * k - s->middle)) * w8(lighter);
        for (int c = 0; c < 3; c++) light[c] = (w8i)lighter_by((w8u)light[c], by);
      }
      const w8b lacks = by_pieces(edge, in.deep);
      w8u shown[3];
      for (int c = 0; c < 3; c++) shown[c] = w8_less_bytes((w8u)light[c], b8_near(light[c], 8), lacks);
      lay(l, k, here & (w8b)(in.deep > b8(SEEN)), (w8b)(in.deep > b8(HALF)), top, shown, left_by(lacks));
      if (k == last) break;
      here = b8(255);
    }
    if (far < b->tall) threads(b, s, down, looks->thread, l);
  }
}

// --- the far tree -------------------------------------------------------------------------

// A flower that is out of focus: how it lies, its middle at nothing and its
// edge at 8192, and how far forward it is; and where it stands now, and its
// light, in 128ths of a byte.
struct blur { struct lies x, y; uint16_t top; };
struct far { int32_t at[2]; int16_t light[4], lighter, middle; };

// How far from the middle something is still seen, and more than half of it,
// in 256ths of the way to the edge, both times themselves.
#define BLUR_SEEN 229
#define BLUR_HALF 117

STEP blurs(const struct blur *restrict blurs, const struct far *restrict fars, const uint8_t *restrict soft_, const struct piece *restrict piece, const struct piece *restrict end, int row, const uint8_t *restrict hidden, const struct laid *restrict l) {
  const pieces soft = pieces_of(soft_);
  for (; piece < end; piece++) {
    if (piece->from >= piece->to) continue;
    const struct blur *restrict b = blurs + piece->which;
    const struct far *restrict f = fars + piece->which;
    const int first = piece->from >> 3, last = (piece->to - 1) >> 3;
    const w8i x_on = lies_eight(&b->x), y_on = lies_eight(&b->y);
    const w4h own = w4_halves(f->light);
    const w8u top = (w8u)w8(b->top);
    w8i x = lies_at(f->at[0], &b->x, 8 * first, row), y = lies_at(f->at[1], &b->y, 8 * first, row);
    w8b here = b8_from(piece->from & 7);
    for (int k = first; k <= last; k++, x += x_on, y += y_on, here = b8(255)) {
      if (hidden[k] == 2) continue;
      if (k == last) here &= b8_up_to((piece->to - 1) & 7);
      const w8b far = b8_held(w8_more(w8_times(x, x), w8_times(y, y)), 3), much = by_pieces(soft, far);
      const w8i part = w8_whole_part(much);
      w8u light[3] = {(w8u)w8_times_of(part, own, 0), (w8u)w8_times_of(part, own, 1), (w8u)w8_times_of(part, own, 2)};
      if (RARE(f->lighter)) {
        const w8i by = (ramp + w8(8 * k - f->middle)) * w8(f->lighter);
        for (int c = 0; c < 3; c++) light[c] = lighter_by(light[c], by);
      }
      const w8b left = ~much + b8_near(w8_bytes(b8_near(w8_bytes(much, much), 8), b8(29)), 8);
      lay(l, k, here & (w8b)(far < b8(BLUR_SEEN)), (w8b)(far < b8(BLUR_HALF)), top, light, left);
    }
  }
}

// --- the sky, and the wood -------------------------------------------------------------------

// The sky of a row, `part` of the way from one row of places to the next, of
// which there is one at every eighth pixel: what it is at the first of every
// eight, and how much more at each after that.
STEP sky(const int16_t *restrict above, const int16_t *restrict below, int part, int wide, int eights, int16_t *restrict from, int16_t *restrict on) {
  for (int c = 0; c < 3; c++) {
    int16_t here[eights + 16];
    for (int i = 0; i <= eights; i += 8) w8_keep(here + i, w8_mix(w8_load(above + c * wide + i), w8_load(below + c * wide + i), w8(part)));
    W8_WRITTEN(here);
    for (int i = 0; i < eights; i += 8) {
      const w8i a = w8_load(here + i), b = w8_load(here + i + 1), by = (b - a + 4) >> 3;
      w8_keep(on + c * wide + i, by), w8_keep(from + c * wide + i, w8_middle(a, b) - 4 * by);
    }
  }
}

// A lantern: its middle, and how far it reaches across and down, in pixels and
// rows; and for each 256th of the way from its middle to its edge, both times
// themselves, how much less there is of the sky, and its own light (`laid`, one
// after another).
struct lantern { float x, y, wide, high; int16_t lighter, middle; };

// Which eights of a row one comes into, if any: up to the second.
INLINE void lantern_in(const struct lantern *restrict l, int row, int eights, int *from, int *to) {
  const float down = ((float)row - l->y) / l->high, rest = 1.0f - down * down;
  *from = *to = 0;
  if (rest <= 0.0f) return;
  const float half = l->wide * __builtin_sqrtf(rest), last = l->x + half;
  if (last < 0.0f) return;
  *from = l->x - half > 0.0f ? (int)(l->x - half) >> 3 : 0, *to = last < (float)(8 * eights) ? ((int)last >> 3) + 1 : eights;
}

STEP lanterns(const struct lantern *restrict l, const int16_t *restrict laid, int from, int to, int row, const uint8_t *restrict hidden, int many, int16_t *restrict pixels) {
  const float down = ((float)row - l->y) / l->high, by = 4096.0f / l->wide;
  const w8i on = w8_fixed(((w4f){0, 1, 2, 3} * (0.5f * by)), ((w4f){4, 5, 6, 7} * (0.5f * by)), 1), further = w8((int)(512.0f * down * down));
  for (int k = from; k < to; k++) {
    if (hidden[k] == 2) continue;
    const w8i x = on + w8((int)(((float)(8 * k) - l->x) * by));
    const struct fours of = w8_four_from(laid, w8_least((w8_times(x, x) + further) >> 1, w8(255)));
    w8i own[3] = {of.b, of.c, of.d};
    if (RARE(l->lighter)) {
      const w8i by = (ramp + w8(8 * k - l->middle)) * w8(l->lighter) >> 1;
      for (int c = 0; c < 3; c++) own[c] += w8_times(own[c] - w8_times(w8(19 * 64), of.a), by);
    }
    for (int c = 0; c < 3; c++) {
      int16_t *restrict at = pixels + c * many + 8 * k;
      const w8i was = w8_load(at);
      w8_keep(at, was - w8_times(was, of.a) + own[c]);
    }
  }
}

// A bough at every eighth pixel: which row it is in, how far off it the next
// row is, in 1024ths of a unit, and half of how thick it is there, in the same.
struct limb { float y, off, wide; };
// The wood: its boughs, with so many places for each; where the first pixel is
// in the noise that gives it its grain; how much of its light there is at each
// eighth pixel; and for each 32nd of the way from its middle to its lower edge
// its three colors, in half bytes, and then how much more they are where the
// grain is lightest.
struct wood { const struct limb *limbs; const uint32_t *corners; const int16_t *hush; const uint8_t *bark; struct even grain; int32_t places; };

STEP wood(const struct wood *restrict w, const struct piece *restrict piece, const struct piece *restrict end, int row, const uint8_t *restrict hidden, int many, int16_t *restrict to) {
  static const w8i eighths = {0, 4096, 8192, 12288, 16384, 20480, 24576, 28672};
  const struct easing ease = w8_easing();
  const w8i grain_by = w8_even_by(w->grain);
  for (; piece < end; piece++) {
    const int k = piece->from;
    if (hidden[k] == 2) continue;
    const struct limb *restrict a = w->limbs + piece->which * w->places + k, *restrict b = a + 1;
    const float here = ((float)row - a->y) * a->off, next = ((float)row - b->y) * b->off, thick = 0.5f * (a->wide + b->wide);
    const w8i off = w8((int)here) + w8_times_by(eighths, (int16_t)(next - here)), wide = w8((int)a->wide) + w8_times_by(eighths, (int16_t)(b->wide - a->wide));
    // (Its edge is soft over 1.6 units.)
    const w8i much = w8_ease(w8_part(wide - w8_far(off), -819, 1638));
    const w8i grain = w8_noise(w->corners, ease, (w8u)w8_even(w->grain, grain_by, 8 * k), (w8u)w8_by(off, 0.175f));
    const w8i along = w8_up(w8_times_by(off, (int16_t)s_bound(33554432.0f / thick)), 5);
    const w8b at = b8_cut(w8_greatest(along, w8(0)), 8) >> 2;
    for (int c = 0; c < 3; c++) {
      int16_t *restrict pixels = to + c * many + 8 * k;
      const w8i was = w8_load(pixels), light = (w8i)(w8_wide(of_32(w->bark + 32 * c, at)) << 5) + w8_times((w8i)(w8_wide(of_32(w->bark + 32 * (c + 3), at)) << 5), grain);
      w8_keep(pixels, was + w8_times(w8_times_by(light, w->hush[k]) + w8(19 * 64) - was, much));
    }
  }
}

// --- petals -------------------------------------------------------------------------------------

// A petal: how it lies, its picture, and its light in the first row, in 64ths
// of a byte, and how much more it is in the next, both in 512ths of that. And
// what a byte is of its own, with 14 more: 64 of one, in 32768ths.
struct petal { struct lies across, aside; int32_t at[2], light[3], more[3], cells; int16_t of_own[3], lighter, middle; };

// A petal may be over a flower as light as it is, so here what is between two
// lights is that between how they are shown, and a bow: as much as one is
// further from the other, both times itself, by how much there is of the petal
// (`bow` has that in 1024ths, as `edge` has what is not of it).
STEP petals(const struct cell *restrict cells, const struct petal *restrict petals, const uint8_t *restrict edge_, const uint8_t *restrict bow_, const struct piece *restrict piece, const struct piece *restrict end, int row, int many, int16_t *restrict to) {
  const pieces edge = pieces_of(edge_);
  const bends bow = bends_of(bow_);
  for (; piece < end; piece++) {
    if (piece->from >= piece->to) continue;
    const struct petal *restrict p = petals + piece->which;
    const int first = piece->from >> 3, last = (piece->to - 1) >> 3;
    const w8i across_on = lies_eight(&p->across), aside_on = lies_eight(&p->aside);
    w8i across = lies_at(p->at[0], &p->across, 8 * first, row), aside = lies_at(p->at[1], &p->aside, 8 * first, row);
    w8b here = b8_from(piece->from & 7);
    for (int k = first; k <= last; k++, across += across_on, aside += aside_on, here = b8(255)) {
      if (k == last) here &= b8_up_to((piece->to - 1) & 7);
      const w8b deep = within_edge(cells + p->cells, 16, (w8u)across, aside).deep & here;
      const w8i much = w8_whole_part(~by_pieces(edge, deep)), bent = by_bends(bow, deep) << 2;
      for (int c = 0; c < 3; c++) {
        int16_t *restrict at = to + c * many + 8 * k;
        w8i own = w8((p->light[c] + p->more[c] * row) >> 9);
        if (RARE(p->lighter)) own += w8_times(own - w8(19 * 64), (ramp + w8(8 * k - p->middle)) * w8(p->lighter) >> 1);
        const w8i was = w8_load(at), further = own - was;
        w8_keep(at, was + w8_times(further, w8_more(much, w8_times(w8_up(w8_times_by(further, p->of_own[c]), 3), bent))));
      }
    }
  }
}

// --- a row ----------------------------------------------------------------------------------------

struct night {
  const struct cell *cells;
  const struct bloom *blooms;
  const struct stand *stands;
  const struct blur *blurs;
  const struct far *hazy;
  const struct petal *petals;
  const struct lantern *lanterns;
  const int16_t *laid;
  struct wood wood;
  struct looks_of looks;
  // How much there is of a flower out of focus, by how far from its middle; and
  // of a petal.
  const uint8_t *blur, *petal, *bow;
};
// The two rows of places that a row of the sky is between, and `part` of the
// way; and the pieces of each kind that are in it, from the first to the last.
struct here { const int16_t *sky[2]; int32_t part, wide, row, many; const struct piece *blooms[2], *blurs[2], *wood[2], *petals[2]; };

void sonora_nightblossoms_row(const struct night *restrict n, const struct here *restrict h, uint8_t *restrict rgba) {
  const int many = h->many, row = h->row, wide = h->wide, eights = many / 8;
  uint16_t light[2][3 * many] __attribute__((aligned(16))), top[2][many] __attribute__((aligned(16)));
  uint8_t left[2][many] __attribute__((aligned(16))), some[2][eights], more[eights];
  memset(some, 0, sizeof some), memset(more, 0, sizeof more);
  const struct laid near = {light[0], top[0], left[0], some[0], many}, far = {light[1], top[1], left[1], some[1], many};
  blossoms(n->cells, n->blooms, n->stands, &n->looks, h->blooms[0], h->blooms[1], row, &near);
  covered(&near);
  blurs(n->blurs, n->hazy, n->blur, h->blurs[0], h->blurs[1], row, near.some, &far);
  int16_t from[3 * wide], on[3 * wide];
  sky(h->sky[0], h->sky[1], h->part, wide, eights, from, on);
  W8_WRITTEN(from);
  W8_WRITTEN(on);

  // Where there is more than a sky and flowers.
  int hung[7][2];
  for (int i = 0; i < 7; i++) {
    lantern_in(n->lanterns + i, row, eights, &hung[i][0], &hung[i][1]);
    for (int k = hung[i][0]; k < hung[i][1]; k++) more[k] = 1;
  }
  for (const struct piece *p = h->wood[0]; p < h->wood[1]; p++) if (near.some[p->from] != 2) more[p->from] = 1;
  for (const struct piece *p = h->petals[0]; p < h->petals[1]; p++) if (p->from < p->to) for (int k = p->from >> 3; k <= (p->to - 1) >> 3; k++) more[k] = 1;

  // The rest is done at once, eight after eight, without going to memory.
  int16_t pixels[3 * many] __attribute__((aligned(16)));
  uint16_t later[eights];
  const w8i none = w8(MORE);
  int most = 0;
  for (int k = 0; k < eights; k++) {
    if (more[k]) later[most++] = (uint16_t)k;
    if (near.some[k] == 2 && more[k]) continue;
    w8i of[3];
    if (near.some[k] != 2) {
      for (int c = 0; c < 3; c++) of[c] = w8_each(from + c * wide + k) + ramp * w8_each(on + c * wide + k);
      if (more[k]) {
        for (int c = 0; c < 3; c++) w8_keep(pixels + c * many + 8 * k, of[c]);
        continue;
      }
      if (far.some[k]) over(&far, k, of);
    }
    if (near.some[k]) over(&near, k, of);
    EIGHT_PIXELS(of[0] - none, of[1] - none, of[2] - none, 6, rgba + 32 * k);
  }
  if (!most) return;

  for (int i = 0; i < 7; i++) if (hung[i][0] < hung[i][1]) lanterns(n->lanterns + i, n->laid + 1024 * i, hung[i][0], hung[i][1], row, near.some, many, pixels);
  for (int tree = 0; tree < 2; tree++) {
    const struct laid *restrict l = tree ? &near : &far;
    if (tree) wood(&n->wood, h->wood[0], h->wood[1], row, near.some, many, pixels);
    for (int i = 0; i < most; i++) {
      const int k = later[i];
      if (!l->some[k] || (!tree && near.some[k] == 2)) continue;
      w8i of[3];
      if (l->some[k] != 2) for (int c = 0; c < 3; c++) of[c] = w8_load(pixels + c * many + 8 * k);
      over(l, k, of);
      for (int c = 0; c < 3; c++) w8_keep(pixels + c * many + 8 * k, of[c]);
    }
  }
  petals(n->cells, n->petals, n->petal, n->bow, h->petals[0], h->petals[1], row, many, pixels);
  for (int i = 0; i < most; i++) {
    const int k = later[i];
    EIGHT_PIXELS(w8_load(pixels + 8 * k) - none, w8_load(pixels + many + 8 * k) - none, w8_load(pixels + 2 * many + 8 * k) - none, 6, rgba + 32 * k);
  }
}

// --- once a frame ---------------------------------------------------------------------------------------

// The sky at a row of places: its color there by itself; the light of a place
// low in it, whose color `glow` is, by how far across it is, in 460ths of a
// unit; and that of the lanterns, `glow` too, about each, whose middle is so
// far across and down: it is even within `inner` of it, and ends at 140. And
// how much of all of it there is at each place, and the bound.
struct heaven {
  const struct looks *looks;
  const float *hush;
  float part, knee, most, x, on, glow[3];
};
struct heaven_row { float color[3], low; int32_t lanterns; float at[7][2], inner[7]; };

void sonora_nightblossoms_sky(const struct heaven *restrict h, const struct heaven_row *restrict r, int wide, int16_t *restrict out) {
  for (int i = 0; i < wide; i += 8) {
    w4f light[3][2];
    for (int half = 0; half < 2; half++) {
      const int from = i + 4 * half;
      const w4f x = h->x + h->on * ((w4f){0, 1, 2, 3} + (float)from), aside = (x - 300.0f) * (1.0f / 460.0f), hush = fractions(h->hush + from);
      const w4f low = 0.05f * w4_exp(-w4_sqrt(aside * aside + r->low));
      w4f lit = w4(0.0f);
      for (int n = 0; n < r->lanterns; n++) {
        const w4f dx = x - r->at[n][0], far = dx * dx + r->at[n][1], inner = w4(r->inner[n]);
        const w4f shone = w4_exp(-w4_sqrt(w4_max(far, inner)) * (1.0f / 24.0f)) * (1.0f + w4_max(inner - far, w4(0.0f)) * (1.0f / 48.0f) * w4_inversesqrt(inner));
        lit += w4_pick(far < 140.0f * 140.0f, shone, w4(0.0f));
      }
      const w4f c[3] = {(r->color[0] + h->glow[0] * low) * hush, (r->color[1] + h->glow[1] * low) * hush, (r->color[2] + h->glow[2] * low) * hush};
      const w4f l = c[0] * 0.2126f + c[1] * 0.7152f + c[2] * 0.0722f, room = w4(h->most - h->knee);
      const w4f held = w4_pick(l > h->knee, (h->knee + room * (1.0f - w4_exp((h->knee - l) / room))) / w4_max(l, w4(1e-6f)), w4(1.0f));
      for (int k = 0; k < 3; k++) light[k][half] = (c[k] * held + h->glow[k] * 0.055f * lit * hush) * h->part;
    }
    for (int k = 0; k < 3; k++) w8_keep(out + k * wide + i, (one_shown(h->looks->shown, w8_fixed(light[k][0], light[k][1], 15)) >> 1) + w8(MORE));
  }
}

// An oval of so many pixels and rows: its middle, half its width, how much
// further to the right its middle is a row on, and half its height.
struct oval { float x, y, wide, lean, high; };
INLINE int oval_from(const struct oval *restrict o) { const float from = o->y - o->high; return from > 0.0f ? (int)from + 1 : 0; }
INLINE int oval_to(const struct oval *restrict o, int rows) { const float to = o->y + o->high; return to < 0.0f ? 0 : to < (float)rows ? (int)to + 1 : rows; }

// How many ovals there may be in each row, after the first of `counts`.
void sonora_nightblossoms_count(const struct oval *restrict ovals, int many, int rows, uint32_t *restrict counts) {
  for (int n = 0; n < many; n++) for (int row = oval_from(ovals + n), to = oval_to(ovals + n, rows); row < to; row++) counts[row + 1]++;
}
// The pixels of each row that each comes into, given where the next piece of
// each row is to go: they are in the order of the ovals.
void sonora_nightblossoms_pieces(const struct oval *restrict ovals, int many, int rows, int across, uint32_t *restrict next, struct piece *restrict out) {
  for (int n = 0; n < many; n++) {
    const struct oval *restrict o = ovals + n;
    const float flat = 1.0f / (o->high * o->high);
    for (int row = oval_from(o), to = oval_to(o, rows); row < to; row += 4) {
      const w4f down = (w4f){0, 1, 2, 3} + ((float)row - o->y), half = w4_sqrt(w4_max(1.0f - down * down * flat, w4(0.0f))) * o->wide, middle = o->x + down * o->lean;
      const w4f most = w4((float)across);
      const w4i from = w4_whole(w4_min(w4_max(middle - half + 1.0f, w4(0.0f)), most)), end = w4_whole(w4_min(w4_max(middle + half + 1.0f, w4(0.0f)), most));
      int a[4], b[4];
      w4_apart(from, a, a + 1, a + 2, a + 3), w4_apart(end, b, b + 1, b + 2, b + 3);
      for (int i = 0; i < 4 && row + i < to; i++) out[next[row + i]++] = (struct piece){(uint16_t)n, (uint16_t)a[i], (uint16_t)b[i], 0};
    }
  }
}
