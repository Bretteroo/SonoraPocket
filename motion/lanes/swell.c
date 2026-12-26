// SPDX-License-Identifier: AGPL-3.0-only

// The rows of swell (../src/pictures/swell.rs says how they are laid out).

#include "eights.h"

// How many numbers there are of each eight columns of a line: how far it is
// lifted, in 256ths; how much of the way down from it is straight away from
// it; and its color, as a place in the table of them.
#define EACH 24
enum { LIFTED, AWAY, INK };
// How many lines a row looks at.
#define LINES 17

// What a wave is at eight places so far along from where it begins, and so
// far down: how high, in 15000ths, and how steep going across, in 234ths.
// `waves` has it by 256ths of how far off a place is.
INLINE void wave(const int16_t *restrict waves, w4f a, w4f b, float down, w8i *restrict high, w8i *restrict steep) {
  const w4f under = w4(down * down + 1e-6f), aa = a * a + under, bb = b * b + under;
  const w4f over_a = w4_inversesqrt(aa), over_b = w4_inversesqrt(bb);
  const w8u far = w8_round(aa * over_a * 8192.0f + 8.7f, bb * over_b * 8192.0f + 8.7f);
  const struct pairs two = w8_two_from(waves, (w8i)(far >> 5));
  int16_t part[8] __attribute__((aligned(16)));
  w4_keep_part(part, a * over_a), w4_keep_part(part + 4, b * over_b);
  *high += two.a + (((w8i)(far & 31) - 16) * two.b >> 7);
  *steep += w8_times(two.b, w8_load(part));
}

// One line of it: `x` is how far along the first column is, and `step` how far
// it is from each to the next; `begins`, where each of the two waves does, and
// how far down from there the line is; `lift`, how far one as high as can be
// lifts it. `slopes` has, for how steep it is, how much of the way down is
// straight away, and how much further up its ink begins. After the numbers of
// all the columns comes, for each eight, how far up from its foot any of them
// has something to show.
void sonora_swell_line(const int16_t *restrict waves, const int16_t *restrict slopes, float x, float step, const float begins[2][2], int lift, int n, int16_t *restrict line) {
  int16_t *const reach = line + EACH * (n / 8);
  const w4f first = w4(x) + (w4f){0.0f, 1.0f, 2.0f, 3.0f} * step;
  for (int i = 0; i < n; i += 8, line += EACH) {
    w8i high = w8(0), steep = w8(0);
    const w4f a = first + (float)i * step, b = a + 4.0f * step;
    for (int k = 0; k < 2; k++) wave(waves, a - begins[k][0], b - begins[k][0], begins[k][1], &high, &steep);
    const struct pairs slope = w8_two_from(slopes, w8_least(w8_greatest(steep, -steep) >> 3, W8(511)));
    const w8i lifted = w8_times_by(high, (int16_t)lift);
    w8_keep(line + 8 * LIFTED, lifted);
    w8_keep(line + 8 * AWAY, slope.a);
    w8_keep(line + 8 * INK, w8_least(w8_greatest(w8_by(high, 0.42f * 512.0f / 15000.0f) + 256, w8(0)), w8(511)));
    reach[i / 8] = (int16_t)w8_most(w8_more(lifted, slope.b));
  }
}

struct swell {
  // The lines the row may show, from the nearest on.
  const int16_t *lines[LINES];
  // By how far off from a line a place is: how much of it is its ink, how much
  // of its color there is, how much more where it is high, and how much hides
  // what is behind. And the colors, from the deepest to the highest, each less
  // the paper's, with how high that is.
  const int16_t *laid, *inks;
  // How pale it is across, behind the words, if it is, and how much of that
  // there is in this row.
  const int16_t *words;
  int32_t pale;
  int32_t eights;
  // How far down from the foot of each line the row is, in 256ths.
  int32_t down[LINES];
  // How far from white the paper is.
  int16_t paper[3];
};

void sonora_swell(const uint8_t *restrict shown, const struct bound *restrict bound, const struct swell *restrict s, uint8_t *restrict rgba) {
  const w8i full = w8(FULL), whole = w8(32767);
  for (int i = 0; i < s->eights; i++, rgba += 32) {
    w8i left = whole, r = w8(0), g = r, b = r, ink = r;
    for (int k = 0; k < LINES; k++) {
      const int down = s->down[k];
      if (down + s->lines[k][EACH * s->eights + i] <= 0) continue;
      const int16_t *line = s->lines[k] + EACH * i;
      const w8i off = w8_times(w8_more(w8_load(line + 8 * LIFTED), w8(down)), w8_load(line + 8 * AWAY));
      // (In 64ths of a unit near it, and in fourths farther off.)
      const struct fours laid = w8_four_from(s->laid, w8_greatest(w8_least((off >> 2) + 116, (off >> 6) + 416), w8(0)));
      const struct fours color = w8_four_from(s->inks, w8_load(line + 8 * INK));
      const w8i much = w8_times(left, laid.b + w8_times(laid.c, color.d));
      r += w8_times(much, color.a), g += w8_times(much, color.b), b += w8_times(much, color.c);
      ink += w8_times(left, laid.a);
      left -= w8_times(left, laid.d);
      if (!w8_some(left > 327)) break;
    }
    if (s->pale) {
      const w8i keep = whole - w8_times_by(w8_load(s->words + 8 * i), (int16_t)s->pale);
      r = w8_times(r, keep), g = w8_times(g, keep), b = w8_times(b, keep), ink = w8_times(ink, keep);
    }
    // How far from white it is, and less where that is far; but the ink is to
    // stand out, and keeps more.
    r = w8(s->paper[0]) - r, g = w8(s->paper[1]) - g, b = w8(s->paper[2]) - b;
    const w8i dark = w8_by(r, 0.2126f) + w8_by(g, 0.7152f) + w8_by(b, 0.0722f);
    if (w8_some(dark > w8(bound->knee))) {
      w8i held = w8_from(bound->held, (w8i)((w8u)w8_greatest(dark, w8(0)) >> 3));
      held += w8_times(whole - held, w8_by(ink, 0.6f));
      r = w8_times(r, held), g = w8_times(g, held), b = w8_times(b, held);
    }
    w8_show(shown, full - r, full - g, full - b, rgba);
  }
}
