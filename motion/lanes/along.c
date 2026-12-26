// SPDX-License-Identifier: AGPL-3.0-only

// What the pictures written by hand, which are Rust, want of a whole row at
// once, worked out four points at a time (../src/along.rs says what each is).

#include "eights.h"

// Four numbers, or as many as are left of a row.
INLINE w4f w4_load(const float *v, int left) {
  w4f four = {0};
  if (RARE(left < 4)) memcpy(&four, v, sizeof(float) * left);
  else memcpy(&four, v, sizeof four);
  return four;
}
INLINE void w4_keep(float *v, w4f four, int left) { memcpy(v, &four, RARE(left < 4) ? sizeof(float) * left : sizeof four); }

// And of the three numbers of each point.
INLINE w4v3 w4_threes(const float *v, int left) {
  float last[12] = {0};
  if (RARE(left < 4)) memcpy(last, v, sizeof(float) * 3 * left), v = last;
#ifdef __ARM_NEON
  const float32x4x3_t all = vld3q_f32(v);
  return (w4v3){(w4f)all.val[0], (w4f)all.val[1], (w4f)all.val[2]};
#else
  return (w4v3){{v[0], v[3], v[6], v[9]}, {v[1], v[4], v[7], v[10]}, {v[2], v[5], v[8], v[11]}};
#endif
}
INLINE void w4_keep_threes(float *v, w4v3 all, int left) {
  float last[12], *to = RARE(left < 4) ? last : v;
#ifdef __ARM_NEON
  const float32x4x3_t of = {{(float32x4_t)all.x, (float32x4_t)all.y, (float32x4_t)all.z}};
  vst3q_f32(to, of);
#else
  for (int i = 0; i < 4; i++) to[3 * i] = all.x[i], to[3 * i + 1] = all.y[i], to[3 * i + 2] = all.z[i];
#endif
  if (RARE(left < 4)) memcpy(v, last, sizeof(float) * 3 * left);
}

#define EACH for (int i = 0; i < n; i += 4)
// The places along a line: from (x, y) on, (dx, dy) apart.
#define PLACE const w4f nth = (w4f){i, i + 1, i + 2, i + 3}, px = x + dx * nth, py = y + dy * nth

#define FIELD(name, of) \
  void sonora_##name(const struct stage *restrict stage, float x, float y, float dx, float dy, int n, float *restrict out) { \
    EACH { PLACE; w4_keep(out + i, of(stage, px, py), n - i); } \
  }
FIELD(noise, w4_noise)
FIELD(fbm, w4_fbm)
FIELD(fbm3, w4_fbm3)

// The same at places of their own, each so many times as far out, and so far
// on from there.
#define FIELD_BY(name, of) \
  void sonora_##name##_by(const struct stage *restrict stage, const float *restrict x, const float *restrict y, const float *restrict size, const float *restrict on, int n, float *restrict out) { \
    const float wide = size[0], high = size[1], across = on[0], down = on[1]; \
    EACH { w4_keep(out + i, of(stage, w4_load(x + i, n - i) * wide + across, w4_load(y + i, n - i) * high + down), n - i); } \
  }
FIELD_BY(noise, w4_noise)
FIELD_BY(fbm, w4_fbm)
FIELD_BY(fbm3, w4_fbm3)

// Numbers given for one place in `every` (one, two, or a number of fours),
// so much of each, added to what is at all of them, evenly between.
INLINE void w4_spread(const float *restrict few, int every, float much, int n, float *restrict to) {
  if (every == 1) {
    EACH w4_keep(to + i, w4_load(to + i, n - i) + much * w4_load(few + i, n - i), n - i);
    return;
  }
  if (every == 2) {
    const float half = 0.5f * much;
    EACH {
      const float *f = few + i / 2;
      w4_keep(to + i, w4_load(to + i, n - i) + half * (w4f){f[0] + f[0], f[0] + f[1], f[1] + f[1], f[1] + f[2]}, n - i);
    }
    return;
  }
  const float over = 1.0f / every;
  for (int k = 0, at = 0; at < n; k++, at += every) {
    const float on = (few[k + 1] - few[k]) * over * much;
    w4f v = few[k] * much + on * (w4f){0, 1, 2, 3};
    const w4f four = w4(4.0f * on);
    for (int i = at; i < at + every && i < n; i += 4, v += four) w4_keep(to + i, w4_load(to + i, n - i) + v, n - i);
  }
}
void sonora_between(const float *restrict few, int every, int n, float *restrict out) {
  memset(out, 0, sizeof(float) * n);
  w4_spread(few, every, 1.0f, n, out);
}

// Numbers given for one place in `every` (which is two to the power of
// something), added to what is at all of them, evenly between.
INLINE void w8_spread(const int16_t *restrict few, int every, int n, int16_t *restrict to) {
#define ADD(i, v) w8_keep(to + (i), w8_load(to + (i)) + (v))
  if (every == 1) {
    for (int i = 0; i < n; i += 8) ADD(i, w8_load(few + i));
  } else if (every == 2) {
    for (int i = 0; i < n; i += 16, few += 8) {
      const w8i a = w8_load(few), b = w8_load(few + 1), half = a + ((b - a) >> 1);
#ifdef __ARM_NEON
      const int16x8x2_t both = vzipq_s16(Q16(a), Q16(half));
      ADD(i, (w8i)both.val[0]);
      ADD(i + 8, (w8i)both.val[1]);
#else
      ADD(i, ((w8i){a[0], half[0], a[1], half[1], a[2], half[2], a[3], half[3]}));
      ADD(i + 8, ((w8i){a[4], half[4], a[5], half[5], a[6], half[6], a[7], half[7]}));
#endif
    }
  } else if (every == 4) {
    const w8i part = {0, 8192, 16384, 24576, 0, 8192, 16384, 24576};
    for (int i = 0; i < n; i += 8, few += 2) {
      const int16_t a = few[0], b = few[1], on = b - a, next = few[2] - b;
      ADD(i, ((w8i){a, a, a, a, b, b, b, b}) + w8_times((w8i){on, on, on, on, next, next, next, next}, part));
    }
  } else {
    const w8i part = {0, 4096, 8192, 12288, 16384, 20480, 24576, 28672};
    const int eights = every / 8;
    for (int i = 0; i < n; i += every, few++) {
      const int way = few[1] - few[0];
      w8i v = w8(few[0]) + (eights == 1 ? w8_times_by(part, (int16_t)way) : w8_times_by(part, (int16_t)(way / eights)));
      const w8i on = w8(way / eights);
      for (int k = 0; k < eights && i + 8 * k < n; k++, v += on) ADD(i + 8 * k, v);
    }
  }
#undef ADD
}

// Where a place is in noise's grid: which corner, of those that come round,
// and so many 65536ths on from there.
INLINE uint32_t in_grid(float x) {
  const int whole = (int)x - (x < 0.0f);
  return ((uint32_t)whole << 16) + (uint32_t)(int)((x - (float)whole) * 65536.0f);
}

// Noise of so many sizes along a line, worked out eight places at a time.
// Where the places lie close together, each size is worked out at as few of
// them as it takes, the fainter ones less exactly, and lies evenly between.
void sonora_soft(const uint32_t *restrict four, int sizes, float x, float y, float dx, float dy, int n, float *restrict out) {
  enum { MOST = 256 };
  const struct easing ease = w8_easing();
  float whole = 0.0f;
  for (int k = 0; k < sizes; k++) whole = 0.5f * whole + 0.5f;
  for (int from = 0; from < n; from += MOST, x += MOST * dx, y += MOST * dy, out += MOST) {
    const int left = n - from < MOST ? n - from : MOST;
    int16_t all[MOST + 32], few[MOST + 32];
    memset(all, 0, sizeof(int16_t) * (left + 16));
    float px = x, py = y, on = dx, down = dy, much = 0.5f / whole;
    for (int size = 0; size < sizes; size++, much *= 0.5f) {
      const float far = s_greatest(on < 0.0f ? -on : on, down < 0.0f ? -down : down) * s_sqrt(much);
      int every = 1;
      while (every < 64 && far * every < 0.05f) every *= 2;
      const int places = every == 1 ? left : (left - 1) / every + 3;
      const uint32_t sx = (uint32_t)(int)(on * every * 65536.0f), sy = (uint32_t)(int)(down * every * 65536.0f);
      const uint32_t ax = in_grid(px), ay = in_grid(py);
      const int16_t k = P15(s_least(much, 32767.0f / 32768.0f));
#ifdef __ARM_NEON
      const uint32x4_t nth = {0, 1, 2, 3}, more_x = vdupq_n_u32(8 * sx), more_y = vdupq_n_u32(8 * sy);
      uint32x4_t x0 = vmlaq_n_u32(vdupq_n_u32(ax), nth, sx), y0 = vmlaq_n_u32(vdupq_n_u32(ay), nth, sy);
      uint32x4_t x1 = vaddq_u32(x0, vdupq_n_u32(4 * sx)), y1 = vaddq_u32(y0, vdupq_n_u32(4 * sy));
      for (int i = 0; i < places; i += 8) {
        const w8u gx = (w8u)vcombine_u16(vshrn_n_u32(x0, 8), vshrn_n_u32(x1, 8)), gy = (w8u)vcombine_u16(vshrn_n_u32(y0, 8), vshrn_n_u32(y1, 8));
        w8_keep(few + i, w8_times_by(w8_noise(four, ease, gx, gy), k));
        x0 = vaddq_u32(x0, more_x), x1 = vaddq_u32(x1, more_x), y0 = vaddq_u32(y0, more_y), y1 = vaddq_u32(y1, more_y);
      }
#else
      for (int i = 0; i < places; i += 8) {
        w8u gx, gy;
        for (int j = 0; j < 8; j++) gx[j] = (uint16_t)((ax + sx * (uint32_t)(i + j)) >> 8), gy[j] = (uint16_t)((ay + sy * (uint32_t)(i + j)) >> 8);
        w8_keep(few + i, w8_times_by(w8_noise(four, ease, gx, gy), k));
      }
#endif
      w8_spread(few, every, left, all);
      const float was = px, across = on;
      px = 1.6f * px - 1.2f * py + 11.3f, py = 1.2f * was + 1.6f * py + 11.3f;
      on = 1.6f * on - 1.2f * down, down = 1.2f * across + 1.6f * down;
    }
    for (int i = 0; i < left; i += 4) {
#ifdef __ARM_NEON
      const w4f v = (w4f)vcvtq_f32_s32(vmovl_s16(vld1_s16(all + i))) * (1.0f / ALL_NOISE);
#else
      const w4f v = (w4f){all[i], all[i + 1], all[i + 2], all[i + 3]} * (1.0f / ALL_NOISE);
#endif
      w4_keep(out + i, v, left - i);
    }
  }
}

// Random numbers for places one apart, none of them whole.
void sonora_hash2(float x, float y, int n, float *restrict out) {
  EACH { w4_keep(out + i, w4_alike(x + (w4f){i, i + 1, i + 2, i + 3}, w4(y)).x, n - i); }
}

// What a sheet of colors has along a line between two of its rows. (A number
// more is read than a color has, and one more is written for all but the
// last.)
void sonora_read(const float *restrict upper, const float *restrict lower, const float *restrict down, const float *restrict across, int n, float *restrict out) {
  int32_t at = (int32_t)(across[0] * 65536.0f);
  const int32_t on = (int32_t)(across[1] * 65536.0f);
  float part = down[0];
  const float sinks = down[1];
  for (int i = 0; i < n; i++, at += on, part += sinks) {
    const int place = 3 * (at >> 16);
    w4f a, b, c, d;
    memcpy(&a, upper + place, sizeof a), memcpy(&b, upper + place + 3, sizeof b);
    memcpy(&c, lower + place, sizeof c), memcpy(&d, lower + place + 3, sizeof d);
    a += (c - a) * part, b += (d - b) * part;
    a += (b - a) * ((float)(at & 0xffff) * (1.0f / 65536.0f));
    memcpy(out + 3 * i, &a, i + 1 < n ? 16 : 12);
  }
}

// What of each point's light is over a bound, so much of it as is given for
// every fourth point, and evenly between them.
void sonora_bright(const float *restrict col, float bound, const float *restrict much, int n, float *restrict out) {
  EACH {
    const w4v3 c = w4_threes(col + 3 * i, n - i);
    const w4f k = much[i / 4] + (much[i / 4 + 1] - much[i / 4]) * (w4f){0.0f, 0.25f, 0.5f, 0.75f};
    const w4f none = w4(0.0f);
    w4_keep_threes(out + 3 * i, (w4v3){w4_max(c.x - bound, none) * k, w4_max(c.y - bound, none) * k, w4_max(c.z - bound, none) * k}, n - i);
  }
}

// From one number on, in even steps.
void sonora_steps(float from, float on, int n, float *restrict out) {
  w4f v = from + on * (w4f){0, 1, 2, 3};
  const w4f four = w4(4.0f * on);
  EACH { w4_keep(out + i, v, n - i); v += four; }
}

// Add to a row a number that is at each point so many times what it was at
// the point before.
void sonora_fall(float first, float each, int n, float *restrict row) {
  const float two = each * each;
  w4f v = first * (w4f){1.0f, each, two, two * each};
  const w4f four = w4(two * two);
  EACH { w4_keep(row + i, w4_load(row + i, n - i) + v, n - i); v *= four; }
}

// Multiply one row by another.
void sonora_by(const float *restrict much, int n, float *restrict row) {
  EACH w4_keep(row + i, w4_load(row + i, n - i) * w4_load(much + i, n - i), n - i);
}

// Fill a row with the sum of a color and as much of four others as there is
// of each at every point, all of it so many times, over a ground.
void sonora_sum(float *restrict col, const float *restrict ground, const float *restrict times, const float *restrict colors, const float *restrict a, const float *restrict b,
                const float *restrict c, const float *restrict d, int n) {
  EACH {
    const w4f k[4] = {w4_load(a + i, n - i), w4_load(b + i, n - i), w4_load(c + i, n - i), w4_load(d + i, n - i)}, all = w4_load(times + i, n - i);
    w4f to[3];
    for (int j = 0; j < 3; j++) to[j] = ground[j] + all * (colors[j] + colors[3 + j] * k[0] + colors[6 + j] * k[1] + colors[9 + j] * k[2] + colors[12 + j] * k[3]);
    w4_keep_threes(col + 3 * i, (w4v3){to[0], to[1], to[2]}, n - i);
  }
}

void sonora_far(float x, float y, float dx, float dy, int n, float *restrict out) { EACH { PLACE; w4_keep(out + i, w4_sqrt(px * px + py * py), n - i); } }
void sonora_round(float x, float y, float dx, float dy, int n, float *restrict out) { EACH { PLACE; w4_keep(out + i, w4_atan2(py, px), n - i); } }

#define OF(name, of) \
  void sonora_##name(int n, float *restrict v) { \
    EACH { const w4f x = w4_load(v + i, n - i); w4_keep(v + i, of, n - i); } \
  }
OF(sin, w4_sin(x))
OF(cos, w4_cos(x))
OF(exp, w4_exp(x))
OF(sqrt, w4_sqrt(x))
void sonora_smooth(float low, float high, int n, float *restrict v) {
  const float over = 1.0f / (high - low);
  EACH { const w4f x = w4_part((w4_load(v + i, n - i) - low) * over); w4_keep(v + i, x * x * (3.0f - 2.0f * x), n - i); }
}

void sonora_lay(float *restrict col, const float *restrict color, const float *restrict much, int n) {
  EACH {
    const w4v3 was = w4_threes(col + 3 * i, n - i);
    const w4f k = w4_load(much + i, n - i);
    w4_keep_threes(col + 3 * i, (w4v3){was.x + (color[0] - was.x) * k, was.y + (color[1] - was.y) * k, was.z + (color[2] - was.z) * k}, n - i);
  }
}
void sonora_add(float *restrict col, const float *restrict color, const float *restrict much, int n) {
  EACH {
    const w4v3 was = w4_threes(col + 3 * i, n - i);
    const w4f k = w4_load(much + i, n - i);
    w4_keep_threes(col + 3 * i, (w4v3){was.x + color[0] * k, was.y + color[1] * k, was.z + color[2] * k}, n - i);
  }
}
// The same with two colors, and how much there is of each.
void sonora_add_two(float *restrict col, const float *restrict colors, const float *restrict one, const float *restrict two, int n) {
  EACH {
    const w4v3 was = w4_threes(col + 3 * i, n - i);
    const w4f a = w4_load(one + i, n - i), b = w4_load(two + i, n - i);
    w4_keep_threes(col + 3 * i, (w4v3){was.x + colors[0] * a + colors[3] * b, was.y + colors[1] * a + colors[4] * b, was.z + colors[2] * a + colors[5] * b}, n - i);
  }
}

// What lies evenly between colors given for every fourth or every eighth
// point: fill a row with it, or add it to one.
#define SHADE(name, was) \
void name(float *restrict col, const float *restrict few, int every, int n) { \
  const w4f nth = w4(1.0f / every) * (w4f){0, 1, 2, 3}; \
  for (int i = 0; i < n; i += every, few += 3) { \
    const float x = few[3] - few[0], y = few[4] - few[1], z = few[5] - few[2]; \
    w4v3 here = {few[0] + x * nth, few[1] + y * nth, few[2] + z * nth}; \
    for (int j = i; j < i + every && j < n; j += 4) { \
      const w4v3 to = was; \
      w4_keep_threes(col + 3 * j, (w4v3){to.x + here.x, to.y + here.y, to.z + here.z}, n - j); \
      here = (w4v3){here.x + 0.5f * x, here.y + 0.5f * y, here.z + 0.5f * z}; \
    } \
  } \
}
SHADE(sonora_shade, ((w4v3){w4(0), w4(0), w4(0)}))
SHADE(sonora_shine, w4_threes(col + 3 * j, n - j))

void sonora_times(float *restrict col, const float *restrict much, int n) {
  EACH {
    const w4v3 was = w4_threes(col + 3 * i, n - i);
    const w4f k = w4_load(much + i, n - i);
    w4_keep_threes(col + 3 * i, (w4v3){was.x * k, was.y * k, was.z * k}, n - i);
  }
}

// The noise along a line in whole numbers, eight places at a time: from
// (x, y) on, (dx, dy) apart, 1 << 24 to the way from one corner to the next.
typedef uint32_t w4u __attribute__((vector_size(16)));
#ifdef __ARM_NEON
INLINE w8u w8_upper(w4u a, w4u b) { return (w8u)vcombine_u16(vshrn_n_u32((uint32x4_t)a, 16), vshrn_n_u32((uint32x4_t)b, 16)); }
#else
INLINE w8u w8_upper(w4u a, w4u b) { return (w8u){a[0] >> 16, a[1] >> 16, a[2] >> 16, a[3] >> 16, b[0] >> 16, b[1] >> 16, b[2] >> 16, b[3] >> 16}; }
#endif
void sonora_noise_whole(const uint32_t *restrict four, uint32_t x, uint32_t y, uint32_t dx, uint32_t dy, int n, int16_t *restrict out) {
  const struct easing ease = w8_easing();
  const w4u nth = {0, 1, 2, 3}, on_x = (w4u){dx, dx, dx, dx} * 4, on_y = (w4u){dy, dy, dy, dy} * 4;
  w4u px = x + dx * nth, py = y + dy * nth;
  for (; n > 0; n -= 8, out += 8) {
    const w4u qx = px + on_x, qy = py + on_y;
    const w8i of = w8_noise(four, ease, w8_upper(px, qx), w8_upper(py, qy));
    if (RARE(n < 8)) memcpy(out, &of, sizeof(int16_t) * n);
    else w8_keep(out, of);
    px = qx + on_x, py = qy + on_y;
  }
}

// The same at places that are not along a line, whole eights of them.
void sonora_noise_each(const uint32_t *restrict four, const uint32_t *restrict x, const uint32_t *restrict y, int n, int16_t *restrict out) {
  const struct easing ease = w8_easing();
  for (int i = 0; i < n; i += 8) {
    w4u at[4];
    memcpy(at, x + i, 32), memcpy(at + 2, y + i, 32);
    w8_keep(out + i, w8_noise(four, ease, w8_upper(at[0], at[1]), w8_upper(at[2], at[3])));
  }
}

// The same at a few sizes laid over each other, each turned a little: for
// each size where its line begins, how far on the next place is, how far both
// ways a place is moved for each of what `aside` has there (if it is given),
// and how much of it there is.
struct size { uint32_t x, y, dx, dy; int16_t aside_x, aside_y, much, none; };
INLINE w4u w4_aside(w4u at, const int16_t *aside, int16_t by) {
#ifdef __ARM_NEON
  return (w4u)vmlal_n_s16((int32x4_t)at, vld1_s16(aside), by);
#else
  return at + (w4u){(uint32_t)(aside[0] * by), (uint32_t)(aside[1] * by), (uint32_t)(aside[2] * by), (uint32_t)(aside[3] * by)};
#endif
}
void sonora_sizes_whole(const uint32_t *restrict four, const struct size *restrict sizes, int many, const int16_t *restrict aside, int n, int16_t *restrict out) {
  const struct easing ease = w8_easing();
  const w4u nth = {0, 1, 2, 3}, next = {4, 4, 4, 4};
  for (int i = 0; i < n; i += 8, out += 8) {
    int16_t last[8] = {0};
    const int16_t *moved = aside ? aside + i : 0;
    if (aside && RARE(n - i < 8)) memcpy(last, moved, sizeof(int16_t) * (n - i)), moved = last;
    w8i sum = w8(0);
    for (int k = 0; k < many; k++) {
      const struct size size = sizes[k];
      const w4u dx = {size.dx, size.dx, size.dx, size.dx}, dy = {size.dy, size.dy, size.dy, size.dy};
      w4u px = size.x + (uint32_t)i * size.dx + dx * nth, py = size.y + (uint32_t)i * size.dy + dy * nth, qx = px + dx * next, qy = py + dy * next;
      if (moved) {
        px = w4_aside(px, moved, size.aside_x), qx = w4_aside(qx, moved + 4, size.aside_x);
        py = w4_aside(py, moved, size.aside_y), qy = w4_aside(qy, moved + 4, size.aside_y);
      }
      sum += w8_times_by(w8_noise(four, ease, w8_upper(px, qx), w8_upper(py, qy)), size.much);
    }
    if (RARE(n - i < 8)) memcpy(out, &sum, sizeof(int16_t) * (n - i));
    else w8_keep(out, sum);
  }
}

// Add to a row as much of four colors as there is of each at every point, all
// of it so many times. The colors are the red of each, the green, and the
// blue, and `much` has a row for each of them, all 16384 to one.
void sonora_inks(float *restrict col, const int16_t (*restrict colors)[4], const int16_t *restrict much, int apart, const float *restrict times, int n) {
  EACH {
    const w4v3 was = w4_threes(col + 3 * i, n - i);
    const w4f k = w4_load(times + i, n - i);
    w4f to[3];
#ifdef __ARM_NEON
    const int16x4_t a = vld1_s16(much + i), b = vld1_s16(much + apart + i), c = vld1_s16(much + 2 * apart + i), d = vld1_s16(much + 3 * apart + i);
    for (int j = 0; j < 3; j++) {
      const int16x4_t of = vld1_s16(colors[j]);
      to[j] = (w4f)vcvtq_n_f32_s32(vmlal_lane_s16(vmlal_lane_s16(vmlal_lane_s16(vmull_lane_s16(a, of, 0), b, of, 1), c, of, 2), d, of, 3), 28);
    }
#else
    for (int j = 0; j < 3; j++) for (int m = 0; m < 4; m++) {
      const int16_t *row = much + i + m, *of = colors[j];
      to[j][m] = (row[0] * of[0] + row[apart] * of[1] + row[2 * apart] * of[2] + row[3 * apart] * of[3]) * (1.0f / (1 << 28));
    }
#endif
    w4_keep_threes(col + 3 * i, (w4v3){was.x + to[0] * k, was.y + to[1] * k, was.z + to[2] * k}, n - i);
  }
}
