// SPDX-License-Identifier: AGPL-3.0-only

// The cloth of curtain, and its weave (../src/pictures/curtain.rs says how
// they are laid out).

#include "spread.h"

enum { WAVES = 5 };

// The cloth along a row of a grid: how much of each wave's sine and cosine
// there is in how high it stands (by 8192ths), and of its cosine and sine in
// how much light falls on it (by 16384ths); and how far the row is below the
// window's crossbar, by 8192ths of how far the shadow of that goes.
struct folds { int16_t waves[WAVES][4], below; };

struct cloth {
  // How many places there are across, by sixteens, and down.
  int32_t sixteens, high;
  // What stands still: the sine and the cosine of each wave, by eights; how
  // far each place is beside an upright of the window; and the sun at each
  // place of every row.
  const int16_t *waves, *beside, *sun;
  // The cloth in the shade, how much lighter it is in the light, how it is
  // where it lies doubled, all of the sun, and the frame of the window.
  int16_t color[5][4];
  // What the bound leaves of a light, and how much of that the weave takes
  // and gives; and how it is shown, by 64ths and past what is full. Both are
  // for every 8 of 16384 parts.
  const int16_t *held, *shown;
  // Whether the style is a light one, and how far on the weave begins, 65536
  // being once round.
  int32_t day, turn;
};

INLINE w8i as_shown(const int16_t *restrict shown, w8i v) { return w8_from(shown, w8_more(w8_greatest(v, w8(0)), w8(4)) >> 3); }

// The cloth as it is shown: reds, greens, and blues of each row, one after
// another, and at every other place the weave: how much of it goes with the
// sine across, and with the cosine.
void sonora_curtain_cloth(const struct cloth *restrict t, const struct folds *restrict f, int16_t *restrict out) {
  const int wide = 16 * t->sixteens;
  const int16_t *sun = t->sun;
  for (int row = 0; row < t->high; row++, f++, out += 4 * wide) {
    const int16_t *waves = t->waves;
    for (int i = 0; i < wide; i += 16) {
      w8i weave[2], turn[2];
      for (int k = 0; k < 2; k++, sun += 8) {
        const int at = i + 8 * k;
        w8i high = w8(0), light = w8(FULL / 2);
        for (int n = 0; n < WAVES; n++, waves += 16) {
          const w8i s = w8_load(waves), c = w8_load(waves + 8);
          const w4h by = w4_halves(f->waves[n]);
          high += w8_times_of(s, by, 0) + w8_times_of(c, by, 1), light += w8_times_of(c, by, 2) + w8_times_of(s, by, 3);
        }
        const w8i lit = w8_least(w8_greatest(light, w8(0)), w8(FULL - 1)) << 1, deep = w8_ease(w8_part(-high, 0.4f * 8192, 1.2f * 8192));
        const w8i sunny = w8_times(w8_times(w8_load(sun), 16384 + (lit >> 1)), 32767 - w8_by(deep, 0.6f));
        const w8i near = w8_least(w8_far(w8_less(w8_load(t->beside + at), w8_by(high, 4.0f / 14.0f))), w8_far(w8_less(w8(f->below), w8_by(high, 3.0f / 12.0f))));
        const w8i bars = w8_by(w8_ease((8191 - w8_least(near, w8(8191))) << 2), 0.16f), half = deep >> 1;
        const w4h shade = w4_halves(t->color[0]), more = w4_halves(t->color[1]), doubled = w4_halves(t->color[2]), all = w4_halves(t->color[3]), frame = w4_halves(t->color[4]);
#define COLOR(n) w8_mix(w8_mix(w8_all(shade, n) + w8_times_of(lit, more, n), w8_all(doubled, n), half) + w8_times_of(sunny, all, n), w8_all(frame, n), bars)
        w8v3 c = {COLOR(0), COLOR(1), COLOR(2)};
#undef COLOR
        const w8i full = w8(FULL);
        if (t->day) c.x = full - c.x, c.y = full - c.y, c.z = full - c.z;
        const struct pairs held = w8_two_from(t->held, w8_greatest(w8_by(c.x, 0.2126f) + w8_by(c.y, 0.7152f) + w8_by(c.z, 0.0722f), w8(0)) >> 3);
        c.x = w8_times(c.x, held.a), c.y = w8_times(c.y, held.a), c.z = w8_times(c.z, held.a);
        if (t->day) c.x = full - c.x, c.y = full - c.y, c.z = full - c.z;
        w8_keep(out + at, as_shown(t->shown, c.x)), w8_keep(out + wide + at, as_shown(t->shown, c.y)), w8_keep(out + 2 * wide + at, as_shown(t->shown, c.z));
        weave[k] = held.b, turn[k] = (w8i)((w8u)high + (w8u)w8_by(high, 65536.0f / 6.2831853f / 8192.0f - 1.0f));
      }
      const w8i much = w8_sides(weave[0], weave[1]).a, on = (w8i)((w8u)w8_sides(turn[0], turn[1]).a + (w8u)w8(t->turn));
      w8_keep(out + 3 * wide + i / 2, w8_times(w8_sine((w8i)((w8u)on + 16384)), much)), w8_keep(out + 3 * wide + wide / 2 + i / 2, w8_times(w8_sine(on), much));
    }
  }
}

// A row of pixels between two of those, `part` of the way from the one to the
// other, of whose places the first is before the first pixel. `down` is how
// the weave goes there from row to row, and `threads` its sine and cosine
// across, by eights.
void sonora_curtain_row(const int16_t *restrict above, const int16_t *restrict below, int wide, int part, int down, int apart, const int16_t *restrict threads, int pixels, uint8_t *restrict rgba) {
  int16_t line[3 * wide], few[wide / 2 + 1], weave[2 * wide];
  const int16_t upper = (int16_t)(down * (32768 - part) / 32768), lower = (int16_t)(down * part / 32768);
  for (int k = 0; k < 2; k++) {
    const int16_t *const a = above + 3 * wide + k * wide / 2, *const b = below + 3 * wide + k * wide / 2;
    for (int i = 0; i < wide / 2; i += 8) w8_keep(few + i, w8_times_by(w8_load(a + i), upper) + w8_times_by(w8_load(b + i), lower));
    few[wide / 2] = few[wide / 2 - 1];
    for (int i = 0; i < wide / 2; i += 8) {
      w8i two[2];
      spread_2(w8_load(few + i), w8_load(few + i + 1), two);
      w8_keep(weave + k * wide + 2 * i, two[0]), w8_keep(weave + k * wide + 2 * i + 8, two[1]);
    }
  }
  if (part) between(above, below, part, 3 * wide, line), above = line;
#define RUN(apart) \
  for (int i = 1; pixels > 0; i += 8, pixels -= 8 * apart, threads += 16 * apart, rgba += 32 * apart) { \
    w8i r[apart], g[apart], b[apart], c[apart], s[apart]; \
    uint8_t rest[32 * apart], *const to = pixels < 8 * apart ? rest : rgba; \
    SPREAD(above + i, apart, r), SPREAD(above + wide + i, apart, g), SPREAD(above + 2 * wide + i, apart, b); \
    SPREAD(weave + i, apart, c), SPREAD(weave + wide + i, apart, s); \
    for (int k = 0; k < apart; k++) { \
      const w8i w = w8_times(w8_load(threads + 16 * k), c[k]) + w8_times(w8_load(threads + 16 * k + 8), s[k]); \
      EIGHT_PIXELS(r[k] + w8_times(r[k], w), g[k] + w8_times(g[k], w), b[k] + w8_times(b[k], w), 6, to + 32 * k); \
    } \
    if (to == rest) memcpy(rgba, rest, 4 * (size_t)pixels); \
  }
  if (apart == 2) RUN(2) else RUN(4)
#undef RUN
}
