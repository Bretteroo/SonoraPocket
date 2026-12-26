// SPDX-License-Identifier: AGPL-3.0-only

// The rows of harmonics (../src/waves.rs): seven waves of light over each
// other, two echoes of each, and the wave they make together. All of them go
// by the column, so what there is of each is worked out once a frame, eight
// columns to a block, and with it from which row to which it can be seen
// there: a row looks only at what is near. Heights are in 128ths of a unit
// from the line the waves swing about.

#include "whole.h"

#define WAVES 7
// The one they make together comes after them.
#define SUM WAVES

struct block {
  // From where to where there is anything at all, a halo, a line, and a
  // ribbon of each, and the lines of either echo.
  w8i ends, halos[2], lines[2], ribbons[2], echoes[2][2];
  // Where each is, and how much nearer to it a place is than it is above or
  // below it, because it leans; and that of the last for its line.
  struct { w8i y, lean; } wave[WAVES + 1];
  w8i thin;
  // One over how high it is, and sixteen over that.
  struct { w8i one, tall; } over[WAVES];
  struct { w8i y, lean; } echo[2][WAVES];
};

// A wave is so high, comes so many radians on in the whole of Sonora's
// screen, and begins there; for either echo, the sine and the cosine of how
// far behind it is, and how high.
struct wave { float high, turns, at, echoes[2][3]; };

// The colors: of the halos, the ribbons, and the echoes, and the light of the
// last wave's line, in 65536ths; of the other lines, in 8192ths, since a few
// of them can cross at one point; and the last one's spark, in 16384ths.
struct colors { int16_t halo[WAVES + 1][4], ribbon[WAVES][4], line[WAVES][4], echo[2][WAVES][4], all[4], spark[4]; };

// How far off, in units, each can be seen, in the order of what they are made
// with below.
#define HALO 64.0f
#define SUM_HALO (HALO * 9.0f / 11.0f)
#define LINE 4.0f
#define SUM_LINE 4.5607017f
#define ECHO 3.6878178f

INLINE void keep_height(int16_t *to, w4f y) { w4_keep_part(to, y * (1.0f / 256.0f)); }
INLINE int lowest(const int16_t v[8]) { int least = v[0]; for (int i = 1; i < 8; i++) least = v[i] < least ? v[i] : least; return least; }
INLINE int highest(const int16_t v[8]) { int most = v[0]; for (int i = 1; i < 8; i++) most = v[i] > most ? v[i] : most; return most; }

// The waves at so many blocks of columns, the first and what is from one to
// the next being parts of Sonora's screen.
void sonora_waves_lay(const struct wave *restrict waves, float from, float step, int blocks, struct block *restrict out) {
  for (int b = 0; b < blocks; b++) {
    struct block *o = out + b;
    int16_t halo[2][WAVES + 1][8], line[2][WAVES + 1][8], echo[2][2][WAVES][8];
#define INTO(v) ((int16_t *)&(v) + 4 * half)
    for (int half = 0; half < 2; half++) {
      const int first = 8 * b + 4 * half;
      const w4f x = from + step * (w4f){first, first + 1, first + 2, first + 3};
      const w4f ends = w4_sin(3.14159265f * w4_part(x * 0.92f + 0.04f));
      w4f sum = w4(0.0f), steep = w4(0.0f);
#define SEEN(kept, y, reach, over_lean) { const w4f far_ = (reach) * (over_lean); keep_height(kept[0][n] + 4 * half, (y) - far_), keep_height(kept[1][n] + 4 * half, (y) + far_); }
      for (int n = 0; n < WAVES; n++) {
        const struct wave *wave = waves + n;
        const w4f at = wave->turns * x + wave->at, sine = w4_sin(at), cosine = w4_cos(at), high = wave->high * ends, by = high * (wave->turns / 800.0f);
        const w4f y = high * sine, dy = by * cosine, lean = w4_inversesqrt(1.0f + dy * dy), over = w4_over(lean), one = w4_over(y);
        sum += y, steep += dy;
        keep_height(INTO(o->wave[n].y), y), w4_keep_part(INTO(o->wave[n].lean), lean);
        w4_keep_part(INTO(o->over[n].one), one), w4_keep_part(INTO(o->over[n].tall), 16.0f * one);
        SEEN(halo, y, HALO, over) SEEN(line, y, LINE, over)
        for (int k = 0; k < 2; k++) {
          const float *behind = wave->echoes[k];
          const w4f y2 = high * (sine * behind[1] + cosine * behind[0]) * behind[2], dy2 = by * (cosine * behind[1] - sine * behind[0]), lean2 = w4_inversesqrt(1.0f + dy2 * dy2);
          keep_height(INTO(o->echo[k][n].y), y2), w4_keep_part(INTO(o->echo[k][n].lean), (0.5f * LINE / ECHO) * lean2);
          SEEN(echo[k], y2, ECHO, w4_over(lean2))
        }
      }
      const int n = SUM;
      const w4f y = 0.42f * sum, lean = w4_inversesqrt(1.0f + 0.18f * steep * steep), over = w4_over(lean);
      keep_height(INTO(o->wave[n].y), y), w4_keep_part(INTO(o->wave[n].lean), (0.5f * HALO / SUM_HALO) * lean), w4_keep_part(INTO(o->thin), (LINE / SUM_LINE) * lean);
      SEEN(halo, y, SUM_HALO, over) SEEN(line, y, SUM_LINE, over)
#undef SEEN
    }
#undef INTO
    int least = 32767, most = -32768;
    for (int n = 0; n < 8; n++) {
      const int from = lowest(halo[0][n]), to = highest(halo[1][n]);
      o->halos[0][n] = from, o->halos[1][n] = to;
      least = from < least ? from : least, most = to > most ? to : most;
      o->lines[0][n] = lowest(line[0][n]), o->lines[1][n] = highest(line[1][n]);
      // (Lanes that nothing is in are never near.)
      o->ribbons[0][n] = 32767, o->ribbons[1][n] = -32768;
      for (int k = 0; k < 2; k++) o->echoes[k][0][n] = 32767, o->echoes[k][1][n] = -32768;
      if (n == SUM) break;
      const int low = lowest((const int16_t *)&o->wave[n].y), high = highest((const int16_t *)&o->wave[n].y);
      o->ribbons[0][n] = low < 0 ? low : 0, o->ribbons[1][n] = high > 0 ? high : 0;
      for (int k = 0; k < 2; k++) {
        const int from = lowest(echo[k][0][n]), to = highest(echo[k][1][n]);
        o->echoes[k][0][n] = from, o->echoes[k][1][n] = to;
        least = from < least ? from : least, most = to > most ? to : most;
      }
    }
    // (A ribbon lies between its wave and the line they all swing about, so
    // that has to be between the ends too.)
    o->ends[0] = least < 0 ? least : 0, o->ends[1] = most > 0 ? most : 0;
  }
}

// Which of eight have a yes, one bit for each.
INLINE uint32_t yes_of(w8i yes) {
#ifdef __ARM_NEON
  uint8x8_t bits = vand_u8(vmovn_u16((uint16x8_t)yes), vcreate_u8(0x8040201008040201u));
  for (int i = 0; i < 3; i++) bits = vpadd_u8(bits, bits);
  return vget_lane_u8(bits, 0);
#else
  uint32_t bits = 0;
  for (int i = 0; i < 8; i++) bits |= (yes[i] ? 1u : 0u) << i;
  return bits;
#endif
}
#ifdef __ARM_NEON
INLINE w8i w8_fourth(w8i v) { return (w8i)vrshrq_n_s16((int16x8_t)v, 2); }
#else
INLINE w8i w8_fourth(w8i v) { return EIGHT((int16_t)((v[i] + 2) >> 2)); }
#endif

INLINE w8i twice_squared(w8i v) { const w8i v2 = w8_times(v, v); return w8_times(v2, v2); }
// A halo, by how far off it a place is, `HALO` being all there is: to within
// a 1000th of exp(-far / 11).
INLINE w8i halo_at(w8i far) {
  const w8i v = 32767 + w8_times(far, w8_times(far, W8(P15(0.22304f))) - W8(P15(0.7222f)));
  return twice_squared(w8_times(v, v));
}
// A line, `LINE` being all there is: to within a 1000th of exp(-far * far / 2).
INLINE w8i line_at(w8i far) {
  const w8i u = w8_times(far, far), left = 32767 - u;
  return twice_squared(w8_times(left, left + w8_times(w8_times(u, u), W8(P15(0.95504f)))));
}
// A ribbon, by how much of the way from the still line to the wave a place
// is: that to the power of 4.2, and three times that less twice as much of
// it, to within a 1000th.
INLINE w8i ribbon_at(w8i on) {
  const w8i v = w8_times(twice_squared(on), W8(FULL) + w8_times(32767 - on, W8(P15(0.57992f)) + w8_times(on, W8(P15(0.33178f)))));
  return w8_more(v, v);
}

#define ADD(to, much, color) { const w8i much_ = (much); const w4h of_ = h4_load(color); to.x = w8_more(to.x, w8_times_lane(much_, of_, 0)), to.y = w8_more(to.y, w8_times_lane(much_, of_, 1)), to.z = w8_more(to.z, w8_times_lane(much_, of_, 2)); }

// A row at a height `d`: `base` is the light where no wave is near, in
// 65536ths, and `much` times 2 to the power of `up` what the row's height is,
// or a 16th of it if it is a `tall` one, to go by the numbers in `over`.
void sonora_waves_row(const struct block *restrict block, const struct colors *restrict colors, const int16_t *restrict base, int d, int tall, int much, int up, const uint8_t *restrict shown, const int16_t *restrict held, int knee, int n, uint8_t *restrict rgba) {
  uint8_t plain[32], some[32];
  const w4h ground = h4_load(base);
  const w8v3 bare = {w8_all_of(ground, 0), w8_all_of(ground, 1), w8_all_of(ground, 2)};
  memset(plain, 255, sizeof plain);
  show(shown, held, knee, 0, (w8v3){w8_fourth(bare.x), w8_fourth(bare.y), w8_fourth(bare.z)}, 0, 0, 0, plain);
  const w8i at = w8(d), below = w8(d < 0 ? -1 : 0);
  for (int i = 0; i < n; i += 8, block++) {
    uint8_t *const out = i + 8 <= n ? rgba + 4 * i : some;
    if (d < block->ends[0] || d > block->ends[1]) {
      memcpy(out, plain, 32);
    } else {
#define NEAR(ends) yes_of((at >= (ends)[0]) & (at <= (ends)[1]))
      const uint32_t halos = NEAR(block->halos), lines = NEAR(block->lines), ribbons = NEAR(block->ribbons);
      w8v3 soft = bare, line = {w8(0), w8(0), w8(0)};
      for (uint32_t left = (halos | ribbons) & ((1u << WAVES) - 1); left; left &= left - 1) {
        const int k = __builtin_ctz(left);
        const w8i off = w8_less(at, block->wave[k].y), far = w8_times(w8_far(off), block->wave[k].lean);
        if (halos >> k & 1) ADD(soft, halo_at(w8_four(far)), colors->halo[k])
        if ((ribbons | lines) >> k & 1) {
          const w8i over = tall ? block->over[k].tall : block->over[k].one;
          w8i ribbon = ribbon_at(w8_greatest(w8_up(w8_times_by(over, (int16_t)much), up), w8(0)));
          if (lines >> k & 1) {
            // It ends softly, a unit and a half further out than the wave.
            const w8i past = w8_least(w8_greatest((off ^ below) - below, w8(0)), W8(192)), more = past + w8_times(past, w8_far(over) >> (tall ? 4 : 0));
            ribbon = w8_times(ribbon, w8_ease(32767 - w8_least(more, W8(192)) * (int16_t)170));
            ADD(line, line_at(w8_up(far, 6)), colors->line[k])
          }
          ADD(soft, ribbon, colors->ribbon[k])
        }
      }
      for (int e = 0; e < 2; e++) {
        for (uint32_t left = NEAR(block->echoes[e]); left; left &= left - 1) {
          const int k = __builtin_ctz(left);
          ADD(soft, line_at(w8_up(w8_times(w8_far(w8_less(at, block->echo[e][k].y)), block->echo[e][k].lean), 7)), colors->echo[e][k])
        }
      }
      w8v3 spark = {w8_by(line.x, 0.32f), w8_by(line.y, 0.32f), w8_by(line.z, 0.32f)};
      if (halos >> SUM & 1) {
        const w8i far = w8_far(w8_less(at, block->wave[SUM].y));
        ADD(soft, halo_at(w8_eight(w8_times(far, block->wave[SUM].lean))), colors->halo[SUM])
        if (lines >> SUM & 1) {
          const w8i all = line_at(w8_up(w8_times(far, block->thin), 6));
          ADD(soft, all, colors->all)
          ADD(spark, w8_times(all, all), colors->spark)
        }
      }
      const w8v3 c = {w8_fourth(soft.x) + w8_by(line.x, 0.68f), w8_fourth(soft.y) + w8_by(line.y, 0.68f), w8_fourth(soft.z) + w8_by(line.z, 0.68f)};
      if (lines) show(shown, held, knee, 0, c, &spark, 0, 0, out);
      else show(shown, held, knee, 0, c, 0, 0, 0, out);
#undef NEAR
    }
    if (i + 8 > n) for (int k = 0; i + k < n; k++) memcpy(rgba + 4 * (i + k), some + 4 * k, 3);
  }
}
