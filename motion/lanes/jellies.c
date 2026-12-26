// SPDX-License-Identifier: AGPL-3.0-only

// The rows of jellies (../src/pictures/jellies.rs says how they are laid out).
// Where a point is in a jelly goes by how large its bell is: across it and
// down from its middle, in 16384ths of that, and down its threads, which hang
// further than that has room for, in 4096ths.

#include "more.h"

enum { THREADS = 9, ARMS = 3, RINGS = 4 };

// What is the same for every jelly.
struct shapes {
  // By how far out a point of the bell is, times itself, in 2048ths: how much
  // its skin shines there, and how far that is past the bell's edge.
  const int16_t *dome;
  // By how far across it is, in 1024ths: how far down the hem hangs.
  const int16_t *hem;
  // By how far down it is, in 1024ths: one over how wide a round thing is
  // there, in 4096ths; and by how far round it is, in 1024ths, its canals.
  const int16_t *round, *canals;
  // By how far down it is, in 512ths from 2 above its middle on: how light its
  // body is, and how much of the canals shows.
  const int16_t *body;
  // The light at its hem, by 4096ths from there.
  const int16_t *rim;
  // The rings in its middle: by how far from the middle of one a point is,
  // times itself, in 4096ths, the ring and the light about it; and one over
  // how far that is, by 32768ths of it times itself, in 512ths.
  const int16_t *ring, *over;
  // A thread, by 32nds of one of Sonora's points from its middle: with its
  // glow (three times that), and alone.
  const int16_t *thread;
};
enum { DOME = 2560, HEM = 2799, ROUND = 1399, RIM = 287, RING = 2304, OVER = 2400, THREAD = 768 };

struct jelly {
  // Where a point of the screen is in it: that of the screen's corner, and how
  // much more with each of one to the right and down.
  float at[2], across[2], down[2];
  float size, wide, tall;
  // How much further down its hem hangs than it does at rest.
  int16_t shut;
  // How bright it is: for its colors, and for what is bright past the bound.
  int16_t light, spark;
  // Its rings: the middle of each across and down, and which way it opens.
  int16_t ring[RINGS][4];
  // Its arms, one after the other: by so many steps to a bell's size, from
  // 0.02 above the hem on, where the middle of each is, half of how wide it
  // is, and how much there is of it.
  const int16_t *arms;
  int32_t steps;
  float apart;
};

// Where a thread crosses a row: across the jelly, and how far down the thread;
// how far across it goes with each of one down; and how much there is of it in
// the first of the jelly's colors and the second, and past the bound.
struct thread { int16_t x, y, slope, blue, red, spark; };

// A jelly in one row: the blocks of eight points its bell comes into, if any,
// and its threads, if it has any there.
struct on_row { const struct jelly *jelly; int32_t from, to; const struct thread *threads; };

// What a row is told of the water: how much of the light from above there is
// left at every eighth point; how much light its shafts have at every point,
// how far on to the next one that is, and how much of them there is so far
// down; how much the jellies light up of it, at every fourth point a little
// above the row and a little below it, and how far down between them it is.
struct water {
  const int16_t *day, *shafts, *glow[2];
  int32_t on, much, between;
  int16_t deep[3], more[3], first[3];
  // The jellies' own colors.
  int16_t color[3][3];
};

struct mote { uint16_t at; int16_t much; };

// The planes a row is painted in: how much there is at each point of each of
// the jellies' colors, in 8192ths, and of what is bright past the bound, in
// 16384ths; and which blocks there is anything in.
struct planes { int16_t *blue, *red, *pale, *spark; uint8_t *met; };
INLINE void add(int16_t *restrict plane, w8i much) { w8_keep(plane, w8_load(plane) + much); }

// Something that changes evenly along a row, in so many parts of one.
INLINE struct even evenly(float at, float on, float parts) { return (struct even){(int32_t)(at * parts * 65536.0f), (int32_t)(on * parts * 65536.0f)}; }
#define AT(e, i) w8_even(e, e##_by, i)
#define EVENLY(name, at, on, parts) const struct even name = evenly(at, on, parts); const w8i name##_by = w8_even_by(name)
// So many times something: up to 128 (and no more than sixteen bits hold).
#define TIMES(x, by) w8_shifted(w8_times_by(x, by), 7)
#define BY(x) P15((x) * (1.0f / 128.0f))

static __attribute__((noinline)) void bell(const struct shapes *restrict shapes, const struct jelly *restrict jelly, int from, int to, float x, float y, float step, const struct planes *restrict on) {
  const float qx = jelly->at[0] + jelly->across[0] * (x + step * 8 * from) + jelly->down[0] * y, by_x = jelly->across[0] * step;
  const float qy = jelly->at[1] + jelly->across[1] * (x + step * 8 * from) + jelly->down[1] * y, by_y = jelly->across[1] * step;
  EVENLY(across, qx, by_x, 16384.0f);
  EVENLY(down, qy, by_y, 16384.0f);
  EVENLY(wide, qx / jelly->wide, by_x / jelly->wide, 16384.0f);
  EVENLY(tall, qy / jelly->tall, by_y / jelly->tall, 16384.0f);
  const int16_t edge = BY(jelly->size * 0.25f), edge2 = BY(jelly->size * 0.5f);
  for (int b = from, i = 0; b < to; b++, i += 8) {
    const w8i X = AT(wide, i), Y = AT(tall, i), high = w8_least(Y, w8(0)), v = AT(down, i);
    const struct pairs dome = w8_two_from(shapes->dome, w8_least(w8_more(w8_squared(X), w8_squared(high)), W8(4 * DOME)) >> 2);
    const w8i hung = v - w8_from(shapes->hem, w8_size(X) >> 4) - w8(jelly->shut);
    // How much of a point is within it.
    const w8i within = w8_least(w8_less(W8(8192), TIMES(dome.b, edge)), w8_less(W8(8192), TIMES(hung, edge2)));
    if (!w8_some(within > w8(0))) continue;
    w8i in = W8(32767);
    if (w8_some(within < W8(16384))) {
      const w8i one = w8_ease(2 * w8_least(w8_greatest(w8_less(W8(8192), TIMES(dome.b, edge)), w8(0)), W8(16383)));
      in = w8_times(one, w8_ease(2 * w8_least(w8_greatest(w8_less(W8(8192), TIMES(hung, edge2)), w8(0)), W8(16383))));
    }
    // The canals that run down it, seen on a round thing.
    const w8i about = w8_times(w8_shifted(X, 1), w8_from(shapes->round, w8_least(w8_size(Y) >> 4, W8(ROUND))));
    const w8i canals = w8_from(shapes->canals, w8_least(w8_size(about), W8(4096)) >> 2);
    const struct pairs body = w8_two_from(shapes->body, (w8i)((w8u)(v + W8(-32768)) >> 5));
    const w8i blue = body.a + w8_by(dome.a, 0.42f) + w8_times(canals, body.b);
    // Its rings, each open toward the middle.
    w8i red = w8(0);
    const w8i u = AT(across, i);
    for (int k = 0; k < RINGS; k++) {
      const int16_t *restrict ring = jelly->ring[k];
      const w8i ox = w8_shifted(u - w8(ring[0]), 1), oy = w8_shifted(v - w8(ring[1]), 1);
      const w8i wide_ = w8_size(ox), high_ = w8_size(oy), h2 = w8_squared(high_);
      const w8i far = w8_more(w8_squared(wide_), h2), flat = w8_more(far, w8_more(h2, h2 >> 2));
      const struct pairs light = w8_two_from(shapes->ring, w8_least(flat >> 3, W8(RING)));
      w8i much = light.a;
      if (w8_some(much > W8(33))) {
        const w8i toward = w8_shifted(w8_times_by(ox, ring[2]) + w8_times_by(oy, ring[3]), 1);
        const w8i turned = w8_times(toward, w8_from(shapes->over, w8_least(far, W8(OVER))));
        much = w8_times(much, w8_ease(w8_part(turned, -922, 1127)));
      }
      red = w8_more(red, w8_more(much, light.b));
    }
    w8i bright = w8_by(w8_times(dome.a, dome.a), 0.45f);
    const w8i near = w8_size(hung + W8(328));
    if (w8_some(near < W8(4 * RIM))) bright += w8_from(shapes->rim, w8_least(near >> 2, W8(RIM)));
    add(on->blue + 8 * b, w8_times_by(w8_times(blue, in), jelly->light));
    add(on->red + 8 * b, w8_times_by(w8_times(red, in), jelly->light));
    add(on->spark + 8 * b, w8_times_by(w8_times(bright, in), jelly->spark));
    on->met[b] = 1;
  }
}

// How far a thread's glow reaches.
#define REACH 24.0f

// The threads from its hem, and the frilled arms under its middle.
static __attribute__((noinline)) void under(const struct shapes *restrict shapes, const struct jelly *restrict jelly, const struct thread *restrict threads, float x, float y, float step, int blocks, int16_t *restrict room, const struct planes *restrict on) {
  const float qx = jelly->at[0] + jelly->across[0] * x + jelly->down[0] * y, by_x = jelly->across[0] * step;
  const float qy = jelly->at[1] + jelly->across[1] * x + jelly->down[1] * y, by_y = jelly->across[1] * step;
  const float over = 1.0f / by_x;
  // It is looked at no further than 1.7 to either side.
  const int first = (int)s_max((-1.7f - qx) * over * 0.125f, 0.0f), last = (int)s_min(s_max((1.7f - qx) * over * 0.125f + 1.0f, 0.0f), (float)blocks);
  if (first >= last) return;
#define BLOCK(at) ((int)s_min(s_max((at) * 0.125f, (float)first), (float)last))
  int from[THREADS + ARMS], to[THREADS + ARMS], low = last, high = first;
  for (int k = 0; k < THREADS; k++) {
    from[k] = to[k] = 0;
    if (!(threads[k].blue | threads[k].red)) continue;
    const float slope = threads[k].slope * (1.0f / 16384.0f), at = (threads[k].x * (1.0f / 16384.0f) - qx) * over;
    const float reach = REACH / (jelly->size * s_max(by_x - slope * by_y, 0.3f * by_x)) + 2.0f;
    from[k] = BLOCK(at - reach), to[k] = BLOCK(at + reach + 8.0f);
  }
  const float reach = (0.2f + 1.0f / jelly->size) * over;
  for (int k = 0; k < ARMS; k++) {
    float at = 0.15f * (k - 1);
    for (int again = 0; again < 2; again++) {
      const float down = qy + (at - qx) * over * by_y - 0.06f - jelly->shut * (0.5f / 16384.0f);
      const int step_ = (int)s_min(s_max((down + 0.02f) * jelly->apart, 0.0f), (float)(jelly->steps - 1));
      at = jelly->arms[4 * (k * jelly->steps + step_)] * (1.0f / 16384.0f);
    }
    from[THREADS + k] = BLOCK((at - qx) * over - reach), to[THREADS + k] = BLOCK((at - qx) * over + reach + 8.0f);
    const float down = qy + (at - qx) * over * by_y;
    if (down > 2.0f || down < -0.25f) from[THREADS + k] = to[THREADS + k] = 0;
  }
#undef BLOCK
  for (int k = 0; k < THREADS + ARMS; k++) if (from[k] < to[k]) low = from[k] < low ? from[k] : low, high = to[k] > high ? to[k] : high;
  if (low >= high) return;
  EVENLY(across, qx + 8 * low * by_x, by_x, 8192.0f);
  EVENLY(wide, (qx + 8 * low * by_x) / jelly->wide, by_x / jelly->wide, 8192.0f);
  EVENLY(down, qy + 8 * low * by_y, by_y, 4096.0f);
  // How far down from the hem each point is: nothing is above it, nor too far
  // to the side.
  for (int b = low, i = 0; b < high; b++, i += 8) {
    const w8i hem = w8_from(shapes->hem, w8_least(w8_size(AT(wide, i)) >> 3, W8(HEM))) + w8(jelly->shut);
    w8_keep(room + 8 * b, w8_pick(w8_size(AT(across, i)) <= W8(13926), AT(down, i) - (hem >> 3), W8(-32768)));
    on->met[b] = 1;
  }
  const w8i above = W8(-82);
  const int16_t size = P15(jelly->size * (1.0f / 512.0f));
  for (int k = 0; k < THREADS; k++) {
    const struct thread *restrict thread = threads + k;
    if (from[k] >= to[k]) continue;
    EVENLY(aside, qx + 8 * from[k] * by_x - thread->x * (1.0f / 16384.0f), by_x, 16384.0f);
    const w8i at = w8(thread->y);
    for (int b = from[k], i = 0; b < to[k]; b++, i += 8) {
      const w8i depth = w8_load(room + 8 * b), there = depth > above;
      const w8i off = w8_size(w8_times_by(AT(aside, i) - w8_times_by(w8_shifted(w8_less(depth, at), 3), thread->slope), size));
      const struct pairs line = w8_two_from(shapes->thread, w8_least(off, W8(THREAD)));
      const w8i both = line.a & there;
      add(on->blue + 8 * b, w8_times_by(both, thread->blue));
      add(on->red + 8 * b, w8_times_by(both, thread->red));
      if (w8_some(off < W8(96))) add(on->spark + 8 * b, w8_times_by(line.b & there, thread->spark));
    }
  }
  const float px = 1.0f / jelly->size;
  const w8i outer = w8((int)((0.02f + px) * 16384.0f));
  const int16_t sharp = P15(1.0f / (0.02f + 2.0f * px) / 32.0f), steps = P15(jelly->apart / 4096.0f);
  const int16_t red = (int16_t)(jelly->light * 0.7f), pale = (int16_t)(jelly->light * 0.3f);
  for (int k = 0; k < ARMS; k++) {
    const int16_t *restrict arm = jelly->arms + 4 * k * jelly->steps;
    EVENLY(aside, qx + 8 * from[THREADS + k] * by_x, by_x, 16384.0f);
    for (int b = from[THREADS + k], i = 0; b < to[THREADS + k]; b++, i += 8) {
      const w8i depth = w8_load(room + 8 * b), there = depth > above;
      const struct fours at = w8_four_from(arm, w8_least(w8_greatest(w8_times_by(w8_more(depth, W8(82)), steps), w8(0)), w8(jelly->steps - 1)));
      const w8i off = w8_less(w8_size(w8_less(AT(aside, i), at.a)), at.b);
      const w8i within = w8_less(outer, off) & there;
      if (!w8_some(within > w8(0))) continue;
      const w8i in = w8_ease(w8_shifted(w8_times_by(w8_shifted(w8_greatest(within, w8(0)), 3), sharp), 3));
      const w8i much = w8_times(w8_times(in, at.c), W8(P15(0.1f)) + w8_by(w8_ease(w8_part(off, -819, 819)), 0.2f));
      add(on->red + 8 * b, w8_times_by(much, red));
      add(on->pale + 8 * b, w8_times_by(much, pale));
    }
  }
}

// How much light there is about the jellies, along a row at every so many
// points, added to what is there: `much` of it at a middle that is so far off
// at the row's first point, and so much nearer at each after that, in 4096ths
// of how far it takes to die away; so far off down the screen, that times
// itself, in 512ths.
void sonora_jellies_glow(const int16_t *restrict dying, struct even aside, int down, int much, int n, int16_t *restrict out) {
  const w8i aside_by = w8_even_by(aside), far = w8(down);
  for (int i = 0; i < n; i += 8) {
    const w8i x = AT(aside, i);
    add(out + i, w8_times_by(w8_from(dying, w8_more(w8_squared(x), far) >> 2), (int16_t)much));
  }
}

// `n` points, whole eights; `room` is for six numbers of each.
void sonora_jellies(const uint8_t *restrict shown, const struct bound *restrict bound, const struct shapes *restrict shapes, const struct water *restrict water, const struct on_row *restrict jellies, int many, const struct mote *restrict motes, int many_motes, float x, float y, float step, int n, int16_t *restrict room, uint8_t *restrict rgba) {
  const struct planes on = {room, room + n, room + 2 * n, room + 3 * n, (uint8_t *)(room + 5 * n)};
  memset(on.met, 0, (size_t)n / 8);
  if (many + many_motes) memset(room, 0, 8 * (size_t)n);
  for (int k = 0; k < many; k++) {
    if (jellies[k].from < jellies[k].to) bell(shapes, jellies[k].jelly, jellies[k].from, jellies[k].to, x, y, step, &on);
    if (jellies[k].threads) under(shapes, jellies[k].jelly, jellies[k].threads, x, y, step, n / 8, room + 4 * n, &on);
  }
  for (int k = 0; k < many_motes; k++) on.spark[motes[k].at] += motes[k].much, on.met[motes[k].at / 8] |= 2;
  const w8i along = w8(water->on);
  const int16_t *restrict above = water->glow[0], *restrict below = water->glow[1];
#define GLOW(k) (above[k] + ((below[k] - above[k]) * water->between >> 15))
  int glow = GLOW(0);
  for (int i = 0; i < n; i += 8, above += 2, below += 2) {
    const w8i day = w8_ramp(water->day[i / 8], water->day[i / 8 + 1]);
    const w8i shaft = w8_times_by(w8_mix(w8_load(water->shafts + i), w8_load(water->shafts + i + 1), along), (int16_t)water->much);
    const int middle = GLOW(1), next = GLOW(2);
    const w8i about = w8_ramps(glow, middle, next);
    glow = next;
    w8i of[3], spark[3] = {w8(0), w8(0), w8(0)};
    for (int c = 0; c < 3; c++) of[c] = w8(water->deep[c]) + w8_times_by(day, water->more[c]) + w8_times_by(shaft, water->first[c]) + w8_times_by(about, water->color[0][c]);
    if (on.met[i / 8]) {
      const w8i blue = w8_load(on.blue + i), red = w8_load(on.red + i), pale = w8_load(on.pale + i), bright = w8_load(on.spark + i);
      for (int c = 0; c < 3; c++) {
        of[c] = w8_more(of[c], w8_shifted(w8_times_by(blue, water->color[0][c]) + w8_times_by(red, water->color[1][c]) + w8_times_by(pale, water->color[2][c]), 1));
        spark[c] = w8_times_by(bright, water->color[2][c]);
      }
    }
    w8_put(shown, bound, of, spark, rgba + 4 * i);
  }
#undef GLOW
}
