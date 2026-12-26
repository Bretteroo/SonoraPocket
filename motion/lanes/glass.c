// SPDX-License-Identifier: AGPL-3.0-only

// The rows of glass (../src/pictures/glass.rs says how they are laid out).
// Places in the window are in 16384ths of a cell, and come round after four.

#include "more.h"

enum { TILE = 8, DONE = 512, FAR = 32767, SIDE = 255 };

// A pane: where its middle is, where its cell begins, how bright it is now (as
// the steps of its finished colors go), its color and what of the band of
// sunlight it lets through in each color, how light it is, and how near it is to
// having no color at all.
struct pane { int16_t at[2], cell[2], bright, light, color[3], tint[3], dim, unused; };

// The panes that can be the nearest or the second nearest to a point of a tile
// of eight points by eight rows, those that can be the nearest first: how many
// of either there are, and which are left out for some of the tile's points.
struct tile { uint8_t pane[TILE], near, many, part, unused; };

struct window {
  // The colors of each pane when they are finished, by how bright it is.
  const uint32_t *done;
  const struct pane *panes;
  // By two distances times themselves added up, one over the root of twice
  // that; and by how much farther the second nearest pane is than the nearest:
  // how much that leaves of its steps, and how much of the glass there is there,
  // and that as bright as its thickness lets it be.
  const int16_t *over, *lead, *leads;
  // How much the bound leaves of a color, by how light it is.
  const int16_t *held;
  // How many times over the colors are halved.
  int32_t halved;
  int16_t behind[3], behind_light;
};

// What is known at every eighth point of the two rows a row is between: how far
// across the window and how far down it a point is, and the sunlight, as the
// steps of finished colors go, and as it is.
struct nodes { const int16_t *above[4], *below[4]; int32_t down; };

// How far across and down its cell the middle of each pane is, in 8192ths, so
// many cells to a row.
struct sites { const int16_t *across, *down; int32_t wide; };

// The two least of sixteen numbers.
INLINE void two_least(w8i a, w8i b, int *restrict one, int *restrict two) {
#ifdef __ARM_NEON
  const int16x8_t less = vminq_s16(Q16(a), Q16(b)), more = vmaxq_s16(Q16(a), Q16(b));
  int16x4_t l = vmin_s16(vget_low_s16(less), vget_high_s16(less));
  int16x4_t m = vmin_s16(vmax_s16(vget_low_s16(less), vget_high_s16(less)), vmin_s16(vget_low_s16(more), vget_high_s16(more)));
#define HALVE(by) { const int16x4_t other = vext_s16(l, l, by), others = vext_s16(m, m, by); m = vmin_s16(vmax_s16(l, other), vmin_s16(m, others)), l = vmin_s16(l, other); }
  HALVE(2) HALVE(1)
#undef HALVE
  const int both = vget_lane_s32(vreinterpret_s32_s16(vzip_s16(l, m).val[0]), 0);
  *one = (int16_t)both, *two = both >> 16;
#else
  *one = *two = 32767;
  for (int i = 0; i < 16; i++) {
    const int v = i < 8 ? a[i] : b[i - 8];
    if (v < *one) *two = *one, *one = v; else if (v < *two) *two = v;
  }
#endif
}

// Which of sixteen it is so of, a bit for each, and which of sixteen others.
INLINE uint32_t which_of(w8i a, w8i b, w8i c, w8i d) {
#ifdef __ARM_NEON
  static const uint8_t bits[8] __attribute__((aligned(8))) = {1, 2, 4, 8, 16, 32, 64, 128};
  const uint8x8_t bit = vld1_u8(bits);
#define BITS(v) vand_u8(vmovn_u16((uint16x8_t)(v)), bit)
  const uint8x8_t v = vpadd_u8(vpadd_u8(BITS(a), BITS(b)), vpadd_u8(BITS(c), BITS(d)));
#undef BITS
  return vget_lane_u32(vreinterpret_u32_u8(vpadd_u8(v, v)), 0);
#else
  return w8_which(a) | w8_which(b) << 8 | w8_which(c) << 16 | w8_which(d) << 24;
#endif
}

// The panes of each tile. `across` and `down` are how far across the cells and
// how far down them every eighth point of every eighth row is, `nodes` of them
// to a row, in 16384ths of a cell.
void sonora_glass_tiles(const struct sites *restrict sites, const int32_t *restrict across, const int32_t *restrict down, int nodes, int wide, int high, struct tile *restrict tiles) {
  // A tile's cells are one or two across, and one or two down. By which: the
  // cells that any of its points has a pane of, of the four by four from the
  // one before its first on, and those that all of its points have.
  int16_t any[4][16], all[4][16];
  uint32_t of_all[4];
  for (int k = 0; k < 4; k++) {
    of_all[k] = 0;
    for (int i = 0; i < 16; i++) {
      const int x = i % 4, y = i / 4, more = k % 2, deep = k / 2;
      any[k][i] = -(x <= 2 + more && y <= 2 + deep), all[k][i] = -(x >= more && x <= 2 && y >= deep && y <= 2);
      of_all[k] |= (uint32_t)(all[k][i] & 1) << i;
    }
  }
  static const int16_t steps[4] = {-16384, -8192, 0, 8192};
  const w8i columns = w8_fours(steps, steps);
  for (int y = 0; y < high; y++) {
    for (int x = 0; x < wide; x++, tiles++) {
      const int32_t *restrict a = across + y * nodes + x, *restrict b = a + nodes, *restrict c = down + y * nodes + x, *restrict d = c + nodes;
      const int32_t ax[4] = {a[0], a[1], b[0], b[1]}, ay[4] = {c[0], c[1], d[0], d[1]};
      const int mx = (ax[0] + ax[1] + ax[2] + ax[3]) >> 2, my = (ay[0] + ay[1] + ay[2] + ay[3]) >> 2;
      int left = ax[0], right = ax[0], top = ay[0], bottom = ay[0], reach = 0;
      for (int k = 0; k < 4; k++) {
        const int dx = ax[k] - mx, dy = ay[k] - my, far = dx * dx + dy * dy;
        reach = far > reach ? far : reach;
        left = ax[k] < left ? ax[k] : left, right = ax[k] > right ? ax[k] : right;
        top = ay[k] < top ? ay[k] : top, bottom = ay[k] > bottom ? ay[k] : bottom;
      }
      left >>= 14, top >>= 14;
      const int kind = (right >> 14 > left) + 2 * (bottom >> 14 > top);
      const int before = (top - 1) * sites->wide + left - 1;
      const int16_t *restrict sx = sites->across + before, *restrict sy = sites->down + before;
      const int w = sites->wide;
      const w8i px = w8((mx >> 1) - (left + 1) * 8192), one_down = w8_halves(0, 8192);
      const w8i py = w8((my >> 1) - (top - 1) * 8192);
#define FAR_OF(row) ({ const w8i dx = w8_fours(sx + (row) * w, sx + ((row) + 1) * w) + columns - px, dy = w8_fours(sy + (row) * w, sy + ((row) + 1) * w) + one_down + w8((row) * 8192 - 16384) - py + w8(16384); w8_more(w8_squared(dx), w8_squared(dy)); })
      const w8i far = FAR_OF(0), farther = FAR_OF(2);
#undef FAR_OF
      int one, two;
      two_least(w8_pick(w8_load(all[kind]), far, w8(FAR)), w8_pick(w8_load(all[kind] + 8), farther, w8(FAR)), &one, &two);
      // From the tile's middle to its farthest corner a pane comes no nearer
      // than by that much, and another goes no farther.
      const w4f of = w4_sqrt(__builtin_convertvector(((w4i){reach, one, two, 0}), w4f) * (w4f){1.0f / 268435456.0f, 1.0f / 2048.0f, 1.0f / 2048.0f, 0.0f});
      const w4f within = of + 2.0f * of[0];
      const w4i most = __builtin_convertvector(within * within * 2048.0f, w4i) + 3;
      const w8i near = w8(most[1] < FAR ? most[1] : FAR - 1), many = w8(most[2] < FAR ? most[2] : FAR - 1);
      const w8i here = w8_load(any[kind]), there = w8_load(any[kind] + 8);
      const uint32_t bits = which_of((far <= near) & here, (farther <= near) & there, (far <= many) & here, (farther <= many) & there);
      struct tile tile = {{0}, 0, 0, 0, 0};
      uint32_t some = bits & 0xffff;
      for (int k = 0; k < 2; k++, some = (bits >> 16) & ~bits & 0xffff) {
        for (; some && tile.many < TILE; some &= some - 1) {
          const int i = __builtin_ctz(some);
          tile.part |= (uint8_t)((~of_all[kind] >> i & 1) << tile.many);
          tile.pane[tile.many++] = (uint8_t)(before + i / 4 * w + i % 4);
        }
        if (!k) tile.near = tile.many;
      }
      *tiles = tile;
    }
  }
}

INLINE w8i far(const struct pane *restrict pane, int part, w8i x, w8i y) {
  const w8i dx = x - w8(pane->at[0]), dy = y - w8(pane->at[1]);
  const w8i d = w8_more(w8_squared(dx), w8_squared(dy));
  if (!part) return d;
  // A point has only the panes of its own cell and of the eight about it.
  return w8_pick((x - w8(pane->cell[0]) >= w8(-16384)) & (y - w8(pane->cell[1]) >= w8(-16384)), d, w8(FAR));
}

// The eight points of a block with the band of sunlight on them.
static __attribute__((noinline)) void sunlit(const uint8_t *restrict shown, const struct window *restrict window, const struct tile *restrict tile, const struct pane *restrict only, w8i which, w8i v, w8i sun, w8i shaft, uint8_t *restrict rgba) {
  w8i of[8];
  if (only) {
    for (int c = 0; c < 3; c++) of[c] = w8(only->color[c]), of[3 + c] = w8(only->tint[c]);
    of[6] = w8(only->light), of[7] = w8(only->dim);
  } else {
    int16_t at[8], each[8][8];
    w8_keep(at, which);
    for (int i = 0; i < 8; i++) {
      const struct pane *pane = window->panes + tile->pane[at[i]];
      for (int c = 0; c < 3; c++) each[c][i] = pane->color[c], each[3 + c][i] = pane->tint[c];
      each[6][i] = pane->light, each[7][i] = pane->dim;
    }
    for (int k = 0; k < 8; k++) of[k] = w8_load(each[k]);
  }
  const struct pairs glass = w8_two_from(window->leads, v);
  const w8i much = w8_times(sun, glass.b);
  // No lighter than the bound, which it comes up to gently.
  const w8i light = w8_more(w8_times(of[6], much), w8(window->behind_light >> window->halved));
  const w8i held = w8_from(window->held, light >> 3), left = w8_times(much, held);
  // A pane with next to no color has the sunlight's own.
  const w8i own = w8_shifted(w8_times(sun, of[7]), 3), band = w8_times(shaft, glass.a);
  const w8i up = w8(1 << window->halved);
  w8i col[3], spark[3];
  for (int c = 0; c < 3; c++) {
    col[c] = w8_times(of[c], left) * up + w8_times(w8(window->behind[c]), held);
    spark[c] = w8_times(band, w8(P14(0.06f * 0.35f)) + w8_times(of[3 + c], own));
  }
  const struct bound unbound = {window->held, 32767, 0};
  w8_put(shown, &unbound, col, spark, rgba);
}

// `n` points, whole eights, of a row; `shaft` is how much of the band of
// sunlight is on each, and there is room for what is known at every eighth in
// `room`.
void sonora_glass(const uint8_t *restrict shown, const struct window *restrict window, const struct tile *restrict tiles, const struct nodes *restrict nodes, const int16_t *restrict shaft, int n, int16_t *restrict room, uint8_t *restrict rgba) {
  const int apart = n / 8 + 8;
  int16_t *restrict known[4];
  for (int k = 0; k < 4; k++) {
    known[k] = room + k * apart;
    for (int i = 0; i <= n / 8; i += 8) {
      const w8i above = w8_load(nodes->above[k] + i);
      w8_keep(known[k] + i, above + w8_times_by(w8_load(nodes->below[k] + i) - above, (int16_t)nodes->down));
    }
  }
  for (int b = 0; b < n / 8; b++, rgba += 32) {
    const struct tile *tile = tiles + b;
    const w8i x = w8_ramp(known[0][b], known[0][b + 1]), y = w8_ramp(known[1][b], known[1][b + 1]);
    w8i first = far(window->panes + tile->pane[0], tile->part & 1, x, y), second = w8(FAR), which = w8(0);
    int k = 1;
    for (; k < tile->near; k++) {
      const w8i d = far(window->panes + tile->pane[k], tile->part >> k & 1, x, y), nearer = d < first;
      second = w8_least(second, w8_greatest(d, first)), first = w8_least(d, first), which = w8_pick(nearer, w8(k), which);
    }
    for (; k < tile->many; k++) second = w8_least(second, far(window->panes + tile->pane[k], tile->part >> k & 1, x, y));
    // How much farther the second is than the first: the difference of the two
    // times themselves, over the two added up, which is near enough to the root
    // of twice what they add up to times themselves.
    const w8i over = w8_from(window->over, (w8i)((w8u)w8_more(first, second) >> 4));
    const w8i v = w8_least(w8_times(w8_shifted(second - first, 2), over), w8(4095)) >> 1;
    const struct pane *only = tile->near == 1 ? window->panes + tile->pane[0] : !w8_some(which != w8(which[0])) ? window->panes + tile->pane[which[0]] : 0;
    if (shaft[8 * b] | shaft[8 * b + 7]) {
      sunlit(shown, window, tile, only, which, v, w8_ramp(known[3][b], known[3][b + 1]), w8_load(shaft + 8 * b), rgba);
      continue;
    }
    const w8i bright = w8_times(w8_ramp(known[2][b], known[2][b + 1]), w8_from(window->lead, v));
    if (only) {
      const uint32_t *restrict done = window->done + DONE * (only - window->panes);
      uint32_t at[4], of[8];
      w8_apart(w8_times_by(bright, only->bright) >> 6, at);
      for (int i = 0; i < 4; i++) of[2 * i] = done[at[i] & 0xffff], of[2 * i + 1] = done[at[i] >> 16];
      memcpy(rgba, of, 32);
    } else {
      int16_t of[8], at[8];
      w8_keep(of, which), w8_keep(at, bright);
      for (int i = 0; i < 8; i++) {
        const int pane = tile->pane[of[i]];
        memcpy(rgba + 4 * i, window->done + DONE * pane + (at[i] * window->panes[pane].bright >> 21), 4);
      }
    }
  }
}
