// SPDX-License-Identifier: AGPL-3.0-only

// The rows of windowcat (../src/pictures/windowcat.rs says how they are laid
// out). How far a point is from the edge of a shape is told in 512ths, less
// than nothing being inside.

#include "more.h"

enum { SINES = 4096, SUN = 1760, RIMS = 1025, SPRIG = 800, FINE = 136, WIDE = 24 };

// What is worked out for each point across and is the same for every row, one
// after another (../src/pictures/windowcat.rs says what each is).
enum { BAR, INSIDE, ENDS, SHADE, BAR_TINT, END_TINT, HOLE, WAVE, LIMB_TOP, LIMB_LOW, LIMB_FROM, BOARD, UNDER, CREASE, FADE, FINE_AT, FINE_ON, WIDE_AT, WIDE_ON, SWIRL, NARROW };

struct tables { const int16_t *sines, *sun, *rims, *sprig, *fine, *wide; };

// A rod with round ends: where it begins, how far it goes from there, one over
// that times itself, how thick it is, and how much more at its other end.
struct rod { float x, y, to_x, to_y, over, thick, more; };
// A thing by its middle and how it is turned, and its color.
struct turned { float x, y, cos, sin; int16_t color[4]; };
// A spot of light among the leaves of the garden: its middle, how far it goes,
// the square it is in, how much lower than others it begins to show, how sharp
// its edge is, and its color.
struct disc { float x, y, r, left, right, top, bottom, low; int16_t sharp, color[3]; };
struct bird { float x, y, way, cos, sin; };
struct flyer { float x, y, flap; };
struct cat { float over, look, turned, cos, sin, ear_cos[2], ear_sin[2], muzzle, nose, nosed; struct rod neck, tail[16]; };

struct things {
  // The row's first point, and how far apart they are; how far the wall and the
  // garden have moved; how the branch sways, and between which heights it is;
  // and how far the curtains are in breathing, and in folding.
  float left, step, wall[2], garden[2], sway, limb[2], breath, folding;
  int32_t n;
  int16_t paper[4], sprig[4], sky[4], ground[4], plain[4], cloth[4], fold[4], coat[4], grain[4], stripe[4], inner[4];
  struct turned leaves[9], greens[7], flowers[4];
  struct bird bird;
  struct flyer flyers[3];
  struct cat cat;
};

// A row: where its first point is on the wall and in the garden, one over how
// wide a block of eight points is, and the blocks to be done.
struct line { const struct things *s; const struct tables *tables; const int16_t *columns; float qx, qy, sx, sy, over; int from, to; w8i *restrict col; };
#define COLUMN(l, name, b) w8_load((l)->columns + (name) * (l)->s->n + 8 * (b))

// --- pieces ----------------------------------------------------------------------

// The blocks that have any of the points between two places.
struct span { int from, to; };
INLINE struct span between(const struct line *restrict l, float first, float left, float right) {
  const float a = (left - first) * l->over, b = (right - first) * l->over;
  return (struct span){a > (float)l->from ? (int)a : l->from, b < (float)l->to ? (int)s_greatest(b, -1.0f) + (b >= 0.0f) : l->to};
}

// Eight places of a row, as fractions.
typedef struct { w4f a, b; } places;
INLINE places places_from(float first, float step) {
  const w4f a = w4(first) + w4(step) * (w4f){0.0f, 1.0f, 2.0f, 3.0f};
  return (places){a, a + w4(4.0f * step)};
}
INLINE w8i in_512ths(w4f a, w4f b) {
#ifdef __ARM_NEON
  return (w8i)vcombine_s16(vqmovn_s32(vcvtq_n_s32_f32((float32x4_t)a, 9)), vqmovn_s32(vcvtq_n_s32_f32((float32x4_t)b, 9)));
#else
  return EIGHT(s_bounded((int)((i < 4 ? a[i] : b[i - 4]) * 512.0f)));
#endif
}
// What `far` is at eight places, x being four of them at a time.
#define FAR(all, far) ({ w4f x = (all).a; const w4f far_ = (far); x = (all).b; in_512ths(far_, (far)); })

// smoothstep(from, to, far), where it falls and where it rises.
#define FALLS(far, from, to) w8_ease(w8_part(w8_less(w8((int)((from) * 512.0f)), far), 0, (int)(((from) - (to)) * 512.0f)))
#define RISES(far, from, to) w8_ease(w8_part(w8_less(far, w8((int)((from) * 512.0f))), 0, (int)(((to) - (from)) * 512.0f)))
#define COVER(far) FALLS(far, 0.7f, -0.7f)

INLINE struct even evenly(float at, float on) { return (struct even){(int32_t)(at * 65536.0f), (int32_t)(on * 65536.0f)}; }
// The same of turns, that come round.
INLINE struct even turns(float at, float on) { return (struct even){(int32_t)(uint32_t)((at - s_floor(at)) * 4294967040.0f), (int32_t)(on * 4294967296.0f)}; }

INLINE void lay(w8i *restrict col, const int16_t *restrict color, w8i much) {
  for (int c = 0; c < 3; c++) col[c] = w8_mix(col[c], w8(color[c]), much);
}
INLINE void whiten(w8i *restrict col, w8i much) {
  for (int c = 0; c < 3; c++) col[c] += w8_times(FULL - col[c], much);
}
INLINE void darken(w8i *restrict col, w8i much) {
  for (int c = 0; c < 3; c++) col[c] -= w8_times(col[c], much);
}

INLINE w4f length_of(w4f x, w4f y) { return w4_sqrt(x * x + y * y); }
INLINE w4f far_of(const struct rod *restrict rod, w4f x, float y) {
  const float down = y - rod->y;
  const w4f across = x - w4(rod->x), h = w4_part((across * w4(rod->to_x) + w4(down * rod->to_y)) * w4(rod->over));
  return length_of(across - h * w4(rod->to_x), w4(down) - h * w4(rod->to_y)) - w4(rod->thick) - h * w4(rod->more);
}
// Two shapes run together.
INLINE w4f melted(w4f a, w4f b, float k) {
  const w4f h = w4_part(w4(0.5f) + (b - a) * w4(0.5f / k));
  return b + (a - b) * h - h * (w4(1.0f) - h) * w4(k);
}

// --- the wall ---------------------------------------------------------------------

static void lay_wall(const struct line *restrict l) {
  const struct things *restrict s = l->s;
  for (int b = l->from; b < l->to; b++) for (int c = 0; c < 3; c++) l->col[3 * b + c] = w8(s->paper[c]);
  // A sprig in the middle of each square of the paper: a dot, and a smaller one
  // to either side, below it.
  const float gy = l->qy / 34.0f, row = s_floor(gy), fy = (gy - row - 0.5f) * 34.0f, by = 65536.0f / 38.0f;
  if (fy > -3.0f && fy < 5.5f) {
    const int y0 = (int)(fy * by), y1 = (int)((fy - 3.4f) * by);
    const w8i yy0 = w8(y0 * y0 >> 15), yy1 = w8(y1 * y1 >> 15), last = w8(SPRIG - 1);
    const struct even across = turns(l->qx / 38.0f + ((int)row & 1 ? 0.0f : 0.5f), s->step / 38.0f);
    const w8i on = w8_even_by(across);
    for (int b = l->from; b < l->to; b++) {
      const w8i x = w8_size(w8_even(across, on, 8 * b)), side = x - w8((int)(4.4f * by));
      if (!w8_some(x < w8((int)(6.5f * by)))) continue;
      const w8i dot = w8_from(l->tables->sprig, w8_least(w8_more(w8_squared(x), yy0), last));
      const w8i small = w8_from(l->tables->sprig + SPRIG, w8_least(w8_more(w8_squared(side), yy1), last));
      lay(l->col + 3 * b, s->sprig, w8_greatest(dot, small));
    }
  }
  // The sun, through the panes.
  const float ray = l->qx + 0.62f * l->qy - 70.0f;
  const int16_t much = P15(1.0f - 0.75f * s_smoothstep(10.0f, 4.0f, s_abs(l->qy - 250.0f)) - 0.00002f);
  const struct span lit = between(l, ray, 0.0f, 220.0f);
  const struct even across = evenly((ray + (float)(8 * lit.from) * s->step) * 32.0f, s->step * 32.0f);
  const w8i on = w8_even_by(across);
  for (int b = lit.from; b < lit.to; b++) {
    const w8i at = w8_least(w8_greatest(w8_even(across, on, 8 * (b - lit.from)), w8(0)) >> 2, w8(SUN - 1));
    whiten(l->col + 3 * b, w8_times_by(w8_from(l->tables->sun, at), much));
  }
}

// --- the garden ---------------------------------------------------------------------

static void lay_discs(const struct line *restrict l, const struct disc *restrict discs, const uint32_t *restrict which, int many) {
  const w8i count = {0, 1, 2, 3, 4, 5, 6, 7};
  const float step = l->s->step;
  for (int k = 0; k < many; k++) {
    const struct disc *restrict of = discs + which[k];
    const float dy = l->sy - of->y, rest = of->r * of->r - dy * dy;
    if (rest <= 0.0f || l->sy < of->top || l->sy >= of->bottom) continue;
    const int16_t much = P15(0.62f * s_smoothstep(60.0f, 300.0f, l->sy + of->low));
    if (much <= 0) continue;
    // (It ends where its square does.)
    const float half = s_sqrt(rest), left = s_greatest(of->x - half, of->left), right = s_least(of->x + half, of->right);
    const struct span span = between(l, l->sx, left, right);
    const int first = (int)((left - l->sx) / step + 1.0f), last = (int)((right - l->sx) / step + 1.0f) - 1;
    const float by = 16384.0f / of->r;
    const struct even across = evenly((l->sx + (float)(8 * span.from) * step - of->x) * by, step * by);
    const w8i on = w8_even_by(across), down = w8((int)(dy * dy / (of->r * of->r) * 8192.0f));
    for (int b = span.from; b < span.to; b++) {
      const w8i x = w8_even(across, on, 8 * (b - span.from));
      const w8i in = w8_from(l->tables->rims, w8_least(w8_more(w8_squared(x), down) >> 3, w8(RIMS - 1)));
      w8i there = w8_times_by(w8_ease(w8_shifted(w8_times_by(in, of->sharp), 2)), much);
      if (8 * b < first || 8 * b + 7 > last) {
        const w8i i = w8(8 * b) + count;
        there &= (i >= w8(first)) & (i <= w8(last));
      }
      lay(l->col + 3 * b, of->color, there);
    }
  }
}

static void lay_branch(const struct line *restrict l) {
  static const int16_t bark[3] = {P14(0.62f), P14(0.48f), P14(0.38f)};
  const struct things *restrict s = l->s;
  const float y = l->sy - 112.0f - s->sway;
  if (y > s->limb[0] && y < s->limb[1]) {
    const struct span span = between(l, l->sx, 451.0f, 1e6f);
    const w8i at = w8((int)(y * 512.0f));
    for (int b = span.from; b < span.to; b++) {
      const w8i far = w8_greatest(w8_less(COLUMN(l, LIMB_TOP, b), at), w8_less(at, COLUMN(l, LIMB_LOW, b)));
      lay(l->col + 3 * b, bark, w8_least(COVER(far), COLUMN(l, LIMB_FROM, b)));
    }
  }
  for (const struct turned *restrict of = s->leaves; of < s->leaves + 9; of++) {
    const float dy = l->sy - of->y, reach = 8.6f;
    if (dy < -reach || dy > reach) continue;
    const struct span span = between(l, l->sx, of->x - reach, of->x + reach);
    for (int b = span.from; b < span.to; b++) {
      const places all = places_from(l->sx + (float)(8 * b) * s->step - of->x, s->step);
      lay(l->col + 3 * b, of->color, COVER(FAR(all, length_of(w4_abs(x * w4(of->cos) - w4(dy * of->sin)) + w4(3.6f), x * w4(of->sin) + w4(dy * of->cos)) - w4(8.6f))));
    }
  }
}

static void lay_birds(const struct line *restrict l) {
  static const int16_t tail[3] = {P14(0.32f), P14(0.45f), P14(0.68f)}, back[3] = {P14(0.38f), P14(0.55f), P14(0.8f)}, breast[3] = {P14(0.98f), P14(0.7f), P14(0.5f)}, beak[3] = {P14(0.95f), P14(0.7f), P14(0.25f)}, eye[3] = {P14(0.1f), P14(0.1f), P14(0.1f)}, far[3] = {P14(0.4f), P14(0.45f), P14(0.55f)};
  static const struct rod feathers = {-6.0f, 1.0f, -13.0f, 4.0f, 1.0f / 185.0f, 3.0f, -1.4f};
  const struct things *restrict s = l->s;
  const struct bird *restrict bird = &s->bird;
  const float y = l->sy - bird->y;
  if (y > -14.5f && y < 9.2f) {
    const struct span span = bird->way > 0.0f ? between(l, l->sx, bird->x - 21.4f, bird->x + 17.5f) : between(l, l->sx, bird->x - 17.5f, bird->x + 21.4f);
    // (Its head goes down by itself when it pecks.)
    const float hy = y + 7.0f;
#define HEAD_X ((x - w4(6.0f)) * w4(bird->cos) - w4(hy * bird->sin))
#define HEAD_Y ((x - w4(6.0f)) * w4(bird->sin) + w4(hy * bird->cos))
    for (int b = span.from; b < span.to; b++) {
      const places all = places_from((l->sx + (float)(8 * b) * s->step - bird->x) * bird->way, s->step * bird->way);
      w8i *restrict col = l->col + 3 * b;
      lay(col, tail, COVER(FAR(all, far_of(&feathers, x, y))));
      lay(col, back, COVER(FAR(all, length_of(x * w4(0.8f), w4(y)) - w4(8.4f))));
      lay(col, breast, COVER(FAR(all, length_of((x - w4(3.0f)) * w4(1.0f / 1.3f), w4(y - 2.6f)) - w4(5.6f))));
      lay(col, back, COVER(FAR(all, length_of(HEAD_X, HEAD_Y) - w4(5.8f))));
      lay(col, beak, COVER(FAR(all, w4_max(w4_abs(HEAD_Y) - w4(1.9f) + w4(0.32f) * (HEAD_X - w4(4.0f)), w4_max(w4(4.0f) - HEAD_X, HEAD_X - w4(10.0f))))));
      lay(col, eye, COVER(FAR(all, length_of(HEAD_X - w4(2.4f), HEAD_Y + w4(1.4f)) - w4(1.3f))));
    }
  }
  for (const struct flyer *restrict of = s->flyers; of < s->flyers + 3; of++) {
    const float dy = l->sy - of->y;
    if (dy < -9.5f || dy > 9.5f) continue;
    const struct span span = between(l, l->sx, of->x - 10.7f, of->x + 10.7f);
    for (int b = span.from; b < span.to; b++) {
      const places all = places_from(l->sx + (float)(8 * b) * s->step - of->x, s->step);
      lay(l->col + 3 * b, far, COVER(FAR(all, w4_max(w4_abs(w4(dy) + w4(0.5f * of->flap) * w4_abs(x) - w4(0.035f) * x * x) - w4(1.5f) + w4(1.5f / 11.0f) * w4_abs(x), w4_abs(x) - w4(10.0f)))));
    }
  }
}

static void lay_garden(const struct line *restrict l, const struct disc *restrict discs, const uint32_t *restrict which, int many) {
  const struct things *restrict s = l->s;
  const struct span hole = between(l, l->qx, 360.0f, 772.0f);
  if (hole.from >= hole.to) return;
  // (The wall is put back where the window ends within a block.)
  w8i *restrict col = l->col, wall[2][3];
  for (int c = 0; c < 3; c++) wall[0][c] = col[3 * hole.from + c], wall[1][c] = col[3 * hole.to - 3 + c];
  const int16_t high = P15(0.2f + 0.6f * s_smoothstep(20.0f, 250.0f, l->sy));
  for (int c = 0; c < 3; c++) {
    const w8i day = w8(s->sky[c] + ((FULL - s->sky[c]) * high >> 15));
    for (int b = hole.from; b < hole.to; b++) col[3 * b + c] = day;
  }
  struct line in = *l;
  in.from = hole.from, in.to = hole.to;
  lay_discs(&in, discs, which, many);
  if (l->sy > 251.0f) {
    const w8i y = w8((int)((l->sy - 262.0f) * 256.0f));
    for (int b = hole.from; b < hole.to; b++) lay(col + 3 * b, s->ground, w8_by(w8_ease(w8_part(y + COLUMN(l, WAVE, b), 0, 12800)), 0.75f));
  }
  if (l->sy < 160.0f) lay_branch(&in), lay_birds(&in);
  // What the glass throws back, and the shade of the frame and the bars.
  const float down = l->qy - 170.0f;
  const struct even across = evenly((0.8f * (l->qx + (float)(8 * hole.from) * s->step - 566.0f) + down + 40.0f) * 64.0f, 0.8f * s->step * 64.0f);
  const w8i on = w8_even_by(across), shade = w8(P15(0.1f * s_smoothstep(9.0f, 0.0f, s_least(150.0f - s_abs(down), s_abs(down + 12.0f) - 4.4f))));
  for (int b = hole.from; b < hole.to; b++) {
    const w8i off = w8_size(w8_even(across, on, 8 * (b - hole.from)));
    const w8i glare = w8_ease(w8_part(w8(46 * 64) - off, 0, 26 * 64));
    whiten(col + 3 * b, w8(P15(0.13f)) + w8_by(glare, 0.2f));
    darken(col + 3 * b, w8_greatest(COLUMN(l, SHADE, b), shade));
  }
  for (int k = 0; k < 2; k++) {
    const int b = k ? hole.to - 1 : hole.from;
    for (int c = 0; c < 3; c++) col[3 * b + c] = w8_pick(COLUMN(l, HOLE, b), col[3 * b + c], wall[k][c]);
  }
}

// --- the window --------------------------------------------------------------------

INLINE int16_t covered(float far) { return P15(s_smoothstep(0.7f, -0.7f, far) * 0.99998f); }

static void lay_frame(const struct line *restrict l) {
  const struct things *restrict s = l->s;
  const float y = l->qy - 170.0f, off = s_abs(y);
  // Either way by itself: a point is as far from the frame, or a bar, as it is
  // across or as it is down, whichever is more, or less.
  const w8i within = w8(covered(off - 150.0f)), ends = w8(covered(off - 163.0f)), level = w8(covered(s_abs(y + 12.0f) - 4.4f)), all = w8(32767);
  const w8i old = w8(P15(0.99998f * s_smoothstep(5.0f, 12.0f, off - 150.0f)));
  const int plain = off < 149.0f && s_abs(y + 12.0f) > 5.2f;
  const struct span span = between(l, l->qx, 566.0f - 219.8f, 566.0f + 219.8f);
  for (int b = span.from; b < span.to; b++) {
    const w8i inside = COLUMN(l, INSIDE, b), bar_ = COLUMN(l, BAR, b);
    if (plain && !w8_some((bar_ > w8(0)) | (inside < all))) continue;
    const w8i bar = w8_greatest(w8_least(bar_, within), w8_least(level, inside));
    const w8i frame = w8_least(w8_least(COLUMN(l, ENDS, b), ends), w8_greatest(all - inside, all - within));
    const w8i bar_tint = COLUMN(l, BAR_TINT, b), frame_tint = w8(P15(0.08f)) + w8_by(w8_greatest(COLUMN(l, END_TINT, b), old), 0.13f);
    for (int c = 0; c < 3; c++) {
      const int16_t less = (int16_t)(FULL - s->sky[c]);
      w8i v = l->col[3 * b + c];
      v = w8_mix(v, FULL - w8_times_by(bar_tint, less), bar);
      l->col[3 * b + c] = w8_mix(v, FULL - w8_times_by(frame_tint, less), frame);
    }
  }
}

static void lay_curtains(const struct line *restrict l) {
  const struct things *restrict s = l->s;
  const float y = (l->qy + 6.0f) / 330.0f;
  if (y < 0.0f || y > 1.1f) return;
  for (int i = 0; i < 2; i++) {
    const float side = i ? 1.0f : -1.0f, edge = 14.0f - 18.0f * s_sin(3.14159f * s_least(y, 1.0f)) - 9.0f * s_sin(s->breath + 3.0f * y + (float)i) * y;
    const struct span span = i ? between(l, l->qx, 725.0f + edge, 823.0f) : between(l, l->qx, 309.0f, 407.0f - edge);
    if (span.from >= span.to) continue;
    const float x = (l->qx + (float)(8 * span.from) * s->step - 566.0f) * side - 160.0f;
    const struct even across = evenly(x * 256.0f, s->step * side * 256.0f);
    const struct even folds = turns(((x + 26.0f * y) * 0.29f + 1.6f * s_sin(s->folding + 2.0f * y)) / TAU, s->step * side * 0.29f / TAU);
    const w8i on = w8_even_by(across), fold = w8_even_by(folds), from = w8((int)(edge * 256.0f)), to = w8(96 * 256);
    for (int b = span.from; b < span.to; b++) {
      const w8i at = w8_even(across, on, 8 * (b - span.from)), far = w8_greatest(from - at, at - to);
      const w8i much = w8_by(w8_ease(w8_part(w8_less(w8(205), far), 0, 410)), 0.93f);
      const w8i sine = w8_from(l->tables->sines, (w8i)((w8u)w8_even(folds, fold, 8 * (b - span.from)) >> 4));
      for (int c = 0; c < 3; c++) l->col[3 * b + c] = w8_mix(l->col[3 * b + c], w8(s->cloth[c]) - w8_times_by(sine, s->fold[c]), much);
    }
  }
}

// --- the sill, and what stands on it ------------------------------------------------

// The sine of so many times the angle a point is seen at from the middle, five
// or six, for petals and the edges of leaves; and how far off it is.
struct seen { w4f off, x, y; };
INLINE struct seen seen_at(w4f x, w4f y) {
  const w4f off = x * x + y * y + w4(1e-6f), over = w4_inversesqrt(off);
  return (struct seen){off * over, x * over, y * over};
}
INLINE w4f sine_of_six(struct seen of) {
  const w4f x2 = of.x * of.x - of.y * of.y, y2 = w4(2.0f) * of.x * of.y;
  return w4(2.0f) * (x2 * of.x - y2 * of.y) * (y2 * of.x + x2 * of.y);
}
INLINE w4f sine_of_five(struct seen of, float cos, float sin) {
  const w4f x2 = of.x * of.x - of.y * of.y, y2 = w4(2.0f) * of.x * of.y;
  const w4f x4 = x2 * x2 - y2 * y2, y4 = w4(2.0f) * x2 * y2;
  return (y4 * of.x + x4 * of.y) * w4(cos) + (x4 * of.x - y4 * of.y) * w4(sin);
}

static void lay_pots(const struct line *restrict l) {
  static const int16_t bright[3] = {P14(1.0f), P14(0.62f), P14(0.62f)}, rosy[3] = {P14(1.0f), P14(0.5f), P14(0.66f)}, green[3] = {P14(0.4f), P14(0.66f), P14(0.42f)}, light[3] = {P14(0.62f), P14(0.82f), P14(0.55f)};
  static const int16_t clay[3] = {P14(0.9f), P14(0.52f), P14(0.34f)};
  static const struct rod cactus[3] = {{0.0f, -34.0f, 0.0f, -44.0f, 1.0f / 1936.0f, 11.0f, -1.0f}, {10.0f, -52.0f, 10.0f, -4.0f, 1.0f / 116.0f, 4.5f, 0.0f}, {20.0f, -56.0f, 0.0f, -13.0f, 1.0f / 169.0f, 4.5f, -0.5f}};
  const struct things *restrict s = l->s;
  const float y = l->qy - 330.0f;
  for (int i = 0; i < 2; i++) {
    const float first = l->qx - (i ? 738.0f : 390.0f);
    if (i == 0) {
      for (const struct turned *restrict of = s->greens; of < s->greens + 7; of++) {
        const float dy = y - of->y, reach = 11.9f;
        if (dy < -reach || dy > reach) continue;
        const struct span span = between(l, first, of->x - reach, of->x + reach);
        for (int b = span.from; b < span.to; b++) {
          const places all = places_from(first + (float)(8 * b) * s->step - of->x, s->step);
          lay(l->col + 3 * b, of->color, COVER(FAR(all, ({ const struct seen at = seen_at(x, w4(dy)); at.off - w4(10.0f) - w4(1.2f) * sine_of_six(at); }))));
        }
      }
      for (const struct turned *restrict of = s->flowers; of < s->flowers + 4; of++) {
        const float dy = y - of->y, reach = 9.0f;
        if (dy < -reach || dy > reach) continue;
        const struct span span = between(l, first, of->x - reach, of->x + reach);
        for (int b = span.from; b < span.to; b++) {
          const places all = places_from(first + (float)(8 * b) * s->step - of->x, s->step);
          lay(l->col + 3 * b, of->color, COVER(FAR(all, ({ const struct seen at = seen_at(x, w4(dy)); at.off - w4(6.6f) - w4(1.7f) * sine_of_five(at, of->cos, of->sin); }))));
          lay(l->col + 3 * b, bright, COVER(FAR(all, length_of(x + w4(1.5f), w4(dy + 1.5f)) - w4(2.2f))));
        }
      }
    } else if (y < -20.0f) {
      const struct span span = between(l, first, -11.8f, 25.3f);
      for (int b = span.from; b < span.to; b++) {
        const places all = places_from(first + (float)(8 * b) * s->step, s->step);
        w8i *restrict col = l->col + 3 * b;
        const w8i rib = FAR(all, w4_abs(x * w4(1.0f / 5.5f) + w4(0.5f) - w4_floor(x * w4(1.0f / 5.5f) + w4(0.5f)) - w4(0.5f)) * w4(5.5f));
        const w8i there = COVER(FAR(all, w4_min(far_of(cactus, x, y), w4_min(far_of(cactus + 1, x, y), far_of(cactus + 2, x, y))))), between_ = RISES(rib, 0.4f, 1.6f);
        for (int c = 0; c < 3; c++) col[c] = w8_mix(col[c], w8_mix(w8(green[c]), w8(light[c]), between_), there);
        lay(col, rosy, COVER(FAR(all, ({ const struct seen at = seen_at(x - w4(3.0f), w4(y + 91.0f)); at.off - w4(5.0f) - w4(1.4f) * sine_of_five(at, 1.0f, 0.0f); }))));
      }
    }
    if (y < -37.0f) continue;
    const struct span span = between(l, first, -19.8f, 19.8f);
    for (int b = span.from; b < span.to; b++) {
      const places all = places_from(first + (float)(8 * b) * s->step, s->step);
      const w8i pot = COVER(FAR(all, w4_max(w4_abs(x) + w4(0.13f * y - 13.0f), w4(s_greatest(y, -y - 32.0f))))), lip = COVER(FAR(all, w4_max(w4_abs(x) - w4(19.0f), w4(s_abs(y + 31.0f) - 4.6f))));
      // (Lighter to the left.)
      const w8i less = w8_by(FAR(all, x), 0.012f * 32.0f), lit = w8(P14(1.02f - 0.012f * 8.0f)) - less;
      for (int c = 0; c < 3; c++) {
        const w8i v = w8_shifted(w8_times_by(lit, clay[c]), 1);
        l->col[3 * b + c] = w8_mix(w8_mix(l->col[3 * b + c], v, pot), v + w8_by(v, 0.06f), lip);
      }
    }
  }
}

static void lay_sill(const struct line *restrict l) {
  const struct things *restrict s = l->s;
  const float y = l->qy - 330.0f;
  const struct span span = between(l, l->qx, 309.0f, 834.0f);
  if (y >= 9.0f && y < 46.0f) {
    const w8i down = w8(P15(0.14f * s_smoothstep(16.0f, 0.0f, s_abs(y - 21.0f) - 9.0f)));
    for (int b = span.from; b < span.to; b++) darken(l->col + 3 * b, w8_least(COLUMN(l, UNDER, b), down));
  }
  if (y > -99.0f && y < 0.7f) lay_pots(l);
  if (y > -2.7f && y < 16.7f) {
    const w8i down = w8(covered(s_abs(y - 7.0f) - 9.0f)), crease = w8(P15(0.09f * s_smoothstep(1.3f, 0.3f, s_abs(y + 1.2f))));
    const float tint = 0.1f + 0.022f * (y + 2.0f);
    int16_t board[3];
    for (int c = 0; c < 3; c++) board[c] = (int16_t)(FULL - (int)((float)(FULL - s->sky[c]) * tint));
    for (int b = span.from; b < span.to; b++) {
      lay(l->col + 3 * b, board, w8_least(COLUMN(l, BOARD, b), down));
      darken(l->col + 3 * b, crease & COLUMN(l, CREASE, b));
    }
  }
}

// --- the cat -----------------------------------------------------------------------

// Noise along a row, at the corners of its grid: `corners` has them in rows.
static void corners_along(const int16_t *restrict corners, int wide, float y, int16_t *restrict line) {
  const float row = s_floor(y), f = y - row;
  const int16_t down = P15(f * f * f * (f * (f * 6.0f - 15.0f) + 10.0f) * 0.99998f);
  corners += (int)row * wide;
  for (int i = 0; i < wide; i += 8) {
    const w8i above = w8_load(corners + i), below = w8_load(corners + wide + i);
    w8_keep(line + i, above + w8_times_by(below - above, down));
  }
  W8_WRITTEN(line);
}
INLINE w8i noise_at(const int16_t *restrict line, w8i at, w8i on) {
  const struct pairs side = w8_pairs_from(line, at);
  return w8_mix(side.a, side.b, on);
}
INLINE w8i coat_of(const struct things *restrict s, int c, w8i grain) { return w8(s->coat[c]) + w8_times_by(grain, s->grain[c]); }

// A row of the cat: what of it comes into the row, how far down its body and its
// neck the row is, and where the head's own row begins.
struct posed { int headed, bodied; float y, wide[2], low, high, head[2]; };
struct half { w4f all, head, inner, round, crown; };
INLINE struct half half_of(const struct cat *restrict cat, const struct posed *restrict r, w4f x) {
  struct half of = {w4(99.0f), w4(99.0f), w4(99.0f), w4(99.0f), w4(99.0f)};
  if (r->headed) {
    const w4f hx = x * w4(cat->cos) + w4(r->head[0]), hy = x * w4(cat->sin) + w4(r->head[1]);
    // Its ears go round with it when it turns.
    const w4f round = hx - w4(7.0f * cat->turned), size = w4_abs(round);
    const w4f ax = size * w4_pick(round > 0.0f, w4(1.0f + 0.16f * cat->turned), w4(1.0f - 0.16f * cat->turned)) - w4(16.0f), ay = hy + w4(17.0f);
    const w4i right = hx > 0.0f;
    const w4f cos = w4_pick(right, w4(cat->ear_cos[1]), w4(cat->ear_cos[0])), sin = w4_pick(right, w4(cat->ear_sin[1]), w4(cat->ear_sin[0]));
    const w4f ex = w4_abs(cos * ax - sin * ay) - w4(0.62f) * (sin * ax + cos * ay), ey = sin * ax + cos * ay;
    const w4f ear = w4_max(ex - w4(9.6f), w4_max(ey - w4(7.0f), -ey - w4(19.0f)));
    const w4f muzzle = length_of((hx - w4(cat->muzzle)) * w4(1.0f / 1.15f), hy - w4(7.0f)) - w4(8.4f);
    of.head = melted(length_of(hx * w4(1.0f / 1.13f), hy) - w4(24.0f), muzzle, 5.0f);
    of.all = melted(w4_min(of.head, ear), far_of(&cat->neck, x, r->y), 7.0f);
    of.inner = w4_max(ex - w4(6.0f), w4_max(ey - w4(4.0f), -ey - w4(12.0f)));
    of.crown = w4_pick(hy > 2.0f, w4(99.0f), w4_abs(size - w4(7.5f) + w4(0.1f) * hy));
    of.round = w4_pick(hy > 2.0f, w4(99.0f), size);
  }
  if (r->bodied) {
    const w4f a = x * w4(r->wide[0]), b = (x + w4(1.0f)) * w4(r->wide[1]);
    const w4f body = w4_max(melted(w4_sqrt(a * a + w4(r->low * r->low)) - w4(36.0f), w4_sqrt(b * b + w4(r->high * r->high)) - w4(34.0f), 22.0f), w4(r->y));
    of.all = r->headed ? melted(of.all, body, 8.0f) : body;
  }
  return of;
}

static void lay_face(const struct line *restrict l, float y) {
  static const int16_t nose[3] = {P14(0.86f), P14(0.42f), P14(0.4f)};
  const struct cat *restrict cat = &l->s->cat;
  const float first = l->qx - 540.0f - 0.45f * cat->look, head[2] = {-cat->sin * (y + 128.0f), cat->cos * (y + 128.0f)};
  const struct span span = between(l, first, -62.0f, 62.0f);
  for (int b = span.from; b < span.to; b++) {
    const places all = places_from(first + (float)(8 * b) * l->s->step, l->s->step);
#define FACE_X (x * w4(cat->cos) + w4(head[0]))
#define FACE_Y (x * w4(cat->sin) + w4(head[1]))
    w8i *restrict col = l->col + 3 * b;
    if (cat->nosed > 0.0f) {
      const w8i there = COVER(FAR(all, length_of(FACE_X - w4(cat->nose), (FACE_Y - w4(4.0f)) * w4(1.25f)) - w4(2.4f)));
      if (w8_some(there > w8(0))) lay(col, nose, w8_times_by(there, P15(cat->nosed * 0.99998f)));
    }
    // Whiskers, longer on the side its face is turned to.
    const w8i across = FAR(all, FACE_X), down = FAR(all, FACE_Y), right = across > w8(0);
    const float more = 9.0f * s_abs(cat->turned), longer = 7.0f * cat->turned;
    const w8i begins = w8_pick(right, w8((int)((24.0f + (cat->turned > 0.0f ? more : 0.0f)) * 512.0f)), w8((int)((24.0f + (cat->turned < 0.0f ? more : 0.0f)) * 512.0f)));
    const w8i ends = w8_pick(right, w8((int)((21.0f + longer) * 512.0f)), w8((int)((21.0f - longer) * 512.0f)));
    const w8i out = w8_less(w8_size(across), begins), there = (out >= w8(0)) & (out <= ends);
    if (!w8_some(there)) continue;
    // (0.006 of how far out times itself, all in 512ths: 0.006 * 64 of what the
    // product of the two is.)
    const w8i bend = w8_by(w8_squared(out), 0.006f * 64.0f), fan = w8_by(out, 0.1f);
    for (int k = -1; k < 2; k++) {
      const w8i off = w8_size(w8_more(w8_less(down, w8((int)((6.0f + 3.4f * (float)k) * 512.0f)) + (int16_t)k * fan), bend));
      whiten(col, w8_by(FALLS(off, 0.9f, 0.2f), 0.85f) & there);
    }
  }
}

static void lay_cat(const struct line *restrict l, float y, const int16_t *restrict fine) {
  static const int16_t sunny[3] = {P14(1.0f), P14(0.95f), P14(0.82f)};
  const struct things *restrict s = l->s;
  const struct cat *restrict cat = &s->cat;
  int16_t wide[WIDE] __attribute__((aligned(16)));
  corners_along(l->tables->wide, WIDE, y * 0.1f + 18.0f, wide);
  const struct posed r = {y < -66.0f, y > -130.0f, y, {cat->over / 1.2f, cat->over / 0.82f}, (y + 34.0f) * cat->over, (y + 78.0f) * cat->over / 1.1f, {-cat->sin * (y + 128.0f) - 0.45f * cat->look * cat->cos, cat->cos * (y + 128.0f) - 0.45f * cat->look * cat->sin}};
  float reach = 40.0f, middle = 0.0f;
  if (y < -98.0f) reach = 54.0f, middle = 0.45f * cat->look;
  else if (y > -66.0f) reach = 1.0f + s_greatest(s_sqrt(43.0f * 43.0f - r.low * r.low) / r.wide[0], s_sqrt(41.0f * 41.0f - r.high * r.high) / r.wide[1]);
  const float first = l->qx - 540.0f;
  const struct span span = between(l, first, middle - reach, middle + reach);
  if (span.from >= span.to) return;
  // Stripes: down the back in bars, on the crown in three.
  const float turned = 0.42f * y / TAU, bars_much = 0.75f * s_smoothstep(-104.0f, -92.0f, y), spine_much = 0.6f * s_smoothstep(-108.0f, -94.0f, y);
  const w8i phase = w8((int)((turned - s_floor(turned)) * 65536.0f));
  const struct even off = evenly((first + (float)(8 * span.from) * s->step + 1.5f * s_sin(0.1f * y)) * 256.0f, s->step * 256.0f);
  const w8i on = w8_even_by(off);
  const int16_t shade = P15(0.99998f * (1.0f - 0.1f * s_smoothstep(-60.0f, 0.0f, y)));
  for (int b = span.from; b < span.to; b++) {
    const places all = places_from(first + (float)(8 * b) * s->step, s->step);
    const struct half p = half_of(cat, &r, all.a), q = half_of(cat, &r, all.b);
    const w8i far = in_512ths(p.all, q.all), there = COVER(far);
    if (!w8_some(there > w8(0))) continue;
    const w8i grain = noise_at(fine, COLUMN(l, FINE_AT, b), COLUMN(l, FINE_ON, b)), stir = noise_at(wide, COLUMN(l, WIDE_AT, b), COLUMN(l, WIDE_ON, b));
    const w8u angle = (w8u)phase + (w8u)COLUMN(l, SWIRL, b) + (w8u)w8_times_by(stir, 10430);
    const w8i sine = w8_from(l->tables->sines, (w8i)(angle >> 4));
    const w8i bars = w8_ease(w8_part((sine >> 1) - COLUMN(l, NARROW, b) + w8(P14(0.12f)), P14(0.42f), P14(0.18f)));
    const w8i spine = w8_ease(w8_part(w8_less(w8(5 * 256), w8_size(w8_even(off, on, 8 * (b - span.from)))), 0, 3 * 256));
    const w8i dark = w8_greatest(w8_times_by(bars, P15(bars_much)), w8_times_by(spine, P15(spine_much)));
    w8i crown = w8(0);
    if (r.headed) {
      const w8i head = in_512ths(p.head, q.head);
      crown = w8_more(FALLS(in_512ths(p.crown, q.crown), 2.6f, 1.2f), FALLS(in_512ths(p.round, q.round), 2.2f, 1.0f));
      crown = w8_by(w8_times(crown, FALLS(head, 1.0f, -1.0f)), 0.7f);
    }
    // Sun comes round the edge of it.
    const w8i rim = w8_by(RISES(far, -7.0f, 0.0f), 0.6f);
    w8i *restrict col = l->col + 3 * b;
    for (int c = 0; c < 3; c++) {
      w8i v = w8_mix(coat_of(s, c, grain), w8(s->stripe[c]), dark);
      if (r.headed) v = w8_mix(v, w8(s->stripe[c]), crown);
      v = w8_times_by(w8_mix(v, w8(sunny[c]), rim), shade);
      col[c] = w8_mix(col[c], v, there);
    }
    if (r.headed) {
      const w8i inner = FALLS(in_512ths(p.inner, q.inner), 0.8f, -0.8f) & (in_512ths(p.head, q.head) >= w8(0));
      if (w8_some(inner > w8(0))) lay(col, s->inner, inner >> 1);
    }
  }
}

static void lay_tail(const struct line *restrict l, float y, const int16_t *restrict fine) {
  const struct things *restrict s = l->s;
  const struct cat *restrict cat = &s->cat;
  // (Its shadow is on the wall below the sill.)
  const float margin = y >= 16.0f ? 10.0f : 0.8f, first = l->qx - 540.0f;
  const struct rod *near[16];
  int many = 0;
  float left = 1e6f, right = -1e6f;
  for (const struct rod *rod = cat->tail; rod < cat->tail + 16; rod++) {
    const float reach = rod->thick + margin, top = s_least(rod->y, rod->y + rod->to_y), low = s_greatest(rod->y, rod->y + rod->to_y);
    if (y < top - reach || y > low + reach) continue;
    left = s_least(left, s_least(rod->x, rod->x + rod->to_x) - reach), right = s_greatest(right, s_greatest(rod->x, rod->x + rod->to_x) + reach);
    near[many++] = rod;
  }
  if (!many) return;
  const struct span span = between(l, first, left, right);
  if (span.from >= span.to) return;
  const struct even round = turns((y + 0.4f * (first + (float)(8 * span.from) * s->step)) * 0.36f / TAU, 0.4f * 0.36f * s->step / TAU);
  const w8i on = w8_even_by(round), end = w8(P15(0.99998f * s_smoothstep(76.0f, 96.0f, y)));
  for (int b = span.from; b < span.to; b++) {
    const places all = places_from(first + (float)(8 * b) * s->step, s->step);
    w4f p = w4(99.0f), q = w4(99.0f);
    for (int k = 0; k < many; k++) p = w4_min(p, far_of(near[k], all.a, y)), q = w4_min(q, far_of(near[k], all.b, y));
    const w8i far = in_512ths(p, q), there = COVER(far);
    w8i *restrict col = l->col + 3 * b;
    if (y >= 16.0f) darken(col, w8_by(FALLS(far, 10.0f, -4.0f), 0.12f));
    if (!w8_some(there > w8(0))) continue;
    const w8i grain = noise_at(fine, COLUMN(l, FINE_AT, b), COLUMN(l, FINE_ON, b));
    const w8i sine = w8_from(l->tables->sines, (w8i)((w8u)w8_even(round, on, 8 * (b - span.from)) >> 4));
    const w8i rings = w8_by(w8_ease(w8_part(sine >> 1, P14(0.35f), P14(0.25f))), 0.75f), shade = w8_by(RISES(far, -9.0f, 1.0f), 0.13f);
    for (int c = 0; c < 3; c++) {
      w8i v = w8_mix(w8_mix(coat_of(s, c, grain), w8(s->stripe[c]), rings), w8(s->stripe[c]), end);
      v -= w8_times(v, shade);
      col[c] = w8_mix(col[c], v, there);
    }
  }
}

// --- a row ------------------------------------------------------------------------

// The blocks of eight points `from` one `to` another of a row at a height, of
// the picture without its tail if `still`. `which` are the discs that may come
// into the row; there is room for three eights for each of its blocks in `col`.
void sonora_windowcat_row(const uint8_t *restrict shown, const struct bound *restrict bound, const struct tables *restrict tables, const struct things *restrict s, const int16_t *restrict columns, const struct disc *restrict discs, const uint32_t *restrict which, int many, float y, int from, int to, int still, w8i *restrict col, uint8_t *restrict rgba) {
  const struct line l = {s, tables, columns, s->left + s->wall[0], y + s->wall[1], s->left + s->garden[0], y + s->garden[1], 0.125f / s->step, from, to, col};
  const float down = s_abs(l.qy - 170.0f), at = l.qy - 333.0f;
  lay_wall(&l);
  if (down < 150.0f) lay_garden(&l, discs, which, many);
  if (down < 164.0f) lay_frame(&l);
  lay_curtains(&l);
  lay_sill(&l);
  if (at > -174.0f && at < 135.0f && !still) {
    int16_t fine[FINE] __attribute__((aligned(16)));
    corners_along(tables->fine, FINE, at * 0.16f + 28.0f, fine);
    if (at < 0.8f) lay_cat(&l, at, fine);
    if (at > -157.0f && at < -91.0f) lay_face(&l, at);
    if (at > -20.0f) lay_tail(&l, at, fine);
  }
  const w8i none[3] = {w8(0), w8(0), w8(0)};
  for (int b = from; b < to; b++) {
    const w8i fade = COLUMN(&l, FADE, b);
    if (w8_some(fade > w8(0))) lay(col + 3 * b, s->plain, fade);
    w8_put(shown, bound, col + 3 * b, none, rgba + 32 * b);
  }
}
