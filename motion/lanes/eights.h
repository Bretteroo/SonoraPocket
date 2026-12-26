// SPDX-License-Identifier: AGPL-3.0-only

// Eight points at once, in whole numbers of sixteen bits.
//
// The vector unit of a small ARM is no quicker with four fractions than its
// core is with one after another: each of the four costs a turn. With whole
// numbers it does four in a turn, or eight of a byte. So what a picture has
// to work out at every point goes quickest in these, and sixteen bits are
// enough for what comes out as a byte.
//
// w8_ begins what takes eight points. A part of one is written as so many
// 32768ths (P15), and light as so many 16384ths (P14), so that there is room
// above full light and below none.

#ifndef SONORA_EIGHTS_H
#define SONORA_EIGHTS_H

#include "lanes.h"

typedef int16_t w8i __attribute__((vector_size(16)));
typedef uint16_t w8u __attribute__((vector_size(16)));
typedef uint8_t w8b __attribute__((vector_size(8)));
typedef uint32_t w4u __attribute__((vector_size(16)));

#define P15(x) ((int16_t)((x) * 32768.0f + ((x) < 0 ? -0.5f : 0.5f)))
#define P14(x) ((int16_t)((x) * 16384.0f + ((x) < 0 ? -0.5f : 0.5f)))
#define FULL 16384

INLINE w8i w8(int x) { const int16_t v = (int16_t)x; return (w8i){v, v, v, v, v, v, v, v}; }
#if defined(__ARM_NEON) && !defined(__aarch64__)
// A constant in all eight, read as eight (as W4_CONST is).
#define W8(x) ({ \
  static const w8i eight_ __attribute__((aligned(16))) = {x, x, x, x, x, x, x, x}; \
  w8i read_; \
  __asm__("vld1.64 {%e0, %f0}, [%1:128]" : "=w"(read_) : "r"(&eight_), "m"(eight_)); \
  read_; })
#else
#define W8(x) w8(x)
#endif
INLINE w8i w8_pick(w8i yes, w8i a, w8i b) { return (a & yes) | (b & ~yes); }

#ifdef __ARM_NEON
#define Q16(v) ((int16x8_t)(v))
// One number times a part of one.
INLINE w8i w8_times(w8i a, w8i b) { return (w8i)vqrdmulhq_s16(Q16(a), Q16(b)); }
// (Filled whole, as a compiler saves what else is in a register that it puts one
// number in.)
INLINE w8i w8_times_by(w8i a, int16_t b) { return (w8i)vqrdmulhq_lane_s16(Q16(a), vdup_n_s16(b), 0); }
INLINE w8i w8_least(w8i a, w8i b) { return (w8i)vminq_s16(Q16(a), Q16(b)); }
INLINE w8i w8_greatest(w8i a, w8i b) { return (w8i)vmaxq_s16(Q16(a), Q16(b)); }
// Added, and no further than sixteen bits go.
INLINE w8i w8_more(w8i a, w8i b) { return (w8i)vqaddq_s16(Q16(a), Q16(b)); }
INLINE w8i w8_less(w8i a, w8i b) { return (w8i)vqsubq_s16(Q16(a), Q16(b)); }
// How much it is, whichever way.
INLINE w8i w8_absolute(w8i x) { return (w8i)vqabsq_s16(Q16(x)); }
// So many bits up, and no further than sixteen go.
#define w8_lift(x, bits) ((w8i)vqshlq_n_s16(Q16(x), bits))
INLINE w8i w8_load(const int16_t *v) { return (w8i)vld1q_s16(v); }
INLINE void w8_keep(int16_t *v, w8i x) { vst1q_s16(v, Q16(x)); }
INLINE w8b w8_low(w8u x) { return (w8b)vmovn_u16((uint16x8_t)x); }
INLINE w8u w8_wide(w8b x) { return (w8u)vmovl_u8((uint8x8_t)x); }
// a times b, and that with c times d added, of bytes.
INLINE w8u w8_bytes(w8b a, w8b b) { return (w8u)vmull_u8((uint8x8_t)a, (uint8x8_t)b); }
INLINE w8u w8_and_bytes(w8u sum, w8b a, w8b b) { return (w8u)vmlal_u8((uint16x8_t)sum, (uint8x8_t)a, (uint8x8_t)b); }
// Two rows of four fractions as light, in sixteen bits.
INLINE w8i w8_light(float32x4_t a, float32x4_t b) { return (w8i)vcombine_s16(vqmovn_s32(vcvtq_n_s32_f32(a, 14)), vqmovn_s32(vcvtq_n_s32_f32(b, 14))); }
// Eight fractions with so many bits after the point.
#define w8_fixed(a, b, bits) ((w8i)vcombine_s16(vqmovn_s32(vcvtq_n_s32_f32((float32x4_t)(a), bits)), vqmovn_s32(vcvtq_n_s32_f32((float32x4_t)(b), bits))))
// What is worked out for every other point, and between two of them the mean.
INLINE w8i w8_halfway(const int16_t *v) {
  const int16x4_t here = vld1_s16(v), next = vld1_s16(v + 1);
  const int16x4x2_t both = vzip_s16(here, vhadd_s16(here, next));
  return (w8i)vcombine_s16(both.val[0], both.val[1]);
}
#else
#define EIGHT(of) ({ w8i out_ = {0}; for (int i = 0; i < 8; i++) out_[i] = (of); out_; })
INLINE int16_t s_bounded(int x) { return (int16_t)(x < -32768 ? -32768 : x > 32767 ? 32767 : x); }
INLINE w8i w8_times(w8i a, w8i b) { return EIGHT(s_bounded((a[i] * b[i] + 16384) >> 15)); }
INLINE w8i w8_times_by(w8i a, int16_t b) { return w8_times(a, w8(b)); }
INLINE w8i w8_least(w8i a, w8i b) { return w8_pick(a < b, a, b); }
INLINE w8i w8_greatest(w8i a, w8i b) { return w8_pick(a < b, b, a); }
INLINE w8i w8_more(w8i a, w8i b) { return EIGHT(s_bounded(a[i] + b[i])); }
INLINE w8i w8_less(w8i a, w8i b) { return EIGHT(s_bounded(a[i] - b[i])); }
INLINE w8i w8_absolute(w8i x) { return w8_greatest(x, w8_less(w8(0), x)); }
#define w8_lift(x, bits) ({ const w8i x_ = (x); EIGHT(s_bounded(x_[i] * (1 << (bits)))); })
INLINE w8i w8_load(const int16_t *v) { w8i x; memcpy(&x, v, 16); return x; }
INLINE void w8_keep(int16_t *v, w8i x) { memcpy(v, &x, 16); }
INLINE w8b w8_low(w8u x) { return __builtin_convertvector(x, w8b); }
INLINE w8u w8_wide(w8b x) { return __builtin_convertvector(x, w8u); }
INLINE w8u w8_bytes(w8b a, w8b b) { return w8_wide(a) * w8_wide(b); }
INLINE w8u w8_and_bytes(w8u sum, w8b a, w8b b) { return sum + w8_bytes(a, b); }
#define w8_fixed(a, b, bits) ({ const w4f a_ = (a), b_ = (b); EIGHT(s_bounded((int)s_max(s_min((i < 4 ? a_[i] : b_[i - 4]) * (float)(1 << (bits)), 4e4f), -4e4f))); })
INLINE w8i w8_halfway(const int16_t *v) { return EIGHT(i % 2 ? (int16_t)((v[i / 2] + v[i / 2 + 1]) >> 1) : v[i / 2]); }
#endif

// By a constant.
#define w8_by(a, x) w8_times(a, W8(P15(x)))

// Four numbers in half a register, each to be had in all eight, or as what
// eight are taken times: that is quicker than reading each by itself.
typedef int16_t w4h __attribute__((vector_size(8)));
#ifdef __ARM_NEON
INLINE w4h w4_halves(const int16_t *v) { return (w4h)vld1_s16(v); }
#define w8_all(v, n) ((w8i)vdupq_lane_s16((int16x4_t)(v), n))
#define w8_times_of(a, v, n) ((w8i)vqrdmulhq_lane_s16(Q16(a), (int16x4_t)(v), n))
INLINE w8i w8_least_whole(w8i a, w8i b) { return (w8i)vminq_u16((uint16x8_t)a, (uint16x8_t)b); }
// Which of them it is so of, a bit for each.
INLINE uint32_t w8_which(w8i yes) {
  static const uint8_t bits[8] __attribute__((aligned(8))) = {1, 2, 4, 8, 16, 32, 64, 128};
  uint8x8_t v = vand_u8(vmovn_u16((uint16x8_t)yes), vld1_u8(bits));
  v = vpadd_u8(v, v), v = vpadd_u8(v, v), v = vpadd_u8(v, v);
  return vget_lane_u8(v, 0);
}
#else
INLINE w4h w4_halves(const int16_t *v) { w4h x; memcpy(&x, v, 8); return x; }
#define w8_all(v, n) w8((v)[n])
#define w8_times_of(a, v, n) w8_times_by(a, (v)[n])
// The lesser, taken as numbers with no sign.
INLINE w8i w8_least_whole(w8i a, w8i b) { return w8_pick((w8i)((w8u)a < (w8u)b), a, b); }
INLINE uint32_t w8_which(w8i yes) { uint32_t bits = 0; for (int i = 0; i < 8; i++) bits |= (uint32_t)(yes[i] & 1) << i; return bits; }
#endif

// What is some way from one row of numbers to another: whole eights of them.
INLINE void w8_rows_between(const int16_t *restrict upper, const int16_t *restrict lower, int16_t down, int many, int16_t *restrict out) {
  for (int i = 0; i < many; i += 8) {
    const w8i here = w8_load(upper + i);
    w8_keep(out + i, here + w8_times_by(w8_load(lower + i) - here, down));
  }
}
// The way from one of what is known at every eighth point to the next, and how
// far from the straight way a bend takes it that is as much on either side.
static const w8i w8_eighths __attribute__((unused)) = {0, 4096, 8192, 12288, 16384, 20480, 24576, 28672}, w8_bow __attribute__((unused)) = {0, 3584, 6144, 7680, 8192, 7680, 6144, 3584};
// Such a thing at the eight points from one of them on; and with its bend,
// for which the one before that and the third from there are asked for, too.
#define w8_eighth(of, e) (w8((of)[e]) + w8_times_by(w8_eighths, (int16_t)((of)[(e) + 1] - (of)[e])))
#define w8_eighth_bent(of, e) (w8_eighth(of, e) + w8_times_by(w8_bow, (int16_t)((int16_t)((of)[e] + (of)[(e) + 1] - (of)[(e) - 1] - (of)[(e) + 2]) >> 2)))

// The same of what is known at every fourth.
#ifdef __ARM_NEON
INLINE w8i w8_twos(int16_t a, int16_t b) { return (w8i)vcombine_s16(vdup_n_s16(a), vdup_n_s16(b)); }
#else
INLINE w8i w8_twos(int16_t a, int16_t b) { return (w8i){a, a, a, a, b, b, b, b}; }
#endif
static const w8i w8_quarters __attribute__((unused)) = {0, 8192, 16384, 24576, 0, 8192, 16384, 24576};
#define w8_of_fourths(of, e) ({ \
  const int16_t a_ = (of)[e], b_ = (of)[(e) + 1], c_ = (of)[(e) + 2]; \
  w8_twos(a_, b_) + w8_times(w8_quarters, w8_twos((int16_t)(b_ - a_), (int16_t)(c_ - b_))); })
// What is halfway between a and b, on a curve that goes through the ones
// before and after them as well. (None of them may be less than nothing.)
#ifdef __ARM_NEON
INLINE w8i w8_midway(w8i before, w8i a, w8i b, w8i after) {
  const int16x8_t near = vhaddq_s16(Q16(a), Q16(b)), far = vhaddq_s16(Q16(before), Q16(after));
  return (w8i)vqaddq_s16(near, vshrq_n_s16(vsubq_s16(near, far), 3));
}
#else
INLINE w8i w8_midway(w8i before, w8i a, w8i b, w8i after) { return EIGHT(s_bounded(((a[i] + b[i]) >> 1) + ((((a[i] + b[i]) >> 1) - ((before[i] + after[i]) >> 1)) >> 3))); }
#endif

// Eight numbers, and on by so many bytes to the next place to read.
#if defined(__ARM_NEON) && !defined(__aarch64__)
#define w8_load_on(p, by) ({ w8i read_; __asm__("vld1.16 {%e0, %f0}, [%1], %2" : "=w"(read_), "+r"(p) : "r"(by), "m"(*(const int16_t (*)[8])(p))); read_; })
#else
#define w8_load_on(p, by) ({ const w8i read_ = w8_load(p); (p) = (const int16_t *)((const char *)(p) + (by)); read_; })
#endif
// Eight of each of four, by turns.
INLINE void w8_keep_four(int16_t *v, w8i a, w8i b, w8i c, w8i d) {
#ifdef __ARM_NEON
  vst4q_s16(v, (int16x8x4_t){{Q16(a), Q16(b), Q16(c), Q16(d)}});
#else
  for (int i = 0; i < 8; i++) v[4 * i] = a[i], v[4 * i + 1] = b[i], v[4 * i + 2] = c[i], v[4 * i + 3] = d[i];
#endif
}

// The greatest of eight.
INLINE int w8_most(w8i v) {
#ifdef __ARM_NEON
  int16x4_t two = vmax_s16(vget_low_s16(Q16(v)), vget_high_s16(Q16(v)));
  two = vpmax_s16(two, two), two = vpmax_s16(two, two);
  return vget_lane_s16(two, 0);
#else
  int most = v[0];
  for (int i = 1; i < 8; i++) if (v[i] > most) most = v[i];
  return most;
#endif
}

// Whether it is so of any of them.
INLINE int w8_some(w8i yes) { return w4_some((w4i)yes); }
// Two halves of eight, each two numbers a word: the first in the low half.
INLINE void w8_apart(w8i v, uint32_t two[4]) { w4_apart((w4i)v, (int *)two, (int *)two + 1, (int *)two + 2, (int *)two + 3); }

// The way from a to b, k of it.
INLINE w8i w8_mix(w8i a, w8i b, w8i k) { return a + w8_times(b - a, k); }
// Eased, from a part of one to a part of one.
INLINE w8i w8_ease(w8i x) { const w8i x2 = w8_times(x, x); return x2 + 2 * w8_times(x2, 32767 - x); }

// What part of the way x is from one number to so many more, all of it from
// there on: for constants, the way being less than 32767.
#define w8_part(x, from, wide) ({ \
  const w8i on_ = w8_least(w8_greatest((x) - W8((int16_t)(from)), w8(0)), W8((int16_t)(wide))); \
  const float by_ = 32767.0f / (int)(wide); \
  on_ * (int16_t)by_ + w8_times(on_, W8(P15(32767.0f / (int)(wide) - (int)(32767.0f / (int)(wide))))); })

// The cosine of eight angles, which are told in 65536ths of a round, in
// 16384ths: to within one in two hundred.
INLINE w8i w8_cosine(w8i angle) {
  const w8i c = W8(16384) - w8_absolute(angle), full = w8_more(c, c);
  return w8_times(full, W8(P15(0.774)) - w8_by(w8_times(full, full), 0.27625f));
}

// --- products ----------------------------------------------------------------------

// Eight numbers of 32 bits: the first four and the last.
typedef struct { w4u a, b; } w8l;

#ifdef __ARM_NEON
INLINE w8l w8_product(w8u a, w8u b) { return (w8l){(w4u)vmull_u16(vget_low_u16((uint16x8_t)a), vget_low_u16((uint16x8_t)b)), (w4u)vmull_u16(vget_high_u16((uint16x8_t)a), vget_high_u16((uint16x8_t)b))}; }
INLINE w8l w8_and_wide(w8l p, w8u b) { return (w8l){(w4u)vaddw_u16((uint32x4_t)p.a, vget_low_u16((uint16x8_t)b)), (w4u)vaddw_u16((uint32x4_t)p.b, vget_high_u16((uint16x8_t)b))}; }
// Sixteen bits of each, from the one that `down` says.
#define w8_bits_of(p, down) ((w8u)vcombine_u16(vshrn_n_u32((uint32x4_t)(p).a, down), vshrn_n_u32((uint32x4_t)(p).b, down)))
// One over how long (x, y, z) is, as a part of one: x and y in 4096ths, and
// z times itself in parts of 2 to the 24th.
INLINE w8i w8_over_length(w8i x, w8i y, uint32_t zz) {
  const int16x4_t xa = vget_low_s16(Q16(x)), xb = vget_high_s16(Q16(x)), ya = vget_low_s16(Q16(y)), yb = vget_high_s16(Q16(y));
  const float32x4_t a = vcvtq_f32_u32(vaddq_u32(vreinterpretq_u32_s32(vmlal_s16(vmull_s16(xa, xa), ya, ya)), vdupq_n_u32(zz)));
  const float32x4_t b = vcvtq_f32_u32(vaddq_u32(vreinterpretq_u32_s32(vmlal_s16(vmull_s16(xb, xb), yb, yb)), vdupq_n_u32(zz)));
  return (w8i)vcombine_s16(vqmovn_s32(vcvtq_n_s32_f32((float32x4_t)w4_inversesqrt((w4f)a), 27)), vqmovn_s32(vcvtq_n_s32_f32((float32x4_t)w4_inversesqrt((w4f)b), 27)));
}
// a times x and b times y, added: of what is in 4096ths, times a part of
// one, in 2048ths.
INLINE w8i w8_dot(w8i a, w8i x, w8i b, w8i y) {
  return (w8i)vcombine_s16(vqrshrn_n_s32(vmlal_s16(vmull_s16(vget_low_s16(Q16(a)), vget_low_s16(Q16(x))), vget_low_s16(Q16(b)), vget_low_s16(Q16(y))), 16),
                           vqrshrn_n_s32(vmlal_s16(vmull_s16(vget_high_s16(Q16(a)), vget_high_s16(Q16(x))), vget_high_s16(Q16(b)), vget_high_s16(Q16(y))), 16));
}
// Each four fractions as whole numbers of sixteen bits: those between -1 and
// 1 as parts of one, and any at all, of which the lowest sixteen are kept.
INLINE void w4_keep_part(int16_t *to, w4f x) { vst1_s16(to, vqrshrn_n_s32(vcvtq_n_s32_f32((float32x4_t)x, 31), 16)); }
INLINE void w4_keep_round(uint16_t *to, w4f x) { vst1_u16(to, vmovn_u32(vreinterpretq_u32_s32(vcvtq_s32_f32((float32x4_t)w4_floor(x + 0.5f))))); }
// The lowest sixteen bits of eight fractions' whole parts.
INLINE w8u w8_round(w4f a, w4f b) { return (w8u)vcombine_u16(vmovn_u32(vreinterpretq_u32_s32(vcvtq_s32_f32((float32x4_t)a))), vmovn_u32(vreinterpretq_u32_s32(vcvtq_s32_f32((float32x4_t)b)))); }
#else
INLINE w8l w8_product(w8u a, w8u b) { return (w8l){{a[0] * (uint32_t)b[0], a[1] * (uint32_t)b[1], a[2] * (uint32_t)b[2], a[3] * (uint32_t)b[3]}, {a[4] * (uint32_t)b[4], a[5] * (uint32_t)b[5], a[6] * (uint32_t)b[6], a[7] * (uint32_t)b[7]}}; }
INLINE w8l w8_and_wide(w8l p, w8u b) { return (w8l){p.a + (w4u){b[0], b[1], b[2], b[3]}, p.b + (w4u){b[4], b[5], b[6], b[7]}}; }
#define w8_bits_of(p, down) ({ const w8l p_ = (p); w8u out_; for (int i = 0; i < 4; i++) out_[i] = (uint16_t)(p_.a[i] >> (down)), out_[4 + i] = (uint16_t)(p_.b[i] >> (down)); out_; })
INLINE w8i w8_over_length(w8i x, w8i y, uint32_t zz) { return EIGHT(s_bounded((int)(134217728.0f / __builtin_sqrtf((float)((uint32_t)(x[i] * x[i]) + (uint32_t)(y[i] * y[i]) + zz))))); }
INLINE w8i w8_dot(w8i a, w8i x, w8i b, w8i y) { return EIGHT(s_bounded((int)((a[i] * (int64_t)x[i] + b[i] * (int64_t)y[i] + 32768) >> 16))); }
INLINE void w4_keep_part(int16_t *to, w4f x) { for (int i = 0; i < 4; i++) to[i] = s_bounded((int)s_floor(s_max(s_min(x[i], 1.0f), -1.0f) * 32768.0f + 0.5f)); }
INLINE void w4_keep_round(uint16_t *to, w4f x) { const w4i v = w4_whole(w4_floor(x + 0.5f)); for (int i = 0; i < 4; i++) to[i] = (uint16_t)v[i]; }
INLINE w8u w8_round(w4f a, w4f b) { const w4i v = w4_whole(a), w = w4_whole(b); return (w8u){(uint16_t)v[0], (uint16_t)v[1], (uint16_t)v[2], (uint16_t)v[3], (uint16_t)w[0], (uint16_t)w[1], (uint16_t)w[2], (uint16_t)w[3]}; }
#endif

// A number that changes evenly along a row: what it is at the first point,
// and how much more at each after that, in 65536ths. w8_even has it at the
// eight points from one on.
struct even { int32_t at, on; };
#define w8_even_by(e) ({ w8i by_; for (int i_ = 0; i_ < 8; i_++) by_[i_] = (int16_t)((i_ * (int64_t)(e).on + 32768) >> 16); by_; })
#define w8_even(e, by, i) (w8((int)((uint32_t)(e).at + (uint32_t)(e).on * (uint32_t)(i)) >> 16) + (by))

// --- fields laid out ahead ---------------------------------------------------------

// Has what the function itself has written at p in its place, for what reads
// it unseen by the compiler: w8_next, and w8_pairs_from with it.
#define W8_WRITTEN(p) __asm__ volatile("" : : "r"(p) : "memory")

// Pairs of neighbors of sixteen bits, at eight places that are so many bytes
// on from one: those of the first four places, and of the last. w8_next goes
// on to the next pair so many bytes further on from each.
struct pairs { w8i a, b; };
#if defined(__ARM_NEON) && !defined(__aarch64__)
#define w8_four_of(half, p, by) __asm__("vld1.32 {%e0[]}, [%1], %5\n\tvld1.32 {%e0[1]}, [%2], %5\n\tvld1.32 {%f0[]}, [%3], %5\n\tvld1.32 {%f0[1]}, [%4], %5" : "=&w"(half), "+r"((p)[0]), "+r"((p)[1]), "+r"((p)[2]), "+r"((p)[3]) : "r"(by))
#define w8_next(p, by) ({ \
  struct pairs two_; \
  const int by_ = (by); \
  w8_four_of(two_.a, p, by_); \
  w8_four_of(two_.b, p + 4, by_); \
  two_; })
#else
#define w8_next(p, by) ({ \
  struct pairs two_; \
  for (int i = 0; i < 8; i++) { w8i *half_ = i < 4 ? &two_.a : &two_.b; memcpy((char *)half_ + i % 4 * 4, p[i], 4), p[i] += (by); } \
  two_; })
#endif
#ifdef __ARM_NEON
// Two eights by turns, one number of each; each number of one twice, side by
// side; and pairs taken apart: the left ones, and the right.
INLINE struct pairs w8_by_turns(w8i a, w8i b) { const int16x8x2_t both = vzipq_s16(Q16(a), Q16(b)); return (struct pairs){(w8i)both.val[0], (w8i)both.val[1]}; }
INLINE struct pairs w8_twice(w8i v) { const int16x8x2_t both = vzipq_s16(Q16(v), Q16(v)); return (struct pairs){(w8i)both.val[0], (w8i)both.val[1]}; }
INLINE struct pairs w8_sides(w8i a, w8i b) { const int16x8x2_t both = vuzpq_s16(Q16(a), Q16(b)); return (struct pairs){(w8i)both.val[0], (w8i)both.val[1]}; }
#else
INLINE struct pairs w8_by_turns(w8i a, w8i b) { return (struct pairs){{a[0], b[0], a[1], b[1], a[2], b[2], a[3], b[3]}, {a[4], b[4], a[5], b[5], a[6], b[6], a[7], b[7]}}; }
INLINE struct pairs w8_twice(w8i v) { return (struct pairs){{v[0], v[0], v[1], v[1], v[2], v[2], v[3], v[3]}, {v[4], v[4], v[5], v[5], v[6], v[6], v[7], v[7]}}; }
INLINE struct pairs w8_sides(w8i a, w8i b) { return (struct pairs){{a[0], a[2], a[4], a[6], b[0], b[2], b[4], b[6]}, {a[1], a[3], a[5], a[7], b[1], b[3], b[5], b[7]}}; }
#endif
// What is between four neighbors: the upper two and the lower two of each
// place, how far down it is (twice for each), and how far across.
INLINE w8i w8_among(struct pairs upper, struct pairs lower, struct pairs down, w8i across) {
  const struct pairs side = w8_sides(w8_mix(upper.a, lower.a, down.a), w8_mix(upper.b, lower.b, down.b));
  return w8_mix(side.a, side.b, across);
}
// The same of bytes: pairs of neighbors at eight places, and at those `by`
// bytes on from them, `across` of a 255th from the left to the right one and
// `down` from the first pair to the second. So many parts of ALL_NOISE.
INLINE w8i w8_among_bytes(const char *const p[8], int by, w8b across, w8i down) {
#ifdef __ARM_NEON
#define PAIRS_AT(on) ({ \
  uint16x4_t a_ = vld1_dup_u16((const uint16_t *)(p[0] + on)), b_ = vld1_dup_u16((const uint16_t *)(p[4] + on)); \
  a_ = vld1_lane_u16((const uint16_t *)(p[1] + on), a_, 1), a_ = vld1_lane_u16((const uint16_t *)(p[2] + on), a_, 2), a_ = vld1_lane_u16((const uint16_t *)(p[3] + on), a_, 3); \
  b_ = vld1_lane_u16((const uint16_t *)(p[5] + on), b_, 1), b_ = vld1_lane_u16((const uint16_t *)(p[6] + on), b_, 2), b_ = vld1_lane_u16((const uint16_t *)(p[7] + on), b_, 3); \
  const uint8x8x2_t side_ = vuzp_u8(vreinterpret_u8_u16(a_), vreinterpret_u8_u16(b_)); \
  w8_and_bytes(w8_bytes((w8b)side_.val[0], ~across), (w8b)side_.val[1], across); })
#else
#define PAIRS_AT(on) ({ w8u of_; for (int i = 0; i < 8; i++) of_[i] = (uint16_t)((uint8_t)p[i][on] * (255 - across[i]) + (uint8_t)p[i][(on) + 1] * across[i]); of_; })
#endif
  const w8i above = (w8i)(PAIRS_AT(0) >> 1), below = (w8i)(PAIRS_AT(by) >> 1);
#undef PAIRS_AT
  return w8_mix(above, below, down);
}
// Eight places in a table, by how many bytes on from its beginning each is.
INLINE void w8_places(const void *from, w8l at, const char *p[8]) {
  uint32_t on[8];
  w4_apart((w4i)at.a, (int *)on, (int *)on + 1, (int *)on + 2, (int *)on + 3);
  w4_apart((w4i)at.b, (int *)on + 4, (int *)on + 5, (int *)on + 6, (int *)on + 7);
  for (int i = 0; i < 8; i++) p[i] = (const char *)from + on[i];
}

// --- noise -----------------------------------------------------------------------

// `noise` at eight places, each given in 256ths of the way from one corner of
// its grid to the next, that come round every 256 of them: so many parts of
// ALL_NOISE. `four` has the values at each corner and at the three after it
// (across, below, and both), a byte of each.
#define ALL_NOISE 32512.5f
// How far one corner's value has gone over to the next one's, in 32 steps,
// and how much each eighth of a step adds, by eighths of a 255th.
static const uint8_t eased[32] __attribute__((aligned(16), unused)) = {0, 0, 1, 2, 4, 8, 12, 19, 26, 35, 46, 58, 70, 84, 98, 113, 127, 142, 157, 171, 185, 197, 209, 220, 229, 236, 243, 247, 251, 253, 254, 255};
static const uint8_t easing[32] __attribute__((aligned(16), unused)) = {0, 1, 1, 2, 4, 4, 7, 7, 9, 11, 11, 12, 14, 14, 15, 14, 15, 15, 14, 14, 13, 12, 11, 9, 7, 7, 4, 4, 2, 2, 1, 0};

#ifdef __ARM_NEON
struct easing { uint8x16_t at[2], on[2]; };
INLINE struct easing w8_easing(void) { return (struct easing){{vld1q_u8(eased), vld1q_u8(eased + 16)}, {vld1q_u8(easing), vld1q_u8(easing + 16)}}; }
#ifdef __aarch64__
#define LOOK_UP(name, first, second, four) \
  INLINE uint8x8_t name(const uint8x16_t table[2], uint8x8_t at) { return vqtbl2_u8((uint8x16x2_t){{table[0], table[1]}}, at); }
#else
// (Left to itself, the compiler puts the tables away and gets them out again
// at every turn. So each has registers of its own.)
#define LOOK_UP(name, first, second, four) \
  INLINE uint8x8_t name(const uint8x16_t table[2], uint8x8_t at) { \
    register uint8x16_t one __asm__(first) = table[0], two __asm__(second) = table[1]; \
    uint8x8_t out; \
    __asm__("vtbl.8 %P0, " four ", %P1" : "=w"(out) : "w"(at), "w"(one), "w"(two)); \
    return out; \
  }
#endif
LOOK_UP(w8_eased, "q12", "q13", "{d24-d27}")
LOOK_UP(w8_easing_on, "q14", "q15", "{d28-d31}")
#undef LOOK_UP
INLINE w8i w8_noise(const uint32_t *restrict four, struct easing ease, w8u x, w8u y) {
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
  // The left ones, of both rows by turns, and the right ones.
  const uint8x16x2_t side = vuzpq_u8((uint8x16_t)p, (uint8x16_t)q);
  const uint16x8_t a = vmlal_u8(vmull_u8(vget_low_u8(side.val[0]), vmvn_u8(twice.val[0])), vget_low_u8(side.val[1]), twice.val[0]);
  const uint16x8_t b = vmlal_u8(vmull_u8(vget_high_u8(side.val[0]), vmvn_u8(twice.val[1])), vget_high_u8(side.val[1]), twice.val[1]);
  const uint16x8x2_t row = vuzpq_u16(a, b);
  const w8i above = (w8i)vshrq_n_u16(row.val[0], 1), below = (w8i)vshrq_n_u16(row.val[1], 1);
  return w8_mix(above, below, (w8i)vshlq_n_u16(ey, 4));
}
#else
struct easing { int none; };
INLINE struct easing w8_easing(void) { return (struct easing){0}; }
INLINE w8i w8_noise(const uint32_t *restrict four, struct easing ease, w8u x, w8u y) {
  w8i above, below, part;
  (void)ease;
  for (int i = 0; i < 8; i++) {
    const uint32_t v = four[(y[i] & 0xff00) | x[i] >> 8];
    const int fx = x[i] & 255, fy = y[i] & 255;
    const int ux = (eased[fx >> 3] * 8 + easing[fx >> 3] * (fx & 7) + 4) >> 3;
    above[i] = (int16_t)(((v & 255) * (255 - ux) + (v >> 8 & 255) * ux) >> 1);
    below[i] = (int16_t)(((v >> 16 & 255) * (255 - ux) + (v >> 24) * ux) >> 1);
    part[i] = (int16_t)((eased[fy >> 3] * 8 + easing[fy >> 3] * (fy & 7)) << 4);
  }
  return w8_mix(above, below, part);
}
#endif

// What a table has at eight places.
INLINE w8i w8_from(const int16_t *restrict table, w8i at_) {
  uint32_t at[4];
  w8_apart(at_, at);
#ifdef __ARM_NEON
  int16x4_t a = vld1_dup_s16(table + (at[0] & 0xffff)), b = vld1_dup_s16(table + (at[2] & 0xffff));
  a = vld1_lane_s16(table + (at[0] >> 16), a, 1), a = vld1_lane_s16(table + (at[1] & 0xffff), a, 2), a = vld1_lane_s16(table + (at[1] >> 16), a, 3);
  b = vld1_lane_s16(table + (at[2] >> 16), b, 1), b = vld1_lane_s16(table + (at[3] & 0xffff), b, 2), b = vld1_lane_s16(table + (at[3] >> 16), b, 3);
  return (w8i)vcombine_s16(a, b);
#else
  return EIGHT(table[at[i / 2] >> (i % 2 * 16) & 0xffff]);
#endif
}

// The same of a table that has two numbers for each place, or four; and
// what it has at eight places and at the next ones.
struct fours { w8i a, b, c, d; };
INLINE struct pairs w8_pairs_from(const int16_t *restrict table, w8i at_) {
  uint32_t at[4];
  const char *p[8];
  w8_apart(at_, at);
  for (int i = 0; i < 4; i++) p[2 * i] = (const char *)(table + (at[i] & 0xffff)), p[2 * i + 1] = (const char *)(table + (at[i] >> 16));
  const struct pairs two = w8_next(p, 0);
  return w8_sides(two.a, two.b);
}
#ifdef __ARM_NEON
INLINE struct pairs w8_two_from(const int16_t *restrict table, w8i at_) {
  uint32_t at[4];
  w8_apart(at_, at);
  const uint32_t *two = (const uint32_t *)table;
  const uint32x2_t a = vld1_lane_u32(two + (at[0] >> 16), vld1_dup_u32(two + (at[0] & 0xffff)), 1), b = vld1_lane_u32(two + (at[1] >> 16), vld1_dup_u32(two + (at[1] & 0xffff)), 1);
  const uint32x2_t c = vld1_lane_u32(two + (at[2] >> 16), vld1_dup_u32(two + (at[2] & 0xffff)), 1), d = vld1_lane_u32(two + (at[3] >> 16), vld1_dup_u32(two + (at[3] & 0xffff)), 1);
  return w8_sides((w8i)vcombine_u32(a, b), (w8i)vcombine_u32(c, d));
}
INLINE struct fours w8_four_from(const int16_t *restrict table, w8i at_) {
  uint32_t at[4];
  w8_apart(at_, at);
#define TWO(i) (w8i)vcombine_s16(vld1_s16(table + 4 * (at[i] & 0xffff)), vld1_s16(table + 4 * (at[i] >> 16)))
  const struct pairs x = w8_sides(TWO(0), TWO(1)), y = w8_sides(TWO(2), TWO(3));
#undef TWO
  const struct pairs odd = w8_sides(x.a, y.a), even = w8_sides(x.b, y.b);
  return (struct fours){odd.a, even.a, odd.b, even.b};
}
#else
#define ONE(many, n) EIGHT(table[(many) * (at[i / 2] >> (i % 2 * 16) & 0xffff) + (n)])
INLINE struct pairs w8_two_from(const int16_t *restrict table, w8i at_) {
  uint32_t at[4];
  w8_apart(at_, at);
  return (struct pairs){ONE(2, 0), ONE(2, 1)};
}
INLINE struct fours w8_four_from(const int16_t *restrict table, w8i at_) {
  uint32_t at[4];
  w8_apart(at_, at);
  return (struct fours){ONE(4, 0), ONE(4, 1), ONE(4, 2), ONE(4, 3)};
}
#undef ONE
#endif

// Places along a line, given in 65536ths of the way from one corner to the
// next: which corner each is past, and what part of the way on.
struct along { w4u four, by; };
INLINE struct along w8_along(struct even e, int from) {
  const uint32_t at = (uint32_t)e.at + (uint32_t)e.on * (uint32_t)from, on = (uint32_t)e.on;
  return (struct along){{at, at + on, at + 2 * on, at + 3 * on}, {4 * on, 4 * on, 4 * on, 4 * on}};
}
// `noise` at the next eight places of a line, `two` having what it is at each
// of 256 corners there and at the one after it: so many parts of ALL_NOISE.
INLINE w8i w8_noise_along(const int16_t *restrict two, struct along *restrict at) {
  const w8l place = {at->four, at->four + at->by};
  at->four = place.b + at->by;
  const struct pairs side = w8_two_from(two, (w8i)w8_bits_of(place, 16) & 255);
  const w8i x = (w8i)(w8_bits_of(place, 1) & 32767), x2 = w8_times(x, x), x3 = w8_times(x2, x);
  // (Ten less fifteen of x and six of its square is eight and what there is
  // room for in 4096ths. That the sum runs over on the way does no harm.)
  const w8i eased = 8 * w8_least(x3 + w8_times(x3, W8(8192) - 2 * w8_times(x, W8(30720)) + w8_times(x2, W8(24576))), W8(4095));
  return w8_mix(side.a, side.b, eased);
}

// --- finishing --------------------------------------------------------------------

// Eight points' light as the bytes it is shown by.
INLINE void w8_show(const uint8_t *restrict shown, w8i r, w8i g, w8i b, uint8_t *restrict rgba) {
  const w8i of[3] = {r, g, b}, none = w8(0), full = w8(FULL);
  for (int c = 0; c < 3; c++) {
    uint32_t at[4];
    w8_apart(w8_least(w8_greatest(of[c], none), full), at);
    for (int i = 0; i < 4; i++) rgba[8 * i + c] = shown[at[i] & 0xffff], rgba[8 * i + 4 + c] = shown[at[i] >> 16];
  }
}

// The last thing done to eight points (as `sonora_finish_quick` does it): `held` is how much of its light a point keeps, by eighths of what
// FULL is one of, once it is past `knee`.
struct bound { const int16_t *held; int knee, day; };
INLINE void w8_put(const uint8_t *restrict shown, const struct bound *restrict bound, const w8i col[3], const w8i light[3], uint8_t *restrict rgba) {
  const w8i none = w8(0), full = w8(FULL);
  w8i r = w8_greatest(col[0], none), g = w8_greatest(col[1], none), b = w8_greatest(col[2], none);
  if (bound->day) r = full - r, g = full - g, b = full - b;
  const w8i l = w8_by(r, 0.2126f) + w8_by(g, 0.7152f) + w8_by(b, 0.0722f);
  if (w8_some(l > w8(bound->knee))) {
    const w8i k = w8_from(bound->held, (w8i)((w8u)w8_greatest(l, none) >> 3));
    r = w8_times(r, k), g = w8_times(g, k), b = w8_times(b, k);
  }
  if (bound->day) r = full - r, g = full - g, b = full - b;
  w8_show(shown, w8_more(r, light[0]), w8_more(g, light[1]), w8_more(b, light[2]), rgba);
}

// Shows eight points that are given in 128ths of a step.
INLINE void w8_put_bytes(const w8i of[3], uint8_t *restrict rgba) {
#ifdef __ARM_NEON
  vst4_u8(rgba, (uint8x8x4_t){{vqrshrun_n_s16(Q16(of[0]), 7), vqrshrun_n_s16(Q16(of[1]), 7), vqrshrun_n_s16(Q16(of[2]), 7), vdup_n_u8(255)}});
#else
  for (int i = 0; i < 8; i++) for (int c = 0; c < 4; c++) rgba[4 * i + c] = (uint8_t)(c == 3 ? 255 : s_max(s_min((of[c][i] + 64) >> 7, 255), 0));
#endif
}
// Sixteen, those of the one and of the other by turns.
INLINE void w8_put_turns(const w8i a[3], const w8i b[3], uint8_t *restrict rgba) {
#ifdef __ARM_NEON
  uint8x8x2_t of[3];
  for (int c = 0; c < 3; c++) of[c] = vzip_u8(vqrshrun_n_s16(Q16(a[c]), 7), vqrshrun_n_s16(Q16(b[c]), 7));
  vst4_u8(rgba, (uint8x8x4_t){{of[0].val[0], of[1].val[0], of[2].val[0], vdup_n_u8(255)}});
  vst4_u8(rgba + 32, (uint8x8x4_t){{of[0].val[1], of[1].val[1], of[2].val[1], vdup_n_u8(255)}});
#else
  w8i one[3], two[3];
  for (int c = 0; c < 3; c++) { const struct pairs both = w8_by_turns(a[c], b[c]); one[c] = both.a, two[c] = both.b; }
  w8_put_bytes(one, rgba), w8_put_bytes(two, rgba + 32);
#endif
}
// As much of it as w8_put does before it is put away, with what is shown told
// in 128ths of a step of 255: for what is worked out only here and there, and
// gone between evenly. `day` is whether the style is a light one, and `light`
// what is added at the end, if anything is.
INLINE void w8_in_steps(const uint8_t *restrict shown, const struct bound *restrict bound, int day, w8i col[3], const w8i *restrict light) {
  const w8i none = w8(0), full = w8(FULL);
  w8i of[3];
  for (int c = 0; c < 3; c++) of[c] = day ? full - w8_greatest(col[c], none) : w8_greatest(col[c], none);
  const w8i l = w8_by(of[0], 0.2126f) + w8_by(of[1], 0.7152f) + w8_by(of[2], 0.0722f);
  if (w8_some(l > w8(bound->knee))) {
    const w8i k = w8_from(bound->held, (w8i)((w8u)w8_greatest(l, none) >> 3));
    for (int c = 0; c < 3; c++) of[c] = w8_times(of[c], k);
  }
  for (int c = 0; c < 3; c++) {
    if (light) of[c] = day ? of[c] - light[c] : of[c] + light[c];
    of[c] = w8_greatest(day ? of[c] : full - of[c], none);
  }
  // A curve that is good to within a sixteenth of a step, for all that is
  // lighter than a quarter; a table for the rest.
  for (int c = 0; c < 3; c++) {
    const w8i d = w8_more(of[c], of[c]);
    col[c] = W8(32640) - w8_times(d, W8(14085) + w8_times(d, W8(7033) + w8_times(d, w8_times_by(d, 10951) - W8(6834))));
  }
  if (w8_some(w8_greatest(w8_greatest(of[0], of[1]), of[2]) > W8(12288))) {
    for (int c = 0; c < 3; c++) {
      int16_t v[8];
      w8_keep(v, full - w8_least(of[c], full));
      for (int k = 0; k < 8; k++) v[k] = (int16_t)(shown[v[k]] << 7);
      col[c] = w8_pick(of[c] > W8(12288), w8_load(v), col[c]);
    }
  }
}

#endif
