// SPDX-License-Identifier: AGPL-3.0-only

// The rows of earthrise (../src/pictures/earthrise.rs says how they are laid
// out). Places in the map are in 128ths of one of its points where it is read
// as it is, and in 64ths where it is read softer.

#include "more.h"

enum { SIZES = 8, LAID = 1536, LIGHTS = 2048, OFF = 2960, UP = 2049, SHINE = 1025, SOFTER = 4096 };

// A row of the ground at one of the map's sizes: the two rows of points that it
// is between, how far down it is from the one to the other (of 255), how many
// points go round, and from which on it is wanted.
struct strip { const uint8_t *above, *below; int32_t down, wide, from; };

// What stays the same of a row. From the first block with any of the moon in
// it: how far round it each point is, in 262144ths of a turn, and how light the
// sun makes the ground there; and for each four points of the first so many
// blocks, how soft the map is read: at which size, and how far on to the next.
struct ground {
  const int16_t *round, *shade, *size, *toward;
  int32_t first, soft, sizes;
};

struct photo_of { const uint8_t *px; int32_t wide, high; };

// The earth, by how far a point is from its middle, how large it is being one.
struct home {
  // By that times itself, in 1024ths: how far up toward us it is there, how much
  // of the point is in it, how much of the glow about it there is, and one over
  // twice as far; and how much of its air is seen.
  const int16_t *off, *air;
  // By how far up its axis a point is: how far down its map, and one over how
  // far it is round there, in 8ths; and by how far round that is, that in the
  // map. How it shines, by how near the sun's own way back it is; the light of
  // the map's shades; and by how far apart in the map two points beside each
  // other are, which of its sizes they want, and how far on to the next.
  const int16_t *up, *across, *shine, *light, *softer;
  struct photo_of map[SIZES];
  // Where the points of a row are on it, in 16384ths, and how far it has
  // turned.
  struct even across_row;
  int32_t turned;
  int16_t blue[3], more;
};

struct star { uint16_t at; int16_t much; };

struct frame {
  // By how light the ground is: a point of it when it is done, the same where it
  // is dimmed the most, and before that, its color and what of it is past the
  // bound.
  const uint32_t *done, *dimmed;
  const int16_t *lights;
  // How much is left of each point beside the page, if any is dimmed, and of
  // those that are dimmed the most.
  const int16_t *hush;
  int32_t least;
  int32_t round, grains[2];
  uint32_t night;
  int16_t dark[3];
};

struct line {
  struct strip map[SIZES];
  // The two rows of random numbers its two grains are between, and how far
  // down between them each is.
  const uint32_t *grains[2];
  int32_t down[2];
  // How much of each point is the moon's in the first so many blocks of it.
  const int16_t *disk;
  int32_t rim;
  const struct star *stars;
  int32_t many;
  // The blocks that the earth and its glow come into, and how far down it the
  // row is.
  int32_t from, to, on_earth;
};

// The ground at one size, between its two rows.
static void lay(const struct strip *restrict strip, int many, int16_t *restrict out) {
  const int down = strip->down;
  for (int at = strip->from; many > 0; at = 0) {
    const int run = many < strip->wide - at ? many : strip->wide - at;
    const uint8_t *restrict above = strip->above + at, *restrict below = strip->below + at;
    int i = 0;
#ifdef __ARM_NEON
    const uint8x8_t much = vdup_n_u8((uint8_t)down), rest = vdup_n_u8((uint8_t)(255 - down));
    for (; i + 8 <= run; i += 8) vst1q_s16(out + i, vreinterpretq_s16_u16(vshrq_n_u16(vmlal_u8(vmull_u8(vld1_u8(above + i), rest), vld1_u8(below + i), much), 1)));
#endif
    for (; i < run; i++) out[i] = (int16_t)((above[i] * (255 - down) + below[i] * down) >> 1);
    out += run, many -= run;
  }
}

// A row of random numbers between two of the grid's, and the first of them
// again after the last.
static void grain_line(const uint32_t *restrict four, int down, uint8_t *restrict out) {
#ifdef __ARM_NEON
  const uint8x8_t much = vdup_n_u8((uint8_t)down), rest = vdup_n_u8((uint8_t)(255 - down));
  for (int i = 0; i < 256; i += 8) {
    const uint8x8x4_t of = vld4_u8((const uint8_t *)(four + i));
    vst1_u8(out + i, vrshrn_n_u16(vmlal_u8(vmull_u8(of.val[0], rest), of.val[2], much), 8));
  }
#else
  for (int i = 0; i < 256; i++) out[i] = (uint8_t)(((four[i] & 255) * (uint32_t)(255 - down) + (four[i] >> 16 & 255) * (uint32_t)down + 128) >> 8);
#endif
  out[256] = out[0];
}

// The noise along such a row, at eight places in 256ths of the way from one
// number to the next.
INLINE w8i grain_at(const uint8_t *restrict line, struct easing ease, w8u x) {
#ifdef __ARM_NEON
  uint32_t at[4];
  w8_apart((w8i)(x >> 8), at);
#define TWO(i) (const uint16_t *)(line + (at[(i) / 2] >> ((i) % 2 * 16) & 0xffff))
  uint16x4_t a = vld1_dup_u16(TWO(0)), b = vld1_dup_u16(TWO(4));
  a = vld1_lane_u16(TWO(1), a, 1), a = vld1_lane_u16(TWO(2), a, 2), a = vld1_lane_u16(TWO(3), a, 3);
  b = vld1_lane_u16(TWO(5), b, 1), b = vld1_lane_u16(TWO(6), b, 2), b = vld1_lane_u16(TWO(7), b, 3);
#undef TWO
  const uint8x8x2_t side = vuzp_u8(vreinterpret_u8_u16(a), vreinterpret_u8_u16(b));
  const uint8x8_t part = vmovn_u16((uint16x8_t)x), step = vshr_n_u8(part, 3), on = vand_u8(part, vdup_n_u8(7));
  const uint8x8_t over = vrshrn_n_u16(vmlal_u8(vshll_n_u8(w8_eased(ease.at, step), 3), w8_easing_on(ease.on, step), on), 3);
  return (w8i)vshrq_n_u16(vmlal_u8(vmull_u8(side.val[0], vmvn_u8(over)), side.val[1], over), 1);
#else
  (void)ease;
  return EIGHT(({
    const int part = x[i] & 255, over = (eased[part >> 3] * 8 + easing[part >> 3] * (part & 7) + 4) >> 3;
    (int16_t)((line[x[i] >> 8] * (255 - over) + line[(x[i] >> 8) + 1] * over) >> 1);
  }));
#endif
}

#ifdef __ARM_NEON
INLINE w8u w8_halved(w8u x, w8i times) { return (w8u)vshlq_u16((uint16x8_t)x, vnegq_s16(Q16(times))); }
#else
INLINE w8u w8_halved(w8u x, w8i times) { w8u out; for (int i = 0; i < 8; i++) out[i] = (uint16_t)(x[i] >> times[i]); return out; }
#endif

// How light the ground is at eight points of the moon.
struct lying { int16_t of[LAID]; int16_t start[SIZES + 1]; uint8_t grains[2][264]; };
INLINE w8i ground_at(const struct lying *restrict lying, const struct ground *restrict ground, const struct frame *restrict frame, struct easing ease, int i, int soft) {
  const w8i round = w8_load(ground->round + i);
  w8i rock;
  if (soft) {
    const w8u at = (w8u)(round >> 1) + (w8u)w8(frame->round >> 1);
    const int one = ground->size[i / 4], other = ground->size[i / 4 + 1];
    const w8i size = w8_halves(one, other);
    const w8u here = w8_halved(at, size) + 32, next = w8_halved(at, size + 1) + 32;
    const struct pairs a = w8_pairs_from(lying->of, (w8i)(here >> 6) + w8_halves(lying->start[one], lying->start[other]));
    const struct pairs b = w8_pairs_from(lying->of, (w8i)(next >> 6) + w8_halves(lying->start[one + 1], lying->start[other + 1]));
    rock = w8_mix(w8_mix(a.a, a.b, (w8i)((here & 63) << 9)), w8_mix(b.a, b.b, (w8i)((next & 63) << 9)), w8_halves(ground->toward[i / 4], ground->toward[i / 4 + 1]));
  } else {
    const w8u here = (w8u)round + (w8u)w8(frame->round + 64);
    const struct pairs a = w8_pairs_from(lying->of, (w8i)(here >> 7));
    rock = w8_mix(a.a, a.b, (w8i)((here & 127) << 8));
  }
  // Finer than the map goes, the ground is still rough.
  const w8i one = grain_at(lying->grains[0], ease, (w8u)(2 * round + w8_by(round, 0.34375f) + w8(frame->grains[0])));
  const w8i other = grain_at(lying->grains[1], ease, (w8u)(4 * round + round + w8_by(round, 0.390625f) + w8(frame->grains[1])));
  const w8i rough = W8(P15(0.92f / 1.08f)) + w8_by(one, 0.096f / 1.08f * 32768.0f / ALL_NOISE) + w8_by(other, 0.064f / 1.08f * 32768.0f / ALL_NOISE);
  const w8i light = w8_least(w8_times(rock, rough), W8((int16_t)(ALL_NOISE / 1.08f)));
  return w8_times(light, w8_load(ground->shade + i)) >> 4;
}

INLINE void done_points(const uint32_t *restrict done, w8i light, uint8_t *restrict rgba) {
  uint32_t at[4], of[8];
  w8_apart(light, at);
  for (int i = 0; i < 4; i++) of[2 * i] = done[at[i] & 0xffff], of[2 * i + 1] = done[at[i] >> 16];
  memcpy(rgba, of, 32);
}

// What the map has at one place of the earth, at one of its sizes: its red, its
// green, and its blue, which are side by side in it.
INLINE void earth_at(const struct photo_of *restrict map, int size, int x, int y, int of[3]) {
  const int wide = map[size].wide, u = (x >> size) - 32, v = ((384 * 64 + y) >> size) - 32;
  const int across = u & 63, down = v & 63, row = v >> 6;
  const uint8_t *restrict p = map[size].px + row * wide + (u >> 6), *restrict q = row + 1 < map[size].high ? p + wide : p;
  for (int c = 0; c < 3; c++, p += 384 >> size, q += 384 >> size) of[c] = ((p[0] * (64 - across) + p[1] * across) * (64 - down) + (q[0] * (64 - across) + q[1] * across) * down) >> 5;
}

// The earth, and the glow of its air about it, laid over what is there.
static __attribute__((noinline)) void home_at(const struct home *restrict home, int y, int i, w8i col[3], w8i spark[3]) {
  const w8i x = w8_even(home->across_row, w8_even_by(home->across_row), i);
  const w8i off = w8_more(w8_squared(x), w8((y * y) >> 15));
  if (!w8_some(off < W8(8 * OFF))) return;
  const w8i far = w8_least(off >> 3, W8(OFF));
  const struct fours at = w8_four_from(home->off, far);
#define HERE(k) w8((y * P15(k)) >> 15)
  if (w8_some(at.b > w8(0))) {
    const w8i z = at.a >> 1;
    // Set aslant, as it is, and turning.
    const w8i wx = w8_by(x, 0.917121f) + HERE(0.398609f), wy = w8_by(x, 0.398609f) - HERE(0.917121f);
    const w8i vy = w8_by(wy, 0.955336f) + w8_by(z, 0.295520f), vz = w8_by(z, 0.955336f) - w8_by(wy, 0.295520f);
    const struct pairs up = w8_two_from(home->up, w8_least(w8_greatest(vy + W8(16384), w8(0)), W8(32767)) >> 4);
    const w8i s = w8_least(w8_greatest(w8_shifted(w8_times(wx, up.b), 3), W8(-16384)), W8(16383));
    const w8i lon = w8_pick(vz > w8(0), w8_from(home->across, (s + W8(16384)) >> 4), w8_pick(wx < w8(0), W8(-4096), W8(4096)));
    int16_t u[8], v[8], within[8], of[3][8];
    w8_keep(u, lon + w8(home->turned)), w8_keep(v, up.a), w8_keep(within, at.b);
    if (home->map[0].px) {
      for (int four = 0; four < 8; four += 4) {
        // How soft it is read goes by how far apart in it two points beside
        // each other come out.
#define APART(of) ({ const int a_ = of[four + 1] - of[four], b_ = of[four + 3] - of[four + 2], c_ = a_ < 0 ? -a_ : a_, d_ = b_ < 0 ? -b_ : b_; c_ < d_ ? c_ : d_; })
        const int across = APART(u), down = APART(v), apart = across > down ? across : down;
#undef APART
        const int16_t *restrict soft = home->softer + 2 * (apart < SOFTER ? apart : SOFTER - 1);
        for (int k = four; k < four + 4; k++) {
          int one[3] = {0, 0, 0}, other[3];
          if (within[k] > 0) {
            earth_at(home->map, soft[0], u[k], v[k], one);
            if (soft[1]) {
              earth_at(home->map, soft[0] + 1, u[k], v[k], other);
              for (int c = 0; c < 3; c++) one[c] += ((other[c] - one[c]) * soft[1]) >> 15;
            }
          }
          for (int c = 0; c < 3; c++) of[c][k] = (int16_t)one[c];
        }
      }
    }
    w8i look[3] = {W8(P14(0.1f)), W8(P14(0.25f)), W8(P14(0.5f))};
    if (home->map[0].px) for (int c = 0; c < 3; c++) look[c] = w8_from(home->light, w8_load(of[c]) >> 5);
    // Its seas shine where the sun strikes them; its air is blue, and there is
    // more of it to see through at the edge.
    const w8i sea = w8_ease(w8_part(look[2] - look[0], 328, 1638));
    const w8i day = HERE(-0.376473f) - w8_by(x, 0.815692f) + w8_by(z, 0.439219f);
    const w8i lit = w8_ease(w8_part(day, -1638, 11796));
    const w8i back = w8_less(w8_shifted(w8_times(at.a, day), 1), W8(P14(0.439219f)));
    const w8i air = w8_from(home->air, far);
    look[1] += w8_by(look[1], 0.02f), look[2] += w8_by(look[2], 0.08f);
    look[0] = w8_mix(look[0], W8(P14(0.24f)), air), look[1] = w8_mix(look[1], W8(P14(0.5f)), air), look[2] = w8_mix(look[2], W8(16384), air);
    if (w8_some(back > W8(12288))) {
      const w8i shine = w8_times(w8_from(home->shine, w8_least(w8_greatest(back, w8(0)), W8(16384)) >> 4), sea);
      look[0] += shine >> 1, look[1] += w8_by(shine, 0.46f), look[2] += w8_by(shine, 0.375f);
    }
    for (int c = 0; c < 3; c++) {
      const w8i light = w8_times(look[c], lit);
      col[c] = w8_mix(col[c], w8_times_by(light, home->more), at.b), spark[c] = w8_mix(spark[c], w8_by(light, 0.92f), at.b);
    }
  }
  const w8i sunward = w8_ease(w8_part(w8_times(HERE(-0.419058f) - w8_by(x, 0.907960f), at.d), -4506, 10650));
#undef HERE
  const w8i glow = w8_times(at.c, sunward);
  for (int c = 0; c < 3; c++) spark[c] += w8_times_by(glow, home->blue[c]);
}

// The ground's lights finished, `n` of them, whole eights.
void sonora_earthrise_done(const uint8_t *restrict shown, const struct bound *restrict bound, const int16_t *restrict lights, int n, uint8_t *restrict rgba) {
  for (int i = 0; i < n; i += 8) {
    const w8i light = 2 * (w8(i) + (w8i){0, 1, 2, 3, 4, 5, 6, 7});
    const struct fours one = w8_four_from(lights, light), other = w8_four_from(lights, light + W8(1));
    const w8i col[3] = {one.a, one.b, one.c}, spark[3] = {other.a, other.b, other.c};
    w8_put(shown, bound, col, spark, rgba + 4 * i);
  }
}

// `n` points, whole eights.
void sonora_earthrise(const uint8_t *restrict shown, const struct bound *restrict bound, const struct frame *restrict frame, const struct ground *restrict ground, const struct home *restrict home, const struct line *restrict line, int n, uint8_t *restrict rgba) {
  const struct easing ease = w8_easing();
  const int first = ground->first < n / 8 ? ground->first : n / 8, many = n / 8 - first;
  struct lying lying;
  if (many) {
    // As much of the ground as there is of it in the row.
    int start = 0;
    const int last = (ground->round[8 * many - 1] + frame->round) >> 1;
    const int soft = (ground->round[8 * ground->soft - (ground->soft > 0)] + frame->round) >> 1;
    for (int k = 0; k < ground->sizes; k++) {
      const int wanted = (((k ? soft : last) >> k) + 32) / 64 + 3;
      lying.start[k] = (int16_t)start;
      lay(line->map + k, wanted, lying.of + start);
      start += wanted;
    }
    for (int k = 0; k < 2; k++) grain_line(line->grains[k], line->down[k], lying.grains[k]);
  }
  const struct star *star = line->stars, *const stars = star + line->many;
  for (int b = 0; b < first + line->rim && b < n / 8; b++, rgba += 32) {
    const int i = 8 * b, near = b >= line->from && b < line->to, lit = star < stars && star->at < i + 8;
    if (b < first && !near && !lit) {
      for (int k = 0; k < 8; k++) memcpy(rgba + 4 * k, &frame->night, 4);
      continue;
    }
    w8i col[3] = {w8(frame->dark[0]), w8(frame->dark[1]), w8(frame->dark[2])}, spark[3] = {w8(0), w8(0), w8(0)};
    if (lit) {
      int16_t much[8] = {0};
      for (; star < stars && star->at < i + 8; star++) much[star->at - i] = (int16_t)(much[star->at - i] + star->much);
      spark[2] = w8_load(much), spark[1] = w8_by(spark[2], 0.88f), spark[0] = w8_by(spark[2], 0.8f);
    }
    if (near) home_at(home, line->on_earth, i, col, spark);
    if (b >= first) {
      const int j = i - 8 * first;
      const w8i light = ground_at(&lying, ground, frame, ease, j, b - first < ground->soft), disk = w8_load(line->disk + j);
      const struct fours one = w8_four_from(frame->lights, 2 * light), other = w8_four_from(frame->lights, 2 * light + W8(1));
      col[0] = w8_mix(col[0], one.a, disk), col[1] = w8_mix(col[1], one.b, disk), col[2] = w8_mix(col[2], one.c, disk);
      spark[0] = w8_mix(spark[0], other.a, disk), spark[1] = w8_mix(spark[1], other.b, disk), spark[2] = w8_mix(spark[2], other.c, disk);
      if (frame->hush) for (int c = 0; c < 3; c++) col[c] = w8_times(col[c], w8_load(frame->hush + i)), spark[c] = w8_times(spark[c], w8_load(frame->hush + i));
    }
    w8_put(shown, bound, col, spark, rgba);
  }
  for (int b = first + line->rim; b < n / 8; b++, rgba += 32) {
    const int i = 8 * b, j = i - 8 * first;
    const w8i light = b - first < ground->soft ? ground_at(&lying, ground, frame, ease, j, 1) : ground_at(&lying, ground, frame, ease, j, 0);
    const uint32_t *done = !frame->hush || frame->hush[i + 7] == 32767 ? frame->done : frame->hush[i] <= frame->least ? frame->dimmed : 0;
    if (done) {
      done_points(done, light, rgba);
      continue;
    }
    const w8i hush = w8_load(frame->hush + i);
    const struct fours one = w8_four_from(frame->lights, 2 * light), other = w8_four_from(frame->lights, 2 * light + W8(1));
    const w8i col[3] = {w8_times(one.a, hush), w8_times(one.b, hush), w8_times(one.c, hush)}, spark[3] = {w8_times(other.a, hush), w8_times(other.b, hush), w8_times(other.c, hush)};
    w8_put(shown, bound, col, spark, rgba);
  }
}
