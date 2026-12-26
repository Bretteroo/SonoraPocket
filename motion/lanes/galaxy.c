// SPDX-License-Identifier: AGPL-3.0-only

// The rows of galaxy (../src/pictures/galaxy.rs says how they are laid out).

#include "eights.h"

// Where the points of a row are in the galaxy's own plane, before it turns.
struct lie {
  // Where each is in the noise its clouds are made of, in 4096ths; how far
  // out it is, by the logarithm of that (../src/eights.rs has `far`); and how
  // far round the spiral of its arms, in 65536ths of a turn.
  const int16_t *x, *y, *far, *round;
  // How much there is to be seen, for each eight: IN_IT, and what more.
  const uint8_t *much;
  // The noise of the sky behind.
  const int16_t *sky;
};

// How many sizes of noise each eight needs, of the first and of the second,
// by the lowest two bits; and whether it is near the heart.
enum { SIZES = 3, HEART = 4 };
static const uint8_t cloud_sizes[4] = {0, 3, 4, 5}, fine_sizes[4] = {0, 2, 3, 4};

struct cloud_size {
  // By how much the two of a place count, and how far out it is, across and
  // down; and where that begins.
  int16_t by[4];
  int32_t x, y;
};
struct fine_size {
  // Where a row's points are, and how much the clouds move them.
  struct even x, y;
  int16_t by[2];
};

struct galaxy {
  struct cloud_size cloud[5];
  struct fine_size fine[4];
  // How far it has turned, in 65536ths of a turn, and how much more light
  // there is while a song is new.
  int32_t turned, more;
  // Of each color, how much the second to the last count: the blue, the
  // yellow, the pink, and the white. Then the two of the sky.
  int16_t inks[3][4], sky[3][2];
};

struct tables {
  // By how far round an arm a point is, in 2048ths of half a turn: how light
  // that is, and how dusty.
  const int16_t *arms;
  // By how far out it is: how light the disk is there, whether there is dust,
  // how yellow it is, and the light of the heart. And for the heart alone, how
  // thick the stars are, and how much light goes past the bound.
  const int16_t *out, *heart;
  // How light a sun and a knot are so far off their middle.
  const int16_t *sun, *knot;
  const uint32_t *corners;
};

// A sun, or a knot of pink or blue: where it is, how thick the stars have to
// be for it to be there (or whether it is pink), how light it is, and where
// it lies in its own cell, that it does not go out of, in 1024ths.
struct sun { float x, y; int16_t least, much, at[2]; };
// Those of one size that are near a row; how far across they go, and how far
// it is in their cells to the next point, and for each unit along and down.
struct suns { const struct sun *of; int32_t many; float half, along[2], down[2]; };

// A star far behind: which points it is on, how light it is there, and how
// much of that is blue, and how much yellow.
struct star { int32_t from, many; const int16_t *light; int32_t blue, yellow; };

struct row {
  float x, y, step;
  int32_t n;
  struct suns suns[2], knots;
  const struct star *stars;
  int32_t stars_many;
  // How much light there is left by how far across, if any is lost.
  const int16_t *hush;
};

// What each point has: the two noises, how light the disk is there, how much
// dust, how yellow it is, the light of the heart, and what of that is past the
// bound, how thick the stars are; and what is painted there: suns, and of blue
// (and of pink) clouds and points, and points of yellow.
struct lines { int16_t *cloud, *fine, *body, *dust, *yellow, *heart, *past, *thick, *suns, *puff[2], *point[2], *gold; };
#define LINES 14

#define STEP static __attribute__((noinline)) void

// Where each point of a row is, given from the middle of the galaxy in its
// own plane, and how far it is to the next one there.
void sonora_galaxy_places(const float at[2], const float on[2], const int16_t *restrict out, int n, int16_t *restrict to, uint8_t *restrict much) {
  int16_t *x = to, *y = to + n, *far = to + 2 * n, *round = to + 3 * n;
  for (int i = 0; i < n; i += 4) {
    const w4f k = (float)i + (w4f){0, 1, 2, 3};
    const w4f dx = at[0] + on[0] * k, dy = at[1] + on[1] * k;
    const w4f r = w4_sqrt(dx * dx + dy * dy);
    const w4f l = w4_log(w4_max(r, w4(4.0f)) * 0.025f), a = w4_atan2(dy, dx) - 2.15f * l;
    w4_keep_part(x + i, (3.51f * w4_cos(a) + 0.0075f * dx) * 0.125f), w4_keep_part(y + i, (3.51f * w4_sin(a) + 0.0075f * dy) * 0.125f);
    // (Closer in than the logarithm goes, evenly down to nothing.)
    w4_keep_part(far + i, w4_pick(r < 4.0f, r * 0.009375f - 1.0f, (l - 0.2f) * (1.0f / 2.6f)));
    w4_keep_round((uint16_t *)round + i, a * (65536.0f / 6.2831853f));
  }
  W8_WRITTEN(to);
  for (int i = 0; i < n; i += 8) {
    const w8i at = (w8i)((w8u)(w8_load(far + i) ^ W8(-32768)) >> 6);
    const w8i light = w8_four_from(out, at).a;
    const int sizes = !w8_some(light > W8(26)) ? 0 : !w8_some(light > W8(524)) ? 1 : !w8_some(light > W8(1573)) ? 2 : 3;
    much[i / 8] = sizes | (w8_some(at < W8(888)) ? HEART : 0);
  }
}

#define HALF ((int16_t)(ALL_NOISE / 2))

STEP cloud_at(const struct galaxy *restrict g, const struct tables *restrict t, const struct lie *restrict r, int n, const struct lines *restrict l) {
  static const int16_t part[5] = {P15(0.516129f), P15(0.258065f), P15(0.129032f), P15(0.0645161f), P15(0.0322581f)};
  // (What is left out counts as half.)
  static const int16_t rest[6] = {HALF, 0, 0, (int16_t)(0.0483871f * ALL_NOISE), (int16_t)(0.016129f * ALL_NOISE), 0};
  const struct easing ease = w8_easing();
  for (int i = 0; i < n; i += 8) {
    const int sizes = cloud_sizes[r->much[i / 8] & SIZES];
    w8i sum = w8(rest[sizes]);
    const w8i x = w8_load(r->x + i), y = w8_load(r->y + i), far = w8_load(r->far + i);
    for (int k = 0; k < sizes; k++) {
      const struct cloud_size *s = g->cloud + k;
      const w4h by = w4_halves(s->by);
      const w8i across = w8_times_of(x, by, 0) - w8_times_of(y, by, 1) + 2 * w8_times_of(far, by, 2) + w8(s->x);
      const w8i down = w8_times_of(x, by, 1) + w8_times_of(y, by, 0) + 2 * w8_times_of(far, by, 3) + w8(s->y);
      sum += w8_times_by(w8_noise(t->corners, ease, (w8u)across, (w8u)down), part[k]);
    }
    w8_keep(l->cloud + i, sum);
  }
}

STEP fine_at(const struct galaxy *restrict g, const struct tables *restrict t, const struct lie *restrict r, int n, const struct lines *restrict l) {
  static const int16_t part[4] = {P15(0.516129f), P15(0.258065f), P15(0.129032f), P15(0.0645161f)};
  static const int16_t rest[5] = {HALF, 0, (int16_t)(0.1129032f * ALL_NOISE), (int16_t)(0.0483871f * ALL_NOISE), (int16_t)(0.016129f * ALL_NOISE)};
  const struct easing ease = w8_easing();
  w8i by[4][2];
  for (int k = 0; k < 4; k++) by[k][0] = w8_even_by(g->fine[k].x), by[k][1] = w8_even_by(g->fine[k].y);
  for (int i = 0; i < n; i += 8) {
    const int sizes = fine_sizes[r->much[i / 8] & SIZES];
    w8i sum = w8(rest[sizes]);
    const w8i cloud = w8_load(l->cloud + i);
    for (int k = 0; k < sizes; k++) {
      const struct fine_size *s = g->fine + k;
      const w8i across = w8_even(s->x, by[k][0], i) + w8_times_by(cloud, s->by[0]), down = w8_even(s->y, by[k][1], i) + w8_times_by(cloud, s->by[1]);
      sum += w8_times_by(w8_noise(t->corners, ease, (w8u)across, (w8u)down), part[k]);
    }
    w8_keep(l->fine + i, sum);
  }
}

// What there is at each point: `body` in 13107ths, and how thick the stars
// are in 4096ths.
STEP shape_at(const struct galaxy *restrict g, const struct tables *restrict t, const struct lie *restrict r, int n, const struct lines *restrict l) {
  for (int i = 0; i < n; i += 8) {
    const int much = r->much[i / 8];
    if (!much) {
      w8_keep(l->thick + i, w8(0));
      continue;
    }
    const w8i cloud = w8_load(l->cloud + i), fine = w8_load(l->fine + i), out = (w8i)((w8u)(w8_load(r->far + i) ^ W8(-32768)) >> 6);
    // Three quarters of a radian, there and back, by how the cloud is there.
    const w8i round = 2 * (w8_load(r->round + i) + w8((int16_t)g->turned) + w8_times(cloud, W8(7884)) - W8(3911));
    const struct pairs arm = w8_two_from(t->arms, (w8i)((w8u)round >> 5));
    const struct fours by = w8_four_from(t->out, out);
    const w8i inside = w8_times(arm.a, W8(P14(0.45f)) + w8_by(fine, 0.9f * 16384.0f / ALL_NOISE));
    const w8i body = w8_times(W8((int16_t)(0.16f * 8192.0f)) + inside + (inside >> 1), by.a);
    w8i dust = w8_times(arm.b, by.b), thick = w8_by(body, 0.8125f), past = w8(0);
    if (w8_some(dust > W8(32))) dust = w8_times(dust, w8_ease(w8_part(w8_by(fine, 0.5f) + w8_by(cloud, 0.125f), 0.15f * ALL_NOISE, 0.16f * ALL_NOISE)));
    if (much & HEART) {
      const struct pairs heart = w8_two_from(t->heart, out);
      thick += heart.a, past = heart.b;
    }
    w8_keep(l->body + i, body), w8_keep(l->dust + i, dust), w8_keep(l->yellow + i, by.c), w8_keep(l->heart + i, by.d);
    w8_keep(l->past + i, past), w8_keep(l->thick + i, thick);
  }
}

// The points of a row that a sun or a knot may be on, and where the first of
// them is in its cell from the middle of it, in 1024ths, 64ths of those.
#define EACH_OF(s, sun, row) \
  const float dx_ = (row)->x - (sun)->x, dy_ = (row)->y - (sun)->y; \
  const int from = s_whole(s_max(-dx_ - (s)->half, 0.0f) * over + 0.999f), to = s_whole(s_min((-dx_ + (s)->half) * over + 1.0f, end)); \
  const float first_ = dx_ + (float)from * (row)->step; \
  int ex = s_whole(first_ * (s)->along[0] + dy_ * (s)->down[0]), ey = s_whole(first_ * (s)->along[1] + dy_ * (s)->down[1]); \
  for (int i = from; i < to; i++, ex += on_x, ey += on_y)

STEP suns_at(const struct row *restrict r, const struct tables *restrict t, const struct lines *restrict l) {
  const float over = 1.0f / r->step, end = (float)r->n;
  for (int size = 0; size < 2; size++) {
    const struct suns *s = r->suns + size;
    const int on_x = s_whole(s->along[0] * r->step), on_y = s_whole(s->along[1] * r->step);
    for (const struct sun *sun = s->of; sun < s->of + s->many; sun++) {
      EACH_OF(s, sun, r) {
        const int x = ex >> 6, y = ey >> 6, off = (x * x + y * y) >> 8;
        if (off >= 368 || l->thick[i] < sun->least || (unsigned)(x + sun->at[0]) >= 1024 || (unsigned)(y + sun->at[1]) >= 1024) continue;
        l->suns[i] += (int16_t)(sun->much * t->sun[off] >> 15);
      }
    }
  }
}

STEP knots_at(const struct row *restrict r, const struct tables *restrict t, const struct lines *restrict l) {
  const float over = 1.0f / r->step, end = (float)r->n;
  const struct suns *s = &r->knots;
  const int on_x = s_whole(s->along[0] * r->step), on_y = s_whole(s->along[1] * r->step);
  for (const struct sun *knot = s->of; knot < s->of + s->many; knot++) {
    int16_t *puff = l->puff[knot->least], *point = l->point[knot->least];
    EACH_OF(s, knot, r) {
      const int x = ex >> 6, y = ey >> 6, off = (x * x + y * y) >> 6;
      if (off >= 3009 || (unsigned)(x + knot->at[0]) >= 1024 || (unsigned)(y + knot->at[1]) >= 1024) continue;
      puff[i] += (int16_t)(knot->much * t->knot[2 * off] >> 15), point[i] += (int16_t)(knot->much * t->knot[2 * off + 1] >> 15);
    }
  }
}

STEP stars_at(const struct row *restrict r, const struct lines *restrict l) {
  for (const struct star *s = r->stars; s < r->stars + r->stars_many; s++) {
    int16_t *blue = l->point[0] + s->from, *gold = l->gold + s->from;
    for (int i = 0; i < s->many; i++) blue[i] += (int16_t)(s->light[i] * s->blue >> 15), gold[i] += (int16_t)(s->light[i] * s->yellow >> 15);
  }
}

STEP colors_at(const uint8_t *restrict shown, const struct bound *restrict bound, const struct galaxy *restrict g, const struct lie *restrict r, const struct row *restrict row, const struct lines *restrict l, uint8_t *restrict rgba) {
  const w4h red = w4_halves(g->inks[0]), green = w4_halves(g->inks[1]), blue = w4_halves(g->inks[2]);
  for (int i = 0; i < row->n; i += 8) {
    const int much = r->much[i / 8];
    // How much there is of the blue, the yellow, and the pink, and of those
    // and white past the bound.
    w8i of[3] = {w8_load(l->puff[0] + i), w8(0), w8_load(l->puff[1] + i)}, past[3] = {w8_load(l->point[0] + i), w8_load(l->gold + i), w8_load(l->point[1] + i)}, white = w8(0);
    if (much) {
      const w8i body = w8_load(l->body + i), dust = w8_load(l->dust + i), yellow = w8_load(l->yellow + i), suns = w8_load(l->suns + i);
      const w8i left = 32767 - w8_by(dust, 0.8f);
      w8i light = w8_times(w8_by(body, 0.775f), left), heart = w8_times(w8_load(l->heart + i), left);
      if (g->more) light += w8_times_by(light, (int16_t)g->more), heart += w8_times_by(heart, (int16_t)g->more);
      const w8i gold = w8_times(light, yellow);
      of[0] += light - gold, of[1] = gold + heart;
      const w8i sun = w8_times(suns, 32767 - w8_by(dust, 0.7f));
      white = w8_by(sun, 0.4f);
      const w8i more = w8_times(w8_by(w8_greatest(body - W8((int16_t)(0.14f * 13107.2f)), w8(0)), 0.15f), 32767 - dust) + sun - white, its = w8_times(more, yellow);
      past[0] += more - its, past[1] += its + w8_load(l->past + i);
    }
    const w8i sky = w8_load(r->sky + i);
    const int pink = w8_some((of[2] | past[2]) != 0);
    w8i col[3], light[3];
#define INK(c, ink) { \
      w8i a = w8(g->sky[c][0]) + w8_times_by(sky, g->sky[c][1]) + w8_times_of(of[0], ink, 0) + w8_times_of(of[1], ink, 1); \
      w8i b = w8_times_of(past[0], ink, 0) + w8_times_of(past[1], ink, 1) + w8_times_of(white, ink, 3); \
      if (pink) a += w8_times_of(of[2], ink, 2), b += w8_times_of(past[2], ink, 2); \
      col[c] = a, light[c] = b; \
    }
    INK(0, red) INK(1, green) INK(2, blue)
#undef INK
    if (row->hush) {
      const w8i left = w8_load(row->hush + i);
      for (int c = 0; c < 3; c++) col[c] = w8_times(col[c], left), light[c] = w8_times(light[c], left);
    }
    w8_put(shown, bound, col, light, rgba + 4 * i);
  }
}

void sonora_galaxy(const uint8_t *restrict shown, const struct bound *restrict bound, const struct galaxy *restrict g, const struct tables *restrict t, const struct lie *restrict r, const struct row *restrict row, uint8_t *restrict rgba) {
  const int n = row->n;
  int16_t all[LINES][n] __attribute__((aligned(16)));
  const struct lines l = {all[0], all[1], all[2], all[3], all[4], all[5], all[6], all[7], all[8], {all[9], all[10]}, {all[11], all[12]}, all[13]};
  memset(all[8], 0, 6 * sizeof all[0]);
  cloud_at(g, t, r, n, &l);
  fine_at(g, t, r, n, &l);
  shape_at(g, t, r, n, &l);
  suns_at(row, t, &l);
  knots_at(row, t, &l);
  stars_at(row, &l);
  colors_at(shown, bound, g, r, row, &l, rgba);
}
