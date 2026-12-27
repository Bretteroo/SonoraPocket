// SPDX-License-Identifier: AGPL-3.0-only

// The rows of maelstrom (../src/pictures/maelstrom.rs says how it is laid
// out): what stays where it is about the whirlpool's middle, the folds, and
// the water itself.

#include "eights.h"

// A sheet is laid out in strips WIDE across, each with a few of the next
// one's at its end (a processor is slow to find what lies on many pages of
// memory, and this way what is near in the picture is near there): EACH
// numbers to a row of one. The noise the folds are made of is on a sheet of
// its own, GRAINS of its bytes to a row, 512 of them once round, and a row
// for every other one of the folds.
#define WIDE 64
#define EACH 72
#define LONG (EACH * 2)
#define GRAINS 520
// Across a sheet of folds once round, and down it in steps of how far out it
// is (lr in Sonora's program): FINE a step from where lr is nothing, which
// is HOLE steps down, and COARSE before that, down the hole, where there is
// next to no light. A place in one is given in 64ths of a step.
#define ROUND 1077
#define FINE 0.005f
#define COARSE 0.02f
#define HOLE 63
#define MIDDLE (HOLE * 64)
// How far on the slope is taken, both ways: 0.035, which is so many places
// of a sheet across, and down.
#define ON 0.035f
#define ACROSS 6
// What a height of one is in a sheet, and how a place is told of in turns.
#define HIGH 28000.0f
#define TURNS (65536.0f / 6.2831853f)
// Spindrift lies in cells: so many once round, so many of them for each of
// lr, and each has numbers of its own, that come round every CELLS of them.
#define AROUND 57
#define OUT 14.0f
#define CELLS 256

// What is kept of each point of a row while the whirlpool stays where it
// is, `many` of each, one after another.
enum { DOWN_AT, ROUND_AT, WOUND, LAMP_OUT, LAMP_ROUND, FUNNEL, CLEAR, LIP, FOAMS, KEPT };

struct maelstrom {
  // How far each is there, how far it is wound (in 9ths, 23rds, and so on of
  // what those are wound by), and how much of it is seen.
  uint32_t wound[2], wound9[2], wound23[2];
  int32_t back[2], ahead[2], seen[2];
  uint32_t gone, gone9, gone23, up;
  int32_t foams;
  float lamp, blown;
  int16_t colors[5][3];
};

// Where the points of a row are, and all that hangs on that alone.
void sonora_maelstrom_places(float x, float y, float step, const float *restrict pool, const float *restrict lamp, int many, int16_t *restrict kept, float *restrict wind) {
  uint16_t *whole = (uint16_t *)kept;
  const w4f over = w4(1.0f / pool[2]);
  const w4f dy = w4((y - pool[1]) * 1.16f);
  for (int i = 0; i < many; i += 4) {
    const w4f dx = x + step * (w4f){i, i + 1, i + 2, i + 3} - pool[0];
    const w4f r = w4_max(w4_sqrt(dx * dx + dy * dy) * over, w4(0.05f));
    const w4f a = w4_atan2(dy, dx), lr = w4_log(r + 0.25f);
    const w4f down = HOLE + lr * w4_pick(lr < 0.0f, w4(1.0f / COARSE), w4(1.0f / FINE));
    w4_keep_round(whole + DOWN_AT * many + i, down * 64.0f);
    w4_keep_round(whole + ROUND_AT * many + i, (a - 1.7f * lr) * TURNS);
    w4_keep_round(whole + WOUND * many + i, w4_exp(-1.15f * lr) * (65535.0f / 4.0f));
    const w4f c = w4_cos(a), s = w4_sin(a);
    w4_keep_part(kept + LAMP_OUT * many + i, c * lamp[0] + s * lamp[1]);
    w4_keep_part(kept + LAMP_ROUND * many + i, c * lamp[1] - s * lamp[0]);
    const w4f deep = w4_over(1.0f + 0.55f * r * r);
    w4_keep_part(kept + FUNNEL * many + i, 0.125f * 1.9f * deep * w4_smoothstep(w4(0.4f), w4(1.6f), r));
    const w4f hole = w4_smoothstep(w4(1.62f), w4(0.75f), r);
    w4_keep_part(kept + CLEAR * many + i, 1.0f - hole);
    const w4f lip = (r - 1.95f) * (1.0f / 0.55f);
    w4_keep_part(kept + LIP * many + i, 0.24f * w4_exp(-lip * lip) * (1.0f - 0.93f * hole));
    w4_keep_part(kept + FOAMS * many + i, w4_smoothstep(w4(1.05f), w4(1.8f), r) * (0.5f + 0.5f * w4_smoothstep(w4(7.5f), w4(2.0f), r)));
    const w4f ex = w4_exp(-0.6f * lr);
    memcpy(wind + i, &ex, sizeof ex);
  }
}

// The noise the folds of one turn of the water are made of, at four places
// in still water.
INLINE w4f grain_of(const struct stage *restrict stage, int layer, w4f b, float lr) {
  const float out = 1.3f + 0.5f * lr;
  const w4f x = w4_cos(b) * out + lr * 2.6f + 7.0f * layer, y = w4_sin(b) * out + lr * 1.7f + 7.0f * layer;
  return 0.6f * w4_noise(stage, x * 1.7f, y * 1.7f) + 0.27f * w4_noise(stage, x * 4.1f + 3.0f, y * 4.1f + 3.0f) + 0.13f * w4_noise(stage, x * 9.7f + 5.0f, y * 9.7f + 5.0f);
}
#define DOWN_TO(row) ((row - HOLE) * (row < HOLE ? COARSE : FINE))

// A strip of its folds, `rows` down, and a row of the noise.
void sonora_maelstrom_folds(const struct stage *restrict stage, int layer, int strip, int rows, int16_t *restrict folds) {
  for (int row = 0; row < rows; row++, folds += EACH) {
    const float lr = DOWN_TO(row);
    for (int i = 0; i < EACH; i += 4) {
      const w4f b = ((float)(strip * WIDE) + (w4f){i, i + 1, i + 2, i + 3}) * (6.2831853f / ROUND), grain = grain_of(stage, layer, b, lr);
      w4_keep_part(folds + i, (0.55f * (0.5f + 0.5f * w4_sin(3.0f * b + 5.0f * grain + 1.6f * lr)) + 0.6f * grain) * (HIGH / 32768.0f));
    }
  }
}
void sonora_maelstrom_grain(const struct stage *restrict stage, int layer, int row, uint8_t *restrict to) {
  for (int i = 0; i < GRAINS; i += 4) {
    const w4i whole = w4_whole(grain_of(stage, layer, (w4f){i, i + 1, i + 2, i + 3} * (6.2831853f / 512.0f), DOWN_TO(2 * row)) * 255.0f + 0.5f);
    for (int k = 0; k < 4; k++) to[i + k] = (uint8_t)whole[k];
  }
}

// The spindrift, for so many rows of its cells: how bright the drop in each
// is (nothing where there is none), AROUND of every 64 of them; and then
// where in its cell each drop is, both ways, CELLS to a row.
void sonora_maelstrom_drops(const struct stage *restrict stage, int rows, uint8_t *restrict drops) {
  for (int y = 0; y < rows; y++) {
    for (int x = 0; x < AROUND; x++) {
      const float *h = stage->pairs + 2 * (y * PLACES + x);
      drops[64 * y + x] = h[0] < 0.9f ? 0 : (uint8_t)(h[1] * 254.0f + 1.5f);
    }
    for (int x = 0; x < CELLS; x++) {
      for (int c = 0; c < 2; c++) drops[64 * rows + 2 * (CELLS * y + x) + c] = (uint8_t)(stage->pairs[2 * ((y + 7) % PLACES * PLACES + (x + 7) % PLACES) + c] * 255.0f + 0.5f);
    }
  }
}

// Which way from the middle a point is, in turns, by how far round and how
// far out it is.
#define WAY(around, out) ((w8i)(around) + (out) + w8_by(out, 1.7f * FINE / 64.0f * TURNS - 1.0f))

// How many points of a row are worked out before the next ones: all that is
// passed on from one step to the next stays in the first cache.
#define AT_ONCE 480
typedef int16_t line[AT_ONCE] __attribute__((aligned(16)));

// One turn of the water at a row of points: how far round in still water each
// is, how high it stands, how much higher that is a little further round, and
// how high a little further out.
static __attribute__((noinline)) void folds_at(const struct maelstrom *restrict m, int f, const int16_t *restrict folds, int rows_, const uint16_t *restrict down_, const uint16_t *restrict around, const uint16_t *restrict wound_, int n, line place, line here, line slant, line on) {
  const int back = m->back[f];
  const w8u rows = (w8u)w8(rows_), row = (w8u)w8(LONG), columns = (w8u)w8(ROUND), wound = (w8u)w8(m->wound[f]), gone = (w8u)w8(m->gone);
  const w8i ahead = w8(m->ahead[f]);
  for (int i = 0; i < n; i += 8) {
    const w8u down = (w8u)w8_load((const int16_t *)down_ + i), far = (w8u)w8_load((const int16_t *)wound_ + i);
    const w8u wind = w8_bits_of(w8_product(far, wound), 13);
    w8u at = (w8u)w8_load((const int16_t *)around + i) - gone;
    at = back ? at + wind : at - wind;
    w8_keep(place + i, (w8i)at);
    const char *p[8];
    w8l across = w8_product(at, columns);
    w8_places(folds, w8_and_wide(w8_product((down >> 6) + w8_bits_of(across, 16) / WIDE * rows, row), w8_bits_of(across, 15) & 2 * (WIDE - 1)), p);
    const struct pairs a = w8_next(p, 2 * ACROSS), b = w8_next(p, LONG - 2 * ACROSS), la = w8_next(p, 2 * ACROSS), lb = w8_next(p, 0);
    w8i aside = (w8i)(w8_bits_of(across, 1) & 32767);
    struct pairs part = w8_twice((w8i)((down & 63) << 9));
    const w8i high = w8_among(a, la, part, aside);
    w8_keep(here + i, high);
    w8_keep(slant + i, w8_among(b, lb, part, aside) - high);
    // Further out it is wound less, and the hole's rows are further apart.
    const w8i then_ = (w8i)(down + 112), then = then_ + 3 * w8_least(w8_greatest(then_ - MIDDLE, w8(0)), w8(112));
    at = at + (w8u)w8_times((w8i)(far >> 1), ahead) - (uint16_t)(1.7f * ON * TURNS + 0.5f);
    across = w8_product(at, columns);
    w8_places(folds, w8_and_wide(w8_product(((w8u)then >> 6) + w8_bits_of(across, 16) / WIDE * rows, row), w8_bits_of(across, 15) & 2 * (WIDE - 1)), p);
    const struct pairs d = w8_next(p, LONG), ld = w8_next(p, 0);
    aside = (w8i)(w8_bits_of(across, 1) & 32767);
    part = w8_twice((then & 63) << 9);
    w8_keep(on + i, w8_among(d, ld, part, aside));
  }
}

// The lace of foam on its arms, where there can be any.
static __attribute__((noinline)) void foam_at(const struct maelstrom *restrict m, int f, const uint8_t *restrict grains, const uint32_t *restrict corners, const uint16_t *restrict down_, const uint16_t *restrict around, const uint16_t *restrict wound, const int16_t *restrict foams, const line place, const line here, int n, line foam) {
  const struct easing ease = w8_easing();
  const int back = m->back[f];
  const w8i seen = w8(m->seen[f]);
  for (int i = 0; i < n; i += 8) {
    w8i much = w8(0);
    if (w8_some(w8_load(foams + i))) {
      const w8u down = (w8u)w8_load((const int16_t *)down_ + i), at_ = (w8u)w8_load(place + i);
      const char *p[8];
      w8_places(grains, w8_and_wide(w8_product(down >> 7, (w8u)w8(GRAINS)), at_ >> 7), p);
      const w8i grain = w8_among_bytes(p, GRAINS, w8_low(at_ << 1), (w8i)((down & 127) << 8));
      much = w8_by(w8_load(here + i), 2.966507f * 4096.0f / HIGH) - w8_by(grain, 1.779904f * 4096.0f / ALL_NOISE) - W8((int16_t)(1.736842f * 4096.0f));
      if (w8_some(much > W8((int16_t)(-1.447368f * 4096.0f)))) {
        const w8i out = (w8i)(down - MIDDLE), w = WAY(w8_load((const int16_t *)around + i), out);
        const w8u far = (w8u)w8_load((const int16_t *)wound + i);
        w8u lean = (w8u)w8_by(grain, 1024.0f / ALL_NOISE), wind = w8_bits_of(w8_product(far, (w8u)w8(m->wound9[f])), 15);
        w8u at = (w8u)(w8_by(w, 0.22089323f) - w8_by(out, 3916.8f * FINE / 64.0f)) - (uint16_t)m->gone9 + lean;
        much += w8_by(w8_noise(corners, ease, back ? at + wind : at - wind, (w8u)w8_by(out, 4352.0f * FINE / 64.0f) - (uint16_t)m->up + lean), 0.868421f * 4096.0f / ALL_NOISE);
        if (w8_some(much > W8((int16_t)(-0.578947f * 4096.0f)))) {
          lean = (w8u)w8_by(grain, 1536.0f / ALL_NOISE), wind = w8_bits_of(w8_product(far, (w8u)w8(m->wound23[f])), 14);
          at = (w8u)(w8_by(w, 0.56450493f) - w8_by(out, 10009.6f * FINE / 64.0f)) - (uint16_t)m->gone23 + lean;
          much += w8_by(w8_noise(corners, ease, back ? at + wind : at - wind, (w8u)w8_by(out, 10496.0f * FINE / 64.0f) + lean), 0.578947f * 4096.0f / ALL_NOISE);
        }
      }
      much = w8_times(w8_ease(w8_least(w8_greatest(much, w8(0)), W8(4095)) << 3), seen);
      if (f) much = w8_more(much, w8_load(foam + i));
    }
    w8_keep(foam + i, much);
  }
}

// How the light falls on it: what of the lamp it catches, how flat it lies,
// and how much of the lamp it throws back.
static __attribute__((noinline)) void lit_at(const struct maelstrom *restrict m, line here[2], line slant[2], line on[2], const int16_t *restrict out, const int16_t *restrict round_, const int16_t *restrict funnel, int n, line high_, line lit, line flat_, line gleam_) {
  const w8i seen = w8(m->seen[0]), lamp = w8((int)(m->lamp * 1.35f * 2048.0f + 0.5f)), half = w8(P15(m->lamp * 0.5f));
  for (int i = 0; i < n; i += 8) {
#define BOTH(of) w8_mix(w8_load(of[1] + i), w8_load(of[0] + i), seen)
    const w8i high = BOTH(here), up = BOTH(on) - high, side = BOTH(slant);
#undef BOTH
    w8_keep(high_ + i, high);
#define STEEP(v) w8_more(v, w8_by(v, 0.34f / ON * 4096.0f / HIGH - 1.0f))
    const w8i gr = w8_more(STEEP(up), w8_load(funnel + i)), gt = STEEP(side);
#undef STEEP
    const w8i over = w8_over_length(gr, gt, (uint32_t)(1.35f * 1.35f * 16777216.0f));
    const w8i flat = 2 * w8_by(over, 1.35f / 2.0f);
    w8i toward = w8_times(lamp - w8_dot(gr, w8_load(out + i), gt, w8_load(round_ + i)), over);
    toward = w8_least(w8_greatest(toward, W8(-2047)), W8(2047)) << 4;
    w8_keep(lit + i, w8_greatest(toward, w8(0)));
    w8_keep(flat_ + i, flat);
    w8i gleam = w8_times(flat, toward) - half;
    gleam = w8_greatest(w8_more(gleam, gleam), w8(0));
    const w8i g2 = w8_times(gleam, gleam), g4 = w8_times(g2, g2), g8 = w8_times(g4, g4);
    w8_keep(gleam_ + i, w8_times(w8_times(w8_times(g8, g8), g4), g2));
  }
}

// The spindrift whirled off the crests, the quicker the nearer in: whether
// there is any, and how bright.
static __attribute__((noinline)) int drift_at(const struct maelstrom *restrict m, const uint8_t *restrict drops, int rows, const uint16_t *restrict down, const uint16_t *restrict around, const int16_t *restrict clear, const float *restrict wind, int n, line drift) {
  const uint8_t *places = drops + 64 * rows;
  const w4f blown = w4(m->blown / AROUND);
  int any = 0;
  for (int i = 0; i < n; i += 8) {
    w8_keep(drift + i, w8(0));
    if (!w8_some(w8_load(clear + i))) continue;
    w4f a, b;
    memcpy(&a, wind + i, sizeof a), memcpy(&b, wind + i + 4, sizeof b);
    const w8i out = w8_load((const int16_t *)down + i) - MIDDLE;
    const w8u round = (w8u)w8_by(WAY(w8_load((const int16_t *)around + i), out), 3.14159265f * 9.0f / AROUND * 2.0f) + w8_round(a * blown * 65536.0f, b * blown * 65536.0f);
    uint32_t cell[4];
    w8_apart((w8i)(((w8u)w8_by(w8_greatest(out, w8(0)), 256.0f * OUT * FINE / 64.0f) >> 8 << 6) + w8_bits_of(w8_product(round, (w8u)w8(AROUND)), 16)), cell);
#define DROP(k) drops[cell[k / 2] >> (k % 2 * 16) & 0xffff]
    const uint32_t here[2] = {DROP(0) | DROP(1) << 8 | DROP(2) << 16 | (uint32_t)DROP(3) << 24, DROP(4) | DROP(5) << 8 | DROP(6) << 16 | (uint32_t)DROP(7) << 24};
#undef DROP
    if (!(here[0] | here[1])) continue;
    for (int k = 0; k < 8; k++) {
      const uint32_t bright = here[k / 4] >> (k % 4 * 8) & 255;
      // (Down the hole there are no cells, and no drop would be seen.)
      if (!bright || down[i + k] < MIDDLE) continue;
      const float lr = (down[i + k] - MIDDLE) * (FINE / 64.0f), a = (int16_t)(around[i + k] + (int)(1.7f * TURNS * lr)) * (1.0f / TURNS);
      const float x = a * 9.0f + m->blown * wind[i + k], y = lr * OUT;
      const float cx = s_floor(x), cy = s_floor(y);
      const uint8_t *at = places + 2 * (CELLS * (int)cy + ((int)cx & (CELLS - 1)));
      const float dx = x - cx - 0.2f - at[0] * (0.6f / 255.0f), dy = y - cy - 0.2f - at[1] * (0.6f / 255.0f), away = dx * dx + dy * dy;
      if (away >= 0.16f * 0.16f) continue;
      const float near = 1.0f - __builtin_sqrtf(away) * (1.0f / 0.16f);
      drift[i + k] = (int16_t)(near * near * (3.0f - 2.0f * near) * bright * (0.4f * 16384.0f / 255.0f)), any = 1;
    }
  }
  return any;
}

void sonora_maelstrom(const uint8_t *restrict shown, const struct bound *restrict bound, const struct maelstrom *restrict m, const int16_t *const folds[2], int rows, const uint8_t *const grains[2], const uint32_t *restrict corners, const uint8_t *restrict drops, int drops_down, const int16_t *restrict kept, const float *restrict wind, int many, uint8_t *restrict rgba) {
#define KEPT_OF(which) (kept + which * many + from)
  for (int from = 0; from < many; from += AT_ONCE) {
    const int n = many - from < AT_ONCE ? many - from : AT_ONCE;
    const uint16_t *down = (const uint16_t *)KEPT_OF(DOWN_AT), *around = (const uint16_t *)KEPT_OF(ROUND_AT), *wound = (const uint16_t *)KEPT_OF(WOUND);
    line place, here[2], slant[2], on[2], foam, high, lit, flat, gleam, drift;
    // (Memory is slow to begin, and can be asked for a few things at once.)
    for (int i = 0; i < n; i += 32) {
      for (int which = 0; which < KEPT; which++) __builtin_prefetch(KEPT_OF(which) + i);
    }
    for (int f = 0; f < 2; f++) {
      folds_at(m, f, folds[f], rows, down, around, wound, n, place, here[f], slant[f], on[f]);
      foam_at(m, f, grains[f], corners, down, around, wound, KEPT_OF(FOAMS), place, here[f], n, foam);
    }
    lit_at(m, here, slant, on, KEPT_OF(LAMP_OUT), KEPT_OF(LAMP_ROUND), KEPT_OF(FUNNEL), n, high, lit, flat, gleam);
    const int drops_ = drift_at(m, drops, drops_down, down, around, KEPT_OF(CLEAR), wind + from, n, drift);
    // Its light, as so much of each color.
    const w8i foamy = w8(m->foams);
    for (int i = 0; i < n; i += 8) {
      const w8i up = w8_load(high + i), l = w8_load(lit + i);
      const w8i clear = w8_load(KEPT_OF(CLEAR) + i), dim = W8(P15(0.07f)) + w8_by(clear, 0.93f);
      const w8i first = w8_times(W8(P14(0.55f)) + w8_by(up, 0.45f * 16384.0f / HIGH), dim);
      const w8i second = w8_times(first, W8(P15(0.22f)) + w8_by(w8_times(l, l), 0.75f));
      const w8i lip = w8_times(W8(P14(0.35f)) + w8_by(up, 0.65f * 16384.0f / HIGH), w8_load(KEPT_OF(LIP) + i));
      const w8i steep = 32767 - w8_load(flat + i);
      const w8i edge = w8_times(w8_times(w8_by(w8_times(steep, steep), 0.06f), l), dim);
      const w8i much = w8_times(w8_times(w8_load(foam + i), w8_load(KEPT_OF(FOAMS) + i)), foamy);
      const w8i laid = w8_by(much, 0.85f), bare = FULL - laid;
      const w8i white = w8_times(W8(P15(0.09f)) + w8_by(l, 0.17f), laid);
      w8i light = w8_times(w8_times(w8_load(gleam + i), clear), W8(P14(0.12f)) + w8_by(up, 0.18f * 16384.0f / HIGH)) + w8_by(w8_times(w8_times(much, much), l), 0.32f);
      if (drops_) light += w8_times(w8_load(drift + i), clear);
      w8i col[3], spark[3];
      for (int c = 0; c < 3; c++) {
        const w8i sum = w8_times(first, w8(m->colors[0][c])) + w8_times(second, w8(m->colors[1][c])) + w8_times(lip, w8(m->colors[4][c])) + w8_times(edge, w8(m->colors[2][c]));
        col[c] = 2 * w8_times(sum, bare) + w8_times(white, w8(m->colors[3][c])), spark[c] = w8_times(light, w8(m->colors[3][c]));
      }
      w8_put(shown, bound, col, spark, rgba + 4 * (from + i));
    }
  }
#undef KEPT_OF
}
