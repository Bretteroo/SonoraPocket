// SPDX-License-Identifier: AGPL-3.0-only

// The rows of pointillist (../src/pictures/pointillist.rs says how they are
// laid out).

#include "eights.h"

// A dab at one moment. Places are in 65536ths of a point of the screen.
struct dab {
  int32_t x, y;
  // The rows it is in, and how far it reaches to every side; and what makes
  // so far down of it a 64th of that.
  int32_t first, rows, reach, sixty_fourth;
  // Its edge is soft. Of the square of how far off its middle a point is,
  // counted so that the soft part is two wide: how much further off each
  // point is (in 65536ths), and what the middle of the soft part comes to (in
  // 512ths).
  int32_t apart, edge;
  // How the way through the soft part bends, for its being a square.
  int16_t bend[2];
  // How much of the light of each color it takes away.
  int16_t takes[3];
  // The lines halfway to its neighbors, which it stops at: those to the left
  // of it, and those to the right.
  int16_t left, right;
  int16_t none;
};

// Where such a line is at the first row the dab is in, and how much further
// right at each row after that.
struct halfway { int32_t at, by; };

struct dabs { const struct dab *dabs; const struct halfway *lines; int32_t many; };

struct paper {
  int16_t color[3];
  // The least of its grain, and how light it is at each point past that, in
  // twos.
  int16_t least;
  const uint8_t *grain;
};

// The first so many of eight.
INLINE w8i first_of(int n) {
  static const int16_t window[16] = {-1, -1, -1, -1, -1, -1, -1, -1};
  return w8_load(window + 8 - n);
}

#ifdef __ARM_NEON
// 64 times as much, and no further than sixteen bits go.
INLINE w8i w8_64_times(w8i v) { return (w8i)vqshlq_n_s16(Q16(v), 6); }
INLINE w8i w8_grain(const uint8_t *v) { return (w8i)vshll_n_u8(vld1_u8(v), 1); }
#else
INLINE w8i w8_64_times(w8i v) { return EIGHT(s_bounded(v[i] * 64)); }
INLINE w8i w8_grain(const uint8_t *v) { return EIGHT((int16_t)(v[i] * 2)); }
#endif

// How much the dabs take away of each color in one row, `many` points of each.
// `chord` is how far to the side a round thing reaches, in 256ths, by 64ths of
// how far down from its middle that is: 128 of them.
void sonora_pointillist_dabs(const struct dabs *restrict all, const uint16_t *restrict chord, int row, int many, int16_t *restrict taken, int next) {
  const struct halfway *line = all->lines;
  for (const struct dab *d = all->dabs, *end = d + all->many; d < end; line += d->left + d->right, d++) {
    const int down = row - d->first;
    if ((unsigned)down >= (unsigned)d->rows) continue;
    const int32_t below = (row << 16) - d->y, half = (d->reach >> 8) * chord[((uint32_t)((below < 0 ? -below : below) >> 4) * (uint32_t)d->sixty_fourth >> 16) & 127];
    int from = (d->x - half + 65535) >> 16, to = (d->x + half) >> 16;
    for (int i = 0; i < d->left; i++) { const int at = ((line[i].at + line[i].by * down) >> 16) + 1; if (at > from) from = at; }
    for (int i = d->left; i < d->left + d->right; i++) { const int at = (line[i].at + line[i].by * down - 1) >> 16; if (at < to) to = at; }
    if (from < 0) from = 0;
    if (to >= many) to = many - 1;
    if (from > to) continue;
    const int32_t y = ((below >> 8) * d->apart) >> 12, off = ((y * y) >> 15) - d->edge;
    int32_t x = (((from << 16) - d->x) >> 8) * d->apart;
    const w8i ramp = {0, 4096, 8192, 12288, 16384, 20480, 24576, 28672}, along = w8_times_by(ramp, (int16_t)(d->apart >> 1));
    for (int i = from; i <= to; i += 8, x += d->apart << 11) {
      const w8i side = w8_more(w8(x >> 12), along);
      // From -1 where it begins to be soft to 1 where it ends.
      const w8i z = w8_64_times(w8_more(w8_times(side, side), w8(off))), w = 32767 - w8_times(z, z);
      const w8i much = 16383 - w8_times(z, 16384 + (w >> 2)) - w8_times(w8_times(w, w), w8(d->bend[0]) - w8_times_by(z, d->bend[1]));
      const w8i its = (z < W8(32767)) & first_of(to - i >= 7 ? 8 : to - i + 1);
      for (int c = 0; c < 3; c++) {
        int16_t *at = taken + c * next + i;
        w8_keep(at, w8_pick(its, w8_times_by(much, d->takes[c]), w8_load(at)));
      }
    }
  }
}

void sonora_pointillist(const uint8_t *restrict shown, const struct bound *restrict bound, const struct paper *restrict paper, const int16_t *restrict taken, int next, int many, uint8_t *restrict rgba) {
  const w8i none[3] = {w8(0), w8(0), w8(0)};
  for (int i = 0; i < many; i += 8, rgba += 32) {
    const w8i grain = w8(paper->least) + w8_grain(paper->grain + i);
    w8i col[3];
    for (int c = 0; c < 3; c++) {
      const w8i bare = w8_times_by(grain, paper->color[c]);
      col[c] = bare - w8_times(bare, w8_load(taken + c * next + i));
    }
    w8_put(shown, bound, col, none, rgba);
  }
}
