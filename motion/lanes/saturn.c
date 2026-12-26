// SPDX-License-Identifier: AGPL-3.0-only

// The rows of saturn (../src/pictures/saturn.rs says how they are laid out).
// How far out a point is comes in 64ths of one of Sonora's, and how far round
// in 65536ths of a turn.

#include "eights.h"

// Something small in a row: which point it comes into, and how bright it is
// there.
struct speck { uint16_t at; int16_t much; };

struct saturn {
  // How far round each ringlet has gone.
  const uint16_t *gone;
  // By every eighth of one out: what color the ice is there, and how it
  // glints; and how much of it there is.
  const int16_t *ice, *much;
  // The waves in the two shores of the gap, by how far past the moon a point
  // is (WAVES of each); and how they die away from there, by quarters of one
  // out from WAVED on.
  const int16_t *waves, *dying;
  // Where in their noise the spokes are, and how far round the moon is.
  int32_t spokes[2], moon;
  // How much brighter it all is while the wheel turns, in 16384ths.
  int32_t stir;
  int16_t ground[3], glint[3];
  // Which way the planet's shadow lies.
  float way[2];
  float middle[2], moon_at[2];
};

#define RINGLET (7 * 64)
#define WAVES 5760
#define BEFORE 2880
#define WAVED 540
#define WAVED_TO 770
#define GAP0 638
#define GAP1 672
#define AMID 655

// How many points of a row are worked out before the next ones.
#define AT_ONCE 480
typedef int16_t line[AT_ONCE] __attribute__((aligned(16)));

// Eight of a constant with no sign.
#define UW8(x) ((w8u)w8((int16_t)(uint16_t)(x)))
#define UPPER(a, k) w8_bits_of(w8_product(a, UW8(k)), 16)

// The planet itself, its pole toward us: belt round belt, and the jet about
// the pole. (A screen as wide as Sonora's has a little of it.)
static __attribute__((noinline)) void planet(const struct stage *restrict stage, const struct saturn *restrict s, const uint16_t *restrict far, const uint16_t *restrict about, float x, float y, float step, int from, line col[3], line light) {
  const float t = stage->time, dy = y - s->middle[1], over = 1.0f / __builtin_sqrtf(1.0f + 0.42f * 0.42f);
  for (int i = from; i < from + 8; i++) {
    const float r = far[i] * (1.0f / 64.0f);
    if (r >= 268.0f) continue;
    const float dx = x + step * i - s->middle[0], a = (int16_t)about[i] * (6.2831853f / 65536.0f), out = r * (1.0f / 262.0f);
    const float z = s_sqrt(s_max(1.0f - out * out, 0.0f)) + 0.05f;
    const float six = 1.0f + 0.025f * s_cos(6.0f * (a + 0.02f * t)), lat = out * (six + (1.0f - six) * s_smoothstep(0.2f, 0.6f, out));
    const float belt = s_part(0.5f + 0.32f * s_sin(lat * 26.0f) + 0.22f * s_sin(lat * 61.0f + 1.0f) + 0.2f * (s_fbm3(stage, a * 3.0f + 0.1f * t + 2.0f * lat, lat * 9.0f) - 0.5f));
    const float nx = dx * (1.0f / 262.0f), ny = dy * (1.0f / 262.0f), long_ = 1.0f / __builtin_sqrtf(nx * nx + ny * ny + z * z);
    const float day = s_part(0.35f + long_ * over * (0.42f * z - nx * s->way[0] - ny * s->way[1]));
    const float in = s_smoothstep(262.7f, 261.3f, r), haze = 0.05f * day * s_exp(-s_max(r - 262.0f, 0.0f) * (1.0f / 6.0f)) * (1.0f - in);
    for (int c = 0; c < 3; c++) {
      const float ball = (stage->c2[c] + (stage->c1[c] - stage->c2[c]) * belt) * 0.2f * day;
      col[c][i] = (int16_t)(col[c][i] * (1.0f - in) + (ball * in + stage->c1[c] * haze) * FULL);
    }
    light[i] = (int16_t)(light[i] * (1.0f - in));
  }
}

// The moon in the gap.
static __attribute__((noinline)) void moon(const struct stage *restrict stage, const struct saturn *restrict s, float x, float y, float step, int n, line col[3], line light) {
  const float my = y - s->moon_at[1];
  if (my > 7.0f || my < -7.0f) return;
  const int from = (int)s_max((s->moon_at[0] - 6.0f - x) / step, 0.0f), to = (int)s_min((s->moon_at[0] + 6.0f - x) / step + 1.0f, (float)n);
  for (int i = from; i < to; i++) {
    const float mx = x + step * i - s->moon_at[0], ball = s_smoothstep(5.4f, 4.2f, s_sqrt(mx * mx + 0.86f * 0.86f * my * my));
    const float toward = mx * s->way[0] + my * s->way[1], lit = 0.05f + 0.25f * s_smoothstep(5.0f, -5.0f, toward);
    for (int c = 0; c < 3; c++) col[c][i] = (int16_t)(col[c][i] + (stage->c1[c] * lit * FULL - col[c][i]) * ball);
    light[i] = (int16_t)(light[i] + (0.45f * FULL * s_smoothstep(3.0f, -4.5f, toward) - light[i]) * ball);
  }
}

// The ice of a row of points: its color, how it glints, how much light falls
// on it, how much of it the gap leaves, and which eighth of one out each point
// is, moved as the waves have it.
static __attribute__((noinline)) void ice_at(const struct saturn *restrict s, const uint32_t *restrict corners, const uint16_t *restrict far, const uint16_t *restrict about, int n, line col[3], line light, line lit, line shown, line out) {
  const struct easing ease = w8_easing();
  const w8i stir = w8(s->stir), moon = w8(s->moon), spokes = w8(s->spokes[0]);
  const w8u spokes_down = (w8u)w8(s->spokes[1]);
  const w8i ground[3] = {w8(s->ground[0]), w8(s->ground[1]), w8(s->ground[2])};
  for (int i = 0; i < n; i += 8) {
    const w8u r = (w8u)w8_load((const int16_t *)far + i), a = (w8u)w8_load((const int16_t *)about + i);
    const w8u ringlet = UPPER(r, 37450) >> 8;
    const w8u b = a + (w8u)w8_from((const int16_t *)s->gone, (w8i)ringlet);
    // Clumps, drawn out long.
    const w8i long_ = w8_noise(corners, ease, UPPER(b, 54689), UPPER(r, 41943));
    const w8i fine = w8_noise(corners, ease, b + b + UPPER(b, 45863), r + UPPER(r, 52429));
    w8i much = W8(P14(0.72f)) + w8_by(long_, 0.3f * FULL / ALL_NOISE) + w8_by(fine, 0.2f * FULL / ALL_NOISE);
    // (Half of how far out it is has room for a sign.)
    const w8i half = (w8i)(r >> 1);
    if (w8_some((half > W8(470 * 32)) & (half < W8(640 * 32)))) {
      // Ghostly spokes over the brightest belt.
      const w8i across = w8_by((w8i)a, 0.41724297f) + w8_by(half, 0.032f) + spokes;
      const w8i spoke = w8_part(w8_noise(corners, ease, (w8u)across, spokes_down), 0.62f * ALL_NOISE, 0.23f * ALL_NOISE);
      const w8i there = w8_times(w8_ease(w8_part(half, 470 * 32, 70 * 32)), 32767 - w8_ease(w8_part(half, 600 * 32, 40 * 32)));
      much = w8_times(much, 32767 - w8_by(w8_times(w8_ease(spoke), there), 0.3f));
    }
    w8u at = r;
    w8i seen = W8(32767);
    if (w8_some((half > W8(WAVED * 32)) & (half < W8(WAVED_TO * 32)))) {
      // The gap, and how the moon's waves move its shores and what is by them.
      const w8i inner = half < W8(AMID * 32);
      const w8i past = w8_least(w8_greatest((w8i)(a + (w8u)moon) >> 2, w8(-BEFORE)), W8(WAVES - BEFORE - 1)) + W8(BEFORE);
      const w8i wave = w8_from(s->waves, past + (~inner & W8(WAVES)));
      const w8i quarter = w8_least(w8_greatest((half >> 3) - W8(WAVED * 4), w8(0)), W8((WAVED_TO - WAVED) * 4));
      at -= (w8u)(w8_times(wave, w8_from(s->dying, quarter)) >> 4);
      // (Waves are kept in 4096ths of one, and this goes by 64ths.)
      const w8i in = (w8i)r - (wave >> 6), over = w8_pick(inner, in - W8(GAP0 * 64 - 51), W8((int16_t)(GAP1 * 64 + 51)) - in);
      seen = 32767 - w8_ease(w8_part(over, 0, 102));
      much = w8_times(much, seen);
    }
    at = (at + 4) >> 3;
    w8_keep(out + i, (w8i)at);
    w8_keep(lit + i, much);
    w8_keep(shown + i, seen);
    const struct fours ice = w8_four_from(s->ice, (w8i)at);
    w8_keep(light + i, w8_times(ice.d, much));
    const w8i brighter = 2 * w8_times(much, stir);
    w8_keep(col[0] + i, w8_times(ice.a, brighter) + ground[0]);
    w8_keep(col[1] + i, w8_times(ice.b, brighter) + ground[1]);
    w8_keep(col[2] + i, w8_times(ice.c, brighter) + ground[2]);
  }
}

void sonora_saturn(const struct stage *restrict stage, const struct bound *restrict bound, const struct saturn *restrict s, const uint32_t *restrict corners, const uint16_t *restrict far, const uint16_t *restrict about, const struct speck *restrict stars, int many_stars, const struct speck *restrict glitter, int many_glitter, float x, float y, float step, int many, uint8_t *restrict rgba) {
  for (int from = 0; from < many; from += AT_ONCE) {
    const int n = many - from < AT_ONCE ? many - from : AT_ONCE;
    line col[3], light, lit, seen, out;
    ice_at(s, corners, far + from, about + from, n, col, light, lit, seen, out);
    // Stars, through the gaps and beyond, and a glitter in the ice itself.
    for (int k = 0; k < many_stars; k++) {
      const int i = stars[k].at - from;
      if (i < 0 || i >= n) continue;
      const float there = s->much[out[i]] * seen[i] * (1.0f / 32768.0f / 32768.0f);
      light[i] += (int16_t)(stars[k].much * (1.0f - s_smoothstep(0.02f, 0.12f, there)));
    }
    for (int k = 0; k < many_glitter; k++) {
      const int i = glitter[k].at - from;
      if (i >= 0 && i < n) light[i] += (int16_t)((glitter[k].much * s->much[out[i]] >> 15) * lit[i] >> 14);
    }
    // The planet's shadow, a long dark band with a soft edge.
    const float x0 = x + step * from, dx = x0 - s->middle[0], dy = y - s->middle[1];
#define EVEN(at, on) ((struct even){(int32_t)((at) * 1048576.0f), (int32_t)((on) * 1048576.0f)})
    const struct even along = EVEN(dx * s->way[0] + dy * s->way[1], step * s->way[0]), aside = EVEN(dy * s->way[0] - dx * s->way[1], -step * s->way[1]);
#undef EVEN
    const w8i along_by = w8_even_by(along), aside_by = w8_even_by(aside);
    const w8i glint[3] = {w8(s->glint[0]), w8(s->glint[1]), w8(s->glint[2])};
    for (int i = 0; i < n; i += 8) {
      const w8i on = w8_even(along, along_by, i), off = w8_even(aside, aside_by, i);
      const w8i wide = w8_greatest(off, -off) + w8_by(on, 0.02f);
      w8i of[3] = {w8_load(col[0] + i), w8_load(col[1] + i), w8_load(col[2] + i)}, bright = w8_load(light + i);
      const w8i yes = (on > w8(0)) & (wide < W8(262 * 16));
      if (w8_some(yes)) {
        const w8i shade = w8_times(w8_ease(w8_part(on, 0, 60 * 16)), 32767 - w8_ease(w8_part(wide, 238 * 16, 24 * 16)));
        const w8i left = 32767 - w8_by(shade, 0.93f);
        for (int c = 0; c < 3; c++) of[c] = w8_times(of[c], left);
        bright = w8_times(bright, 32767 - shade);
      }
      w8_keep(col[0] + i, of[0]), w8_keep(col[1] + i, of[1]), w8_keep(col[2] + i, of[2]), w8_keep(light + i, bright);
      if (RARE(w8_some((w8i)((w8u)w8_load((const int16_t *)far + from + i) < UW8(268 * 64))))) {
        planet(stage, s, far + from, about + from, x0, y, step, i, col, light);
      }
    }
    moon(stage, s, x0, y, step, n, col, light);
    for (int i = 0; i < n; i += 8) {
      const w8i bright = w8_load(light + i), of[3] = {w8_load(col[0] + i), w8_load(col[1] + i), w8_load(col[2] + i)};
      const w8i more[3] = {w8_times(bright, glint[0]), w8_times(bright, glint[1]), w8_times(bright, glint[2])};
      w8_put(stage->shown, bound, of, more, rgba + 4 * (from + i));
    }
  }
}
