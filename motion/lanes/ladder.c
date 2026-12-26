// SPDX-License-Identifier: AGPL-3.0-only

// What a row has of a ladder of two threads twisted round each other, of the
// loose letters about it, and of what is at work on it (../src/ladder.rs).

#include "whole.h"

#define ONE 32767
#define PART(a, b) ((int)(a) * (int)(b) >> 15)
INLINE int far_of(int v) { return v < 0 ? -v : v; }
INLINE int within(int v, int last) { return v < 0 ? 0 : v > last ? last : v; }

// --- a ladder ----------------------------------------------------------------------

// Half the thickness of a thread and of a rung, how far apart the rungs are,
// and how far from the middle one is still joined to its other half, all in
// 128ths.
#define WIDE 896
#define THICK 422
#define GAP 1971.2f
#define JOINED 179

// A rung: how far of the way to the threads' sides it reaches, how light it
// is, and the color of its half to the right and to the left.
struct rung { int16_t far, lit, side[2][4]; };
// `reach` is how far the threads are from the middle, at even places along
// it, `turned` where they have come to round it where that begins, of 65536,
// and `turns` how much further for each one along; `rung` which rung is
// nearest there, and how far past halfway to it from the one before. What is
// out of focus takes `twice` 128ths from nothing to all of it, which `up` and
// `more` make all of one of. The tables have what is seen across a thread or
// a rung, in its color and in white.
struct ladder {
  const float *reach;
  const struct rung *rungs;
  const int16_t (*tube)[2], (*across)[2];
  float turned, turns, rung;
  int32_t blur, twice, up;
  int16_t more, much, hue[2][4], white;
};

// At eight points, from one on in even steps.
INLINE w8i line(float from, float to) {
  static const int16_t counted[8] __attribute__((aligned(16))) = {0, 1, 2, 3, 4, 5, 6, 7};
  const float on = (to - from) * 0.125f;
  return w8((int)from) + w8((int)(on + (on < 0.0f ? -0.5f : 0.5f))) * w8_load(counted);
}
// How much of something there is that far past its side, of all there is
// within it.
INLINE w8i there(w8i past, const struct ladder *l) {
  const w8i in = w8_least(w8_greatest(w8((int16_t)l->blur) - past, w8(0)), w8((int16_t)l->twice)) * w8((int16_t)l->up);
  return w8_ease(in + w8_times_by(in, l->more));
}
// What is left of a glow so many eighths of the way to where nothing is: near
// enough exp(-8 x).
INLINE w8i fades(w8i x) {
  const w8i left = 32767 - w8_times(x, W8(P15(0.99305f))) + w8_times(w8_times(x, x), W8(P15(0.42181f))), left2 = w8_times(left, left), left4 = w8_times(left2, left2);
  return w8_times(left4, left4);
}
INLINE w8i glow(w8i past) { return fades(w8_least(w8_greatest(past, w8(0)), w8(8191)) * 4); }
INLINE w8i glow_rung(w8i past) { const w8i far = w8_least(w8_greatest(past, w8(0)), w8(7167)); return fades(4 * far + w8_times(far, W8(P15(0.5714f)))); }

// `ends` has where every eighth point is along the ladder and across it, and
// `under` the light that nothing here comes in front of.
void sonora_ladder(w4h *restrict light, const w4h *restrict under, const struct ladder *restrict ladder, const float (*restrict ends)[2], int eights) {
  const struct ladder l = *ladder;
  const w8i none = w8(0), blur = w8((int16_t)l.blur);
#define REACH(s) ({ const int i_ = (int)(s); l.reach[i_] + (l.reach[i_ + 1] - l.reach[i_]) * ((s) - i_); })
  float reach1 = REACH(ends[0][0]);
  for (; eights > 0; eights--, light += 8, under += 8, ends++) {
    const float s0 = ends[0][0], v0 = ends[0][1], s1 = ends[1][0], v1 = ends[1][1], reach0 = reach1;
    reach1 = REACH(s1);
    const float outer = (reach0 > reach1 ? reach0 : reach1) + (WIDE + 128 + l.blur) * (1.0f / 128.0f);
    if ((v0 > outer && v1 > outer) || (v0 < -outer && v1 < -outer)) continue;
    // The threads: which way round they are, how far that is across, and how
    // far each point is from them.
    const float t0 = s0 * l.turns + l.turned, t1 = s1 * l.turns + l.turned;
    const float whole = (float)((int)(t0 * (1.0f / 65536.0f)) * 65536);
    const w8i turn = line(t0 - whole, t1 - whole), z = w8_sine(turn), c = w8_sine(turn + 16384);
    const w8i reach = line(reach0 * 128.0f, reach1 * 128.0f), place = w8_times(reach, c), at = line(v0 * 128.0f, v1 * 128.0f), far = w8_far(at);
    const w8i lean = w8_over_length(w8_times(reach + w8_times(reach, W8(P15(0.056f))), z), none, 1 << 24);
    const w8i a = w8_times(w8_less(at, place), lean), b = w8_times(w8_more(at, place), lean), first = z > none;
    const w8i near = w8_pick(first, a, b), behind = w8_pick(first, b, a), deep = w8_far(z), thicker = w8_times(deep, w8(134));
    const w8i past_near = w8_far(near) - WIDE - thicker, past_far = w8_far(behind) - WIDE + thicker;
    // The rung that is nearest, and the next one, which the last of the points
    // may be nearer to.
    const float r0 = s0 * (128.0f / GAP) + l.rung, r1 = s1 * (128.0f / GAP) + l.rung;
    const int n = (int)r0;
    const w8i gone = line((r0 - n) * 65536.0f - 32768.0f, (r1 - n) * 65536.0f - 32768.0f), next = r1 >= r0 ? gone < w8((int)((r0 - n) * 65536.0f - 32768.0f)) : gone > w8((int)((r0 - n) * 65536.0f - 32768.0f));
    const struct rung *restrict rung = l.rungs + n, *restrict other = rung + (r1 >= r0 ? 1 : -1);
    const int two = (int)r1 != n;
    const w8i along = w8_times(gone, W8((int16_t)(GAP * 0.5f)));
    const w8i ends_at = w8_times(reach, two ? w8_pick(next, w8(other->far), w8(rung->far)) : w8(rung->far));
    const w8i over = w8_greatest(w8_far(along) - THICK, far - ends_at);
    const w8i any_near = past_near < blur, any_far = past_far < blur, any_rung = over < blur;
    if (!w8_some(any_near | any_far | any_rung)) continue;

    // How much of each there is, and of its glow, and how light the threads
    // are: in front, and more so between the rungs than at them.
    const w8i is_near = there(past_near, &l), is_far = there(past_far, &l), kept = 32767 - is_near;
    const w8i light_near = 9830 + w8_times(w8_ease(w8_more(w8_times(deep, W8(P15(0.90909f))), w8(17873))), W8(P15(0.7f)));
    const w8i light_far = 9830 + w8_times(w8_ease(w8_greatest(17873 - w8_times(deep, W8(P15(0.90909f))), none)), W8(P15(0.7f)));
    const w8i open = w8_least(w8_greatest(29490 - w8_far(gone), none), w8(22890)), bead = 23592 + w8_times(w8_ease(open + w8_times(open, W8(P15(0.4309f)))), W8(P15(0.28f)));
    w8i see_near = w8_times(glow(past_near), W8(P15(0.1f))), see_far = w8_times(glow(past_far), W8(P15(0.1f))), shine = none;
    w8i see_rung = w8_times(glow_rung(over), W8(P15(0.09f))), is_rung = there(over, &l);
    const float wide = (reach0 + reach1) * 0.5f, apart = (wide * (1.0f / 46.0f) - 1.0f) * (1.0f / 0.95f);
    if (apart > 0.02f) {
      // Whatever is at work has undone the middle of it.
      float cut = apart > 0.4f ? 1.0f : (apart - 0.02f) * (1.0f / 0.38f);
      cut = cut * cut * (3.0f - 2.0f * cut) * 0.86f - 0.06f;
      const float half = wide * rung->far * (1.0f / 32768.0f), half2 = wide * other->far * (1.0f / 32768.0f);
      const int soon = (int)(32767.0f / (3.84f * (half > 1.0f ? half : 1.0f))), soon2 = (int)(32767.0f / (3.84f * (half2 > 1.0f ? half2 : 1.0f)));
      const w8i from = w8_greatest(far - w8_times_by(ends_at, (int16_t)(cut * 32767.0f)), none);
      const w8i part = w8_least(from, w8(1023)) * 32;
      const w8i rest = w8_ease(w8_eight(w8_eight(w8_eight(w8_times(part, two ? w8_pick(next, w8((int16_t)soon2), w8((int16_t)soon)) : w8((int16_t)soon))))));
      is_rung = w8_times(is_rung, rest), see_rung = w8_times(see_rung, rest);
    }
    if (w8_some(any_rung)) {
      const struct pairs seen = w8_two_from(l.across[0], w8_least(w8_greatest(along + THICK, none), w8(2 * THICK - 1)) >> 1);
      w8i lit = is_rung;
      const w8i joined = far < w8(JOINED);
      if (w8_some(joined)) lit = w8_times(lit, 32767 - w8_times(w8_ease(w8_least(w8_greatest(w8(JOINED) - far, none), w8(102)) * 320), W8(P15(0.65f))));
      see_rung += w8_times(w8_times(lit, two ? w8_pick(next, w8(other->lit), w8(rung->lit)) : w8(rung->lit)), seen.a);
      shine = w8_times(w8_times(lit, seen.b), kept);
    }
    const w8i kept_far = w8_times(kept, 32767 - is_rung), white = 19660 + w8_times(bead, W8(P15(0.4f)));
    if (w8_some(any_near)) {
      const struct pairs seen = w8_two_from(l.tube[0], w8_least(w8_greatest(near + WIDE, none), w8(2 * WIDE - 1)) >> 1);
      see_near += w8_times(w8_times(seen.a, is_near), bead);
      shine += w8_times(w8_times(w8_times(seen.b, is_near), white), light_near);
    }
    if (w8_some(any_far)) {
      const struct pairs seen = w8_two_from(l.tube[0], w8_least(w8_greatest(behind + WIDE, none), w8(2 * WIDE - 1)) >> 1);
      see_far += w8_times(w8_times(seen.a, is_far), bead);
      shine += w8_times(w8_times(w8_times(w8_times(seen.b, is_far), white), light_far), kept_far);
    }
    see_near = w8_times(see_near, light_near), see_far = w8_times(w8_times(see_far, light_far), kept_far), see_rung = w8_times(see_rung, kept), shine = w8_times_by(shine, l.white);
    const w8i much = w8_times_by(32767 - w8_times(kept_far, 32767 - is_far), l.much), left = at < none;
    // Whose color is whose.
    const w8i one = w8_pick(first, see_near, see_far), second = w8_pick(first, see_far, see_near);
    w8f was = w8_fours_all(light), rest = w8_fours_all(under);
#define COLOR(c, x) { \
      w8i base = w8_pick(left, w8(rung->side[1][c]), w8(rung->side[0][c])); \
      if (two) base = w8_pick(next, w8_pick(left, w8(other->side[1][c]), w8(other->side[0][c])), base); \
      const w8i all = w8_times_by(one, l.hue[0][c]) + w8_times_by(second, l.hue[1][c]) + w8_times(see_rung, base) + shine + rest.x; \
      was.x = w8_mix(was.x, all, much); \
    }
    COLOR(0, x) COLOR(1, y) COLOR(2, z)
#undef COLOR
    w8_keep_fours(light, was);
  }
#undef REACH
}

// --- a letter ----------------------------------------------------------------------

// Where the first of some points is in a letter's own terms, and where the
// eighth after it is, in 128ths.
struct letter { float at[2], on[2]; };

// Add the light of a letter, which is a bar with a ball at its one end: `bar`
// and `ball` have how much of it there is by how far away a point is from
// each, times itself, of which there are 2 to the `up` and up again and three
// up, less `down`. Of its glow there is no more than there is room for in its
// cell: `room` by how far along that a point is, and `high` by how far down.
// (It reads and writes a whole number of eights.)
INLINE void letter(w4h *restrict light, const int16_t *restrict color, struct letter at, const int16_t *restrict bar, const int16_t *restrict ball, int up, int down, int last, const int16_t *restrict room, float room_at, float room_on, float room_end, int high, int n) {
  static const int16_t counted[8] __attribute__((aligned(16))) = {0, 1, 2, 3, 4, 5, 6, 7};
  const w8i most = w8((int16_t)last), none = w8(0);
  for (; n > 0; n -= 8, light += 8, room_at += room_on, at.at[0] += at.on[0], at.at[1] += at.on[1]) {
    const w8i x = line(at.at[0], at.at[0] + at.on[0]), y = line(at.at[1], at.at[1] + at.on[1]);
#define TIMES_ITSELF(v) ({ const w8i v_ = w8_up(w8_far(v), up); w8_times(v_, v_); })
    const w8i yy = TIMES_ITSELF(y), one = w8_more(TIMES_ITSELF(w8_greatest(w8_far(x) - 5 * 128, none)), yy) >> down, two = w8_more(TIMES_ITSELF(x - 9 * 128), yy) >> down;
#undef TIMES_ITSELF
    w8i much = w8_greatest(w8_from(bar, w8_least(one, most)), w8_from(ball, w8_least(two, most)));
    if (n < 8) much &= w8_load(counted) < w8((int16_t)n);
    if (room) {
      if (high < ONE || room_at < 0.2f * room_end || room_at + room_on > 0.8f * room_end) much = w8_times(much, w8_least(w8_from(room, line(room_at, room_at + room_on)), w8((int16_t)high)));
    }
    w8f was = w8_fours_all(light);
    was.x += w8_times_by(much, color[0]), was.y += w8_times_by(much, color[1]), was.z += w8_times_by(much, color[2]);
    w8_keep_fours(light, was);
  }
}
void sonora_letter_glow(w4h *restrict light, const int16_t *restrict color, const struct letter *restrict at, const int16_t *restrict bar, const int16_t *restrict ball, int last, const int16_t *restrict room, float room_at, float room_on, float room_end, int high, int n) {
  letter(light, color, *at, bar, ball, 2, 3, last, room, room_at, room_on, room_end, high, n);
}
void sonora_letter(w4h *restrict light, const int16_t *restrict color, const struct letter *restrict at, const int16_t *restrict bar, const int16_t *restrict ball, int last, int n) {
  letter(light, color, *at, bar, ball, 4, 2, last, 0, 0.0f, 0.0f, 0.0f, 0, n);
}

// --- what is at work -----------------------------------------------------------------

// Where it is along the ladder, how large, and how its outline wavers three
// times round and five times (the sine and the cosine of where that has come
// to); where its grain begins in noise, both of them, along and across; its
// color and that of its two sites; and by how far past its outline a point
// is, in 16ths from 32 within it: how light it is there, how much its grain
// adds, and how much of it there is; how light a site is by how far from its
// middle a point is, times itself, and how much lighter in its very middle.
struct work {
  const uint32_t *corners;
  const int16_t (*skin)[4], *site;
  float at, size, three[2], five[2], grain[2][2], middle;
  int16_t color[4], hot[4], white[4];
};
#define WITHIN 32
#define SITES 2304

// How far past its outline a place is.
INLINE float past_of(const struct work *w, float o, float v) {
  const float over = 1.0f / __builtin_sqrtf(o * o + v * v + 1e-6f), c = o * over, s = v * over;
  const float c2 = c * c - s * s, s2 = 2.0f * c * s, c3 = c2 * c - s2 * s, s3 = s2 * c + c2 * s, c5 = c3 * c2 - s3 * s2, s5 = s3 * c2 + c3 * s2;
  const float tall = v * (1.0f / 1.16f);
  return __builtin_sqrtf(o * o + tall * tall) - w->size - (s3 * w->three[1] + c3 * w->three[0]) - (s5 * w->five[1] + c5 * w->five[0]);
}

void sonora_ladder_work(w4h *restrict light, const struct work *restrict w, const float (*restrict ends)[2], int eights) {
  const w4h color = h4_load(w->color), hot = h4_load(w->hot), white = h4_load(w->white);
  const struct easing ease = w8_easing();
  float before = past_of(w, ends[0][0] - w->at, ends[0][1]);
  for (; eights > 0; eights--, light += 8, ends++) {
    const float o0 = ends[0][0] - w->at, v0 = ends[0][1], o1 = ends[1][0] - w->at, v1 = ends[1][1];
    const float first = before, last = past_of(w, o1, v1);
    before = last;
    if (first > 8.0f && last > 8.0f) continue;
    const float o_on = (o1 - o0) * 0.125f, v_on = (v1 - v0) * 0.125f, halfway = past_of(w, o0 + 4.0f * o_on, v0 + 4.0f * v_on);
    w8i grain[2];
    for (int k = 0; k < 2; k++) {
      const float by = k ? 0.05f : 0.13f;
#define PLACE(from, step) (struct even){(int32_t)(int64_t)((from) * 16777216.0f), (int32_t)((step) * 16777216.0f)}
      const struct even x = PLACE(o0 * by + w->grain[k][0], o_on * by), y = PLACE(v0 * by + w->grain[k][1], v_on * by);
#undef PLACE
      const w8i x_by = w8_even_by(x), y_by = w8_even_by(y);
      grain[k] = w8_noise(w->corners, ease, (w8u)w8_even(x, x_by, 0), (w8u)w8_even(y, y_by, 0));
    }
    int16_t both[8] __attribute__((aligned(16)));
    w8_keep(both, w8_times(grain[0], grain[1]));
    // How light the two sites are, at the same places its outline is known at.
    int near[3];
    for (int k = 0; k < 3; k++) {
      const float o = o0 + 4.0f * k * o_on + 13.0f, v = v0 + 4.0f * k * v_on;
      const int one = (int)(o * o + (v - 21.0f) * (v - 21.0f)), two = (int)(o * o + (v + 21.0f) * (v + 21.0f));
      near[k] = (one < SITES ? w->site[one] : 0) + (two < SITES ? w->site[two] : 0);
    }
    for (int half = 0; half < 2; half++) {
      const float from = half ? halfway : first, to = half ? last : halfway;
      int at = (int)((from + WITHIN) * 4096.0f), hotter = near[half] << 2;
      const int on = (int)((to - from) * 1024.0f), hotter_on = near[half + 1] - near[half];
      for (int i = 4 * half; i < 4 * half + 4; i++, at += on, hotter += hotter_on) {
        const int16_t *skin = w->skin[within(at >> 8, (WITHIN + 2) * 16 - 1)];
        if (!skin[2]) continue;
        w4h all = light[i] + h4_times_by(color, (int16_t)(skin[0] + PART(skin[1], both[i])));
        const float o = o0 + i * o_on, v = v0 + i * v_on;
        int sites = hotter >> 2;
        // (The middle of a site, and the light on its skin, are small.)
        if (o > -19.0f && o < -7.0f && ((v > 15.0f && v < 27.0f) || (v < -15.0f && v > -27.0f))) {
          const float aside = far_of((int)(v * 256.0f)) * (1.0f / 256.0f) - 21.0f, far = __builtin_sqrtf((o + 13.0f) * (o + 13.0f) + aside * aside), k = far < 3.6f ? 1.0f : far > 5.5f ? 0.0f : (5.5f - far) * (1.0f / 1.9f);
          sites += (int)(w->middle * k * k * (3.0f - 2.0f * k));
        }
        if (o > -45.0f && o < -15.0f && v > 20.7f && v < 39.3f) {
          const float across = (v - 30.0f) * (1.0f / 0.62f), far = __builtin_sqrtf((o + 30.0f) * (o + 30.0f) + across * across), k = far > 15.0f ? 0.0f : (15.0f - far) * (1.0f / 15.0f);
          all += h4_times_by(white, (int16_t)PART(skin[2], (int)(0.32f * 32767.0f * k * k * (3.0f - 2.0f * k))));
        }
        light[i] = all + h4_times_by(hot, (int16_t)PART(sites, skin[2]));
      }
    }
  }
}

// --- what is soft --------------------------------------------------------------------

// The light in the water that the bound is for and that it leaves alone, by
// how murky it is; the colors of the glow of the ladder, and where it has come
// to round it.
struct water { int16_t ground[4], glow[4], spark[4], hue[2][4], body[4]; float turned, turns; };

// A row of places so far apart that it goes evenly between them: the light
// the ladders further off come in front of, all other light, and what of that
// the near one does not come in front of. `ends` has where every eighth place
// is about the near ladder, and `less` how much more of the ground there is
// than all of it, since it does not make way for words as much as the rest.
void sonora_ladder_water(w4h *restrict water, w4h *restrict rest, w4h *restrict close, const struct water *restrict of, const struct work *restrict w, const int16_t *restrict murk, const int16_t *restrict less, const float (*restrict ends)[2], int eights) {
  const w8i none = w8(0);
  for (; eights > 0; eights--, water += 8, rest += 8, close += 8, murk += 8, less += 8, ends++) {
    const w8i much = w8_load(murk), more = w8_load(less);
    const w8i thick = w8_ease(w8_part(much, 0.3f * ALL_NOISE, 0.55f * ALL_NOISE)), bright = w8_ease(w8_part(much, 0.42f * ALL_NOISE, 0.48f * ALL_NOISE));
    w8f sparks = {w8_times_by(bright, of->spark[0]), w8_times_by(bright, of->spark[1]), w8_times_by(bright, of->spark[2]), none};
    w8_keep_fours(water, sparks);
    w8f col = {of->ground[0] + w8_times_by(thick, of->glow[0]), of->ground[1] + w8_times_by(thick, of->glow[1]), of->ground[2] + w8_times_by(thick, of->glow[2]), none};
    w8f near = {none, none, none, none}, about = near;
    const float s0 = ends[0][0], v0 = ends[0][1], s1 = ends[1][0], v1 = ends[1][1];
    // (Nothing of either goes further than this from the ladder.)
    if ((v0 < 190.0f || v1 < 190.0f) && (v0 > -190.0f || v1 > -190.0f)) {
      const w8i at = line(v0 * 128.0f, v1 * 128.0f), far = w8_far(at), past = w8_greatest(far - 46 * 128, none);
      const w8i glows = w8_times(fades(w8_times(past, W8(P15(0.8f)))), W8(P15(0.05f))) & (far < w8(190 * 128));
      const w8i left = w8_least(w8_greatest(86 * 128 - far, none), w8(5119)), dark = 32767 - (w8_ease(6 * left + w8_times(left, W8(P15(0.4f)))) >> 1);
      const float t0 = s0 * of->turns + of->turned, t1 = s1 * of->turns + of->turned, whole = (float)((int)(t0 * (1.0f / 65536.0f)) * 65536);
      const w8i hue = (w8_sine(line(t0 - whole, t1 - whole)) >> 1) + 16384;
#define COLOR(c, x) col.x = w8_times(col.x, dark), near.x = w8_times(of->hue[0][c] + w8_times_by(hue, (int16_t)(of->hue[1][c] - of->hue[0][c])), glows);
      COLOR(0, x) COLOR(1, y) COLOR(2, z)
#undef COLOR
      const float o0 = s0 - w->at, o1 = s1 - w->at;
      if ((v0 < 170.0f || v1 < 170.0f) && (v0 > -170.0f || v1 > -170.0f) && ((o0 > -180.0f && o0 < 180.0f) || (o1 > -180.0f && o1 < 180.0f))) {
        int16_t fades_at[8] __attribute__((aligned(16)));
        for (int i = 0; i < 8; i++) {
          const float far_out = past_of(w, o0 + i * 0.125f * (o1 - o0), v0 + i * 0.125f * (v1 - v0));
          fades_at[i] = (int16_t)(far_out < 0.0f ? 0.0f : far_out > 135.9f ? 17400.0f : far_out * 128.0f);
        }
        const w8i out = w8_load(fades_at), lit = w8_times(fades(out + w8_times(out, W8(P15(0.88235f)))), W8(P15(0.09f)));
        about.x = w8_times_by(lit, of->body[0]), about.y = w8_times_by(lit, of->body[1]), about.z = w8_times_by(lit, of->body[2]);
      }
    }
#define COLOR(x) col.x += w8_times(col.x, more) + about.x;
    COLOR(x) COLOR(y) COLOR(z)
#undef COLOR
    w8_keep_fours(close, col);
    col.x += near.x, col.y += near.y, col.z += near.z;
    w8_keep_fours(rest, col);
  }
}
