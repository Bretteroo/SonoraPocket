// SPDX-License-Identifier: AGPL-3.0-only

// The rows of pool (../src/pictures/pool.rs says how they are laid out).

#include "eights.h"

INLINE w4f four_at(const float *v) { w4f x; memcpy(&x, v, sizeof x); return x; }
INLINE void put_four(float *v, w4f x) { memcpy(v, &x, sizeof x); }
// Four fractions as so many 16384ths of one, no more than sixteen bits hold.
#ifdef __ARM_NEON
INLINE void w4_keep_light(int16_t *to, w4f x) { vst1_s16(to, vqmovn_s32(vcvtq_n_s32_f32((float32x4_t)x, 14))); }
#else
INLINE void w4_keep_light(int16_t *to, w4f x) { for (int i = 0; i < 4; i++) to[i] = s_bounded((int)(s_min(x[i], 4.0f) * 16384.0f)); }
#endif

// A train of ripples: how quickly it goes by across and down, where it is,
// and how much it tilts the water, across and down.
struct ripple { float across, down, at, tilt[2]; };

// What there is at a corner of a block, besides the nets: where it is in the
// tiles, across and down, in 65536ths of one; how much light each net has; and
// the floor's color.
enum { TILE_X, TILE_Y, LIT, LIT_TOO, FLOOR, CORNER = 8 };

struct told {
  // Where in Sonora's screen what has slid begins, and the clock.
  float pan[2], t;
  float upper[3], lower[3];
};

// The corners along a line, `on` apart: what is above, and for the nets where
// each is in them, and how far apart from the green the red and blue are.
void sonora_pool_corners(const uint32_t *restrict four, const struct ripple *restrict ripples, int many, const struct told *restrict told, float x, float y, float on, int n, int16_t *restrict out, float *restrict qx, float *restrict qy, float *restrict sx, float *restrict sy) {
  const float ax = x + told->pan[0], ay = y + told->pan[1], t = told->t;
  const w4f nth = {0.0f, 1.0f, 2.0f, 3.0f};
  for (int i = 0; i < n; i++) sx[i] = 0.0f, sy[i] = 0.0f;
  for (int k = 0; k < many; k++) {
    const struct ripple r = ripples[k];
    const float each = r.across * on, turn = 4.0f * each;
    const w4f th = r.across * ax + r.down * ay + r.at + each * nth;
    const float ct = s_cos(turn), st = s_sin(turn);
    w4f c = w4_cos(th), s = w4_sin(th);
    for (int i = 0; i < n; i += 4) {
      put_four(sx + i, four_at(sx + i) + r.tilt[0] * c);
      put_four(sy + i, four_at(sy + i) + r.tilt[1] * c);
      const w4f was = c;
      c = c * ct - s * st, s = s * ct + was * st;
    }
  }
  const struct easing ease = w8_easing();
  for (int i = 0; i < n; i += 8) {
    w4f px[2], py[2], tx[2], ty[2], lx[2], ly[2];
    int16_t is[CORNER][8] __attribute__((aligned(16)));
    for (int h = 0; h < 2; h++) {
      const int j = i + 4 * h;
      const w4f across = ax + on * ((float)j + nth), tilt_x = four_at(sx + j), tilt_y = four_at(sy + j);
      px[h] = (across + 0.5f * tilt_x) * (1.0f / 96.0f) + t * 0.05f;
      py[h] = (ay + 0.5f * tilt_y) * (1.0f / 62.0f) + t * 0.012f;
      tx[h] = (across + 0.6f * tilt_x) * (65536.0f / 56.0f), ty[h] = (ay + 0.6f * tilt_y) * (65536.0f / 56.0f);
      lx[h] = across, ly[h] = w4(ay);
      const w4f down = w4_smoothstep(w4(-0.2f), w4(1.1f), ((x + on * ((float)j + nth)) * 0.6f + y) * (1.0f / 720.0f));
      for (int c = 0; c < 3; c++) w4_keep_part(is[FLOOR + c] + 4 * h, told->upper[c] + (told->lower[c] - told->upper[c]) * down);
      put_four(sx + j, 0.0006f * tilt_x), put_four(sy + j, 0.0006f * tilt_y);
    }
#define NOISE(x0, x1, y0, y1) w8_noise(four, ease, w8_round((x0) * 256.0f, (x1) * 256.0f), w8_round((y0) * 256.0f, (y1) * 256.0f))
    int16_t aside[2][8];
    w8_keep(aside[0], NOISE(px[0] * 0.8f + t * 0.1f, px[1] * 0.8f + t * 0.1f, py[0] * 0.8f + 3.1f, py[1] * 0.8f + 3.1f));
    w8_keep(aside[1], NOISE(px[0] * 0.8f + 7.7f, px[1] * 0.8f + 7.7f, py[0] * 0.8f + t * 0.09f, py[1] * 0.8f + t * 0.09f));
    for (int k = 0; k < 8; k++) {
      qx[i + k] = px[k / 4][k % 4] + aside[0][k] * (0.22f / ALL_NOISE) - 0.11f;
      qy[i + k] = py[k / 4][k % 4] + aside[1][k] * (0.22f / ALL_NOISE) - 0.11f;
    }
    // How much light falls through here.
    const w8i lit = NOISE(lx[0] * 0.006f - t * 0.12f, lx[1] * 0.006f - t * 0.12f, ly[0] * 0.006f + t * 0.1f, ly[1] * 0.006f + t * 0.1f);
    const w8i too = NOISE(lx[0] * 0.007f + t * 0.1f, lx[1] * 0.007f + t * 0.1f, ly[0] * 0.007f + 9.0f, ly[1] * 0.007f + 9.0f);
#undef NOISE
    w8_keep(is[LIT], W8(P15(0.3f)) + w8_by(w8_ease(w8_part(lit, 0.15f * ALL_NOISE, 0.55f * ALL_NOISE)), 0.7f));
    w8_keep(is[LIT_TOO], w8_ease(w8_part(too, 0.45f * ALL_NOISE, 0.4f * ALL_NOISE)));
    w8_keep(is[TILE_X], (w8i)w8_round(tx[0], tx[1])), w8_keep(is[TILE_Y], (w8i)w8_round(ty[0], ty[1]));
    for (int k = 0; k < 8; k++, out += CORNER) for (int c = 0; c < CORNER; c++) out[c] = c < CORNER - 1 ? is[c][k] : 0;
  }
}

// The cells of a net: their middles and how large each is, row by row, from
// the one at (left, top) on.
struct net { const float *x, *y, *round; int left, top, wide, high; float aside[2]; };

// A cell that may be one of the two nearest to a point of a block: how far
// off its rim is at the block's left side, how much further at its right one,
// and by how much the red and the blue have it nearer or further, the same
// way: along the block's upper side, and along its lower one.
struct cell { int16_t above[4], below[4]; };

// Where a line of corners is in a net, for each of them: across and down, and
// how far off the red and the blue are.
struct place { const float *x, *y, *sx, *sy; };

// How many corners there can be to a line, and columns of cells.
enum { MOST_CORNERS = 256, MOST_COLUMNS = 40 };
// Which cell each corner of a line is in; which rows of cells are near it;
// and which of the corners have a column of cells near, from one up to
// another.
struct in { int16_t across[MOST_CORNERS], down[MOST_CORNERS], from[MOST_COLUMNS], to[MOST_COLUMNS]; int rows[2]; };

static void in_cells(const struct net *restrict net, const struct place *restrict at, int n, struct in *restrict in) {
  for (int k = 0; k < net->wide; k++) in->from[k] = MOST_CORNERS, in->to[k] = 0;
  in->rows[0] = net->high, in->rows[1] = 0;
  for (int i = 0; i < n; i++) {
    int x = (int)s_floor(at->x[i] + net->aside[0]) - net->left, y = (int)s_floor(at->y[i] + net->aside[1]) - net->top;
    x = x < 1 ? 1 : x > net->wide - 2 ? net->wide - 2 : x, y = y < 1 ? 1 : y > net->high - 2 ? net->high - 2 : y;
    in->across[i] = (int16_t)x, in->down[i] = (int16_t)y;
    for (int k = x - 1; k <= x + 1; k++) {
      if (i < in->from[k]) in->from[k] = (int16_t)i;
      in->to[k] = (int16_t)(i + 1);
    }
    if (y - 1 < in->rows[0]) in->rows[0] = y - 1;
    if (y + 1 > in->rows[1]) in->rows[1] = y + 1;
  }
  // (A block has each of its cells at both of its sides.)
  for (int k = 0; k < net->wide; k++) in->from[k] -= in->from[k] > 0, in->to[k] += in->to[k] < n;
}

// What is kept of a line of corners: how far off each cell near it is from
// each corner, and by how much the colors move that; and which row of cells
// the first of them is of. `wide` is how much further on the next cell's are.
struct line { int16_t *off, *aside; int top, wide; };
#define OF(line, what, j, k) ((line).what + (((j) - (line).top) * net->wide + (k)) * (line).wide)

static void far_off(const struct net *restrict net, const struct place *restrict at, const struct in *restrict in, const int rows[2], int fringe, struct line *restrict line) {
  line->top = rows[0];
  for (int j = rows[0]; j <= rows[1]; j++) {
    for (int k = 0; k < net->wide; k++) {
      const int cell = j * net->wide + k, to = in->to[k];
      const float x = net->x[cell] - net->aside[0], y = net->y[cell] - net->aside[1], round = net->round[cell];
      int16_t *off = OF(*line, off, j, k), *aside = OF(*line, aside, j, k);
      for (int i = in->from[k] & ~3; i < to; i += 4) {
        const w4f dx = four_at(at->x + i) - x, dy = four_at(at->y + i) - y, far = dx * dx + dy * dy + 1e-6f;
#if defined(__ARM_NEON) && !defined(__aarch64__)
        // (Once nearer is near enough here.)
        float32x4_t over = vrsqrteq_f32((float32x4_t)far);
        over = vmulq_f32(over, vrsqrtsq_f32(vmulq_f32((float32x4_t)far, over), over));
#else
        const w4f over = w4_inversesqrt(far);
#endif
        w4_keep_light(off + i, far * (w4f)over - round);
        if (fringe) w4_keep_light(aside + i, (four_at(at->sx + i) * dx + four_at(at->sy + i) * dy) * (w4f)over);
      }
    }
  }
}

// The least and the most of a number four corners have.
INLINE int least_of(const int16_t *a, const int16_t *b) { int v = a[0]; v = a[1] < v ? a[1] : v, v = b[0] < v ? b[0] : v; return b[1] < v ? b[1] : v; }
INLINE int most_of(const int16_t *a, const int16_t *b) { int v = a[0]; v = a[1] > v ? a[1] : v, v = b[0] > v ? b[0] : v; return b[1] > v ? b[1] : v; }

// Which cells of a net matter in each block of each band between two lines of
// corners. How many there are of each goes to `many`, and where a band's begin
// to `begin`; how many there are of all of them is returned. `room` has space
// for four numbers of each cell for each of `wide` corners.
int sonora_pool_cells(const struct net *restrict net, const struct place *restrict places, int lines, int blocks, int fringe, int16_t *restrict room, int wide, uint8_t *restrict many, struct cell *restrict cells, int32_t *restrict begin) {
  const int all = net->wide * net->high * wide;
  struct in in[3];
  struct line line[2] = {{room, room + all, 0, wide}, {room + 2 * all, room + 3 * all, 0, wide}};
  struct cell *to = cells;
  in_cells(net, &places[0], blocks + 1, &in[0]);
  in_cells(net, &places[1], blocks + 1, &in[1]);
  for (int n = -1; n + 1 < lines; n++) {
    // The next line, for the rows of cells near it and those by it.
    const struct in *upper = &in[(n + 3) % 3], *lower = &in[(n + 1) % 3];
    if (n + 2 < lines && n >= 0) in_cells(net, &places[n + 2], blocks + 1, &in[(n + 2) % 3]);
    int rows[2] = {lower->rows[0], lower->rows[1]};
    for (int by = n; by <= n + 2; by += 2) {
      if (by < 0 || by >= lines) continue;
      const int *near = in[by % 3].rows;
      if (near[0] < rows[0]) rows[0] = near[0];
      if (near[1] > rows[1]) rows[1] = near[1];
    }
    struct line *b = &line[(n + 1) & 1];
    const struct line *a = &line[n & 1];
    far_off(net, &places[n + 1], lower, rows, fringe, b);
    if (n < 0) continue;
    // By how much at the least and the most each is off in each block, and
    // the second least of those: what is never nearer than that does not
    // matter there.
    int16_t least[MOST_CORNERS + 8] __attribute__((aligned(16))), second[MOST_CORNERS + 8] __attribute__((aligned(16)));
    for (int i = 0; i < blocks; i += 8) w8_keep(least + i, w8(32767)), w8_keep(second + i, w8(32767));
    const int top = upper->rows[0] < lower->rows[0] ? upper->rows[0] : lower->rows[0], bottom = upper->rows[1] > lower->rows[1] ? upper->rows[1] : lower->rows[1];
    for (int k = 0; k < net->wide; k++) {
      const int from = upper->from[k] > lower->from[k] ? upper->from[k] : lower->from[k], end = (upper->to[k] < lower->to[k] ? upper->to[k] : lower->to[k]) - 1;
      for (int j = top; j <= bottom; j++) {
        const int16_t *up = OF(*a, off, j, k), *down = OF(*b, off, j, k);
        for (int i = from; i < end; i += 8) {
          w8i most = w8_greatest(w8_greatest(w8_load(up + i), w8_load(up + i + 1)), w8_greatest(w8_load(down + i), w8_load(down + i + 1)));
          if (end - i < 8) most = w8_pick((w8i){0, 1, 2, 3, 4, 5, 6, 7} < w8(end - i), most, w8(32767));
          const w8i one = w8_load(least + i), two = w8_load(second + i);
          w8_keep(least + i, w8_least(one, most)), w8_keep(second + i, w8_least(two, w8_greatest(one, most)));
        }
      }
    }
    begin[n] = (int)(to - cells);
    for (int i = 0; i < blocks; i++) {
      const int left = least_of(upper->across + i, lower->across + i) - 1, right = most_of(upper->across + i, lower->across + i) + 1;
      const int first = least_of(upper->down + i, lower->down + i) - 1, last = most_of(upper->down + i, lower->down + i) + 1, bound = second[i];
      const struct cell *was = to;
      for (int k = left; k <= right; k++) {
        if (i < upper->from[k] || i < lower->from[k] || i + 1 >= upper->to[k] || i + 1 >= lower->to[k]) continue;
        const int16_t *up = OF(*a, off, first, k) + i, *down = OF(*b, off, first, k) + i;
        for (int j = first; j <= last; j++, up += net->wide * wide, down += net->wide * wide) {
          if (up[0] > bound && up[1] > bound && down[0] > bound && down[1] > bound) continue;
          to->above[0] = up[0], to->above[1] = (int16_t)(up[1] - up[0]), to->below[0] = down[0], to->below[1] = (int16_t)(down[1] - down[0]);
          if (fringe) {
            const int16_t *us = up + all, *ds = down + all;
            to->above[2] = us[0], to->above[3] = (int16_t)(us[1] - us[0]), to->below[2] = ds[0], to->below[3] = (int16_t)(ds[1] - ds[0]);
          }
          to++;
        }
      }
      *many++ = (uint8_t)(to - was);
    }
  }
  return (int)(to - cells);
}

#ifdef __ARM_NEON
INLINE w4h part_way(const struct cell *c, int16_t part) {
  const int16x4_t a = vld1_s16(c->above), b = vld1_s16(c->below);
  return (w4h)vadd_s16(a, vqrdmulh_n_s16(vsub_s16(b, a), part));
}
INLINE w8i w8_size(w8i x) { return (w8i)vqabsq_s16(Q16(x)); }
INLINE w4h w8_first(w8i x) { return (w4h)vget_low_s16(Q16(x)); }
INLINE w4h w8_last(w8i x) { return (w4h)vget_high_s16(Q16(x)); }
#else
INLINE w4h part_way(const struct cell *c, int16_t part) { w4h v; for (int i = 0; i < 4; i++) v[i] = (int16_t)(c->above[i] + (((c->below[i] - c->above[i]) * part + 16384) >> 15)); return v; }
INLINE w8i w8_size(w8i x) { return EIGHT(s_bounded(x[i] < 0 ? -x[i] : x[i])); }
INLINE w4h w8_first(w8i x) { return (w4h){x[0], x[1], x[2], x[3]}; }
INLINE w4h w8_last(w8i x) { return (w4h){x[4], x[5], x[6], x[7]}; }
#endif

struct pool {
  // What an edge of the net gives, by how far off it is in 2048ths of a cell:
  // two numbers of the first net's (what goes past the bound, and what lies on
  // the floor), and one of the second's.
  const int16_t *near, *near_too;
  int16_t ink[3], deep[3], rim[3];
};

// A row: the corners above it and below, how far down between them it is, and
// the cells that matter in its blocks.
void sonora_pool(const uint8_t *restrict shown, const struct bound *restrict bound, const struct pool *restrict pool, const int16_t *restrict above, const int16_t *restrict below, int part, const uint8_t *restrict many, const struct cell *restrict cells, const uint8_t *restrict many_too, const struct cell *restrict cells_too, const int16_t *restrict rings, int blocks, uint8_t *restrict rgba) {
  const w8i ramp = {0, 4096, 8192, 12288, 16384, 20480, 24576, 28672}, down = w8(part), all = w8(32767);
  w8i left = w8_mix(w8_load(above), w8_load(below), down);
  for (int i = 0; i < blocks; i++, rgba += 32) {
    above += CORNER, below += CORNER;
    const w8i right = w8_mix(w8_load(above), w8_load(below), down), more = right - left;
    const w4h l[2] = {w8_first(left), w8_last(left)}, m[2] = {w8_first(more), w8_last(more)};
    left = right;
#define AT(n) (w8_all(l[(n) / 4], (n) % 4) + w8_times_of(ramp, m[(n) / 4], (n) % 4))
    w8i first = all, second = all, fringe = w8(0), fringe_too = w8(0);
    for (int k = many[i]; k > 0; k--, cells++) {
      const w4h c = part_way(cells, (int16_t)part);
      const w8i d = w8_all(c, 0) + w8_times_of(ramp, c, 1), s = w8_all(c, 2) + w8_times_of(ramp, c, 3);
      const w8i yes = d < first, other = w8_pick(yes, first, d), others = w8_pick(yes, fringe, s);
      fringe = w8_pick(yes, s, fringe), first = w8_least(first, d);
      const w8i less = other < second;
      second = w8_least(second, other), fringe_too = w8_pick(less, others, fringe_too);
    }
    w8i one = all, two = all;
    for (int k = many_too[i]; k > 0; k--, cells_too++) {
      const w4h c = part_way(cells_too, (int16_t)part);
      const w8i d = w8_all(c, 0) + w8_times_of(ramp, c, 1), other = w8_greatest(one, d);
      one = w8_least(one, d), two = w8_least(two, other);
    }
    // How far off the edge between the two nearest is, to each color.
    const w8i edge = second - first, split = fringe_too - fringe, last = W8(8191);
    const w8i lit = AT(LIT);
    const struct pairs of[3] = {
      w8_two_from(pool->near, w8_least(w8_size(edge - split), last) >> 3),
      w8_two_from(pool->near, w8_least(edge, last) >> 3),
      w8_two_from(pool->near, w8_least(w8_size(edge + split), last) >> 3),
    };
    const w8i too = w8_times(w8_from(pool->near_too, w8_least(two - one, last) >> 3), AT(LIT_TOO));
    // Each cell is a little darker toward its middle.
    w8i middle = 32767 - w8_more(edge, edge >> 2);
    middle = w8_times(middle, middle), middle = w8_times(middle, middle), middle = w8_times(middle, middle);
    const w8i dark = W8(P15(0.4f)) + w8_by(middle, 0.15f);
    // The tiles.
    const w8i tile = w8_least(w8_size(AT(TILE_X)), w8_size(AT(TILE_Y)));
    const w8i grout = w8_by(w8_ease(w8_part(W8(2575) - tile, 0, 1873)), 0.1f);
    const w8i ring = rings ? w8_load(rings + 8 * i) : w8(0);
    w8i col[3], light[3];
#define COLOR(c) { \
      const w8i floor_ = AT(FLOOR + c), ink = w8_times_by(lit, pool->ink[c]); \
      col[c] = w8_times(floor_ + w8_times(w8(pool->deep[c]) - floor_, grout), dark) + w8_times(of[c].b, ink); \
      if (rings) col[c] += w8_times_by(ring, pool->rim[c]); \
      light[c] = w8_times(of[c].a, ink) + w8_times_by(too, pool->ink[c]); \
    }
    COLOR(0) COLOR(1) COLOR(2)
#undef COLOR
#undef AT
    w8_put(shown, bound, col, light, rgba);
  }
}
