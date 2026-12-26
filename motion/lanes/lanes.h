// SPDX-License-Identifier: AGPL-3.0-only

// What the pictures that scripts/glsl-to-c.mjs writes are written with: four
// numbers at once, in the processor's vector unit, and what Sonora gives
// every picture to start from and finishes it with (pictures.js, HEAD and
// FOOT). It is C, and not Rust, because Rust does not reach the vector unit
// of a 32-bit ARM yet. The compiler's own vectors are used, so it runs on
// any processor; the few things an ARM does better are said for it.
//
// w4_ begins what takes four points, and s_ what takes one.

#ifndef SONORA_LANES_H
#define SONORA_LANES_H

#include <math.h>
#include <stdint.h>
#include <string.h>
#ifdef __ARM_NEON
#include <arm_neon.h>
#endif

#define INLINE static inline __attribute__((always_inline, unused))
#define RARE(x) __builtin_expect(!!(x), 0)

typedef float w4f __attribute__((vector_size(16)));
// Four whole numbers, or four answers: minus one for yes, nothing for no.
typedef int32_t w4i __attribute__((vector_size(16)));
typedef struct { w4f x, y; } w4v2;
typedef struct { w4f x, y, z; } w4v3;
typedef struct { w4f x, y, z, w; } w4v4;
typedef struct { float x, y; } sv2;
typedef struct { float x, y, z; } sv3;
typedef struct { float x, y, z, w; } sv4;

// Sonora's screen, on which every picture is drawn. The wheel's middle and
// the arc about it that a list's rows start on are where a player has them
// (`drum` and `list` in the interface).
#define SCREEN_W 800.0f
#define SCREEN_H 450.0f
#define WHEEL_X 988.25f
#define WHEEL_Y 263.75f
#define WHEEL_ARC 652.0f
#define LEFT_X 152.0f
#define TAU 6.2831853f

// The tables of random numbers (lanes.rs): how many there are for one whole
// number after another, how many each way across a grid, and how far apart
// the rows are in the one that noise reads.
#define FIRSTS 1024
#define PLACES 256
#define CORNERS 320
#define SHOWN 16384
#define COVER 32
#define SLEEVE 128

// Everything a picture is told, for one frame (`Told` in lanes.rs, field for
// field; what each is, `Stage` in stage.rs says).
struct photo { int w, h; const uint8_t *px; };
struct stage {
  float time, place, spin, seed, photoOn;
  float hours[2], sun[3], pan[2];
  float page[4], move[4], art[4], ring[4], tune[4], look[4], rim[4], coverLook[4];
  float ground[3], c0[3], c1[3], c2[3], c3[3], c4[3], c5[3];
  // Tables: random numbers, how light is shown, and what is drawn from.
  const float *firsts, *corners, *pairs;
  const uint8_t *shown;
  const float *cover, *sleeve, *sleeveWas;
  struct photo photos[12];
  int photoLevels;
  float photoLod;
};

// --- one number ------------------------------------------------------------------

INLINE float s_all(float x) { return x; }
#define s_const(x) (x)
#define s_whole_one 12582912.0f
INLINE int s_bits(float x) { int b; memcpy(&b, &x, 4); return b; }
INLINE float s_of_bits(int b) { float x; memcpy(&x, &b, 4); return x; }
INLINE int s_whole(float x) { return (int)x; }
INLINE float s_number(int i) { return (float)i; }
INLINE int s_less(float a, float b) { return -(a < b); }
INLINE float s_pick(int yes, float a, float b) { return yes ? a : b; }
INLINE float s_one(int yes) { return yes ? 1.0f : 0.0f; }
INLINE float s_least(float a, float b) { return b < a ? b : a; }
INLINE float s_greatest(float a, float b) { return a < b ? b : a; }
INLINE float s_over(float x) { return 1.0f / x; }
INLINE float s_sqrt(float x) { return x > 0.0f ? __builtin_sqrtf(x) : 0.0f; }
INLINE float s_inversesqrt(float x) { return 1.0f / __builtin_sqrtf(x); }

#define T float
#define B int
#define N(name) s_##name
#include "functions.h"
#undef T
#undef B
#undef N

// --- four --------------------------------------------------------------------------

INLINE w4f w4(float x) { return (w4f){x, x, x, x}; }
INLINE w4f w4_all(float x) { return w4(x); }
#if defined(__ARM_NEON) && !defined(__aarch64__)
// The compiler would read a constant as one number and copy it to the other
// three, and that takes twice as long as reading four. All four have to be
// the same to the last digit: random numbers are made from them.
#define W4_CONST(x) ({ \
  static const w4f four_ __attribute__((aligned(16))) = {x, x, x, x}; \
  w4f read_; \
  __asm__("vld1.64 {%e0, %f0}, [%1:128]" : "=w"(read_) : "r"(&four_), "m"(four_)); \
  read_; })
#define w4_whole_one W4_CONST(12582912.0f)
INLINE w4f w4_read(const float *x) { return (w4f)vld1q_dup_f32(x); }
#else
#define W4_CONST(x) w4(x)
#define w4_whole_one w4(12582912.0f)
INLINE w4f w4_read(const float *x) { return w4(*x); }
#endif
#define w4_const(x) W4_CONST(x)
INLINE w4i w4_yes(int yes) { const int m = -(yes != 0); return (w4i){m, m, m, m}; }
#define W4_ALL ((w4i){-1, -1, -1, -1})
#define w4_no ((w4i){0, 0, 0, 0})
INLINE w4i w4_bits(w4f x) { return (w4i)x; }
INLINE w4f w4_of_bits(w4i b) { return (w4f)b; }
INLINE w4i w4_less(w4f a, w4f b) { return a < b; }
INLINE w4i w4_pick_yes(w4i yes, w4i a, w4i b) { return (a & yes) | (b & ~yes); }
INLINE w4f w4_one(w4i yes) { return (w4f)(yes & 0x3f800000); }

#ifdef __ARM_NEON
INLINE w4f w4_pick(w4i yes, w4f a, w4f b) { return (w4f)vbslq_f32((uint32x4_t)yes, (float32x4_t)a, (float32x4_t)b); }
INLINE w4i w4_whole(w4f x) { return (w4i)vcvtq_s32_f32((float32x4_t)x); }
INLINE w4f w4_number(w4i i) { return (w4f)vcvtq_f32_s32((int32x4_t)i); }
INLINE w4f w4_least(w4f a, w4f b) { return (w4f)vminq_f32((float32x4_t)a, (float32x4_t)b); }
INLINE w4f w4_greatest(w4f a, w4f b) { return (w4f)vmaxq_f32((float32x4_t)a, (float32x4_t)b); }
INLINE int w4_some(w4i yes) {
  const uint32x2_t two = vorr_u32(vget_low_u32((uint32x4_t)yes), vget_high_u32((uint32x4_t)yes));
#ifdef __aarch64__
  return vget_lane_u64((uint64x1_t)two, 0) != 0;
#else
  // (Left to itself, the compiler goes by way of memory.)
  uint32_t a, b;
  __asm__("vmov %0, %1, %P2" : "=r"(a), "=r"(b) : "w"(two));
  return (a | b) != 0;
#endif
}
#ifdef __aarch64__
INLINE w4f w4_over(w4f x) { return 1.0f / x; }
INLINE w4f w4_sqrt(w4f x) { return (w4f)vsqrtq_f32(vmaxq_f32((float32x4_t)x, vdupq_n_f32(0.0f))); }
INLINE w4f w4_inversesqrt(w4f x) { return 1.0f / (w4f)vsqrtq_f32((float32x4_t)x); }
#else
// Dividing is slow: a guess at one over the number, made better once, which
// brings it within about a hundred-thousandth.
INLINE w4f w4_over(w4f x) {
  const float32x4_t v = (float32x4_t)x, r = vrecpeq_f32(v);
  return (w4f)vmulq_f32(r, vrecpsq_f32(v, r));
}
INLINE w4f w4_inversesqrt(w4f x) {
  const float32x4_t v = (float32x4_t)x, r = vrsqrteq_f32(v);
  return (w4f)vmulq_f32(r, vrsqrtsq_f32(vmulq_f32(v, r), r));
}
INLINE w4f w4_sqrt(w4f x) { return (w4f)((w4i)(x * w4_inversesqrt(x)) & (x > 1e-30f)); }
#endif
#else
INLINE w4f w4_pick(w4i yes, w4f a, w4f b) { return (w4f)(((w4i)a & yes) | ((w4i)b & ~yes)); }
// (An ARM makes nothing of what is no number; others make trouble.)
INLINE w4i w4_whole(w4f x) { return __builtin_convertvector((w4f)((w4i)x & (x > -2.1e9f) & (x < 2.1e9f)), w4i); }
INLINE w4f w4_number(w4i i) { return __builtin_convertvector(i, w4f); }
INLINE w4f w4_least(w4f a, w4f b) { return w4_pick(b < a, b, a); }
INLINE w4f w4_greatest(w4f a, w4f b) { return w4_pick(a < b, b, a); }
INLINE int w4_some(w4i yes) { return (yes[0] | yes[1] | yes[2] | yes[3]) != 0; }
INLINE w4f w4_over(w4f x) { return 1.0f / x; }
INLINE w4f w4_sqrt(w4f x) { return (w4f){s_sqrt(x[0]), s_sqrt(x[1]), s_sqrt(x[2]), s_sqrt(x[3])}; }
INLINE w4f w4_inversesqrt(w4f x) { return 1.0f / w4_sqrt(x); }
#endif

#define T w4f
#define B w4i
#define N(name) w4_##name
#include "functions.h"
#undef T
#undef B
#undef N

// --- random numbers -------------------------------------------------------------

// Sonora makes them with a sine, and asks for nearly all of them at whole
// numbers. Those are kept in tables. A table begins again where it ends (the
// places before nothing are at its end), so there is nothing to test.
// _whole is for what the translator has seen is whole.

INLINE void w4_apart(w4i v, int *a, int *b, int *c, int *d) {
#if defined(__ARM_NEON) && !defined(__aarch64__)
  __asm__("vmov %0, %1, %P2" : "=r"(*a), "=r"(*b) : "w"(vget_low_s32((int32x4_t)v)));
  __asm__("vmov %0, %1, %P2" : "=r"(*c), "=r"(*d) : "w"(vget_high_s32((int32x4_t)v)));
#else
  *a = v[0], *b = v[1], *c = v[2], *d = v[3];
#endif
}
INLINE w4f w4_from(const float *table, w4i at) {
  int a, b, c, d;
  w4_apart(at, &a, &b, &c, &d);
  return (w4f){table[a], table[b], table[c], table[d]};
}
// Two numbers from each of four places in a table, the first ones and the
// second ones together.
INLINE w4v2 w4_twos(const float *a, const float *b, const float *c, const float *d) {
#ifdef __ARM_NEON
  const float32x4x2_t both = vuzpq_f32(vcombine_f32(vld1_f32(a), vld1_f32(b)), vcombine_f32(vld1_f32(c), vld1_f32(d)));
  return (w4v2){(w4f)both.val[0], (w4f)both.val[1]};
#else
  return (w4v2){{a[0], b[0], c[0], d[0]}, {a[1], b[1], c[1], d[1]}};
#endif
}

// For what is not whole, and so in no table: two numbers made without a sine.
static __attribute__((noinline, unused)) w4v2 w4_alike(w4f x, w4f y) {
  x = w4_mod(x, w4(149.0f)), y = w4_mod(y, w4(149.0f));
  w4f a = x * 0.1031f, b = y * 0.1031f;
  a -= w4_floor(a), b -= w4_floor(b);
  const w4f d = a * (b + 33.33f) + b * (a + 33.33f) + a * (a + 33.33f);
  // (In this order: the sums are large, and their last digits show.)
  a += d, b += d;
  const w4f p = (a + b) * a, q = (a + a) * b;
  return (w4v2){p - w4_floor(p), q - w4_floor(q)};
}
INLINE w4i w4_broken(w4f x) { return x != w4_number(w4_whole(x)); }

INLINE w4f w4_hash1_whole(const struct stage *stage, w4f n) { return w4_from(stage->firsts, w4_whole(n) & (FIRSTS - 1)); }
INLINE w4f w4_hash1(const struct stage *stage, w4f n) {
  const w4f kept = w4_hash1_whole(stage, n);
  const w4i broken = w4_broken(n);
  if (!RARE(w4_some(broken))) return kept;
  const w4f n1 = w4_mod(n, w4(719.0f));
  // (Its own round is another one: within it, the rest is as for a place.)
  w4f a = n1 * 0.1031f;
  a -= w4_floor(a);
  const w4f e = a * (a + 33.33f), d = e + e + e;
  a += d;
  const w4f p = (a + a) * a;
  return w4_pick(broken, p - w4_floor(p), kept);
}

INLINE w4i w4_corner(w4i x, w4i y) {
  const w4i row = y & (PLACES - 1);
  return (row << 8) + (row << 6) + (x & (PLACES - 1));
}
INLINE w4f w4_hash2_whole(const struct stage *stage, w4f x, w4f y) { return w4_from(stage->corners, w4_corner(w4_whole(x), w4_whole(y))); }
INLINE w4f w4_hash2(const struct stage *stage, w4f x, w4f y) {
  const w4f kept = w4_hash2_whole(stage, x, y);
  const w4i broken = w4_broken(x) | w4_broken(y);
  return RARE(w4_some(broken)) ? w4_pick(broken, w4_alike(x, y).x, kept) : kept;
}
INLINE w4v2 w4_hash22_whole(const struct stage *stage, w4f x, w4f y) {
  int a, b, c, d;
  w4_apart(((w4_whole(y) & (PLACES - 1)) << 8) + (w4_whole(x) & (PLACES - 1)), &a, &b, &c, &d);
  const float *pairs = stage->pairs;
  return w4_twos(pairs + 2 * a, pairs + 2 * b, pairs + 2 * c, pairs + 2 * d);
}
INLINE w4v2 w4_hash22(const struct stage *stage, w4f x, w4f y) {
  const w4v2 kept = w4_hash22_whole(stage, x, y);
  const w4i broken = w4_broken(x) | w4_broken(y);
  if (!RARE(w4_some(broken))) return kept;
  const w4v2 made = w4_alike(x, y);
  return (w4v2){w4_pick(broken, made.x, kept.x), w4_pick(broken, made.y, kept.y)};
}

// (One is asked for once a frame, or once a row.)
INLINE float s_hash1(const struct stage *stage, float n) { return w4_hash1(stage, w4(n))[0]; }
INLINE float s_hash2(const struct stage *stage, float x, float y) { return w4_hash2(stage, w4(x), w4(y))[0]; }
INLINE sv2 s_hash22(const struct stage *stage, float x, float y) { const w4v2 both = w4_hash22(stage, w4(x), w4(y)); return (sv2){both.x[0], both.y[0]}; }
#define s_hash1_whole s_hash1
#define s_hash2_whole s_hash2
#define s_hash22_whole s_hash22

// --- noise -----------------------------------------------------------------------

// Between nothing and one: a value at each corner of a grid, eased between.
INLINE w4f w4_noise(const struct stage *stage, w4f x, w4f y) {
  w4i i = w4_whole(x), j = w4_whole(y);
  i += x < w4_number(i), j += y < w4_number(j);
  const w4f fx = x - w4_number(i), fy = y - w4_number(j);
  const w4f ux = fx * fx * fx * (fx * (fx * 6.0f - 15.0f) + 10.0f), uy = fy * fy * fy * (fy * (fy * 6.0f - 15.0f) + 10.0f);
  int p, q, r, s;
  w4_apart(w4_corner(i, j), &p, &q, &r, &s);
  // (The table has one more each way than comes round.)
  const float *top = stage->corners, *low = top + CORNERS;
  const w4v2 a = w4_twos(top + p, top + q, top + r, top + s), b = w4_twos(low + p, low + q, low + r, low + s);
  const w4f above = a.x + (a.y - a.x) * ux, below = b.x + (b.y - b.x) * ux;
  return above + (below - above) * uy;
}
INLINE float s_noise(const struct stage *stage, float x, float y) { return w4_noise(stage, w4(x), w4(y))[0]; }

// The same at a few sizes laid over each other, each turned a little so
// that the grid never shows.
#define LAYERS(type, noise, sizes, whole) \
  type v = noise(stage, x, y) * 0.5f; \
  float a = 0.25f; \
  for (int i = 1; i < sizes; i++, a *= 0.5f) { \
    const type was = x; \
    x = 1.6f * x - 1.2f * y + 11.3f, y = 1.2f * was + 1.6f * y + 11.3f; \
    v += a * noise(stage, x, y); \
  } \
  return v * (1.0f / whole);
static __attribute__((unused)) w4f w4_fbm(const struct stage *restrict stage, w4f x, w4f y) { LAYERS(w4f, w4_noise, 5, 0.96875f) }
static __attribute__((unused)) w4f w4_fbm3(const struct stage *restrict stage, w4f x, w4f y) { LAYERS(w4f, w4_noise, 3, 0.875f) }
static __attribute__((unused)) float s_fbm(const struct stage *restrict stage, float x, float y) { LAYERS(float, s_noise, 5, 0.96875f) }
static __attribute__((unused)) float s_fbm3(const struct stage *restrict stage, float x, float y) { LAYERS(float, s_noise, 3, 0.875f) }

// --- the colors, and what plays -------------------------------------------------

// Somewhere of the day's own in a field of noise: the same day, the same place.
INLINE sv2 s_own(const struct stage *stage, float k) { return (sv2){37.0f * s_hash1(stage, stage->seed + k), 37.0f * s_hash1(stage, stage->seed * 1.37f + k + 4.1f)}; }
INLINE w4v2 w4_own(const struct stage *stage, w4f k) {
  const sv2 a = s_own(stage, k[0]), b = s_own(stage, k[1]), c = s_own(stage, k[2]), d = s_own(stage, k[3]);
  return (w4v2){{a.x, b.x, c.x, d.x}, {a.y, b.y, c.y, d.y}};
}

INLINE sv3 s_pal(const struct stage *stage, float i) {
  const float *c = i < 0.5f ? stage->c0 : i < 1.5f ? stage->c1 : i < 2.5f ? stage->c2 : i < 3.5f ? stage->c3 : i < 4.5f ? stage->c4 : stage->c5;
  return (sv3){c[0], c[1], c[2]};
}
INLINE w4v3 w4_pal(const struct stage *stage, w4f i) {
  const sv3 a = s_pal(stage, i[0]), b = s_pal(stage, i[1]), c = s_pal(stage, i[2]), d = s_pal(stage, i[3]);
  return (w4v3){{a.x, b.x, c.x, d.x}, {a.y, b.y, c.y, d.y}, {a.z, b.z, c.z, d.z}};
}

// A square of colors, read as a graphics card reads one: smoothly between
// its points, and no further than its edges.
INLINE sv3 square_at(const float *px, int side, float u, float v) {
  const float x = u * side - 0.5f, y = v * side - 0.5f;
  const float fi = s_floor(x), fj = s_floor(y);
  const float fx = x - fi, fy = y - fj;
  const int i = (int)fi, j = (int)fj;
#define WITHIN(n) ((n) < 0 ? 0 : (n) >= side ? side - 1 : (n))
  const float *top = px + 3 * side * WITHIN(j), *low = px + 3 * side * WITHIN(j + 1);
  const int l = 3 * WITHIN(i), r = 3 * WITHIN(i + 1);
#undef WITHIN
#define AT(n) ((top[l + n] + (top[r + n] - top[l + n]) * fx) * (1.0f - fy) + (low[l + n] + (low[r + n] - low[l + n]) * fx) * fy)
  return (sv3){AT(0), AT(1), AT(2)};
#undef AT
}
INLINE w4v3 squares_at(const float *px, int side, w4f u, w4f v) {
  const sv3 a = square_at(px, side, u[0], v[0]), b = square_at(px, side, u[1], v[1]), c = square_at(px, side, u[2], v[2]), d = square_at(px, side, u[3], v[3]);
  return (w4v3){{a.x, b.x, c.x, d.x}, {a.y, b.y, c.y, d.y}, {a.z, b.z, c.z, d.z}};
}

// The cover as a field of color, read so smoothly that it is no longer a
// picture. u and v run from nothing to one.
static __attribute__((unused)) w4v3 w4_coverAt(const struct stage *restrict stage, w4f u, w4f v) {
  w4f x = w4_part(u) * 31.0f + 1.0f, y = w4_part(v) * 31.0f + 1.0f;
  const w4f i = w4_floor(x), j = w4_floor(y);
  x -= i, y -= j;
  x = x * x * (3.0f - 2.0f * x), y = y * y * (3.0f - 2.0f * y);
  const w4v3 c = squares_at(stage->cover, COVER, (i + x - 0.5f) * (1.0f / 32.0f), (j + y - 0.5f) * (1.0f / 32.0f));
  const w4f light = w4(2.2f);
  return (w4v3){w4_pow(c.x, light), w4_pow(c.y, light), w4_pow(c.z, light)};
}
// The cover itself, as light, met past its edges by its own mirror image.
// k: how far it has taken the place of the one before it.
static __attribute__((unused)) w4v3 w4_sleeveMix(const struct stage *restrict stage, w4f u, w4f v, w4f k) {
  const w4f two = w4(2.0f);
  u = 1.0f - w4_abs(w4_mod(u, two) - 1.0f), v = 1.0f - w4_abs(w4_mod(v, two) - 1.0f);
  w4v3 c = squares_at(stage->sleeve, SLEEVE, u, v);
  if (w4_some(k < 0.999f)) {
    const w4v3 was = squares_at(stage->sleeveWas, SLEEVE, u, v);
    c.x = was.x + (c.x - was.x) * k, c.y = was.y + (c.y - was.y) * k, c.z = was.z + (c.z - was.z) * k;
  }
  const w4f light = w4(2.2f);
  return (w4v3){w4_pow(c.x, light), w4_pow(c.y, light), w4_pow(c.z, light)};
}
// Lit to sit within a dark style's bound, as the field of color is.
INLINE w4v3 w4_sleeveAt(const struct stage *stage, w4f u, w4f v) {
  const w4v3 c = w4_sleeveMix(stage, u, v, w4(stage->coverLook[1]));
  return (w4v3){c.x * stage->coverLook[0], c.y * stage->coverLook[0], c.z * stage->coverLook[0]};
}
// With its own light brought up to full: an ink to print with.
INLINE w4v3 w4_sleeveInk(const struct stage *stage, w4f u, w4f v) {
  const w4v3 c = w4_sleeveMix(stage, u, v, w4(stage->coverLook[1]));
  return (w4v3){w4_part(c.x * stage->coverLook[2]), w4_part(c.y * stage->coverLook[2]), w4_part(c.z * stage->coverLook[2])};
}
#define ONE_OF(v) (sv3){(v).x[0], (v).y[0], (v).z[0]}
INLINE sv3 s_coverAt(const struct stage *stage, float u, float v) { const w4v3 c = w4_coverAt(stage, w4(u), w4(v)); return ONE_OF(c); }
INLINE sv3 s_sleeveMix(const struct stage *stage, float u, float v, float k) { const w4v3 c = w4_sleeveMix(stage, w4(u), w4(v), w4(k)); return ONE_OF(c); }
INLINE sv3 s_sleeveAt(const struct stage *stage, float u, float v) { const w4v3 c = w4_sleeveAt(stage, w4(u), w4(v)); return ONE_OF(c); }
INLINE sv3 s_sleeveInk(const struct stage *stage, float u, float v) { const w4v3 c = w4_sleeveInk(stage, w4(u), w4(v)); return ONE_OF(c); }

// How far a point is outside a cover (within it, less than nothing), with
// its corners rounded and `more` added all round.
#define EDGE(type, f) \
  const type dx = f##_abs(x - ax) - (ar + more - 10.0f), dy = f##_abs(y - ay) - (ar + more - 10.0f); \
  const type ox = f##_max(dx, f##_all(0.0f)), oy = f##_max(dy, f##_all(0.0f)); \
  return f##_sqrt(ox * ox + oy * oy) + f##_min(f##_max(dx, dy), f##_all(0.0f)) - 10.0f;
INLINE w4f w4_edgeOf(const struct stage *stage, w4f x, w4f y, w4f ax, w4f ay, w4f ar, w4f aw, w4f more) { (void)stage, (void)aw; EDGE(w4f, w4) }
INLINE float s_edgeOf(const struct stage *stage, float x, float y, float ax, float ay, float ar, float aw, float more) { (void)stage, (void)aw; EDGE(float, s) }
INLINE w4f w4_coverEdge(const struct stage *stage, w4f x, w4f y, w4f more) { const float *a = stage->art; return w4_edgeOf(stage, x, y, w4(a[0]), w4(a[1]), w4(a[2]), w4(a[3]), more); }
INLINE float s_coverEdge(const struct stage *stage, float x, float y, float more) { const float *a = stage->art; return s_edgeOf(stage, x, y, a[0], a[1], a[2], a[3], more); }

// A photograph in shades of gray that goes round from its right edge to its
// left, at a level of softness: nothing for the picture itself, and half as
// sharp for each more.
static __attribute__((noinline, unused)) float gray_at(const struct stage *stage, float u, float v, float level) {
  if (!stage->photoLevels) return 0.0f;
  level = s_min(s_max(level, 0.0f), stage->photoLevels - 1);
  const int first = (int)level;
  float out = 0.0f, share = 1.0f - (level - first);
  for (int n = first; n < first + 2 && n < stage->photoLevels; n++, share = 1.0f - share) {
    if (share <= 0.0f) continue;
    const struct photo *photo = &stage->photos[n];
    const float x = (u - s_floor(u)) * photo->w - 0.5f, y = v * photo->h - 0.5f;
    const float fi = s_floor(x), fj = s_floor(y);
    const float fx = x - fi, fy = y - fj;
    const int i = (int)fi, l = i < 0 ? i + photo->w : i, r = i + 1 >= photo->w ? i + 1 - photo->w : i + 1;
    int j = (int)fj, k = j + 1;
    j = j < 0 ? 0 : j >= photo->h ? photo->h - 1 : j, k = k < 0 ? 0 : k >= photo->h ? photo->h - 1 : k;
    const uint8_t *top = photo->px + j * photo->w, *low = photo->px + k * photo->w;
    out += share * ((top[l] * (1.0f - fx) + top[r] * fx) * (1.0f - fy) + (low[l] * (1.0f - fx) + low[r] * fx) * fy);
  }
  return out * (1.0f / 255.0f);
}
INLINE sv4 s_photo_soft(const struct stage *stage, float u, float v, float bias) { const float g = gray_at(stage, u, v, stage->photoLod + bias); return (sv4){g, g, g, 1.0f}; }
// How soft a photograph is read is worked out as a graphics card does it, by
// how far apart in it two points beside each other come out.
static __attribute__((noinline, unused)) float softness(const struct stage *stage, w4f u, w4f v) {
  if (!stage->photoLevels) return 0.0f;
  float x = s_abs(u[1] - u[0]), y = s_abs(v[1] - v[0]);
  const float x2 = s_abs(u[3] - u[2]), y2 = s_abs(v[3] - v[2]);
  x = s_min(x, s_abs(x - 1.0f)), x = s_min(x, s_min(x2, s_abs(x2 - 1.0f)));
  y = s_min(y, y2);
  const float far = s_max(x * stage->photos[0].w, y * stage->photos[0].h);
  return far > 1.0f && far < 4096.0f ? s_log2(far) : 0.0f;
}
INLINE w4v4 w4_photo_soft(const struct stage *stage, w4f u, w4f v, w4f bias) {
  const float lod = s_max(softness(stage, u, v), stage->photoLod);
  const w4f g = {gray_at(stage, u[0], v[0], lod + bias[0]), gray_at(stage, u[1], v[1], lod + bias[1]), gray_at(stage, u[2], v[2], lod + bias[2]), gray_at(stage, u[3], v[3], lod + bias[3])};
  return (w4v4){g, g, g, w4(1.0f)};
}
INLINE sv4 s_photo(const struct stage *stage, float u, float v) { return s_photo_soft(stage, u, v, 0.0f); }
INLINE w4v4 w4_photo(const struct stage *stage, w4f u, w4f v) { return w4_photo_soft(stage, u, v, w4(0.0f)); }

// --- finishing (pictures.js, FOOT) ---------------------------------------------

// Rings that go out from a cover while the music plays: a broad soft swell,
// two in sight at a time, gone within a hand's width.
static __attribute__((noinline, unused)) w4f w4_rings(const struct stage *restrict stage, w4f x, float y, const float *art, float circle) {
  const float large = s_smoothstep(84.0f, 150.0f, art[2]);
  const float round = s_max(circle, 0.5f * large);
  const w4f edge = w4_edgeOf(stage, x, w4(y), w4(art[0]), w4(art[1]), w4(art[2]), w4(art[3]), w4(0.0f));
  const w4f dx = x - art[0];
  const float dy = y - art[1];
  const w4f d = edge + (w4_sqrt(dx * dx + dy * dy) - art[2] * 1.16f - edge) * round;
  w4f swell = 0.5f + 0.5f * w4_sin((d - stage->time * 12.0f) * (1.0f / 15.0f));
  swell *= swell, swell *= swell;
  return art[3] * (1.0f - 0.3f * large) * swell * w4_exp(-w4_max(d, w4(0.0f)) * (1.0f / 58.0f)) * w4_smoothstep(w4(5.0f), w4(34.0f), d);
}

INLINE void w4_finish(const struct stage *restrict stage, w4v3 col, w4v3 light, w4f x, float y, uint8_t *restrict rgba, int n) {
  const w4f none = w4(0.0f);
  col.x = w4_max(col.x, none), col.y = w4_max(col.y, none), col.z = w4_max(col.z, none);
  // (The light on the lens's rim, which is there too in Sonora, goes with
  // the arc instead.)
  const float strength = stage->look[1] * stage->page[2];
  if (RARE(strength > 1e-4f)) {
    w4f rings = none;
    if (stage->art[3] > 1e-4f) rings += w4_rings(stage, x, y, stage->art, 0.0f);
    if (stage->ring[3] > 1e-4f) rings += 0.7f * w4_rings(stage, x, y, stage->ring, 1.0f);
    rings *= strength;
    col.x += rings * stage->rim[0], col.y += rings * stage->rim[1], col.z += rings * stage->rim[2];
  }
  // The bound of lightness: no lighter than the style's most on a dark
  // screen, no darker than its least on a light one, coming up to it gently.
  const w4f l = 0.2126f * col.x + 0.7152f * col.y + 0.0722f * col.z;
  const int day = stage->look[3] >= 0.5f;
  const float most = day ? 1.0f - stage->look[0] : stage->look[0], knee = 0.55f * most;
  const w4f far = day ? 1.0f - l : l;
  const w4i past = far > knee;
  if (w4_some(past)) {
    const w4f held = knee + (most - knee) * (1.0f - w4_exp((knee - far) * (1.0f / (most - knee))));
    const w4f k = w4_pick(past, held * w4_over(far), w4(1.0f));
    if (day) col.x = 1.0f - (1.0f - col.x) * k, col.y = 1.0f - (1.0f - col.y) * k, col.z = 1.0f - (1.0f - col.z) * k;
    else col.x *= k, col.y *= k, col.z *= k;
  }
  const w4i r = w4_whole(w4_part(col.x + light.x) * SHOWN + 0.5f), g = w4_whole(w4_part(col.y + light.y) * SHOWN + 0.5f), b = w4_whole(w4_part(col.z + light.z) * SHOWN + 0.5f);
  const uint8_t *shown = stage->shown;
  int at[12];
  w4_apart(r, at, at + 1, at + 2, at + 3), w4_apart(g, at + 4, at + 5, at + 6, at + 7), w4_apart(b, at + 8, at + 9, at + 10, at + 11);
  for (int i = 0; i < 4 && i < n; i++) rgba[4 * i] = shown[at[i]], rgba[4 * i + 1] = shown[at[4 + i]], rgba[4 * i + 2] = shown[at[8 + i]];
}

// A row of points, from (x, y) on, `step` apart.
#define ROW(point) \
  for (int i = 0; i < n; i += 4) { \
    const w4f across = x + step * (w4f){i, i + 1, i + 2, i + 3}; \
    w4v3 light; \
    const w4v3 col = point(stage, frame, across, y, &light); \
    w4_finish(stage, col, light, across, y, rgba + 4 * i, n - i); \
  }

#endif
