// SPDX-License-Identifier: AGPL-3.0-only

// The threads of plasma (../src/pictures/plasma.rs says how they are laid
// out).
//
// Which way a place is from the middle, and how far round a thread has gone,
// is a whole number of which 65536 go round. How far out one is comes in
// steps of its own, 30000 of them to the farthest corner of the screen; and
// what goes by that is known at every 32nd of them.

#include "eights.h"

// How a thread wanders: noise in four sizes, each a number for one corner of
// its grid after another, and which place the first of those is at.
struct walk { const float *lines[4]; float from[4]; };

INLINE w4f walk_at(const struct walk *restrict walk, w4f u, w4f out) {
  static const float often[4] = {1.7f, 5.2f, 15.0f, 11.0f}, much[4] = {0.62f, 0.3f, 0.11f, 0.05f};
  w4f sum = w4(0.0f);
  for (int k = 0; k < 4; k++) {
    const w4f x = (k < 3 ? u : out) * often[k] - walk->from[k];
    const w4i n = w4_whole(x);
    const w4f f = x - w4_number(n), eased = f * f * f * (f * (f * 6.0f - 15.0f) + 10.0f);
    int a, b, c, d;
    w4_apart(n, &a, &b, &c, &d);
    const float *line = walk->lines[k];
    const w4v2 two = w4_twos(line + a, line + b, line + c, line + d);
    sum += much[k] * (two.x + (two.y - two.x) * eased - 0.5f);
  }
  return sum;
}

INLINE w4f w4_load(const float *v) { w4f x; memcpy(&x, v, 16); return x; }

// Which way a thread and its two forks have gone at so many distances, one
// after another: `out` is each of those, `u` the logarithm of it, and `begun`
// how much a thread wanders there. And which way one alone would go that is as
// bright as the three to whoever is well over them, and to whoever is well
// under them: there each fades by as much with every step away. `fades` is by
// how much for each part of `out`.
void sonora_plasma_ways(const float *restrict u, const float *restrict out, const float *restrict begun, int n, float fork, float fades, const struct walk *restrict walks, int16_t *restrict stem, int16_t *restrict forks, int16_t *restrict over, int16_t *restrict under) {
  for (int i = 0; i < n; i += 4) {
    const w4f at = w4_load(u + i), far = w4_load(out + i), way = walk_at(walks, at, far) * w4_load(begun + i);
    w4_keep_part(stem + i, way * (2.0f / TAU));
    if (u[i + 3] < fork) {
      for (int j = i; j < i + 4; j++) forks[2 * j] = forks[2 * j + 1] = over[j] = under[j] = stem[j];
      continue;
    }
    const w4f grown = w4_max(at - fork, w4(0.0f)), aside = 0.16f * grown + 0.05f * w4_sqrt(grown);
    const w4f left = way - aside + 0.7f * grown * walk_at(walks + 1, at, far), right = way + aside + 0.7f * grown * walk_at(walks + 2, at, far);
    int16_t sides[2][4] __attribute__((aligned(16)));
    w4_keep_part(sides[0], left * (2.0f / TAU)), w4_keep_part(sides[1], right * (2.0f / TAU));
    for (int j = 0; j < 4; j++) forks[2 * (i + j)] = sides[0][j], forks[2 * (i + j) + 1] = sides[1][j];
    const w4f by = far * fades, back = 2.0f / TAU / by, a = w4_exp(way * by), b = w4_exp(left * by), c = w4_exp(right * by);
    w4_keep_part(over + i, w4_log((a + 0.6f * (b + c)) * (1.0f / 2.2f)) * back);
    w4_keep_part(under + i, -w4_log((1.0f / a + 0.6f * (1.0f / b + 1.0f / c)) * (1.0f / 2.2f)) * back);
  }
}

// What a table of pairs has at eight places and at the next ones.
INLINE struct fours w8_two_pairs_from(const int16_t *restrict table, w8i at_) {
  uint32_t at[4];
  w8_apart(at_, at);
#ifdef __ARM_NEON
#define TWO(i) (w8i)vcombine_s16(vld1_s16(table + 2 * (at[i] & 0xffff)), vld1_s16(table + 2 * (at[i] >> 16)))
  const struct pairs x = w8_sides(TWO(0), TWO(1)), y = w8_sides(TWO(2), TWO(3));
#undef TWO
  const struct pairs odd = w8_sides(x.a, y.a), even = w8_sides(x.b, y.b);
  return (struct fours){odd.a, even.a, odd.b, even.b};
#else
#define ONE(n) EIGHT(table[2 * (at[i / 2] >> (i % 2 * 16) & 0xffff) + (n)])
  return (struct fours){ONE(0), ONE(1), ONE(2), ONE(3)};
#undef ONE
#endif
}

struct thread {
  // Which way it leaves, from how far out on it is forked, how bright its core
  // is and that of a fork, and a quarter of how bright they are, and all three
  // together; and which way they have gone.
  int32_t to, fork, core, fork_core, bright, fork_bright, all_bright;
  const int16_t *stem, *forks, *over, *under;
};

// How far off a thread goes by at each point: twice the steps round between
// them, times the steps out.
#define FAR(here, next) ({ const w8i w_ = off - w8_mix(here, next, part), twice_ = w8_more(w_, w_); w8_times(w8_greatest(twice_, w8_less(w8(0), twice_)), r); })
#define ABOUT(far_) w8_from(about, w8_least((far_) >> 3, W8(1023)))

// The light of a thread laid on so many points of a row, of which `far` and
// `way` say where they are: what there is about it, by eighths of how far off
// that is, and its core.
void sonora_plasma_thread(const struct thread *restrict t, const int16_t *restrict about, const int16_t *restrict core, const int16_t *restrict far, const int16_t *restrict way, int n, int16_t *restrict glow, int16_t *restrict heart) {
  const w8i to = w8(t->to), fork = w8(t->fork), whole = w8(32767);
  for (int i = 0; i < n; i += 8) {
    const w8i off = w8_load(way + i) - to, in = w8_greatest(off, w8_less(w8(0), off)) < W8(9910);
    if (!w8_some(in)) continue;
    const w8i r = w8_load(far + i), at = (w8i)((w8u)r >> 5), part = (r & 31) << 10, forked = in & (r >= fork);
    const struct pairs stem = w8_pairs_from(t->stem, at);
    const w8i off0 = FAR(stem.a, stem.b);
    w8i sum = w8_load(glow + i) + (w8_times_by(ABOUT(off0), (int16_t)t->bright) & in), off1 = whole, off2 = whole;
    if (w8_some(forked)) {
      const struct fours two = w8_two_pairs_from(t->forks, at);
      off1 = w8_pick(forked, FAR(two.a, two.c), whole), off2 = w8_pick(forked, FAR(two.b, two.d), whole);
      sum = w8_more(sum, w8_times_by(ABOUT(off1) + ABOUT(off2), (int16_t)t->fork_bright));
    }
    w8_keep(glow + i, sum);
    if (w8_some((w8_least(off0, w8_least(off1, off2)) < W8(256)) & in)) {
#define CORE(far_) w8_from(core, w8_least(far_, W8(255)))
      const w8i of = w8_times_by(CORE(off0), (int16_t)t->core) + w8_times_by(CORE(off1) + CORE(off2), (int16_t)t->fork_core);
      w8_keep(heart + i, w8_more(w8_load(heart + i), of & in));
    }
  }
}

// The same for points well over it and its forks, or well under them.
void sonora_plasma_beside(const struct thread *restrict t, int over, const int16_t *restrict about, const int16_t *restrict far, const int16_t *restrict way, int n, int16_t *restrict glow) {
  const w8i to = w8(t->to);
  for (int i = 0; i < n; i += 8) {
    const w8i off = w8_load(way + i) - to, in = w8_greatest(off, w8_less(w8(0), off)) < W8(9910);
    const w8i r = w8_load(far + i), part = (r & 31) << 10;
    const struct pairs one = w8_pairs_from(over ? t->over : t->under, (w8i)((w8u)r >> 5));
    w8_keep(glow + i, w8_more(w8_load(glow + i), w8_times_by(ABOUT(FAR(one.a, one.b)), (int16_t)t->all_bright) & in));
  }
}

struct gas {
  // By every 64th step out: the gas, the color of a thread, and how much more
  // light there is of its core, three numbers each and three to spare.
  const int16_t *colors;
  // By which way it is, in 2048ths of a round: how light it is about the ball.
  const int16_t *round;
  // The clouds in the gas, and what glows about the ball.
  int16_t clouds[3], ball[3];
};
struct gas_row {
  // Where each point is, and how near the ball, which there is something of
  // from one point to another.
  const int16_t *far, *way, *near;
  int32_t near_from, near_to;
  // The clouds at every eighth point of the rows above and below, and how far
  // this one is between.
  const int16_t *above, *below;
  int32_t between;
  const int16_t *glow, *heart;
  int32_t many;
};

void sonora_plasma_row(const uint8_t *restrict shown, const struct bound *restrict bound, const struct gas *restrict g, const struct gas_row *restrict r, uint8_t *restrict rgba) {
  const w8i ramp = {0, 4096, 8192, 12288, 16384, 20480, 24576, 28672};
  // The gas with its clouds at every eighth point; what is between goes evenly.
#define GAS(to, colors_, k) ({ \
  const int cloud_ = r->above[k] + ((r->below[k] - r->above[k]) * r->between >> 15); \
  for (int c_ = 0; c_ < 3; c_++) to[c_] = (int16_t)((colors_)[c_] + ((cloud_ * g->clouds[c_] + 16384) >> 15)); })
#define ALONG(from_, to_) (w8(from_) + w8_times_by(ramp, (int16_t)((to_) - (from_))))
  const int16_t *from = g->colors + 12 * (r->far[0] >> 6);
  int16_t gas[3], ahead[3];
  GAS(gas, from, 0);
  for (int i = 0; i < r->many; i += 8, rgba += 32) {
    const int16_t *to = g->colors + 12 * (r->far[i + 8] >> 6);
    const w8i glow = w8_load(r->glow + i), heart = w8_load(r->heart + i);
    GAS(ahead, to, i / 8 + 1);
    w8i col[3], light[3] = {w8(0), w8(0), w8(0)};
    for (int c = 0; c < 3; c++) col[c] = ALONG(gas[c], ahead[c]), gas[c] = ahead[c];
    if (w8_some(glow)) {
      w8i much = (glow + 1) >> 1;
      if (w8_some(heart)) {
        much = w8_more(much, w8_more(heart, heart));
        const w8i most = w8_least(heart, W8(27000));
        for (int c = 0; c < 3; c++) light[c] = 4 * w8_times(most, ALONG(from[6 + c], to[6 + c]));
      }
      for (int c = 0; c < 3; c++) col[c] = w8_more(col[c], w8_times(much, ALONG(from[3 + c], to[3 + c])));
    }
    if (i >= r->near_from && i < r->near_to) {
      const w8i much = w8_times(w8_load(r->near + i), w8_from(g->round, (w8i)((w8u)(w8_load(r->way + i) ^ W8(-32768)) >> 5)));
      for (int c = 0; c < 3; c++) col[c] = w8_more(col[c], w8_times_by(much, g->ball[c]));
    }
    w8_put(shown, bound, col, light, rgba);
    from = to;
  }
}
