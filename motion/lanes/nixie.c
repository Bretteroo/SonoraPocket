// SPDX-License-Identifier: AGPL-3.0-only

// The tubes of nixie, a row of one at a time, and the glow behind them
// (../src/pictures/nixie.rs says how they are laid out).

#include "spread.h"

// A piece of a wire, in a tube's own measures. A straight one goes from
// (x, y) on by `by`, and `over` is one over how long that is times itself. An
// oval is about (x, y), `by` is one over how far it goes out each way, and
// `over` the lesser of those; of a half there is what `way` points to, and
// where it ends.
struct piece { int32_t kind; float x, y, by[2], over, way[2], ends[4]; };
enum { STRAIGHT, OVAL, HALF };

// How far the nearest of some pieces is from each point of a row, times
// itself.
INLINE void reach(const struct piece *restrict p, int many, float x, float on, float y, int n, float *restrict out) {
  for (int i = 0; i < n; i += 4) memcpy(out + i, &(w4f){1e8f, 1e8f, 1e8f, 1e8f}, 16);
  for (; many > 0; many--, p++) {
    const float down = y - p->y;
#define EACH(...) for (int i = 0; i < n; i += 4) { \
      const w4f across = w4(x - p->x + (float)i * on) + (w4f){0.0f, on, 2.0f * on, 3.0f * on}; \
      w4f far, was; \
      __VA_ARGS__ \
      memcpy(&was, out + i, 16), was = w4_least(was, far), memcpy(out + i, &was, 16); \
    }
    if (p->kind == STRAIGHT) {
      const float each = p->by[0] * p->over, from = down * p->by[1] * p->over;
      EACH(
        const w4f part = w4_part(across * each + from);
        const w4f dx = across - p->by[0] * part; const w4f dy = down - p->by[1] * part;
        far = dx * dx + dy * dy;
      )
      continue;
    }
    const float v = down * p->by[1], vv = v * v;
    if (p->kind == OVAL) {
      EACH(const w4f u = across * p->by[0]; const w4f off = (w4_sqrt(u * u + vv) - 1.0f) * p->over; far = off * off;)
      continue;
    }
    const float side = v * p->way[1], one = (y - p->ends[1]) * (y - p->ends[1]), other = (y - p->ends[3]) * (y - p->ends[3]);
    EACH(
      const w4f u = across * p->by[0]; const w4f off = (w4_sqrt(u * u + vv) - 1.0f) * p->over;
      const w4f a = across + (p->x - p->ends[0]); const w4f b = across + (p->x - p->ends[2]);
      far = w4_pick(u * p->way[0] + side > 0.0f, off * off, w4_least(a * a + one, b * b + other));
    )
#undef EACH
  }
}

// Take from what is seen in a row what a wire that is not lit hides of it.
void sonora_nixie_hide(const struct piece *restrict wire, int many, float x, float on, float y, int n, float *restrict seen) {
  float near[n];
  reach(wire, many, x, on, y, n, near);
  for (int i = 0; i < n; i += 4) {
    w4f v, far;
    memcpy(&v, seen + i, 16), memcpy(&far, near + i, 16);
    v *= 1.0f - 0.62f * w4_smoothstep(w4(2.4f), w4(1.2f), w4_sqrt(far));
    memcpy(seen + i, &v, 16);
  }
}

// Eight columns of a tube, and what goes by how far across it they are: how
// far past the side of the plate (by 256ths), how much of the plate there is,
// of the line about it, and of the two rods, and how light those are; the
// lights down the glass; how far from the middle of a cell of the net (32768
// being its width); how far from the tube's, times itself, by halves; how
// round the socket is; how much is left beside the words; and where in a row
// of the dark wires.
struct column { int16_t beside[8], plate[8], line[8], rods[8], shine[8], streak[8], net[8], far[8], round[8], hush[8], at[8], part[8]; };
// And how near the edge of the glass, and how much there is of its light and
// of what is seen in it.
struct glass { int16_t edge[8], lit[8], body[8]; };

// The glass at a row: `high` is how far that is above where its shoulders
// begin, times itself; and if there is any of the pip, how far that goes to
// either side, and how far past its end the row is.
void sonora_nixie_glass(float x, float on, float high, const float *restrict pip, float soft, int here, int eights, struct glass *restrict out) {
  for (int k = 0; k < eights; k++, out++) for (int i = 0; i < 8; i += 4) {
    const w4f across = w4_abs(w4(x + (float)(8 * k + i) * on) + (w4f){0.0f, on, 2.0f * on, 3.0f * on});
    w4f off = w4_sqrt(across * across + high) - 62.0f;
    if (pip) off = w4_least(off, w4_greatest(across - pip[0], w4(pip[1])));
    const w4f in = w4_smoothstep(w4(soft), w4(-soft), off) * ((float)here * (1.0f / 32768.0f));
    w4_keep_part(out->edge + i, w4_smoothstep(w4(-7.0f), w4(0.0f), off)), w4_keep_part(out->lit + i, in), w4_keep_part(out->body + i, in * in);
  }
}

// Everything that is the same for all tubes.
struct scene {
  struct looks looks;
  // How much light there is so far from a wire (of its core, about it, and
  // white, by 16384ths), by the bits of that times itself; and how much of
  // the net shows so far from the middle of a tube.
  const int16_t *fire, *halo;
  // Colors, 32768 being the most light there is here: what is behind it all,
  // the steel, the light of the edge, and that of the net; of a wire, its
  // core, the light about that, and the white in it; and a quarter of the
  // edge's own light, which flickers as the wires do.
  int16_t behind[4], steel[4], rim[4], mesh[4], core[4], about[4], white[4], shine[4];
  // How light each of the first four is, by the eye.
  int16_t light[4];
};

// A row of a tube: how far down it is, how much of the plate there is, of the
// line about it, and of the rods; how far past the end of the plate; how far
// from the middle of a cell of the net and of the one it lies between, and
// how much of that there is; how far from the tube's middle; how near the end
// of the glass, and how much is left of all of it; and the light at the foot
// and that of the streaks.
struct line {
  float y;
  int32_t plate, line, rods, beside, net[2], mesh, far, edge, keep;
  int16_t violet[4], streak[4];
  // The wires that are not lit, in the row of them above and the one below,
  // and how far on from the one to the other. (Nothing, where there are none.)
  const int16_t *dark; int32_t wide, part;
};

// A wire that is lit: its pieces, and how much of it, by 16384ths.
struct wire { const struct piece *pieces; int32_t many, much; };

// How much of so much light the bound leaves.
INLINE w8i kept(const struct looks *restrict looks, w8i light) { return w8_from(looks->held, w8_greatest(light, w8(0)) >> 4); }

// Add what is in the glass to a row's light: what stands still (`still`) and
// what flickers (`sways`), reds, greens, and blues one after another. (What
// burns is worked out by quarters: more of it comes together than there is
// room for.)
void sonora_nixie_tube(const struct scene *restrict t, const struct column *restrict c, const struct glass *restrict g, const struct line *restrict r, const struct wire *restrict wires, int lit, float x, float on, int eights, int16_t *restrict still, int16_t *restrict sways) {
  const int n = 8 * eights;
  float near[n];
  int16_t fire[3][n];
  memset(fire, 0, sizeof fire);
  for (; lit > 0; lit--, wires++) {
    reach(wires->pieces, wires->many, x, on, r->y, n, near);
    for (int i = 0; i < n; i += 8) {
      w4f a, b;
      memcpy(&a, near + i, 16), memcpy(&b, near + i + 4, 16);
      const w4f least = w4(0.015625f);
      const w8i at = w8_least(w8_sides((w8i)((w4i)w4_greatest(a, least) >> 17), (w8i)((w4i)w4_greatest(b, least) >> 17)).a - 7744, w8(1535));
      const struct fours v = w8_four_from(t->fire, at);
      const int16_t much = (int16_t)wires->much;
      w8_keep(fire[0] + i, w8_load(fire[0] + i) + w8_times_by(v.a, much)), w8_keep(fire[1] + i, w8_load(fire[1] + i) + w8_times_by(v.b, much)), w8_keep(fire[2] + i, w8_load(fire[2] + i) + w8_times_by(v.c, much));
    }
  }
  for (int i = 0; i < n; i += 8, c++, g++) {
    const w8i all = w8_times_by(w8_load(c->hush), (int16_t)r->keep), shines = w8_times(w8_load(g->lit), all), body = w8_times(w8_load(g->body), all);
    const w8i edge = w8_greatest(w8_load(g->edge), w8(r->edge));
    // The plate, the line about it, and the rods.
    const w8i plate = w8_least(w8_load(c->plate), w8(r->plate)), line = w8_pick(w8_load(c->beside) > w8(r->beside), w8_load(c->line), w8(r->line));
    w8i clear = w8(32767);
    if (r->dark) {
      const struct pairs above = w8_pairs_from(r->dark, w8_load(c->at)), below = w8_pairs_from(r->dark + r->wide, w8_load(c->at));
      const w8i part = w8_load(c->part);
      clear = w8_mix(w8_mix(above.a, above.b, part), w8_mix(below.a, below.b, part), w8(r->part));
    }
    const w8i steel = w8_times(w8_by(plate, 0.012f) + w8_by(line, 0.05f) + w8_by(w8_times(w8_least(w8_load(c->rods), w8(r->rods)), w8_load(c->shine)), 0.05f), clear) + w8_by(32767 - clear, 0.022f) + w8_by(edge, 0.02f);
    // The net: how far a point is from the middle of the nearest of its
    // cells, by the side that is nearest.
    w8i net = w8(0);
    if (r->mesh) {
      const w8i one = w8_load(c->net), other = 16384 - one;
      const w8i off = 16384 - w8_least(w8_greatest(one, w8_more(one >> 1, w8(r->net[0]))), w8_greatest(other, w8_more(other >> 1, w8(r->net[1]))));
      net = w8_times_by(w8_times(w8_ease(w8_part(4213 - off, 0, 3277)), plate), (int16_t)r->mesh);
    }
    const w8i shown = w8_times(net, w8_from(t->halo, w8_more(w8_load(c->far), w8(r->far)) >> 3)), through = 32767 - w8_by(net, 0.42f), streak = w8_load(c->streak), edges = w8_times(edge, edge);
    const w8i core = w8_times(w8_load(fire[0] + i), through), about = w8_times(w8_load(fire[1] + i), through), white = w8_times(w8_load(fire[2] + i), through);
    const w4h light = w4_halves(t->light);
    // How much of what is seen the bound leaves.
    const w8i seen = w8_times(w8_times_of(clear, light, 0) + w8_times_of(steel, light, 1) + w8_times_of(edge, light, 2) + w8_times_of(shown, light, 3) + r->violet[3], body);
    const w8i left = w8_some(seen > w8(t->looks.knee)) ? w8_times(body, kept(&t->looks, seen)) : body;
#define ADD(n_, of) { \
      const w8i stands = w8_times(w8_times_of(clear, w4_halves(t->behind), of) + w8_times_of(steel, w4_halves(t->steel), of) + w8_times_of(edge, w4_halves(t->rim), of), left) + w8_times(w8_times_of(streak, w4_halves(r->streak), of), shines); \
      const w8i flickers = w8_times(w8_times_of(shown, w4_halves(t->mesh), of) + r->violet[of], left); \
      const w8i burns = w8_times_of(core, w4_halves(t->core), of) + w8_times_of(about, w4_halves(t->about), of) + w8_times_of(white, w4_halves(t->white), of) + w8_times_of(edges, w4_halves(t->shine), of); \
      w8_keep(still + of * n_ + i, w8_load(still + of * n_ + i) + stands), w8_keep(sways + of * n_ + i, w8_more(flickers, w8_four(w8_times(burns, shines)))); \
    }
    ADD(n, 0) ADD(n, 1) ADD(n, 2)
#undef ADD
  }
}

// Add so much light all over, but for what is taken from it beside the words.
void sonora_nixie_bench(const struct column *restrict c, const int16_t *restrict color, int eights, int16_t *restrict still) {
  const int n = 8 * eights;
  for (int of = 0; of < 3; of++) for (int i = 0; i < eights; i++) w8_keep(still + of * n + 8 * i, w8_load(still + of * n + 8 * i) + w8_times_by(w8_load(c[i].hush), color[of]));
}

// Add the socket: its color where it is flat, how much more there is where
// it is round, and the light on that.
void sonora_nixie_socket(const struct looks *restrict looks, const struct column *restrict c, const struct glass *restrict g, const int16_t (*restrict colors)[4], int keep, int eights, int16_t *restrict still) {
  const int n = 8 * eights;
  const w4h flat = w4_halves(colors[0]), more = w4_halves(colors[1]), shine = w4_halves(colors[2]);
  for (int i = 0; i < n; i += 8, c++, g++) {
    const w8i all = w8_times_by(w8_load(c->hush), (int16_t)keep), round = w8_load(c->round), lit = w8_times(w8_times(w8_load(g->lit), all), round);
    w8i body = w8_times(w8_load(g->body), all);
    const w8i light = w8_times(w8_all(flat, 3) + w8_times_of(round, more, 3), body);
    if (w8_some(light > w8(looks->knee))) body = w8_times(body, kept(looks, light));
#define ADD(of) w8_keep(still + of * n + i, w8_load(still + of * n + i) + w8_times(w8_all(flat, of) + w8_times_of(round, more, of), body) + w8_times_of(lit, shine, of));
    ADD(0) ADD(1) ADD(2)
#undef ADD
  }
}

// A row's light as it is shown (by 128ths), and how far that goes to either
// side of it when what flickers goes as far as it does (by 16ths).
void sonora_nixie_shown(const struct looks *restrict looks, int sway, const int16_t *restrict still, const int16_t *restrict sways, int n, int16_t *restrict shown, int8_t *restrict far) {
  for (int i = 0; i < 3 * n; i += 8) {
    const w8i moves = w8_load(sways + i), v = w8_more(w8_greatest(w8_load(still + i), w8(0)), moves);
    const struct pairs two = w8_pairs_from(looks->shown, v >> 4);
    // (What is as light as can be stays so.)
    const w8i each = (two.b - two.a) & (v < 32767), goes = w8_times(each << 7, w8_times_by(moves, (int16_t)(2 * sway)));
    w8_keep(shown + i, two.a + w8_times(each, (v & 15) << 11));
#ifdef __ARM_NEON
    vst1_s8(far + i, vqmovn_s16((int16x8_t)goes));
#else
    for (int k = 0; k < 8; k++) far[i + k] = (int8_t)(goes[k] < -128 ? -128 : goes[k] > 127 ? 127 : goes[k]);
#endif
  }
}

// Lay such a row over pixels, `on` of 127 of the way that it goes to a side:
// from its `skip`th place on, as many as asked for.
void sonora_nixie_lay(const int16_t *restrict shown, const int8_t *restrict far, int n, int on, int skip, int pixels, uint8_t *restrict rgba) {
  for (int i = 0; i < n && i < skip + pixels; i += 8) {
    uint8_t eight[32], *const to = i < skip || i + 8 > skip + pixels ? eight : rgba + 4 * (i - skip);
    w8i c[3];
    for (int of = 0; of < 3; of++) {
#ifdef __ARM_NEON
      const w8i goes = (w8i)vmull_s8(vld1_s8(far + of * n + i), vdup_n_s8((int8_t)on));
#else
      w8i goes = w8(0);
      for (int k = 0; k < 8; k++) goes[k] = (int16_t)(far[of * n + i + k] * on);
#endif
      c[of] = w8_more(w8_load(shown + of * n + i), goes >> 4);
    }
    EIGHT_PIXELS(c[0], c[1], c[2], 7, to);
    if (to == eight) for (int k = 0; k < 8; k++) if (i + k >= skip && i + k < skip + pixels) memcpy(rgba + 4 * (i + k - skip), eight + 4 * k, 4);
  }
}

// The glow behind them at each place of a grid, as it is shown: reds, greens,
// and blues of each row, one after another. `parts` has for each row how much
// there is of the ground, of the bench, and of the light of each tube; `hums`
// is how bright each of them is, `bench` the same of what light the bench has
// of its own, and `colors` the ground's and the glow's.
void sonora_nixie_ground(const struct looks *restrict looks, const int16_t *restrict parts, const int16_t *restrict hums, int bench, const int16_t (*restrict colors)[4], int wide, int high, int16_t *restrict out) {
  const w4h ground = w4_halves(colors[0]), glow = w4_halves(colors[1]), hum = w4_halves(hums);
  for (; high > 0; high--, parts += 6 * wide, out += 3 * wide) for (int i = 0; i < wide; i += 8) {
    const w8i all = w8_load(parts + i), much = w8_times_by(w8_load(parts + wide + i), (int16_t)bench) + w8_times_of(w8_load(parts + 2 * wide + i), hum, 0) + w8_times_of(w8_load(parts + 3 * wide + i), hum, 1) + w8_times_of(w8_load(parts + 4 * wide + i), hum, 2) + w8_times_of(w8_load(parts + 5 * wide + i), hum, 3);
#define COLOR(of) w8_times_of(all, ground, of) + w8_times_of(much, glow, of)
    const w8v3 c = all_shown(looks, (w8v3){COLOR(0), COLOR(1), COLOR(2)});
#undef COLOR
    w8_keep(out + i, c.x), w8_keep(out + wide + i, c.y), w8_keep(out + 2 * wide + i, c.z);
  }
}
