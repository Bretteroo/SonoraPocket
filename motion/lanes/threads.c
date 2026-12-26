// SPDX-License-Identifier: AGPL-3.0-only

// Threads of ink over a row (../src/threads.rs), eight points at a time. The
// row is kept by color: a row of numbers for the first, `wide` of them, then
// one for the second and the third, and then one for how deep the ink is at
// each point.

#include "whole.h"

// What a thread takes away of each color where it is thickest, and how deep
// it is there.
struct ink { int16_t takes[3], deep; };
// The points of a row that are in one, and how much of its ink it has there;
// how far from its middle the first is, and how much farther each is than the
// last, in 4096ths of how far it reaches. (Where it may end or is cut off,
// which thread it is in place of the first of these.)
struct run { uint16_t x, many, ink; int16_t much, off, on; };
// A thread for a few rows, after the first of which it has `many`: where the
// first point it reaches is in the first of those rows, and how much farther
// on that is with each, and how many points that is wide, in 4096ths; the
// rows in which it may end, `clear` ones after the first; which stretch of a
// row it is kept to; and the rest as a run has it.
struct part { int32_t from, over, wide; uint32_t ink; int32_t on; uint16_t thread, kept; uint8_t first, many, clear, clears; };
// One of its points; how far that is from its middle, and how much farther
// each after it is across and down, in 2^20ths of its reach; how far it is
// past its one end and its other, and how much farther each is past the
// second across and down, in 4096ths.
struct thread { int32_t x, row, off[3], past[2], along[2]; };

// How far from its middle a point is, if there is anything to see of the
// thread from `first` on: that is SEEN from the middle.
#define SEEN 3072
INLINE int off_at(int x, int first, int on) { return (on < 0 ? SEEN : -SEEN) + (((x << 12) - (first - 4095)) * on >> 12); }

// Where a row, `down` from the first of those that the threads are given for,
// crosses them: only within the stretch each is kept to. Those that may end
// in it, or are cut off, or are all but level, are put `apart`. Both have
// room for all. And between which points all of them are.
struct crossed { int runs, apart, from, to; };
void sonora_threads_cross(struct crossed *restrict crossed, struct run *restrict runs, struct run *restrict apart, const struct part *restrict at, int n, unsigned down, const int32_t (*restrict kept)[2]) {
  uint32_t *run = (uint32_t *)runs, *aside = (uint32_t *)apart;
  int least = INT32_MAX, most = 0;
  for (const struct part *end = at + n; at < end; at++) {
    if (down - at->first >= at->many) continue;
    const int first = at->from + (int)down * at->over, last = (first + at->wide) >> 12;
    const int32_t *within = kept[at->kept];
    const int begin = within[0], stop = within[1];
    int from = first >> 12, to = last;
    if (from < begin) from = begin;
    if (to > stop) to = stop;
    const int many = to - from;
    if (many <= 0) continue;
    if (from < least) least = from;
    if (to > most) most = to;
    const int on = at->on;
    const uint32_t where = (uint32_t)from | (uint32_t)many << 16, ink = at->ink;
    if (last <= stop && down - at->clear < at->clears) {
      const int off = off_at(from, first, on);
      run[0] = where, run[1] = ink, run[2] = ((uint32_t)off & 0xffff) | (uint32_t)on << 16;
      run += 3;
    } else {
      aside[0] = where, aside[1] = ink, aside[2] = at->thread | (uint32_t)on << 16;
      aside += 3;
    }
  }
  *crossed = (struct crossed){(int)((struct run *)run - runs), (int)((struct run *)aside - apart), least, most};
}

static const int16_t among[16] = {-1, -1, -1, -1, -1, -1, -1, -1, 0, 0, 0, 0, 0, 0, 0, 0};

#ifdef __ARM_NEON
static const int16_t counted[8] = {0, 1, 2, 3, 4, 5, 6, 7};
// So many 4096ths on at each point, and eight times as much, as far as
// sixteen bits go.
INLINE w8i w8_steady(int from, int on) { return (w8i)vqshlq_n_s16(vmlaq_n_s16(vdupq_n_s16((int16_t)from), vld1q_s16(counted), (int16_t)on), 3); }
#else
// (The least of them, times itself, would be one too many.)
INLINE w8i w8_steady(int from, int on) { return w8_greatest(EIGHT(s_bounded(8 * (int16_t)(from + i * on))), w8(-32767)); }
#endif
#ifdef __ARM_NEON
INLINE w4h h4_steady(int from, int on) { return (w4h)vqshl_n_s16(vmla_n_s16(vdup_n_s16((int16_t)from), vld1_s16(counted), (int16_t)on), 3); }
INLINE w4h h4_less(w4h a, w4h b) { return (w4h)vqsub_s16((int16x4_t)a, (int16x4_t)b); }
INLINE w4h h4_greatest(w4h a, w4h b) { return (w4h)vmax_s16((int16x4_t)a, (int16x4_t)b); }
#else
INLINE w4h h4_steady(int from, int on) { const w8i all = w8_steady(from, on); return (w4h){all[0], all[1], all[2], all[3]}; }
INLINE w4h h4_less(w4h a, w4h b) { w4h out; for (int i = 0; i < 4; i++) out[i] = s_bounded(a[i] - b[i]); return out; }
INLINE w4h h4_greatest(w4h a, w4h b) { w4h out; for (int i = 0; i < 4; i++) out[i] = a[i] > b[i] ? a[i] : b[i]; return out; }
#endif
INLINE void h4_keep(int16_t *v, w4h x) { memcpy(v, &x, 8); }
// The same for places that may be far outside, and with steps that may be more
// than the whole of what a thread reaches: in 1024ths.
INLINE w8i w8_steady_far(int from, int on) {
  from = (from < -65532 ? -65532 : from > 65532 ? 65532 : from) >> 2, on = (on + 2) >> 2;
#ifdef __ARM_NEON
  return (w8i)vqshlq_n_s16(vqaddq_s16(vdupq_n_s16((int16_t)from), vmulq_n_s16(vld1q_s16(counted), (int16_t)on)), 5);
#else
  return w8_greatest(EIGHT(s_bounded(32 * s_bounded(from + i * on))), w8(-32767));
#endif
}

// How thick it is by how far from its middle, all of what it reaches being
// 32768: near enough exp(-8.7 x x), or exp(-4.7 x x).
INLINE w8i w8_thick(w8i square, int fine) {
  w8i x = w8_less(w8(32767), square);
  x = w8_times(x, x), x = w8_times(x, x);
  return fine ? w8_times(x, x) : x;
}
// What it takes away, times how much of it there is.
INLINE w4h takes_of(const struct ink *of, int16_t much) { return h4_times_by(h4_load(of->takes), much); }
// Lay it over the row. What is soft is nowhere deep. (All of it is read
// before anything is written, so that no color has to wait for another.)
INLINE void ink(int16_t *restrict to, int wide, w4h takes, w8i thick, int fine) {
  int16_t *restrict two = to + wide, *restrict three = two + wide, *restrict four = three + wide;
  const w8i a = w8_load(to), b = w8_load(two), c = w8_load(three), d = fine ? w8_load(four) : a;
  const w8i ta = w8_times_lane(thick, takes, 0), tb = w8_times_lane(thick, takes, 1), tc = w8_times_lane(thick, takes, 2), td = w8_times_lane(thick, takes, 3);
  const w8i a2 = a - w8_times(a, ta), b2 = b - w8_times(b, tb), c2 = c - w8_times(c, tc);
  if (fine) w8_keep(four, w8_greatest(d, td));
  w8_keep(to, a2), w8_keep(two, b2), w8_keep(three, c2);
}

// (Of four points, which many threads are no wider than.)
INLINE w4h h4_thick(w4h square, int fine) {
  w4h x = h4_less((w4h){32767, 32767, 32767, 32767}, square);
  x = h4_times(x, x), x = h4_times(x, x);
  return fine ? h4_times(x, x) : x;
}
INLINE void ink_four(int16_t *restrict to, int wide, w4h takes, w4h thick, int fine) {
  int16_t *restrict two = to + wide, *restrict three = two + wide, *restrict four = three + wide;
  const w4h a = h4_load(to), b = h4_load(two), c = h4_load(three), d = fine ? h4_load(four) : a;
  const w4h ta = h4_times_one(thick, takes, 0), tb = h4_times_one(thick, takes, 1), tc = h4_times_one(thick, takes, 2), td = h4_times_one(thick, takes, 3);
  const w4h a2 = a - h4_times(a, ta), b2 = b - h4_times(b, tb), c2 = c - h4_times(c, tc);
  if (fine) h4_keep(four, h4_greatest(d, td));
  h4_keep(to, a2), h4_keep(two, b2), h4_keep(three, c2);
}

INLINE void threads(int16_t *restrict row, int wide, const struct ink *restrict inks, const struct run *restrict runs, int n, int fine) {
  for (; n > 0; n--, runs++) {
    const struct run at = *runs;
    const w4h takes = takes_of(inks + at.ink, at.much);
    int16_t *to = row + at.x;
    int off = at.off;
    if (at.many <= 4) {
      const w4h far = h4_steady(off, at.on);
      ink_four(to, wide, takes, h4_thick(h4_times(far, far), fine), fine);
      continue;
    }
    for (int many = at.many; many > 0; many -= 8, to += 8, off += 8 * at.on) {
      const w8i far = w8_steady(off, at.on);
      ink(to, wide, takes, w8_thick(w8_times(far, far), fine), fine);
    }
  }
}
// (Those apart: past either end, a point is as far from the thread as from
// the end.)
INLINE void ends(int16_t *restrict row, int wide, const struct ink *restrict inks, const struct run *restrict runs, int n, const struct thread *restrict threads, int y, int fine) {
  for (; n > 0; n--, runs++) {
    const struct run at = *runs;
    const w4h takes = takes_of(inks + at.ink, at.much);
    const struct thread *of = threads + (uint16_t)at.off;
    const int across = at.x - of->x, down = y - of->row, step = of->along[0];
    const int along = across * step + down * of->along[1];
    int off = (of->off[0] + across * of->off[1] + down * of->off[2]) >> 8, back = of->past[0] - along, past = of->past[1] + along;
    int16_t *to = row + at.x;
    for (int many = at.many; many > 0; many -= 8, to += 8, off += 8 * at.on, back -= 8 * step, past += 8 * step) {
      const w8i far = w8_steady_far(off, at.on);
      const w8i over = w8_greatest(w8_greatest(w8_steady_far(back, -step), w8_steady_far(past, step)), w8(0));
      w8i thick = w8_thick(w8_more(w8_times(far, far), w8_times(over, over)), fine);
      if (many < 8) thick &= w8_load(among + 8 - many);
      ink(to, wide, takes, thick, fine);
    }
  }
}

void sonora_threads(int16_t *restrict row, int wide, const struct ink *restrict inks, const struct run *restrict runs, int n, int fine) {
  if (fine) threads(row, wide, inks, runs, n, 1); else threads(row, wide, inks, runs, n, 0);
}
void sonora_threads_ends(int16_t *restrict row, int wide, const struct ink *restrict inks, const struct run *restrict runs, int n, const struct thread *restrict threads, int y, int fine) {
  if (fine) ends(row, wide, inks, runs, n, threads, y, 1); else ends(row, wide, inks, runs, n, threads, y, 0);
}

// --- rules --------------------------------------------------------------------------

// Threads of a surface that is seen from the side. How much of its ink one
// has changes from row to row (by `more`, which is put before what the ink
// is, as `ink` has it), and how wide it is, from a few rows to the next. And
// where they crowd, each is only seen between two lines. Those of one kind of
// row are apart from the others: `end` is the end that is near, and one more,
// or nothing. All places are where the first of the few rows crosses them, and
// how much farther on that is with each, in 4096ths of a point.
struct rule { int32_t from, over, wide; uint32_t ink, more; int32_t on; uint16_t end; uint8_t first, many; };
struct kept { struct rule rule; int32_t left, left_over, right, right_over; };
// Where one ends: a point of the grid that is near, and what a thread's
// points have, and how far that is before the line past which there is
// nothing more of it.
struct end { struct thread at; int32_t left[3]; };

// Where a row crosses them: in full, between lines, and near an end.
struct ruled { int32_t runs, cuts, ends; };

INLINE uint32_t *rule(const struct rule *restrict at, int down, int from, int to, uint32_t *restrict run) {
  const int first = at->from + down * at->over, last = (first + at->wide) >> 12, on = at->on;
  if (from < first >> 12) from = first >> 12;
  if (to > last) to = last;
  const int many = to - from;
  if (many <= 0) return run;
  const int off = at->end ? at->end - 1 : off_at(from, first, on);
  run[0] = (uint32_t)from | (uint32_t)many << 16, run[1] = at->ink + (uint32_t)down * at->more, run[2] = ((uint32_t)off & 0xffff) | (uint32_t)on << 16;
  return run + 3;
}
INLINE int32_t kept(const struct kept *restrict at, int n, unsigned down, int wide, struct run *restrict runs) {
  uint32_t *run = (uint32_t *)runs;
  for (; n > 0; n--, at++) {
    if (down - at->rule.first >= at->rule.many) continue;
    const int left = (at->left + (int)down * at->left_over) >> 12, right = (at->right + (int)down * at->right_over) >> 12;
    run = rule(&at->rule, (int)down, left < 0 ? 0 : left, right > wide ? wide : right, run);
  }
  return (int32_t)((struct run *)run - runs);
}
void sonora_rules_cross(struct ruled *restrict ruled, struct run *restrict runs, struct run *restrict cuts, struct run *restrict ends, const struct rule *restrict rules, int n, const struct kept *restrict between, int m, const struct kept *restrict ending, int k, unsigned down, int wide) {
  uint32_t *run = (uint32_t *)runs;
  for (; n > 0; n--, rules++) if (down - rules->first < rules->many) run = rule(rules, (int)down, 0, wide, run);
  *ruled = (struct ruled){(int32_t)((struct run *)run - runs), kept(between, m, down, wide, cuts), kept(ending, k, down, wide, ends)};
}

INLINE void rules_cut(int16_t *restrict row, int wide, const struct ink *restrict inks, const struct run *restrict runs, int n, int fine) {
  for (; n > 0; n--, runs++) {
    const struct run at = *runs;
    const w4h takes = takes_of(inks + at.ink, at.much);
    int16_t *to = row + at.x;
    int off = at.off;
    if (at.many <= 4) {
      const w4h far = h4_steady(off, at.on);
      ink_four(to, wide, takes, h4_thick(h4_times(far, far), fine) & h4_load(among + 8 - at.many), fine);
      continue;
    }
    for (int many = at.many; many > 0; many -= 8, to += 8, off += 8 * at.on) {
      const w8i far = w8_steady(off, at.on);
      w8i thick = w8_thick(w8_times(far, far), fine);
      if (many < 8) thick &= w8_load(among + 8 - many);
      ink(to, wide, takes, thick, fine);
    }
  }
}
INLINE void rules_end(int16_t *restrict row, int wide, const struct ink *restrict inks, const struct run *restrict runs, int n, const struct end *restrict ends, int y, int fine) {
  for (; n > 0; n--, runs++) {
    const struct run at = *runs;
    const w4h takes = takes_of(inks + at.ink, at.much);
    const struct end *end = ends + (uint16_t)at.off;
    const struct thread *of = &end->at;
    const int across = at.x - of->x, down = y - of->row, step = of->along[0], on = of->off[1] >> 8;
    const int along = across * step + down * of->along[1];
    int off = (of->off[0] + across * of->off[1] + down * of->off[2]) >> 8, back = of->past[0] - along, past = of->past[1] + along;
    int left = end->left[0] + across * end->left[1] + down * end->left[2];
    int16_t *to = row + at.x;
    for (int many = at.many; many > 0; many -= 8, to += 8, off += 8 * on, back -= 8 * step, past += 8 * step, left += 8 * end->left[1]) {
      const w8i far = w8_steady_far(off, on);
      const w8i over = w8_greatest(w8_greatest(w8_steady_far(back, -step), w8_steady_far(past, step)), w8(0));
      w8i thick = w8_thick(w8_more(w8_times(far, far), w8_times(over, over)), fine) & (w8_steady_far(left, end->left[1]) > w8(0));
      if (many < 8) thick &= w8_load(among + 8 - many);
      ink(to, wide, takes, thick, fine);
    }
  }
}
void sonora_rules(int16_t *restrict row, int wide, const struct ink *restrict inks, const struct run *restrict cuts, int n, const struct run *restrict runs, int m, const struct end *restrict ends, int y, int fine) {
  if (fine) rules_cut(row, wide, inks, cuts, n, 1), rules_end(row, wide, inks, runs, m, ends, y, 1);
  else rules_cut(row, wide, inks, cuts, n, 0), rules_end(row, wide, inks, runs, m, ends, y, 0);
}

// A hoop seen at a slant, which is laid over some points of a row as a thread
// is: where the first of them is and how much farther each is, both in parts
// of how far it is from the middle to the hoop along it and up, and one over
// how far that is. (How far from it a point is, is near enough how much more
// or less than one it is in those, over how fast that changes there.)
struct hoop { float at[2], on[2], over[2]; };
void sonora_hoop(int16_t *restrict row, int wide, const struct ink *restrict of, const struct hoop *restrict hoop, float thin, int eights) {
  const w4h takes = takes_of(of, 32767);
  const w4f count = {0.0f, 1.0f, 2.0f, 3.0f};
  float u0 = hoop->at[0], v0 = hoop->at[1];
  for (; eights > 0; eights--, row += 8) {
    int16_t much[8] __attribute__((aligned(16)));
    for (int half = 0; half < 8; half += 4, u0 += 4.0f * hoop->on[0], v0 += 4.0f * hoop->on[1]) {
      const w4f u = u0 + hoop->on[0] * count, v = v0 + hoop->on[1] * count, past = u * u + v * v - 1.0f;
      const w4f a = u * hoop->over[0], b = v * hoop->over[1], off = past * (0.5f + 0.125f * past);
      w4f left = w4_greatest(1.0f - off * off * w4_over(a * a + b * b) * thin, w4(0.0f));
      left *= left, left *= left;
      w4_keep_part(much + half, left * left);
    }
    ink(row, wide, takes, w8_load(much), 1);
  }
}

// So much of the way from one color to another at each point: as much as is
// across, `down` of it.
void sonora_threads_ground(int16_t *restrict row, int wide, const int16_t *restrict from, const int16_t *restrict to, const int16_t *restrict across, int down, int n) {
  for (int c = 0; c < 3; c++, row += wide) {
    const w8i color = w8(from[c]);
    const int16_t more = (int16_t)(((to[c] - from[c]) * down + 16384) >> 15);
    for (int i = 0; i < n; i += 8) w8_keep(row + i, color + w8_times_by(w8_load(across + i), more));
  }
}

// --- finishing ------------------------------------------------------------------------

// The three colors of a row from two that have every second point of it, the
// row above and the one below, or itself twice.
void sonora_threads_spread(int16_t *restrict row, int wide, const int16_t *above, const int16_t *below, int half, int n) {
  for (int c = 0; c < 3; c++, row += wide, above += half, below += half) {
    int i = 0;
#ifdef __ARM_NEON
    int16x8_t last = vrhaddq_s16(vld1q_s16(above), vld1q_s16(below));
    for (; i < n; i += 16) {
      const int16x8_t next = vrhaddq_s16(vld1q_s16(above + i / 2 + 8), vld1q_s16(below + i / 2 + 8));
      const int16x8x2_t both = {{last, vhaddq_s16(last, vextq_s16(last, next, 1))}};
      vst2q_s16(row + i, both);
      last = next;
    }
#else
    for (; i < n; i += 2) {
      const int a = (above[i / 2] + below[i / 2] + 1) >> 1, b = (above[i / 2 + 1] + below[i / 2 + 1] + 1) >> 1;
      row[i] = (int16_t)a, row[i + 1] = (int16_t)((a + b) >> 1);
    }
#endif
  }
}

// Finish a row: first so much of the way toward a color, `least` everywhere
// and more by how far across a point is, and then the bound, which lets go of
// `loose` of its hold where the ink is as deep as can be.
void sonora_threads_show(const uint8_t *restrict shown, const int16_t *restrict held, int knee, int day, const int16_t *restrict row, int wide, const int16_t *restrict color, const int16_t *restrict across, int down, int least, int loose, int n, uint8_t *restrict rgba) {
  const w8v3 paper = {w8(color[0]), w8(color[1]), w8(color[2])};
  for (; n > 0; n -= 8, row += 8, across += 8, rgba += 32) {
    w8v3 c = {w8_load(row), w8_load(row + wide), w8_load(row + 2 * wide)};
    w8i deep = w8_load(row + 3 * wide);
    if (down | least) {
      const w8i k = w8((int16_t)least) + w8_times_by(w8_load(across), (int16_t)down);
      c = w8_mix3(c, paper, k), deep -= w8_times(deep, k);
    }
    const w8i free = w8_times_by(deep, (int16_t)loose);
    if (n >= 8) {
      show(shown, held, knee, day, c, 0, &free, 0, rgba);
    } else {
      uint8_t out[32];
      show(shown, held, knee, day, c, 0, &free, 0, out);
      for (int i = 0; i < n; i++) memcpy(rgba + 4 * i, out + 4 * i, 3);
    }
  }
}
