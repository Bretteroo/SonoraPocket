// SPDX-License-Identifier: AGPL-3.0-only

// Where the trails are, and their rows (../src/pictures/trails.rs says how
// they are laid out).

#include "whole.h"

enum { TRAILS = 9 };
// How far off a trail's glow can be seen, and its line: in the distance over
// which the glow goes down to 1 / e.
#define GLOWS 4.375f
#define SHINES 0.6375f

// What is so of every trail at each eighth column: how far along it is, the
// sine and the cosine all of them swing by, how steep those are, and how far
// a tail has come on by there.
struct column { float x, sine, cosine, sine_on, cosine_on, tail; };
// And of one of them: how far down it is before it swings, how steep that is,
// and the color of its glow.
struct own { float down, steep, ink[3]; };
// A trail in this frame: how far it swings, by which sine and cosine, where
// its runner is, and how much of a tail that has at the left.
struct now { float swing, sine, cosine, runner, tail; };

// A trail in eight columns, those beside each other for its line, and every
// other one of sixteen for its glow: how far from it the first row is and how
// much further each row after that, in 4096ths of the same distance, and the
// glow where that is lightest, in 65536ths. (The rows come round, as sixteen
// bits do: it is right wherever the trail is near.)
struct trail { int16_t from[8], on[8], ink[3][8]; };

// Which row a trail is at in a column, and how much nearer to it than a row
// away the next row is.
INLINE void at_column(const struct column *restrict at, const struct own *restrict own, const struct now *restrict now, float rows, float *restrict row, float *restrict apart) {
  const float steep = own->steep + now->swing * (at->sine_on * now->cosine + at->cosine_on * now->sine);
  *row = (own->down + now->swing * (at->sine * now->cosine + at->cosine * now->sine)) * rows - 0.5f;
  *apart = s_inversesqrt(1.0f + steep * steep) / (0.016f * rows);
}

// How light a trail is, at four places: brightest at the head of its runner,
// with a tail behind that.
INLINE w4f light(float runner, w4f x) {
  const w4f behind = runner - x, ahead = behind * (1.0f / 0.018f);
  return 0.42f + 1.5f * w4_exp(w4_pick(w4_less(behind, w4(0.0f)), -ahead * ahead, behind * (-1.0f / 0.22f)));
}

// Say of the rows from one to another that something is near.
INLINE void say(uint16_t *restrict near, float from, float to, int rows, int bit) {
  const int first = (int)s_max(from + 1.0f, 0.0f), last = (int)s_min(to, (float)(rows - 1));
  for (int row = first; row <= last; row++) near[row] |= (uint16_t)bit;
}

// A trail over eight columns, from one place where it is known to the next,
// or to the one after that.
struct place { float row, apart, x, tail; const float *ink; };
INLINE void lay(struct trail *restrict to, const struct now *restrict now, const struct place *restrict a, const struct place *restrict b, const struct place *restrict c, const struct place *restrict d, w4f first, w4f last) {
  // (Told from the row in the middle, near which all of them are.)
  const float middle = s_floor(0.5f * (a->row + d->row));
  const w4f on_a = a->apart + (b->apart - a->apart) * first, on_b = c->apart + (d->apart - c->apart) * last;
  const w8i on = w8_fixed(on_a + 0.5f / 4096.0f, on_b + 0.5f / 4096.0f, 12);
  const w8i from = w8_fixed((middle - a->row - (b->row - a->row) * first) * on_a, (middle - c->row - (d->row - c->row) * last) * on_b, 12);
  w8_keep(to->on, on);
  w8_keep(to->from, from - on * w8((int)middle));
  w4f light_a, light_b;
  if (d->x <= now->runner) {
#define TAIL(p, q, k) (0.42f + 1.5f * now->tail * ((p)->tail + ((q)->tail - (p)->tail) * (k)))
    light_a = TAIL(a, b, first), light_b = TAIL(c, d, last);
#undef TAIL
  } else if (a->x > now->runner + 0.06f) {
    light_a = light_b = w4(0.42f);
  } else {
    light_a = light(now->runner, a->x + (b->x - a->x) * first), light_b = light(now->runner, c->x + (d->x - c->x) * last);
  }
  for (int k = 0; k < 3; k++) w8_keep(to->ink[k], w8_fixed((a->ink[k] + (b->ink[k] - a->ink[k]) * first) * light_a, (c->ink[k] + (d->ink[k] - c->ink[k]) * last) * light_b, 16));
}

// `pairs` is how many times sixteen columns there are; `glows` and `shines`
// say which trails are near, a bit each, for each row of each sixteen columns
// and of each eight.
void sonora_trails_lay(const struct column *restrict at, const struct own *restrict own, const struct now *restrict now, int pairs, int rows, struct trail *restrict halo, struct trail *restrict line, uint16_t *restrict glows, uint16_t *restrict shines) {
  const w4f half = {0.0f, 0.25f, 0.5f, 0.75f}, a = {0.0f, 0.125f, 0.25f, 0.375f}, b = a + 0.5f;
  for (int n = 0; n < TRAILS; n++, own += 2 * pairs + 1, now++) {
    struct place three[3];
#define PLACE(p, i) (at_column(at + (i), own + (i), now, (float)rows, &(p).row, &(p).apart), (p).x = at[i].x, (p).tail = at[i].tail, (p).ink = own[i].ink)
    PLACE(three[2], 0);
    for (int i = 0; i < pairs; i++) {
      three[0] = three[2];
      PLACE(three[1], 2 * i + 1);
      PLACE(three[2], 2 * i + 2);
      const float over = s_over(s_min(s_min(three[0].apart, three[1].apart), three[2].apart));
      const float top = s_min(s_min(three[0].row, three[1].row), three[2].row), bottom = s_max(s_max(three[0].row, three[1].row), three[2].row);
      if (bottom + GLOWS * over < 0.0f || top - GLOWS * over > (float)(rows - 1)) continue;
      say(glows + i * rows, top - GLOWS * over, bottom + GLOWS * over, rows, 1 << n);
      lay(halo + i * TRAILS + n, now, three, three + 1, three + 1, three + 2, half, half);
      for (int k = 0; k < 2; k++) {
        const struct place *const from = three + k, *const to = from + 1;
        const float top = s_min(from->row, to->row) - SHINES * over, bottom = s_max(from->row, to->row) + SHINES * over;
        if (bottom < 0.0f || top > (float)(rows - 1)) continue;
        say(shines + (2 * i + k) * rows, top, bottom, rows, 1 << n);
        lay(line + (2 * i + k) * TRAILS + n, now, from, to, from, to, a, b);
      }
    }
#undef PLACE
  }
}

struct trails {
  // The glows, all of them for each sixteen columns, and the lines, for each
  // eight; and which of them are near.
  const struct trail *halo, *line;
  const uint16_t *glows, *shines;
  int32_t rows;
  // The ground: how light it is at each eighth column of the row, and its
  // color, which make 32768ths; and alone, in runs of one color as it is
  // shown: where each ends, and which it is.
  const int16_t *fall;
  const uint16_t *ends;
  const uint16_t *which;
  const uint32_t *shown;
  int16_t ground[3];
};

// The ground alone, from one column to another, beginning with a run that
// ends no later than the one it is in. It gives that of the last one.
INLINE int ground(const struct trails *restrict t, int run, int x, int to, int n, uint8_t *restrict rgba) {
  while (t->ends[run] <= x) run++;
  for (;; run++) {
    const uint32_t shown = t->shown[t->which[run]];
    const w4u four = {shown, shown, shown, shown};
    const int end = t->ends[run] < to ? t->ends[run] : to;
    // (Four at a time, past its end, where what comes next is put over it.)
    for (; x < end && x + 4 <= n; x += 4) memcpy(rgba + 4 * x, &four, 16);
    for (; x < end; x++) memcpy(rgba + 4 * x, &shown, 4);
    if (end == to) return run;
    x = end;
  }
}

// How far from a trail each of eight places in a row is.
INLINE w8i off(const struct trail *restrict one, w8i row) { return w8_far(w8_load(one->from) + w8_load(one->on) * row); }

// The glow of the trails that are near, at every other one of sixteen columns.
INLINE w8v3 halo(const struct trail *restrict trails, uint32_t near, w8i row) {
  w8v3 all = {w8(0), w8(0), w8(0)};
  do {
    const struct trail *const one = trails + __builtin_ctz(near);
    const w8i far = off(one, row);
    // 1 / e to an eighth of that, eight times by itself.
    w8i v = 32767 - w8_times(far, 32115 - w8_times_by(far, 12634));
    v = w8_times(v, v), v = w8_times(v, v), v = w8_times(v, v);
    v &= far <= w8((int)(GLOWS * 4096.0f));
    all.x = w8_more(all.x, w8_times(w8_load(one->ink[0]), v)), all.y = w8_more(all.y, w8_times(w8_load(one->ink[1]), v)), all.z = w8_more(all.z, w8_times(w8_load(one->ink[2]), v));
  } while (near &= near - 1);
  return all;
}

// And the lines of those that are, at eight columns: a fourth as light.
INLINE w8v3 lines(const struct trail *restrict trails, uint32_t near, w8i row) {
  w8v3 all = {w8(0), w8(0), w8(0)};
  do {
    const struct trail *const one = trails + __builtin_ctz(near);
    const w8i far = w8_least(off(one, row), w8((int)(SHINES * 4096.0f))) << 3, s = w8_times(far, far) << 1;
    w8i v = 32767 - s + w8_times(s, w8_times(s, 30414 - w8_times_by(s, 10121)) - 12518);
    v = w8_times(v, v), v = w8_times(v, v), v = w8_times(v, v);
    all.x = w8_more(all.x, w8_times(w8_load(one->ink[0]), v)), all.y = w8_more(all.y, w8_times(w8_load(one->ink[1]), v)), all.z = w8_more(all.z, w8_times(w8_load(one->ink[2]), v));
  } while (near &= near - 1);
  return all;
}

// Eight numbers and one after them as sixteen, every other one the mean of
// those beside it.
INLINE struct pairs w8_halves(w8i v, w8i after) {
#ifdef __ARM_NEON
  const int16x8x2_t both = vzipq_s16((int16x8_t)v, vhaddq_s16((int16x8_t)v, vextq_s16((int16x8_t)v, (int16x8_t)after, 1)));
  return (struct pairs){(w8i)both.val[0], (w8i)both.val[1]};
#else
  struct pairs out;
  for (int i = 0; i < 8; i++) {
    const int16_t next = i < 7 ? v[i + 1] : after[0], mean = (int16_t)((v[i] + next) >> 1);
    w8i *const to = i < 4 ? &out.a : &out.b;
    (*to)[2 * i % 8] = v[i], (*to)[2 * i % 8 + 1] = mean;
  }
  return out;
#endif
}

// Eight pixels of a row, with the glow there.
INLINE void eight(const uint8_t *restrict shown, const struct bound *restrict bound, const struct trails *restrict t, w8v3 glow, const struct trail *restrict trails, uint32_t shine, w8i row, const int16_t *restrict fall, uint8_t *restrict rgba) {
  const w8i light = w8_mix(w8(fall[0]), w8(fall[1]), (w8i){0, 4096, 8192, 12288, 16384, 20480, 24576, 28672});
  w8v3 col = {w8_times_by(light, t->ground[0]) + (glow.x >> 1), w8_times_by(light, t->ground[1]) + (glow.y >> 1), w8_times_by(light, t->ground[2]) + (glow.z >> 1)};
  if (shine) {
    const w8v3 line = lines(trails, shine, row), spark = {line.x >> 1, line.y >> 1, line.z >> 1};
    col.x = w8_middle(col.x, w8_more(line.x, line.x)), col.y = w8_middle(col.y, w8_more(line.y, line.y)), col.z = w8_middle(col.z, w8_more(line.z, line.z));
    show(shown, bound->held, bound->knee, bound->day, col, &spark, 0, 0, rgba);
  } else {
    col.x >>= 1, col.y >>= 1, col.z >>= 1;
    show(shown, bound->held, bound->knee, bound->day, col, 0, 0, 0, rgba);
  }
}

void sonora_trails(const uint8_t *restrict shown, const struct bound *restrict bound, const struct trails *restrict t, int row, int eights, uint8_t *restrict rgba) {
  const uint16_t *const glows = t->glows + row, *const shines = t->shines + row;
  const int rows = t->rows, pairs = (eights + 1) / 2;
  const w8i down = w8(row);
  int run = 0;
  for (int i = 0; i < pairs;) {
    uint32_t near = glows[i * rows];
    if (!near) {
      const int from = i;
      while (++i < pairs && !glows[i * rows]) {}
      run = ground(t, run, 16 * from, 2 * i < eights ? 16 * i : 8 * eights, 8 * eights, rgba);
      continue;
    }
    w8v3 here = halo(t->halo + i * TRAILS, near, down);
    do {
      const int next = i + 1;
      near = next < pairs ? glows[next * rows] : 0;
      w8v3 after = {w8(0), w8(0), w8(0)};
      if (near) after = halo(t->halo + next * TRAILS, near, down);
      // (Past the end of the row it goes on as it is.)
      else if (next == pairs) after = (w8v3){w8(here.x[7]), w8(here.y[7]), w8(here.z[7])};
      const struct pairs r = w8_halves(here.x, after.x), g = w8_halves(here.y, after.y), b = w8_halves(here.z, after.z);
      const w8v3 two[2] = {{r.a, g.a, b.a}, {r.b, g.b, b.b}};
      for (int k = 2 * i; k < 2 * next && k < eights; k++) eight(shown, bound, t, two[k & 1], t->line + k * TRAILS, shines[k * rows], down, t->fall + k, rgba + 32 * k);
      here = after, i = next;
    } while (near);
  }
}
