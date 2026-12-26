// SPDX-License-Identifier: AGPL-3.0-only

// The threads of Fiber Optic (../src/pictures/fiberoptic.rs says how they are
// laid out). A layer of threads has its own unit, from the foot out, and in
// it a thread let go at some angle is, so far along it (s), at s times the
// angle's cosine across, and less than s times its sine up by the square of s
// times how much it sags. The breath of the room then pushes all of a layer
// to the side, here a little more and there a little less. Places here are
// told in points of the screen, how far a point is off a thread in Sonora's
// units, and light in 16384ths.

#include "eights.h"

// How far off a thread's middle its light is seen; and in what parts of a
// unit that is told, so that its square is how often the light is halved
// there, in 2048ths.
#define SEEN 1.72f
#define OFF 13915.3f
// Threads turn off sharply where they come near the curve that none gets
// past: a point's way off one changes faster and faster. This is how near
// they are followed; the last of them is worked out point by point.
#define NARROW 0.08f

struct layer {
  float across, down;      // the foot, in points of the screen
  float size;              // the layer's own unit in points
  float sag, breath, sway;
  int32_t first, many;     // which of the threads are its own
};
struct threads { const float *sine, *cosine, *longs, *low, *high; };
struct frame {
  const struct layer *layers;
  struct threads of;
  int32_t wide, high;      // the screen
  float step;              // a point of it in Sonora's units
  float clear;             // how near the foot threads needn't be followed
  float steep;             // how far across they may go for each point down, to be painted by rows
  int32_t lift;            // how many bits are left out of how far off a point is for each on
  int32_t before, nodes;   // from how far before the foot on the sway is known, and at how many places
};

// The breath undone: where on the screen something is that belongs at x, y
// units from the foot.
INLINE float unpushed_one(const struct layer *l, float x, float y) {
  const float to = x - l->breath * y * y;
  const float first = to - l->breath * to * to - 0.012f * s_sin(l->sway + 6.0f * to), turn = l->sway + 6.0f * first;
  return first - (first + l->breath * first * first + 0.012f * s_sin(turn) - to) / (1.0f + 2.0f * l->breath * first + 0.072f * s_cos(turn));
}

// --- what there is to paint -------------------------------------------------------

// The threads as they would hang without any breath are cut into pieces: ones
// eight rows high where they go down more than across, and ones as wide as a
// cell where they go across. Nothing in these changes while the foot stays
// where it is. For every eight rows and each layer there are lists of six
// kinds: threads that go down, painted on four points of a row or on eight;
// and those that go across; and each of these once more for those that end
// there, or keep to less room than their light takes. Eight pieces lie
// together, number by number.
enum { NARROWER, WIDER, NARROWER_KEPT, WIDER_KEPT, ACROSS, ACROSS_KEPT, KINDS };
#define ALL_LAYERS 6
// A cell is six points and three quarters wide: the breath makes no more than
// eight of that.
#define CELL 6.75f
static const uint8_t numbers[KINDS] = {9, 9, 18, 18, 10, 18}, swayed_numbers[KINDS] = {12, 12, 21, 21, 24, 32};
struct pieces { int32_t next, many, none[2]; int16_t of[][8]; };
// The last of a thread by the curve: from how far along it, in which rows, and
// between what places across, as it hangs without breath.
struct last { int32_t which, layer; float from; int32_t top, bottom; float left, right; };
struct lists { int32_t *ends, *rooms; int16_t *room; int32_t all, used; struct last *lasts; int32_t many; };

INLINE struct pieces *pieces_at(const struct lists *l, int32_t at) { return (struct pieces *)(void *)(l->room + 8 * at); }

// Adds a piece to a list, and says where its numbers go, eight apart. Without
// room it only counts.
static int16_t *put(struct lists *l, int band, int kind, int layer) {
  static __thread int16_t nowhere[8 * 24];
  int32_t *ends = l->ends + 2 * (ALL_LAYERS * (KINDS * band + kind) + layer);
  struct pieces *last = ends[1] < 0 ? 0 : pieces_at(l, ends[1]);
  if (!last || last->many == 8) {
    const int32_t at = l->used;
    l->used += numbers[kind] + 1, l->rooms[band] += swayed_numbers[kind];
    if (l->used > l->all) return nowhere;
    if (last) last->next = at; else ends[0] = at;
    ends[1] = at, last = pieces_at(l, at), last->next = -1, last->many = 0;
    memset(last->of, 0, 16 * numbers[kind]);
  }
  return l->used > l->all ? nowhere : &last->of[0][last->many++];
}

// What is the same for all pieces of a thread.
struct thread { int which, layer; float low, high, over_long, fades, units, wanted; };
// A place on one: which column (or row) it is in, how much that changes over a
// row (or a point), how much further off a point one on is, and how far along
// the thread it is.
struct place { float at, lean, off, along; };

INLINE int16_t sixteen(int x) { return (int16_t)(x < -32768 ? -32768 : x > 32767 ? 32767 : x); }
INLINE int16_t whole_of(float x) { return sixteen((int)s_floor(s_least(s_greatest(x, -4e4f), 4e4f) + 0.5f)); }
INLINE float thin_at(float sag, float sine, float s) { return s_greatest(1.0f - 2.0f * sag * sine * s, 0.25f * NARROW); }

static struct place at_row(const struct frame *f, const struct layer *l, int n, int down, int row) {
  const float sine = f->of.sine[n], cosine = f->of.cosine[n], sag = l->sag, y = ((float)row - l->down) / l->size;
  const float bent = (down ? 1.0f : -1.0f) * s_sqrt(s_greatest(sine * sine + 4.0f * sag * y, 1e-12f)), s = (sine + bent) / (2.0f * sag);
  return (struct place){l->size * s * cosine, cosine / bent, f->step * bent / thin_at(sag, sine, s), s};
}
static struct place at_cell(const struct frame *f, const struct layer *l, int n, int cell) {
  const float sine = f->of.sine[n], cosine = f->of.cosine[n], sag = l->sag, s = CELL * (float)cell / (l->size * cosine);
  return (struct place){l->down + l->size * s * (sag * s - sine), (2.0f * sag * s - sine) / cosine, -f->step * cosine / thin_at(sag, sine, s), s};
}

// What a thread keeps to on either side here, how much light there is, and
// how far it is from its end, in 128ths of a unit: and how much more at the
// next place.
static void put_kept(const struct thread *t, const struct place *a, const struct place *b, int16_t *to) {
  const int16_t low = whole_of(t->low * a->along), high = whole_of(t->high * a->along), much = whole_of((0.35f + 0.65f * t->over_long * a->along) * 32767.0f);
  to[0] = low, to[8] = sixteen(whole_of(t->low * b->along) - low), to[16] = high, to[24] = sixteen(whole_of(t->high * b->along) - high);
  to[32] = whole_of((1.0f - t->over_long * a->along) * t->units * 128.0f), to[40] = whole_of((a->along - b->along) * (t->over_long * t->units * 128.0f));
  to[48] = much, to[56] = (int16_t)(whole_of((0.35f + 0.65f * t->over_long * b->along) * 32767.0f) - much);
}

// The piece of a thread between two rows: which column it begins in, how far
// past that and how much further the next is, in 256ths; how much that
// changes in eight rows at either end; how much further off a point one on
// is, and how much more that is at the next row; how much light there is; and
// whose piece it is.
static void put_down(const struct frame *f, const struct layer *l, const struct thread *t, const struct place *a, const struct place *b, int band, int rows, float y, struct lists *to) {
  const float far = s_greatest(a->along, b->along), near = s_least(a->along, b->along), low = s_least(a->at, b->at), high = s_greatest(a->at, b->at);
  // (The breath takes it so far to either side at most.)
  const float x = s_greatest(-low, high) / l->size, breath = 0.03f * (x * x + y * y) * l->size + 0.013f * l->size + 6.0f;
  if (l->across + high + breath < 0.0f || l->across + low - breath > (float)f->wide) return;
  const int kept = far > t->fades || near < t->wanted || rows != 255, wide = s_least(__builtin_fabsf(a->off), __builtin_fabsf(b->off)) < 0.5f * 1.12f * SEEN;
  int16_t *of = put(to, band, (kept ? NARROWER_KEPT : NARROWER) + wide, t->layer);
  const int begins = (int)s_floor(a->at * 256.0f + 0.5f), ends = (int)s_floor(b->at * 256.0f + 0.5f), once = begins != ends || rows == 255;
  const float scale = OFF / (float)(4 << f->lift);
  of[0] = (int16_t)(begins >> 8), of[8] = (int16_t)(begins & 255), of[16] = (int16_t)(ends - begins);
  of[24] = once ? whole_of(a->lean * 2048.0f) : 0, of[32] = once ? whole_of(b->lean * 2048.0f) : 0;
  of[40] = whole_of(a->off * scale), of[48] = sixteen(whole_of(b->off * scale) - of[40]);
  of[56] = whole_of((0.35f + 0.325f * t->over_long * (a->along + b->along)) * 32767.0f), of[64] = (int16_t)t->which;
  if (kept) of[72] = (int16_t)rows, put_kept(t, a, b, of + 80);
}

static void lay_rows(const struct frame *f, const struct layer *l, const struct thread *t, int down, int band, int last, struct lists *to) {
  if (band < 0) band = 0;
  if (band > last) return;
  struct place a = at_row(f, l, t->which, down, 8 * band);
  for (; band <= last; band++) {
    const struct place b = at_row(f, l, t->which, down, 8 * band + 8);
    put_down(f, l, t, &a, &b, band, 255, (8.0f * (float)band + 4.0f - l->down) / l->size, to);
    a = b;
  }
}
// The same for single rows, where a thread turns too soon for eight, or ends.
static void lay_single(const struct frame *f, const struct layer *l, const struct thread *t, int down, int row, int last, struct lists *to) {
  if (row < 0) row = 0;
  if (last > f->high - 1) last = f->high - 1;
  for (; row <= last; row++) {
    const struct place a = at_row(f, l, t->which, down, row);
    put_down(f, l, t, &a, &a, row >> 3, 1 << (row & 7), ((float)row - l->down) / l->size, to);
  }
}
// And from cell to cell: which cell it is; which row the thread is in where it
// begins, how far past that in 256ths, how much that changes from one point to
// the next in 2048ths, and how much more each time in 16384ths; how much
// further the breath will push it there and at the next, in 32nds of a point
// for all of a breath; how much further off a point one down is; how much
// light there is; whose piece it is; and which rows it is seen in, of which
// only those above `up` and `down` are wanted before its top and after it.
static void lay_cells(const struct frame *f, const struct layer *l, const struct thread *t, float turn, int cell, int last, int up, int down, struct lists *to) {
  const float cosine = f->of.cosine[t->which], least = -(l->across + 64.0f + 0.05f * l->size) / CELL, most = ((float)f->wide - l->across + 64.0f + 0.05f * l->size) / CELL;
  if ((float)cell < least) cell = (int)least;
  if ((float)last > most) last = (int)most;
  if (cell > last) return;
  struct place a = at_cell(f, l, t->which, cell);
  for (; cell <= last; cell++) {
    const struct place b = at_cell(f, l, t->which, cell + 1);
    const float far = s_greatest(a.along, b.along), near = s_least(a.along, b.along), thick = s_least(__builtin_fabsf(a.off), __builtin_fabsf(b.off));
    // (Where it turns within the cell it goes past both ends.)
    const float bent = l->sag / (l->size * cosine * cosine), past = a.lean * b.lean < 0.0f ? a.lean * a.lean / (4.0f * bent) : 0.0f, reach = SEEN / s_greatest(thick, 0.2f);
    int upper = (int)s_ceil(s_greatest(s_least(a.at - past, b.at) - reach, 0.0f)), lower = (int)s_floor(s_least(s_greatest(a.at, b.at) + reach, (float)(f->high - 1)));
    if (near < turn && lower >= up) lower = up - 1;
    if (far > turn && lower >= down) lower = down - 1;
    const int kept = far > t->fades || near < t->wanted, begins = (int)s_floor(a.at * 256.0f + 0.5f);
    const float over = 32.0f / l->size, y = a.at - l->down, z = b.at - l->down;
    for (int band = upper >> 3; upper <= lower; band++, upper = 8 * band) {
      int16_t *of = put(to, band, kept ? ACROSS_KEPT : ACROSS, t->layer);
      const int past_it = lower - 8 * band;
      of[0] = (int16_t)cell, of[8] = (int16_t)(begins - 2048 * band), of[16] = whole_of(a.lean * 2048.0f), of[24] = whole_of(bent * 16384.0f);
      of[32] = whole_of(y * y * over), of[40] = whole_of(z * z * over), of[48] = whole_of(0.5f * (a.off + b.off) * (OFF / (float)(4 << f->lift)));
      of[56] = whole_of((0.35f + 0.325f * t->over_long * (a.along + b.along)) * 32767.0f), of[64] = (int16_t)t->which;
      of[72] = (int16_t)((255 << (upper - 8 * band)) & (past_it >= 7 ? 255 : (2 << past_it) - 1));
      if (kept) put_kept(t, &a, &b, of + 80);
    }
    a = b;
  }
}

// --- one thread after another -----------------------------------------------------------

static void follow(const struct frame *f, const struct layer *l, int layer, int n, struct lists *to) {
  const float sine = f->of.sine[n], cosine = f->of.cosine[n], longs = f->of.longs[n], sag = l->sag, units = l->size * f->step;
  const int bands = (f->high + 7) >> 3;
#define ROW_AT(s) (l->down + (sag * (s) - sine) * (s) * l->size)
#define CELL_AT(s) ((s) * cosine * l->size / CELL)
  // It comes out of what is worked out point by point about the foot, and
  // ends where it ends, or comes to the curve that none gets past.
  const float near = 0.9f * f->clear / l->size, begin = near / (1.0f + sag * near);
  const float curve = sine > 0.0f ? (1.0f - NARROW) / (2.0f * sag * sine) : 1e9f, end = s_least(longs + 0.5f / units, curve);
  if (end <= begin) return;
  const int cut = end == curve;
  const float room = s_least(-f->of.low[n], f->of.high[n]);
  const struct thread t = {n, layer, f->of.low[n] * units * OFF, f->of.high[n] * units * OFF, 1.0f / longs, longs - 0.6f / units, longs * units, room > 0.0f ? SEEN / (room * units) : 9.0f};
  struct last last = {n, layer, end, 0, f->high - 1, -1e9f, 1e9f};
  // About its top it goes across more than down. (That is as far before the
  // top as after it, and so in the same row.)
  const float turn = sine / (2.0f * sag), aside = __builtin_fabsf(cosine) / (2.0f * sag * f->steep), limit = ROW_AT(turn - aside);
  const int edge = (int)s_ceil(limit * 0.125f), all = 1 << 20;
  const float bent = s_sqrt(sine * sine + 4.0f * sag * (8.0f * (float)edge - l->down) / l->size);
  const int sudden = __builtin_fabsf(cosine) < 0.8f * bent, cap = sudden ? (int)s_ceil(limit) : 8 * edge;
  float from = begin, until = end;
  int up = all, down = all;
  if (turn - aside > begin) {
    const int lowest = (int)s_least(s_floor(ROW_AT(begin) * 0.125f), (float)(bands - 1));
    if (end < turn - aside) {
      // (It ends on its way up: in that row, if it is cut there, and else in
      // that piece.)
      const float y = ROW_AT(end);
      const int row = (int)s_ceil(y), band = (int)s_floor(y * 0.125f), whole = cut ? (row + 7) >> 3 : band;
      lay_rows(f, l, &t, 0, whole > edge ? whole : edge, lowest, to);
      lay_single(f, l, &t, 0, row, 8 * (whole > edge ? whole : edge) - 1, to);
      if (cut) last.bottom = row - 1, to->lasts[to->many++] = last;
      return;
    }
    lay_rows(f, l, &t, 0, edge, lowest, to);
    if (sudden) lay_single(f, l, &t, 0, cap, 8 * edge - 1, to);
    up = cap, from = (sine - s_sqrt(sine * sine + 4.0f * sag * ((float)cap - l->down) / l->size)) / (2.0f * sag);
  }
  if (end > turn + aside) {
    const float y = ROW_AT(end);
    const int row = (int)s_floor(y), ends = row >> 3;
    int first = edge, single = sudden;
    if (begin > turn + aside) {
      // It goes down from the first, though maybe not steeply enough yet at
      // the row where its piece would begin.
      const int begins = (int)s_floor(ROW_AT(begin) * 0.125f);
      single = 0;
      if (begins >= edge) first = begins, from = until = 0.0f;
    }
    if (ends >= first) {
      const int whole = cut && row < 8 * ends + 7 ? ends - 1 : ends;
      lay_rows(f, l, &t, 1, first, whole < bands - 1 ? whole : bands - 1, to);
      if (whole < ends) lay_single(f, l, &t, 1, 8 * ends, row, to);
      if (single) lay_single(f, l, &t, 1, cap, 8 * edge - 1, to);
      if (until > 0.0f) {
        down = single ? cap : 8 * edge;
        until = (sine + s_sqrt(sine * sine + 4.0f * sag * ((float)down - l->down) / l->size)) / (2.0f * sag);
      }
      if (cut) last.top = row + 1, to->lasts[to->many++] = last;
    } else if (single) {
      lay_single(f, l, &t, 1, cap, row, to);
      down = cap, until = turn + aside;
      if (cut) last.top = row + 1, to->lasts[to->many++] = last;
    }
  }
  // Across: as far as it goes there, and as far more as its light is seen; but
  // where it is cut, no further than the last cell that is whole.
  if (until <= from || (up <= 0 && down <= 0)) return;
  const int stops = cut && until == end;
  // (Straight up and down again there is no top to speak of.)
  if (__builtin_fabsf(cosine) * (until - from) * l->size < 0.25f && !stops) return;
  const float a = CELL_AT(from), b = CELL_AT(until), more = 4.0f / CELL;
  int first = (int)s_floor(s_least(a, b) - more), final = (int)s_floor(s_greatest(a, b) + more);
  if (stops && b > a) {
    final = (int)s_floor(b) - 1;
    if (final < first) final = first - 1;
    last.left = CELL * (float)(final + 1);
  } else if (stops) {
    first = (int)s_ceil(b);
    if (first > final) first = final + 1;
    last.right = CELL * (float)first;
  }
  lay_cells(f, l, &t, turn, first, final, up, down, to);
  if (stops) last.from = s_greatest(end - (CELL + 2.0f) / (l->size * s_greatest(__builtin_fabsf(cosine), 0.05f)), begin), last.bottom = (up < down ? up : down) < f->high ? (up < down ? up : down) - 1 : f->high - 1, to->lasts[to->many++] = last;
#undef ROW_AT
#undef CELL_AT
}

// Follows all threads, and says how much room their pieces take: if that is
// more than there is, they have to be followed again.
int32_t sonora_fiberoptic_follow(const struct frame *f, struct lists *to) {
  const int bands = (f->high + 7) >> 3;
  for (int i = 0; i < 2 * ALL_LAYERS * KINDS * bands; i++) to->ends[i] = -1;
  for (int i = 0; i < bands; i++) to->rooms[i] = 0;
  to->used = to->many = 0;
  for (int i = 0; i < ALL_LAYERS; i++) {
    const struct layer *l = f->layers + i;
    for (int n = l->first; n < l->first + l->many; n++) if (f->of.high[n] > f->of.low[n]) follow(f, l, i, n, to);
  }
  return to->used;
}

// Puts all pieces in `out`, one after another in the order they are read in for
// every frame, which is much sooner done than going to and fro for them.
void sonora_fiberoptic_in_order(const struct frame *f, struct lists *l, int16_t *out) {
  const int many = ALL_LAYERS * KINDS * ((f->high + 7) >> 3);
  int32_t to = 0;
  for (int i = 0; i < many; i++) {
    const int size = numbers[i / ALL_LAYERS % KINDS] + 1;
    int32_t at = l->ends[2 * i];
    if (at >= 0) l->ends[2 * i] = to;
    while (at >= 0) {
      struct pieces *p = (struct pieces *)(void *)(out + 8 * to);
      memcpy(p, pieces_at(l, at), 16 * (size_t)size);
      at = p->next, to += size;
      if (at >= 0) p->next = to;
    }
  }
}

// --- the breath ---------------------------------------------------------------------

// How far to the side the breath takes what hangs so far across, for every
// eighth point from some way before the foot on, and how much further at the
// next, in 256ths of a point, for each layer. (Before that the whole row goes
// aside by the square of how far down it is.)
void sonora_fiberoptic_sway(const struct frame *f, int16_t *out) {
  for (int i = 0; i < ALL_LAYERS; i++) {
    const struct layer *l = f->layers + i;
    int was = 0;
    for (int k = 0; k <= f->nodes; k++, out += 2) {
      const float x = (8.0f * (float)k - (float)f->before) / l->size;
      const int now = whole_of((unpushed_one(l, x, 0.0f) - x) * l->size * 256.0f);
      if (k > 0) out[-1] = (int16_t)(now - was);
      if (k == f->nodes) break;
      out[0] = (int16_t)now, was = now;
    }
  }
}
// Of eight places, in 16ths of a point: how far they are taken, and how much
// wider that makes things there, as a part of one.
struct swayed { w8i by, wider; };
INLINE struct swayed swayed(const int16_t *sway, int last, w8i at) {
  const w8i u = w8_least(w8_greatest(at, w8(0)), w8(last));
  const struct pairs two = w8_two_from(sway, u >> 7);
  return (struct swayed){two.a + w8_times(two.b, (u & 127) << 8), two.b << 4};
}

struct swaying { const int16_t *of; int last, across, along, across_next, along_next, lean, lean_next, breath, from; };

// The colors of eight threads, less by how much light there is of each, so
// many numbers from one to the next.
INLINE void colors_of(const int16_t *colors, w8i which, w8i much, int many, int apart, int16_t *to) {
  int16_t whose[8], part[8];
  w8_keep(whose, which), w8_keep(part, much);
  for (int i = 0; i < many; i++, to += apart) {
#ifdef __ARM_NEON
    vst1_s16(to, vqrdmulh_s16(vld1_s16(colors + 4 * whose[i]), vld1_dup_s16(part + i)));
#else
    for (int c = 0; c < 4; c++) to[c] = (int16_t)s_bounded((colors[4 * whose[i] + c] * part[i] + 16384) >> 15);
#endif
  }
}

// Eight pieces that go down, as they are now: how many; the column each begins
// in, how far past it and how much further the next is; how much that changes
// at either end; how much further off a point one on is, and how much more
// that is; and the colors.
static int16_t *sway_down(const struct pieces *p, int kept, const struct swaying *w, const int16_t *colors, int16_t *out) {
  const w8i *of = (const w8i *)(const void *)p->of;
  w8i *to = (w8i *)(void *)out;
  const w8i at = of[0] << 4;
  const struct swayed a = swayed(w->of, w->last, at + (of[1] >> 4) + w8(w->along)), b = swayed(w->of, w->last, at + ((of[1] + of[2]) >> 4) + w8(w->along_next));
  const w8i part = of[1] + w8(w->across & 255) + a.by;
  to[0] = w8(p->many), to[1] = of[0] + w8(w->across >> 8) + (part >> 8), to[2] = part & 255, to[3] = of[2] + (b.by - a.by) + w8(w->across_next - w->across);
  const w8i first = of[3] - w8(w->lean), last = of[4] - w8(w->lean_next), off = of[5], next = w8_more(of[5], of[6]);
  to[4] = first + w8_times(first, a.wider), to[5] = last + w8_times(last, b.wider);
  to[6] = w8_less(off, w8_times(off, a.wider - w8_times(a.wider, a.wider))), to[7] = w8_less(w8_less(next, w8_times(next, b.wider - w8_times(b.wider, b.wider))), to[6]);
  if (!kept) {
    colors_of(colors, of[8], of[7], p->many, 4, out + 64);
    return out + 96;
  }
  for (int i = 0; i < 9; i++) to[8 + i] = of[9 + i];
  colors_of(colors, of[8], W8(32767), p->many, 4, out + 136);
  return out + 168;
}

// Turns eight rows of eight numbers over.
INLINE void turned(w8i v[8]) {
#ifdef __ARM_NEON
  int16x8x2_t a = vtrnq_s16(Q16(v[0]), Q16(v[1])), b = vtrnq_s16(Q16(v[2]), Q16(v[3])), c = vtrnq_s16(Q16(v[4]), Q16(v[5])), d = vtrnq_s16(Q16(v[6]), Q16(v[7]));
#define FOUR(i, x, y, z, w) do { \
    const int32x4x2_t e = vtrnq_s32(vreinterpretq_s32_s16(x), vreinterpretq_s32_s16(y)), g = vtrnq_s32(vreinterpretq_s32_s16(z), vreinterpretq_s32_s16(w)); \
    v[i] = (w8i)vcombine_s32(vget_low_s32(e.val[0]), vget_low_s32(g.val[0])), v[i + 4] = (w8i)vcombine_s32(vget_high_s32(e.val[0]), vget_high_s32(g.val[0])); \
    v[i + 2] = (w8i)vcombine_s32(vget_low_s32(e.val[1]), vget_low_s32(g.val[1])), v[i + 6] = (w8i)vcombine_s32(vget_high_s32(e.val[1]), vget_high_s32(g.val[1])); \
  } while (0)
  FOUR(0, a.val[0], b.val[0], c.val[0], d.val[0]);
  FOUR(1, a.val[1], b.val[1], c.val[1], d.val[1]);
#undef FOUR
#else
  int16_t was[8][8];
  memcpy(was, v, sizeof was);
  for (int k = 0; k < 8; k++) v[k] = EIGHT(was[i][k]);
#endif
}

// Eight pieces that go across, each on its own: the column it begins in, how
// many it takes, and the rows it is in (which go to `rows` as well); how far
// above the first of the eight rows it is there, how much that changes for
// each point, and how much more each time; how much further off a point one
// down is; and the color.
static int16_t *sway_across(const struct pieces *p, int kept, const struct swaying *w, const int16_t *colors, int wide, int16_t *rows, int16_t *out) {
  const w8i *of = (const w8i *)(const void *)p->of;
  // (108 and 27 are a cell, in 16ths of a point and in quarters.)
  const w8i cell = of[0], next = cell + W8(1), at = cell * 27, then = next * 27, pushed = w8_times_by(of[4], (int16_t)w->breath), pushed_next = w8_times_by(of[5], (int16_t)w->breath);
  const struct swayed a = swayed(w->of, w->last, (at << 2) - (pushed >> 4) + w8(w->from)), b = swayed(w->of, w->last, (then << 2) - (pushed_next >> 4) + w8(w->from));
  const w8i begins = ((at & 3) << 6) + w8(w->across & 255) - pushed + a.by, ends = ((then & 3) << 6) + w8(w->across & 255) - pushed_next + b.by;
  const w8i x = (at >> 2) + (begins >> 8), y = (then >> 2) + (ends >> 8), part = begins & 255, part_next = ends & 255;
  // From the first column that is in it: how far that is past where it begins,
  // and how much less than on the screen everything is without the breath.
  const w8i first = x - (part > 0), past = (W8(256) - part) & 255, wider = (((y - x) << 8) + part_next - part - W8(1728)) * 19, less = wider - w8_times(wider, wider);
  const w8i on = past - w8_times(past, less), lean = of[2], bent = of[3], leans = lean + w8_times(bent, on << 5);
  const w8i left = first + w8(w->across >> 8), takes = y - (part_next > 0) - first;
  const w8i seen = (left > W8(-8)) & (left < w8(wide));
  w8i v[8] = {w8_least(w8_greatest(left, W8(-8)), w8(wide)), takes, of[9] & seen, w8(0), of[1] + w8_times(lean, on << 4), leans - w8_times(leans, less), bent - 2 * w8_times(bent, less), of[6]};
  w8_keep(rows, v[2]);
  turned(v);
  colors_of(colors, of[8], kept ? W8(32767) : of[7], p->many, kept ? 24 : 16, out + 8);
  if (!kept) {
    for (int i = 0; i < p->many; i++, out += 16) w8_keep(out, v[i]);
    return out;
  }
  // What it keeps to, how far from its end it is, and how much light there is:
  // there, and how much more eight points on.
  const w8i share = w8_times(on << 5, W8(19418)), eight = W8(19418) - w8_times(W8(19418), less);
  w8i u[8];
  for (int i = 0; i < 4; i++) {
    const w8i more = of[11 + 2 * i];
    u[2 * i] = w8_more(of[10 + 2 * i], w8_times(more, share)), u[2 * i + 1] = w8_more(w8_times(more, eight), w8_times(more, eight));
  }
  turned(u);
  for (int i = 0; i < p->many; i++, out += 24) w8_keep(out, v[i]), w8_keep(out + 16, u[i]);
  return out;
}

// The pieces of eight rows as they are now, kind after kind; `many` says how
// many eights of the ones that go down, and how many of the ones that go
// across, one by one. Each row has a list of the ones of these that are in it,
// with room for all of them.
struct swept { int32_t many[KINDS], at[KINDS], lists[2], found[2][8], none[2]; int16_t of[]; };
_Static_assert(sizeof(struct swept) == 128, "eight eights");
void sonora_fiberoptic_swept(const struct frame *f, const struct lists *l, const int16_t *sways, const int16_t *colors, int32_t band, struct swept *out) {
  struct swaying w[ALL_LAYERS];
  for (int i = 0; i < ALL_LAYERS; i++) {
    const struct layer *a = f->layers + i;
    const float y = 8.0f * (float)band - a->down, over = a->breath / a->size, push = y * y * over, push_next = (y + 8.0f) * (y + 8.0f) * over;
#define NEAREST(x) (int)s_floor((x) + 0.5f)
    w[i] = (struct swaying){sways + 2 * f->nodes * i, 128 * (f->nodes - 1) - 1, NEAREST((a->across - push) * 256.0f), NEAREST(((float)f->before - push) * 16.0f), NEAREST((a->across - push_next) * 256.0f), NEAREST(((float)f->before - push_next) * 16.0f),
      NEAREST(4096.0f * y * over), NEAREST(4096.0f * (y + 8.0f) * over), NEAREST(8.0f * 32768.0f * a->breath), 16 * f->before};
  }
  int16_t *to = out->of, rows[l->rooms[band] / 2 + 8];
  for (int kind = 0; kind < KINDS; kind++) {
    out->many[kind] = 0, out->at[kind] = (int32_t)(to - out->of);
    for (int i = 0; i < ALL_LAYERS; i++) {
      struct swaying flat = w[i];
      flat.across = NEAREST(f->layers[i].across * 256.0f);
#undef NEAREST
      for (int32_t at = l->ends[2 * (ALL_LAYERS * (KINDS * band + kind) + i)]; at >= 0;) {
        const struct pieces *p = pieces_at(l, at);
        // (The next ones are asked for while these are worked on.)
        for (int k = 0; k <= numbers[kind]; k += 4) __builtin_prefetch(p->of[numbers[kind] + k]);
        if (kind < ACROSS) to = sway_down(p, kind >= NARROWER_KEPT, w + i, colors, to), out->many[kind]++;
        else to = sway_across(p, kind == ACROSS_KEPT, &flat, colors, f->wide, rows + out->many[kind], to), out->many[kind] += p->many;
        at = p->next;
      }
    }
    if (kind < ACROSS) continue;
    const int many = out->many[kind];
    int32_t *found = out->found[kind - ACROSS];
    memset(found, 0, 32), out->lists[kind - ACROSS] = (int32_t)(to - out->of);
    for (int i = 0; i < many; i++) for (unsigned in = (unsigned)rows[i]; in; in &= in - 1) {
      const int row = __builtin_ctz(in);
      to[row * many + found[row]++] = (int16_t)i;
    }
    to += 8 * many;
  }
}

// --- painting them ------------------------------------------------------------------

// A row of light, three colors of so many points each. There are sixteen
// points more before the first and after the last, for what sticks out.
#define MARGIN 16
struct light { int16_t *of; int32_t apart; };

// Two to the power of so many 2048ths less than nothing.
INLINE w8i halved(w8i z) {
  const w8i part = (z & 2047) << 4, p = W8(32767) - w8_times(part, W8(22006) - w8_by(part, 0.17157f));
#ifdef __ARM_NEON
  return (w8i)vshlq_s16(Q16(p), vnegq_s16(vshrq_n_s16(Q16(z), 11)));
#else
  return EIGHT((int16_t)(p[i] >> (z[i] >> 11)));
#endif
}
INLINE w8i faded(w8i off) { return halved(w8_times(off, off)); }
// Two at once: each step waits for the one before, so that the other's go in
// between.
INLINE void both_faded(w8i *a, w8i *b) {
  const w8i x = w8_times(*a, *a), y = w8_times(*b, *b), px = (x & 2047) << 4, py = (y & 2047) << 4;
  const w8i qx = W8(22006) - w8_by(px, 0.17157f), qy = W8(22006) - w8_by(py, 0.17157f), rx = W8(32767) - w8_times(px, qx), ry = W8(32767) - w8_times(py, qy);
#ifdef __ARM_NEON
  *a = (w8i)vshlq_s16(Q16(rx), vnegq_s16(vshrq_n_s16(Q16(x), 11))), *b = (w8i)vshlq_s16(Q16(ry), vnegq_s16(vshrq_n_s16(Q16(y), 11)));
#else
  *a = EIGHT((int16_t)(rx[i] >> (x[i] >> 11))), *b = EIGHT((int16_t)(ry[i] >> (y[i] >> 11)));
#endif
}

#ifdef __ARM_NEON
#define w8_lift_by(x, bits) ((w8i)vqshlq_s16(Q16(x), vdupq_n_s16(bits)))
#define w4_two(v, i) ((w8i)vcombine_s16(vdup_lane_s16((i) < 4 ? vget_low_s16(Q16(v)) : vget_high_s16(Q16(v)), (i) & 3), vdup_lane_s16((i) + 1 < 4 ? vget_low_s16(Q16(v)) : vget_high_s16(Q16(v)), ((i) + 1) & 3)))
INLINE void add_four(int16_t *at, int apart, int16x4_t v, int16x4_t color) {
  int16_t *to = at;
  const int by = 2 * apart;
  int16x4_t r, g, b;
  __asm__("vld1.16 {%P0}, [%1], %2" : "=w"(r), "+r"(at) : "r"(by), "m"(*(const int16_t (*)[4])at));
  __asm__("vld1.16 {%P0}, [%1], %2" : "=w"(g), "+r"(at) : "r"(by), "m"(*(const int16_t (*)[4])at));
  b = vld1_s16(at);
  r = vqadd_s16(r, vqrdmulh_lane_s16(v, color, 0)), g = vqadd_s16(g, vqrdmulh_lane_s16(v, color, 1)), b = vqadd_s16(b, vqrdmulh_lane_s16(v, color, 2));
  vst1_s16(to, r), vst1_s16(to + apart, g), vst1_s16(to + 2 * apart, b);
}
#define FOUR_ON(at, apart, v, half, color) add_four(at, apart, (half) ? vget_high_s16(Q16(v)) : vget_low_s16(Q16(v)), vld1_s16(color))
#else
#define w8_lift_by(x, bits) ({ const w8i x_ = (x); const int bits_ = (bits); EIGHT(s_bounded(bits_ < 0 ? x_[i] >> -bits_ : x_[i] * (1 << bits_))); })
#define w4_two(v, i) w8_twos((v)[i], (v)[(i) + 1])
#define FOUR_ON(at, apart, v, half, color) do { \
    int16_t *a_ = (at); \
    for (int c_ = 0; c_ < 3; c_++) for (int k_ = 0; k_ < 4; k_++) a_[c_ * (apart) + k_] = (int16_t)s_bounded(a_[c_ * (apart) + k_] + s_bounded(((v)[4 * (half) + k_] * (color)[c_] + 16384) >> 15)); \
  } while (0)
#endif
INLINE void add_eight(int16_t *at, int apart, w8i v, const int16_t color[4]) {
  const w4h by = w4_halves(color);
  const w8i r = w8_times_of(v, by, 0), g = w8_times_of(v, by, 1), b = w8_times_of(v, by, 2);
  const w8i was_r = w8_load(at), was_g = w8_load(at + apart), was_b = w8_load(at + 2 * apart);
  w8_keep(at, w8_more(was_r, r)), w8_keep(at + apart, w8_more(was_g, g)), w8_keep(at + 2 * apart, w8_more(was_b, b));
}

// How a row lies between the two that pieces are told at: how much each of a
// piece's numbers counts there.
struct between { int16_t on, first, last, down; };
INLINE struct between between(int n) {
  const float t = (float)n / 8.0f;
  return (struct between){P15(t * t * (3.0f - 2.0f * t)), P15(t * (1.0f - t) * (1.0f - t)), P15(t * t * (t - 1.0f)), P15(t)};
}

// Eight threads in this row: the point each is past, how far past it (as part
// of four points), and how much further off one on is.
struct crossing { w8i point, part, off; };
INLINE struct crossing crossing(const w8i *of, struct between t, int wide) {
  const w8i at = of[2] + w8_times_by(of[3], t.on) + w8_times_by(of[4], t.first) + w8_times_by(of[5], t.last), point = of[1] + (at >> 8);
  // (What is off to the side stays in the margin.)
  return (struct crossing){w8_least(w8_greatest(point, W8(-10)), w8(wide + 8)), (at & 255) << 5, of[6] + w8_times_by(of[7], t.down)};
}
// What is left of a thread's light so far from its end.
INLINE w8i ending(w8i left) { return w8_ease(w8_lift(w8_least(w8_greatest(w8_more(left, W8(64)), w8(0)), W8(128)), 8)); }

// Four points of each, two threads to a vector.
static __attribute__((noinline)) void paint_narrower(const int16_t *p, int many, struct between t, const struct frame *f, struct light to) {
  static const w8i points = {-8192, 0, 8192, 16384, -8192, 0, 8192, 16384};
  const int lift = 4 + f->lift;
  for (; many > 0; many--, p += 96) {
    const struct crossing c = crossing((const w8i *)(const void *)p, t, f->wide);
    const int16_t *color = p + 64;
    int16_t at[8];
    w8_keep(at, c.point);
#define OF(i) w8_lift_by(w8_times(points - w4_two(c.part, i), w4_two(c.off, i)), lift)
#define PUT(i, v, half) if (p[0] > (i)) FOUR_ON(to.of + at[i] - 1, to.apart, v, half, color + 4 * (i))
#define FOUR(i) do { \
      w8i a = OF(i), b = OF(i + 2); \
      both_faded(&a, &b); \
      PUT(i, a, 0); PUT(i + 1, a, 1); PUT(i + 2, b, 0); PUT(i + 3, b, 1); \
    } while (0)
    FOUR(0);
    if (p[0] > 4) FOUR(4);
#undef FOUR
  }
}
static __attribute__((noinline)) void paint_narrower_kept(const int16_t *p, int many, struct between t, int row, const struct frame *f, struct light to) {
  static const w8i points = {-8192, 0, 8192, 16384, -8192, 0, 8192, 16384};
  const int lift = 4 + f->lift;
  for (; many > 0; many--, p += 168) {
    const w8i *of = (const w8i *)(const void *)p;
    const w8i here = (of[8] >> row & 1) != 0;
    if (!w8_some(here)) continue;
    const struct crossing c = crossing(of, t, f->wide);
    const w8i low = w8_more(of[9], w8_times_by(of[10], t.down)), high = w8_more(of[11], w8_times_by(of[12], t.down));
    const w8i much = w8_times(w8_more(of[15], w8_times_by(of[16], t.down)), ending(w8_more(of[13], w8_times_by(of[14], t.down)))) & here;
    const int16_t *color = p + 136;
    int16_t at[8];
    w8_keep(at, c.point);
#define KEPT(i, off, v) (w8_times(v, w4_two(much, i)) & ~(off < w4_two(low, i)) & (off < w4_two(high, i)))
#define FOUR(i) do { \
      const w8i one = OF(i), other = OF(i + 2); \
      w8i a = one, b = other; \
      both_faded(&a, &b); \
      a = KEPT(i, one, a), b = KEPT(i + 2, other, b); \
      PUT(i, a, 0); PUT(i + 1, a, 1); PUT(i + 2, b, 0); PUT(i + 3, b, 1); \
    } while (0)
    FOUR(0);
    if (p[0] > 4) FOUR(4);
#undef FOUR
#undef KEPT
#undef PUT
#undef OF
  }
}

// Eight points of each.
static const w8i wide_points = {-24576, -16384, -8192, 0, 8192, 16384, 24576, 32767};
static __attribute__((noinline)) void paint_wider(const int16_t *p, int many, struct between t, const struct frame *f, struct light to) {
  const int lift = 4 + f->lift;
  for (; many > 0; many--, p += 96) {
    const struct crossing c = crossing((const w8i *)(const void *)p, t, f->wide);
    int16_t at[8], part[8], by[8];
    w8_keep(at, c.point), w8_keep(part, c.part), w8_keep(by, c.off);
#define OF(i) w8_lift_by(w8_times_by(w8_less(wide_points, w8(part[i])), by[i]), lift)
    for (int i = 0; i < p[0]; i += 2) {
      w8i a = OF(i), b = OF(i + 1);
      both_faded(&a, &b);
      add_eight(to.of + at[i] - 3, to.apart, a, p + 64 + 4 * i);
      if (i + 1 < p[0]) add_eight(to.of + at[i + 1] - 3, to.apart, b, p + 68 + 4 * i);
    }
  }
}
static __attribute__((noinline)) void paint_wider_kept(const int16_t *p, int many, struct between t, int row, const struct frame *f, struct light to) {
  const int lift = 4 + f->lift;
  for (; many > 0; many--, p += 168) {
    const w8i *of = (const w8i *)(const void *)p;
    const w8i here = (of[8] >> row & 1) != 0;
    if (!w8_some(here)) continue;
    const struct crossing c = crossing(of, t, f->wide);
    int16_t at[8], part[8], by[8], low[8], high[8], much[8];
    w8_keep(at, c.point), w8_keep(part, c.part), w8_keep(by, c.off);
    w8_keep(low, w8_more(of[9], w8_times_by(of[10], t.down))), w8_keep(high, w8_more(of[11], w8_times_by(of[12], t.down)));
    w8_keep(much, w8_times(w8_more(of[15], w8_times_by(of[16], t.down)), ending(w8_more(of[13], w8_times_by(of[14], t.down)))) & here);
    for (int i = 0; i < p[0]; i++) {
      if (much[i] == 0) continue;
      const w8i off = OF(i);
      add_eight(to.of + at[i] - 3, to.apart, w8_times_by(faded(off), much[i]) & ~(off < w8(low[i])) & (off < w8(high[i])), p + 136 + 4 * i);
    }
#undef OF
  }
}

// Threads that go across.
static const w8i ones = {0, 4096, 8192, 12288, 16384, 20480, 24576, 28672}, squares = {0, 512, 2048, 4608, 8192, 12800, 18432, 25088}, places = {0, 1, 2, 3, 4, 5, 6, 7};
INLINE w8i off_across(const int16_t *p, int row, int lift) {
#ifdef __ARM_NEON
  const int16x4_t of = vld1_s16(p + 4);
  const w8i at = (w8i)vaddq_s16(vaddq_s16(vdupq_lane_s16(of, 0), vqrdmulhq_lane_s16(Q16(ones), of, 1)), vqrdmulhq_lane_s16(Q16(squares), of, 2));
  return w8_lift_by((w8i)vqrdmulhq_lane_s16(Q16(w8_lift(w8(256 * row) - at, 5)), of, 3), lift);
#else
  return w8_lift_by(w8_times_by(w8_lift(w8(256 * row) - w8(p[4]) - w8_times_by(ones, p[5]) - w8_times_by(squares, p[6]), 5), p[7]), lift);
#endif
}
static __attribute__((noinline)) void paint_across(const int16_t *of, const int16_t *which, int many, int row, const struct frame *f, struct light to) {
  const int lift = 4 + f->lift;
  for (; many > 1; many -= 2, which += 2) {
    const int16_t *p = of + 16 * which[0], *q = of + 16 * which[1];
    w8i a = off_across(p, row, lift), b = off_across(q, row, lift);
    both_faded(&a, &b);
    add_eight(to.of + p[0], to.apart, a & (places < w8(p[1])), p + 8), add_eight(to.of + q[0], to.apart, b & (places < w8(q[1])), q + 8);
  }
  if (many > 0) {
    const int16_t *p = of + 16 * which[0];
    add_eight(to.of + p[0], to.apart, faded(off_across(p, row, lift)) & (places < w8(p[1])), p + 8);
  }
}
static __attribute__((noinline)) void paint_across_kept(const int16_t *of, const int16_t *which, int many, int row, const struct frame *f, struct light to) {
  const int lift = 4 + f->lift;
  for (; many > 0; many--, which++) {
    const int16_t *p = of + 24 * *which;
    const w8i off = off_across(p, row, lift);
#define THERE(i) w8_more(w8(p[16 + 2 * (i)]), w8_times_by(w8_eighths, p[17 + 2 * (i)]))
    const w8i v = w8_times(w8_times(faded(off), THERE(3)), ending(THERE(2))) & (places < w8(p[1])) & ~(off < THERE(0)) & (off < THERE(1));
#undef THERE
    add_eight(to.of + p[0], to.apart, v, p + 8);
  }
}

// All the threads in a row, onto a row of light.
void sonora_fiberoptic_threads(const struct frame *f, const struct swept *s, int32_t row, struct light to) {
  const struct between t = between(row & 7);
  paint_narrower(s->of + s->at[NARROWER], s->many[NARROWER], t, f, to);
  paint_wider(s->of + s->at[WIDER], s->many[WIDER], t, f, to);
  paint_narrower_kept(s->of + s->at[NARROWER_KEPT], s->many[NARROWER_KEPT], t, row & 7, f, to);
  paint_wider_kept(s->of + s->at[WIDER_KEPT], s->many[WIDER_KEPT], t, row & 7, f, to);
  const int16_t *lists[2] = {s->of + s->lists[0] + (row & 7) * s->many[ACROSS], s->of + s->lists[1] + (row & 7) * s->many[ACROSS_KEPT]};
  paint_across(s->of + s->at[ACROSS], lists[0], s->found[0][row & 7], row & 7, f, to);
  paint_across_kept(s->of + s->at[ACROSS_KEPT], lists[1], s->found[1][row & 7], row & 7, f, to);
}

// --- their ends -------------------------------------------------------------------------

// The glow about an end halves every so far; what is told here of how far off
// and how far before it a point is, is in 2048ths of that.
#define GLOW 590.931f

// The end of a thread. How far off the thread a point is, how far before its
// end, and how far past either side of what the thread keeps to lie next to
// each other in a vector: what they are at the end, and how much is added for
// each point down from it, each across, and by the squares of these and by
// the one times the other. Past the curve there is nothing: that is, so far
// down from the end, `aside` and `lower` for each point down, and to either
// side of it `wide` times the root of `peak` and `peaks` for each point down
// (if that is near enough to matter: else `wide` is nothing).
// Close by the curve this doesn't hold. There each point is worked out by
// itself, between `left` and `right` (as the layer hangs without breath), and
// it is told from which column to which in each row (`rows`; -1 for all
// others): the ends there, and the last of some threads.
struct __attribute__((aligned(16))) end {
  w4f none, down, across, downs, both, acrosses;
  float at_across, at_down, reach, span, core, low, high, longs, peak, peaks, wide, aside, lower, left, right, none_;
  int16_t glow[4], core_light[4], spark[4], top, bottom;
  int32_t which, layer, rows, last;
};
_Static_assert(sizeof(struct end) == 208, "as it is in Rust");
struct apart { w4f off, left; };
INLINE struct apart apart(const struct layer *l, float units, float sine, float cosine, float longs, w4f across, w4f down) {
  const float over = 1.0f / l->size, sag = l->sag;
  const w4f y = (down - l->down) * over, q = (across - l->across) * over;
  const w4f x = q + l->breath * (q * q + y * y) + 0.012f * w4_sin(l->sway + 6.0f * q), far = x * x + y * y, b = 1.0f + 2.0f * sag * y;
  const w4f root = w4_sqrt(w4_max(b * b - 4.0f * sag * sag * far, w4(0.0f))), s2 = 2.0f * far * w4_over(b + root);
  return (struct apart){units * (cosine * (sag * s2 - y) - sine * x), (longs - w4_sqrt(s2)) * units};
}

// From which column to which a patch of a layer is seen in each row, given a
// thread, how far to either side of its angle the patch goes, and from where
// along it to where. (What is past the curve isn't there.) Says how many rows
// it takes from `top` on, and nothing of their columns without room for them.
static int outline(const struct frame *f, const struct layer *l, float sine, float cosine, float low, float high, float from, float until, int16_t (*rows)[2], int room, int *top) {
  static const float sides[16] = {0, 0, 0, 0, 0, 0.25f, 0.5f, 0.75f, 1, 1, 1, 1, 1, 0.75f, 0.5f, 0.25f}, alongs[16] = {0, 0.25f, 0.5f, 0.75f, 1, 1, 1, 1, 1, 0.75f, 0.5f, 0.25f, 0, 0, 0, 0};
  float across[17], down[17], least = 1e9f, most = -1e9f;
  for (int i = 0; i < 16; i++) {
    const float turn = low + (high - low) * sides[i], up = sine + turn * (cosine - 0.5f * turn * sine), right = cosine - turn * (sine + 0.5f * turn * cosine);
    const float last = up > 0.0f ? s_least(until, 0.5f / (l->sag * up)) : until, first = s_least(from, last), s = first + (last - first) * alongs[i], y = s * (l->sag * s - up);
    across[i] = l->across + l->size * unpushed_one(l, s * right, y), down[i] = l->down + l->size * y;
    least = s_least(least, down[i]), most = s_greatest(most, down[i]);
  }
  across[16] = across[0], down[16] = down[0];
  const int first = (int)s_ceil(s_greatest(least - 1.0f, 0.0f)), last = (int)s_floor(s_least(most + 1.0f, (float)(f->high - 1))), many = last + 1 - first;
  *top = first;
  if (many <= 0) return 0;
  if (many > room) return many;
  for (int i = 0; i < many; i++) rows[i][0] = 32767, rows[i][1] = -1;
  // (A row takes in what is up to a row from it, and a column on either side,
  // which is more than the way from one of these places to the next bends.)
  for (int i = 0; i < 16; i++) {
    const int under = down[i + 1] > down[i];
    const float x = across[i + !under], y = down[i + !under], tall = down[i + under] - y, wide = across[i + under] - x, slope = tall > 0.01f ? wide / tall : 0.0f;
    const int until_row = (int)s_least(s_floor(y + tall + 1.0f), (float)last);
    for (int row = (int)s_greatest(s_ceil(y - 1.0f), (float)first); row <= until_row; row++) {
      const float a = tall > 0.01f ? s_greatest((float)row - 1.0f - y, 0.0f) * slope : 0.0f, b = tall > 0.01f ? s_least((float)row + 1.0f - y, tall) * slope : wide;
      const int left = (int)s_floor(s_greatest(x + s_least(a, b) - 1.0f, 0.0f)), right = (int)s_ceil(s_least(x + s_greatest(a, b) + 1.0f, (float)(f->wide - 1)));
      int16_t *of = rows[row - first];
      if (left < of[0]) of[0] = (int16_t)left;
      if (right > of[1]) of[1] = (int16_t)right;
    }
  }
  return many;
}

// The ends that can be seen, of which there is room for as many as there are
// threads, and once more for the last of those by the curve. `hues` are four
// numbers for each thread, and `shines` how much of its light it has now. Says
// in `used` how much room the rows of those by the curve take: if that is more
// than there is, this has to be asked again.
int32_t sonora_fiberoptic_ends(const struct frame *f, const struct last *lasts, int32_t lasting, const float *hues, const float *shines, float more, struct end *out, int16_t (*rows)[2], int32_t room, int32_t *used) {
  int32_t many = 0, all = 0;
  for (int i = 0; i < 6; i++) {
    const struct layer *l = f->layers + i;
    const float sag = l->sag, units = l->size * f->step;
    for (int n = l->first; n < l->first + l->many; n++) {
      const float low = f->of.low[n], high = f->of.high[n];
      if (high <= low) continue;
      const float sine = f->of.sine[n], cosine = f->of.cosine[n], longs = f->of.longs[n];
      const float *hue = hues + 4 * n, much = 0.1f * shines[n] * more;
      const float reach = 5.0f * s_log(s_greatest(much * s_greatest(s_greatest(hue[0], hue[1]), hue[2]) / 0.00025f, 1.0f)), points = reach / f->step + 1.0f;
      const float thin = 1.0f - 2.0f * sag * sine * longs, s = thin > 0.0f ? longs : 0.5f / (sag * sine);
      if ((longs - s) * units > reach) continue;
      struct end *e = out + many;
      const float y = (sag * s - sine) * s;
      e->at_down = l->down + y * l->size;
      if (e->at_down < -points || e->at_down > (float)f->high + points) continue;
      e->at_across = l->across + l->size * unpushed_one(l, s * cosine, y);
      if (e->at_across < -points || e->at_across > (float)f->wide + points) continue;
      e->low = low * units, e->high = high * units, e->longs = longs, e->which = n, e->layer = i, e->rows = -1, e->last = 0, e->left = -1e9f, e->right = 1e9f;
      for (int c = 0; c < 3; c++) {
        const float light = shines[n] * hue[c] * more * 16384.0f;
        e->glow[c] = (int16_t)(0.1f * light + 0.5f), e->core_light[c] = (int16_t)(0.34f * light + 0.5f), e->spark[c] = (int16_t)((hue[c] * 0.55f + 0.45f) * 0.55f * shines[n] * 16384.0f + 0.5f);
      }
      e->glow[3] = e->core_light[3] = e->spark[3] = 0;
      if (thin < 0.30f || f->step > 2.6f) {
        const float from = s_greatest(longs - reach / units, 0.02f), aside = reach / (from * units);
        int top;
        const int takes = outline(f, l, sine, cosine, s_greatest(low, -aside), s_least(high, aside), from, longs + reach / units, rows + all, room - all, &top);
        if (takes <= 0) continue;
        e->top = (int16_t)top, e->bottom = (int16_t)(top + takes - 1), e->rows = all, all += takes, many++;
        continue;
      }
      const float by = 8.0f, once = 0.5f * GLOW / by, twice = 0.5f * GLOW / (by * by);
      const struct apart a = apart(l, units, sine, cosine, longs, e->at_across + by * (w4f){1, -1, 0, 0}, e->at_down + by * (w4f){0, 0, 1, -1});
      const struct apart b = apart(l, units, sine, cosine, longs, e->at_across + by * (w4f){1, -1, 1, -1}, e->at_down + by * (w4f){1, -1, -1, 1});
      // (The sides are so much of an angle off the thread, and so further
      // from it the further along it they are.)
#define FOUR(off, left) ({ const float o_ = (off), l_ = (left); (w4f){o_, l_, o_ + low * l_, o_ + high * l_}; })
      e->none = GLOW * longs * units * (w4f){0, 0, -low, -high};
      e->across = FOUR((a.off[0] - a.off[1]) * once, (a.left[0] - a.left[1]) * once), e->down = FOUR((a.off[2] - a.off[3]) * once, (a.left[2] - a.left[3]) * once);
      e->acrosses = FOUR((a.off[0] + a.off[1]) * twice, (a.left[0] + a.left[1]) * twice), e->downs = FOUR((a.off[2] + a.off[3]) * twice, (a.left[2] + a.left[3]) * twice);
      e->both = FOUR((b.off[0] + b.off[1] - b.off[2] - b.off[3]) * (0.5f * twice), (b.left[0] + b.left[1] - b.left[2] - b.left[3]) * (0.5f * twice));
#undef FOUR
      // Where the curve is: the breath is taken to push it as it does the end.
      const float peak = 0.5f / sag * s_sqrt(1.0f + 4.0f * sag * y), q = (e->at_across - l->across) / l->size, turn = l->sway + 6.0f * q;
      const float wider = 1.0f / (1.0f + 2.0f * l->breath * q + 0.072f * s_cos(turn)), side = cosine < 0.0f ? -1.0f : 1.0f;
      e->peak = 0.25f * (1.0f + 4.0f * sag * y) / (sag * sag), e->peaks = 1.0f / (sag * l->size), e->wide = thin < 0.5f ? l->size * wider : 0.0f, e->lower = -2.0f * l->breath * y * wider;
      e->aside = (unpushed_one(l, side * peak, y) - q) * l->size - side * peak * l->size * wider;
      // The rows it is seen in: how far down a point is, by how far off and
      // how far before the end it is, is most where the one is to the other as
      // what each makes of it; but the thread keeps to its sides.
      const float ox = e->across[0], oy = e->down[0], lx = e->across[1], ly = e->down[1], over = 1.0f / (ox * ly - oy * lx), by_off = -lx * over, by_left = ox * over;
      const float wide = GLOW * reach, least = s_greatest(-wide, GLOW * low * (longs * units + reach)), most = s_least(wide, GLOW * high * (longs * units + reach));
      const float grows = s_sqrt(by_off * by_off + by_left * by_left), far = by_off * wide / grows, a_off = s_least(s_greatest(far, least), most), b_off = s_least(s_greatest(-far, least), most);
      const float lower = by_off * a_off + __builtin_fabsf(by_left) * s_sqrt(wide * wide - a_off * a_off), upper = by_off * b_off - __builtin_fabsf(by_left) * s_sqrt(wide * wide - b_off * b_off);
      const float top = s_greatest(s_ceil(e->at_down + upper - 1.5f), 0.0f), bottom = s_least(s_floor(e->at_down + lower + 1.5f), (float)(f->high - 1));
      if (top > bottom) continue;
      e->top = (int16_t)top, e->bottom = (int16_t)bottom, e->reach = wide * wide, e->span = 2.0f * (points + 2.0f), e->core = 4.45f * GLOW * grows;
      many++;
    }
  }
  for (int i = 0; i < lasting; i++) {
    const int n = lasts[i].which;
    const struct layer *l = f->layers + lasts[i].layer;
    const float units = l->size * f->step, aside = SEEN / (lasts[i].from * units), longs = f->of.longs[n];
    int top;
    const int takes = outline(f, l, f->of.sine[n], f->of.cosine[n], s_greatest(f->of.low[n], -aside), s_least(f->of.high[n], aside), lasts[i].from, longs + 0.5f / units, rows + all, room - all, &top);
    if (takes <= 0) continue;
    struct end *e = out + many;
    e->top = (int16_t)(top > lasts[i].top ? top : lasts[i].top), e->bottom = (int16_t)(top + takes - 1 < lasts[i].bottom ? top + takes - 1 : lasts[i].bottom), e->rows = all + e->top - top;
    if (e->top > e->bottom) continue;
    e->low = f->of.low[n] * units, e->high = f->of.high[n] * units, e->longs = longs, e->which = n, e->layer = lasts[i].layer, e->last = 1, e->left = lasts[i].left / l->size, e->right = lasts[i].right / l->size;
    for (int c = 0; c < 4; c++) e->glow[c] = (int16_t)(c < 3 ? 0.055f * hues[4 * n + c] * 16384.0f + 0.5f : 0.0f);
    all += takes, many++;
  }
  *used = all;
  return many;
}

// How much is left of the glow so far from an end, and of its core, given how
// far off it and before it eight points are.
INLINE w8i glowing(w8i off, w8i left) {
#ifdef __ARM_NEON
  const int16x8_t a = Q16(off), b = Q16(left);
  const float32x4_t p = vcvtq_f32_s32(vmlal_s16(vmull_s16(vget_low_s16(a), vget_low_s16(a)), vget_low_s16(b), vget_low_s16(b)));
  const float32x4_t q = vcvtq_f32_s32(vmlal_s16(vmull_s16(vget_high_s16(a), vget_high_s16(a)), vget_high_s16(b), vget_high_s16(b)));
  return halved((w8i)vcombine_s16(vqmovn_s32(vcvtq_s32_f32(vmulq_f32(p, vrsqrteq_f32(p)))), vqmovn_s32(vcvtq_s32_f32(vmulq_f32(q, vrsqrteq_f32(q))))));
#else
  return halved(EIGHT(s_bounded((int)__builtin_sqrtf((float)(off[i] * off[i] + left[i] * left[i])))));
#endif
}
// Two eights of it at once.
INLINE void both_glowing(w8i off, w8i left, w8i off_next, w8i left_next, w8i *a_, w8i *b_) {
#ifdef __ARM_NEON
  const int16x8_t a = Q16(off), b = Q16(left), c = Q16(off_next), d = Q16(left_next);
#define FAR(half) ({ const float32x4_t p_ = vcvtq_f32_s32(half); vcvtq_s32_f32(vmulq_f32(p_, vrsqrteq_f32(p_))); })
  const int32x4_t p = vmlal_s16(vmull_s16(vget_low_s16(a), vget_low_s16(a)), vget_low_s16(b), vget_low_s16(b)), q = vmlal_s16(vmull_s16(vget_high_s16(a), vget_high_s16(a)), vget_high_s16(b), vget_high_s16(b));
  const int32x4_t r = vmlal_s16(vmull_s16(vget_low_s16(c), vget_low_s16(c)), vget_low_s16(d), vget_low_s16(d)), s = vmlal_s16(vmull_s16(vget_high_s16(c), vget_high_s16(c)), vget_high_s16(d), vget_high_s16(d));
  const w8i x = (w8i)vcombine_s16(vqmovn_s32(FAR(p)), vqmovn_s32(FAR(q))), y = (w8i)vcombine_s16(vqmovn_s32(FAR(r)), vqmovn_s32(FAR(s)));
#undef FAR
  *a_ = halved(x), *b_ = halved(y);
#else
  *a_ = glowing(off, left), *b_ = glowing(off_next, left_next);
#endif
}
INLINE w8i core(w8i off, w8i left) {
  const w8i a = w8_lift(w8_by(off, 0.71816f), 4), b = w8_lift(w8_by(left, 0.71816f), 4);
  return halved(w8_more(w8_times(a, a), w8_times(b, b)));
}

// What is `at` some place, grows by `by` from one point to the next, and bends
// by `bent`, for eight points on from there: so much of each of four.
struct going { int16_t at[4], by[4], bent[4]; };
INLINE struct going going(w4f at, w4f by, w4f bent) {
  struct going e;
#ifdef __ARM_NEON
  vst1_s16(e.at, vqmovn_s32(vcvtq_s32_f32((float32x4_t)at))), vst1_s16(e.by, vqmovn_s32(vcvtq_n_s32_f32((float32x4_t)by, 3))), vst1_s16(e.bent, vqmovn_s32(vcvtq_n_s32_f32((float32x4_t)bent, 6)));
#else
  for (int i = 0; i < 4; i++) e.at[i] = s_bounded((int)s_max(s_min(at[i], 4e4f), -4e4f)), e.by[i] = s_bounded((int)s_max(s_min(8.0f * by[i], 4e4f), -4e4f)), e.bent[i] = s_bounded((int)s_max(s_min(64.0f * bent[i], 4e4f), -4e4f));
#endif
  return e;
}

// What is seen of an end in a row: from which point to which, how far off and
// how far before the end those are (`at` the first, how much more eight points
// on, and how much more that is each time), and its color. The glow has one
// color, and the core another and what shines without bound.
struct glow { int16_t first, last, none[2], color[4], at[2], by[2], bent[2], none_[2]; };
struct core { struct glow of; int16_t spark[4], none[4]; };
_Static_assert(sizeof(struct glow) == 32 && sizeof(struct core) == 48, "whole eights");
// All that is seen of the ends in eight rows: for each row how many glows,
// how many cores, and how many ends by the curve (these are looked at point by
// point), and where they are, in eights from the beginning of this.
struct seen { int32_t glows[8], cores[8], curved[8], glows_at[8], cores_at[8], curved_at[8]; };
_Static_assert(sizeof(struct seen) == 192, "twelve eights");
INLINE struct glow *glows_of(struct seen *s, int row) { return (struct glow *)(void *)((char *)s + 16 * s->glows_at[row]); }
INLINE struct core *cores_of(struct seen *s, int row) { return (struct core *)(void *)((char *)s + 16 * s->cores_at[row]); }
INLINE uint16_t *curved_of(struct seen *s, int row) { return (uint16_t *)(void *)((char *)s + 16 * s->curved_at[row]); }

INLINE void keep_whole(int32_t to[4], w4i x) {
#ifdef __ARM_NEON
  vst1q_s32(to, (int32x4_t)x);
#else
  memcpy(to, &x, 16);
#endif
}
// How far off and how far before the end it is along each of four rows, `on`
// being where the first point of each is.
struct four_rows { struct going off, left; };
INLINE struct four_rows four_rows(w4f on, w4f off, w4f left, w4f off_by, w4f left_by, float off_bent, float left_bent) {
  return (struct four_rows){going(off + on * (off_by + on * off_bent), off_by + 2.0f * on * off_bent, w4(off_bent)), going(left + on * (left_by + on * left_bent), left_by + 2.0f * on * left_bent, w4(left_bent))};
}
INLINE void tell(struct glow *g, int first, int last, const int16_t light[4], const struct four_rows *rows, int i) {
  g->first = (int16_t)first, g->last = (int16_t)last, memcpy(g->color, light, 8);
  g->at[0] = rows->off.at[i], g->at[1] = rows->left.at[i], g->by[0] = rows->off.by[i], g->by[1] = rows->left.by[i], g->bent[0] = rows->off.bent[i], g->bent[1] = rows->left.bent[i];
}
// What is left of some windows where `at` and what it grows by across and
// bends by come to more than nothing: that may be the two ends of one.
static int cut(float windows[2][2], int many, float at, float by, float bent) {
  const float under = by * by - 4.0f * bent * at;
  if (under <= 0.0f) return at > 0.0f ? many : 0;
  const float size = __builtin_fabsf(bent) < 1e-6f ? 1e-6f : bent, half = -0.5f * (by < 0.0f ? by - s_sqrt(under) : by + s_sqrt(under)), a = half / size, b = at / half, low = s_least(a, b), high = s_greatest(a, b);
  int left = 0;
  float to[4][2];
  for (int i = 0; i < many; i++) {
    const float from = windows[i][0], until = windows[i][1];
    if (size < 0.0f) {
      if (s_greatest(from, low) <= s_least(until, high)) to[left][0] = s_greatest(from, low), to[left++][1] = s_least(until, high);
      continue;
    }
    if (from <= s_least(until, low)) to[left][0] = from, to[left++][1] = s_least(until, low);
    if (s_greatest(from, high) <= until) to[left][0] = s_greatest(from, high), to[left++][1] = until;
  }
  // (Two sides that are next to each other leave no more than two.)
  if (left > 2) left = 2;
  memcpy(windows, to, sizeof(float[2]) * (size_t)left);
  return left;
}
// A row of an end in which one of the sides is met twice, or not at all.
static __attribute__((noinline)) void see_apart(const struct frame *f, const struct end *e, int row, float from, float until, struct seen *out) {
  const float down = (float)row - e->at_down;
  const w4f at = e->none + down * (e->down + down * e->downs), by = e->across + down * e->both, bent = e->acrosses;
  float windows[2][2] = {{from, until}};
  int many = cut(windows, 1, at[2], by[2], bent[2]);
  many = cut(windows, many, -at[3], -by[3], -bent[3]);
  const float width = by[0] * by[0] + by[1] * by[1], middle = -(at[0] * by[0] + at[1] * by[1]) / width, near = __builtin_fabsf(down) <= e->core ? 4.45f * GLOW / s_sqrt(width) : -1e9f;
  for (int i = 0; i < 2 * many; i++) {
    const float *w = windows[i >> 1], a = i & 1 ? s_greatest(w[0], middle - near) : w[0], b = i & 1 ? s_least(w[1], middle + near) : w[1];
    const int first = (int)s_ceil(s_greatest(e->at_across + a, 0.0f)), last = (int)s_floor(s_least(e->at_across + b, (float)(f->wide - 1)));
    if (a > b || first > last) continue;
    const struct four_rows rows = four_rows(w4((float)first - e->at_across), w4(at[0]), w4(at[1]), w4(by[0]), w4(by[1]), bent[0], bent[1]);
    if (!(i & 1)) { tell(glows_of(out, row & 7) + out->glows[row & 7]++, first, last, e->glow, &rows, 0); continue; }
    struct core *c = cores_of(out, row & 7) + out->cores[row & 7]++;
    tell(&c->of, first, last, e->core_light, &rows, 0), memcpy(c->spark, e->spark, 8);
  }
}
// Four rows of an end. In a row, how far a point is from the end goes by the
// square of how far across it is, and so do both sides of what the thread
// keeps to, and the curve: it is seen within the first, between the others,
// and within the last. Where a side is met twice within reach, or not at all,
// that row is looked at by itself.
static void see_four(const struct frame *f, const struct end *e, int top, struct seen *out) {
  const w4f down = (float)top - e->at_down + (w4f){0, 1, 2, 3}, none = w4(0.0f);
#define AT(i) (e->none[i] + down * (e->down[i] + down * e->downs[i]))
#define BY(i) (e->across[i] + down * e->both[i])
  const w4f off = down * (e->down[0] + down * e->downs[0]), left = down * (e->down[1] + down * e->downs[1]), off_by = BY(0), left_by = BY(1);
  const w4f thin = w4_inversesqrt(off_by * off_by + left_by * left_by), over = thin * thin, middle = -(off * off_by + left * left_by) * over, under = middle * middle - (off * off + left * left - e->reach) * over;
  const w4f reach = w4_sqrt(w4_max(under, none));
  w4f from = middle - reach, until = middle + reach;
  w4i seen = under > 0.0f;
  if (e->wide > 0.0f) {
    const w4f curve = e->peak + down * e->peaks, aside = e->aside + down * e->lower, wide = e->wide * w4_sqrt(w4_max(curve, none));
    from = w4_max(from, aside - wide), until = w4_min(until, aside + wide), seen &= curve > 0.0f;
  }
  // The sides: where each would be met if it were straight, and how much
  // further off that is since it isn't.
  const w4f low_by = BY(2), high_by = BY(3), low_over = w4_over(low_by), high_over = w4_over(high_by), low = -AT(2) * low_over, high = -AT(3) * high_over;
#undef AT
#undef BY
  const w4f a = 1.0f + 4.0f * low * low_over * e->acrosses[2], b = 1.0f + 4.0f * high * high_over * e->acrosses[3], low_more = 1.0f + w4_sqrt(w4_max(a, none)), high_more = 1.0f + w4_sqrt(w4_max(b, none));
  const w4i plain = (a > 0.0f) & (b > 0.0f) & (low_by * high_by > 0.0f) & (w4_abs(low_by) * low_more > e->span * __builtin_fabsf(e->acrosses[2])) & (w4_abs(high_by) * high_more > e->span * __builtin_fabsf(e->acrosses[3]));
  const w4f one = 2.0f * low * w4_over(low_more), other = 2.0f * high * w4_over(high_more);
  const w4f begins = w4_max(from, w4_min(one, other)), ends = w4_min(until, w4_max(one, other));
  // To the next whole point.
  const w4f most = w4((float)(f->wide - 1)), first = w4_max(-w4_floor(-(e->at_across + begins)), none), last = w4_min(w4_floor(e->at_across + ends), most);
  if (!w4_some(seen)) return;
  int32_t firsts[4], lasts[4], there[4], simple[4];
  keep_whole(firsts, w4_whole(first)), keep_whole(lasts, w4_whole(last)), keep_whole(there, seen), keep_whole(simple, plain);
  const struct four_rows rows = four_rows(first - e->at_across, off, left, off_by, left_by, e->acrosses[0], e->acrosses[1]);
  // The core, and from where to where it goes.
  const int cored = (float)top <= e->at_down + e->core && (float)(top + 3) >= e->at_down - e->core;
  struct four_rows core;
  int32_t core_firsts[4], core_lasts[4];
  if (cored) {
    const w4f near = 4.45f * GLOW * thin, core_first = w4_max(-w4_floor(-(e->at_across + middle - near)), first), core_last = w4_min(w4_floor(e->at_across + middle + near), last);
    keep_whole(core_firsts, w4_whole(core_first)), keep_whole(core_lasts, w4_whole(w4_pick(w4_abs(down) <= e->core, core_last, w4(-1.0f))));
    core = four_rows(core_first - e->at_across, off, left, off_by, left_by, e->acrosses[0], e->acrosses[1]);
  }
  for (int i = 0; i < 4; i++) {
    const int row = top + i;
    if (!there[i] || row < e->top || row > e->bottom) continue;
    if (!simple[i]) { see_apart(f, e, row, from[i], until[i], out); continue; }
    if (firsts[i] > lasts[i]) continue;
    tell(glows_of(out, row & 7) + out->glows[row & 7]++, firsts[i], lasts[i], e->glow, &rows, i);
    if (!cored || core_firsts[i] > core_lasts[i]) continue;
    struct core *c = cores_of(out, row & 7) + out->cores[row & 7]++;
    tell(&c->of, core_firsts[i], core_lasts[i], e->core_light, &core, i), memcpy(c->spark, e->spark, 8);
  }
}
// The ends in eight rows: `which` are the ones that have to do with them. Says
// how many eights it takes: if that is more than there is room for, nothing is
// written yet.
int32_t sonora_fiberoptic_seen(const struct frame *f, const struct end *ends, const uint16_t *which, int32_t many, int32_t band, struct seen *out, int32_t room) {
  struct seen to = {{0}, {0}, {0}, {0}, {0}, {0}};
#define ROWS(e) const int top = (e)->top > 8 * band ? (e)->top : 8 * band, bottom = (e)->bottom < 8 * band + 7 ? (e)->bottom : 8 * band + 7
  for (int i = 0; i < many; i++) {
    const struct end *e = ends + which[i];
    ROWS(e);
    for (int row = top; row <= bottom; row++) {
      if (e->rows >= 0) to.curved[row & 7]++;
      else to.glows[row & 7]++, to.cores[row & 7] += __builtin_fabsf((float)row - e->at_down) < e->core + 0.01f;
    }
  }
  // (There may be two of the first two kinds for each.)
  int32_t at = sizeof(struct seen) / 16;
  for (int row = 0; row < 8; row++) {
    to.glows_at[row] = at, at += 2 * 2 * to.glows[row], to.cores_at[row] = at, at += 3 * 2 * to.cores[row], to.curved_at[row] = at, at += (to.curved[row] + 7) >> 3;
    to.glows[row] = to.cores[row] = to.curved[row] = 0;
  }
  if (at > room) return at;
  *out = to;
  for (int i = 0; i < many; i++) {
    const struct end *e = ends + which[i];
    ROWS(e);
    if (e->rows >= 0) for (int row = top; row <= bottom; row++) curved_of(out, row & 7)[out->curved[row & 7]++] = which[i];
    else for (int four = top & ~3; four <= bottom; four += 4) see_four(f, e, four, out);
  }
#undef ROWS
  return at;
}

// Eight points of it, and what has to be added for the next eight, and to that.
#define GLOWS(g, i) \
  const w8i i##_bent = w8_times_by(ones, (g)->bent[i##_]), i##_more = w8(sixteen(2 * (g)->bent[i##_])); \
  w8i i = w8_more(w8_more(w8((g)->at[i##_]), w8_times_by(ones, (g)->by[i##_])), w8_times_by(squares, (g)->bent[i##_])); \
  w8i i##_on = w8_more(w8(sixteen((g)->by[i##_] + (g)->bent[i##_])), w8_more(i##_bent, i##_bent))
#define GO_ON(i) (i = w8_more(i, i##_on), i##_on = w8_more(i##_on, i##_more))
enum { off_ = 0, left_ = 1 };
static __attribute__((noinline)) void paint_glows(const struct glow *g, int many, struct light to) {
  for (; many > 0; many--, g++) {
    int16_t *at = to.of + g->first;
    int more = g->last - g->first;
    GLOWS(g, off);
    GLOWS(g, left);
    for (; more >= 8; more -= 16, at += 16) {
      const w8i one = off, other = left;
      GO_ON(off), GO_ON(left);
      w8i a, b;
      both_glowing(one, other, off, left, &a, &b);
      add_eight(at, to.apart, a, g->color), add_eight(at + 8, to.apart, b & (places <= w8(more - 8)), g->color);
      GO_ON(off), GO_ON(left);
    }
    if (more >= 0) add_eight(at, to.apart, glowing(off, left) & (places <= w8(more)), g->color);
  }
}
static __attribute__((noinline)) void paint_cores(const struct core *c, int many, struct light to) {
  for (; many > 0; many--, c++) {
    int16_t *at = to.of + c->of.first;
    GLOWS(&c->of, off);
    GLOWS(&c->of, left);
    for (int more = c->of.last - c->of.first; more >= 0; more -= 8, at += 8) {
      const w8i light = core(off, left) & (places <= w8(more));
      add_eight(at, to.apart, light, c->of.color), add_eight(at + 3 * to.apart, to.apart, light, c->spark);
      GO_ON(off), GO_ON(left);
    }
  }
}
#undef GLOWS
#undef GO_ON

// How a layer lies along a row, by the middle of some columns: how far across
// a point is before the breath, and more the further it is from that middle.
struct lying { float y, b, bb, middle, at, by, bent, over; };
INLINE struct lying lying(const struct layer *l, int row, int first, int last) {
  const float over = 1.0f / l->size, y = ((float)row - l->down) * over, sag = l->sag, b = 1.0f + 2.0f * sag * y, middle = 0.5f * (float)(first + last), q = (middle - l->across) * over;
  const float turn = l->sway + 6.0f * q, sine = s_sin(turn);
  return (struct lying){y, b, b * b - 4.0f * sag * sag * y * y, middle, q + l->breath * (q * q + y * y) + 0.012f * sine, over * (1.0f + 2.0f * l->breath * q + 0.072f * s_cos(turn)), over * over * (l->breath - 0.216f * sine), over};
}
// Eight points of that row, about a thread that comes near the curve: how far
// off it they are and how far before its end (in so many parts of a unit),
// how far along it, and which are there at all and as near as it keeps to.
struct near { w8i off, left, there; w4f along[2]; };
INLINE struct near near(const struct layer *l, const struct lying *r, float units, float sine, float cosine, float longs, float low, float high, float leftmost, float rightmost, int first, float parts, float lefts) {
  const float sag = l->sag;
  w4f off[2], left[2], along[2];
  w4i there[2];
  for (int k = 0; k < 2; k++) {
    const w4f on = (float)(first + 4 * k) - r->middle + (w4f){0, 1, 2, 3}, x = r->at + on * (r->by + on * r->bent), x2 = x * x;
    const w4f thin = r->bb - 4.0f * sag * sag * x2, s2 = 2.0f * (x2 + r->y * r->y) * w4_over(r->b + w4_sqrt(w4_max(thin, w4(0.0f)))), s = w4_sqrt(s2);
    along[k] = s, off[k] = units * (cosine * (sag * s2 - r->y) - sine * x), left[k] = (longs - s) * units;
    there[k] = (thin >= 0.0f) & (off[k] >= low * s) & (off[k] < high * s) & (x >= leftmost) & (x < rightmost);
  }
#ifdef __ARM_NEON
  const w8i kept = (w8i)vcombine_s16(vmovn_s32((int32x4_t)there[0]), vmovn_s32((int32x4_t)there[1]));
#else
  const w8i kept = EIGHT((int16_t)there[i / 4][i % 4]);
#endif
  return (struct near){w8_fixed(off[0] * (0.5f * parts), off[1] * (0.5f * parts), 1), w8_fixed(left[0] * (0.5f * lefts), left[1] * (0.5f * lefts), 1), kept, {along[0], along[1]}};
}

static __attribute__((noinline)) void end_by_the_curve(const struct frame *f, const struct end *e, int row, const int16_t range[2], struct light to) {
  if (range[0] > range[1]) return;
  const struct layer *l = f->layers + e->layer;
  const struct lying r = lying(l, row, range[0], range[1]);
  const float sine = f->of.sine[e->which], cosine = f->of.cosine[e->which], units = l->size * f->step;
  for (int first = range[0]; first <= range[1]; first += 8) {
    const struct near n = near(l, &r, units, sine, cosine, e->longs, e->low, e->high, e->left, e->right, first, e->last ? OFF : GLOW, e->last ? 128.0f : GLOW);
    const w8i there = n.there & (places <= w8(range[1] - first));
    if (!w8_some(there)) continue;
    if (e->last) {
      const w8i much = w8_fixed(0.35f + 0.65f / e->longs * n.along[0], 0.35f + 0.65f / e->longs * n.along[1], 15);
      add_eight(to.of + first, to.apart, w8_times(w8_times(faded(n.off), much), ending(n.left)) & there, e->glow);
      continue;
    }
    add_eight(to.of + first, to.apart, glowing(n.off, n.left) & there, e->glow);
    const w8i light = core(n.off, n.left) & there;
    if (w8_some(light)) add_eight(to.of + first, to.apart, light, e->core_light), add_eight(to.of + 3 * to.apart + first, to.apart, light, e->spark);
  }
}

// The light of the ends in a row; what shines without bound is three rows on
// from the rest.
void sonora_fiberoptic_shine(const struct frame *f, const struct end *ends, const int16_t (*rows)[2], struct seen *seen, int32_t row, struct light to) {
  paint_glows(glows_of(seen, row & 7), seen->glows[row & 7], to);
  paint_cores(cores_of(seen, row & 7), seen->cores[row & 7], to);
  const uint16_t *which = curved_of(seen, row & 7);
  for (int i = 0; i < seen->curved[row & 7]; i++) {
    const struct end *e = ends + which[i];
    end_by_the_curve(f, e, row, rows[e->rows + row - e->top], to);
  }
}

// --- about the foot ------------------------------------------------------------------

// There the threads are close together, and each point is asked which two of
// a layer it is between, as Sonora asks everywhere. `spots` has for each
// thread its angle, one over how long it is, and its color; `begins` and
// `manies` say which a layer begins with, and how many it has to half a round;
// and `near` is how far this goes from each layer's foot.
INLINE w4f w4_get(const float *from) { w4f x; memcpy(&x, from, 16); return x; }
INLINE void keep_four(int16_t to[4], w4f x) {
#ifdef __ARM_NEON
  vst1_s16(to, vqrshrn_n_s32(vcvtq_n_s32_f32((float32x4_t)x, 4), 4));
#else
  for (int i = 0; i < 4; i++) to[i] = s_bounded((int)s_floor(s_max(s_min(x[i], 4e4f), -4e4f) + 0.5f));
#endif
}
struct spot { float angle, over_long, none[2], color[4]; };
void sonora_fiberoptic_foot(const struct frame *f, const struct spot *spots, const int32_t *begins, const float *manies, float near, int32_t row, struct light to) {
  float low = 1e9f, high = -1e9f, hang = 0.0f;
  const float down = (float)row - f->layers[0].down, half = s_sqrt(near * near - down * down);
  if (near * near <= down * down) return;
  for (int i = 0; i < 6; i++) {
    const struct layer *l = f->layers + i;
    const float foot = l->across + l->size * unpushed_one(l, 0.0f, 0.0f);
    low = s_least(low, foot), high = s_greatest(high, foot), hang = s_greatest(hang, l->sag * near * near / l->size);
  }
  int first = (int)s_floor((low - half) * 0.25f) * 4, last = (int)s_ceil((high + half) * 0.25f) * 4;
  if (first < 0) first = 0;
  if (last > f->wide) last = (f->wide + 3) & ~3;
  if (first >= last) return;
  for (int c = 0; c < 3; c++) memset(to.of + c * to.apart + first, 0, 2 * (size_t)(last - first));
  // (None is let go down to the left, or straight down.)
  if (down > hang + 2.0f) first = (int)s_greatest((float)first, s_floor((low + 0.7f * down - 4.0f) * 0.25f) * 4.0f);
  for (int i = first; i < last; i += 4) {
    w4f sum[4] = {{0}, {0}, {0}, {0}};
    for (int n = 0; n < 6; n++) {
      const struct layer *l = f->layers + n;
      const float over = 1.0f / l->size, y = down * over, sag = l->sag, units = l->size * f->step, b = 1.0f + 2.0f * sag * y;
      const w4f q = ((float)i + (w4f){0, 1, 2, 3} - l->across) * over, x = q + l->breath * (q * q + y * y) + 0.012f * w4_sin(l->sway + 6.0f * q);
      const w4f far = x * x + y * y, root = w4_sqrt(w4_max(b * b - 4.0f * sag * sag * far, w4(0.0f)));
      const w4f s2 = w4_max(2.0f * far * w4_over(b + root), w4(0.00001f)), s = w4_sqrt(s2);
      const w4f angle = w4_atan2(sag * s2 - y, x), g = angle * (manies[n] / 3.14159265f);
      const w4i which = w4_whole(w4_floor(g)) - begins[n], wanted = angle >= -0.9f;
      if (!w4_some(wanted)) continue;
      int at[4];
      w4_apart(which, at, at + 1, at + 2, at + 3);
      const struct spot *of = spots + l->first;
      for (int k = 0; k < 4; k++) at[k] = at[k] < 0 ? 0 : at[k] > l->many - 2 ? l->many - 2 : at[k];
      for (int j = 0; j < 2; j++) {
        const struct spot *a = of + at[0] + j, *c = of + at[1] + j, *d = of + at[2] + j, *e = of + at[3] + j;
        const w4f off = (angle - (w4f){a->angle, c->angle, d->angle, e->angle}) * s * units;
        const w4f much = w4_of_bits(w4_bits(w4_exp(-2.0f * off * off) * (0.35f + 0.65f * s * (w4f){a->over_long, c->over_long, d->over_long, e->over_long})) & wanted);
        sum[0] += w4_get(a->color) * much[0], sum[1] += w4_get(c->color) * much[1], sum[2] += w4_get(d->color) * much[2], sum[3] += w4_get(e->color) * much[3];
      }
    }
    for (int k = 0; k < 4; k++) {
      int16_t color[4];
      keep_four(color, sum[k] * 16384.0f);
      for (int c = 0; c < 3; c++) to.of[c * to.apart + i + k] = color[c];
    }
  }
}

// --- finishing -----------------------------------------------------------------------

// The ground: how much of its light there is at every eighth point, and how
// that alone is shown there, in 128ths of a step, a row each. The light is left
// dark, for the next row.
void sonora_fiberoptic_finish(const uint8_t *shown, const struct bound *bound, const int16_t *ground, int32_t apart, const int16_t *dark, const int16_t *glow, struct light light, int32_t many, uint8_t *rgba) {
  const w4h glows = w4_halves(glow);
  const w8i none = {0};
  for (int k = 0; k < 6; k++) {
    int16_t *before = light.of + k * light.apart - MARGIN, *after = light.of + k * light.apart + many;
    w8_keep(before, none), w8_keep(before + 8, none), w8_keep(after, none), w8_keep(after + 8, none);
  }
  for (int i = 0; i < many; i += 8) {
    int16_t *at = light.of + i, *spark = at + 3 * light.apart;
    w8i col[3] = {w8_load(at), w8_load(at + light.apart), w8_load(at + 2 * light.apart)};
    const w8i sparks[3] = {w8_load(spark), w8_load(spark + light.apart), w8_load(spark + 2 * light.apart)};
    w8_keep(spark, none), w8_keep(spark + light.apart, none), w8_keep(spark + 2 * light.apart, none);
    w8_keep(at, none), w8_keep(at + light.apart, none), w8_keep(at + 2 * light.apart, none);
    if (!w8_some((col[0] | col[1] | col[2]) != 0)) {
      const w8i even[3] = {w8_eighth(ground + apart, i / 8), w8_eighth(ground + 2 * apart, i / 8), w8_eighth(ground + 3 * apart, i / 8)};
      w8_put_bytes(even, rgba + 4 * i);
      continue;
    }
    const w8i k = w8_eighth(ground, i / 8);
    col[0] = w8_more(col[0], w8(dark[0]) + w8_times_of(k, glows, 0)), col[1] = w8_more(col[1], w8(dark[1]) + w8_times_of(k, glows, 1)), col[2] = w8_more(col[2], w8(dark[2]) + w8_times_of(k, glows, 2));
    w8_put(shown, bound, col, sparks, rgba + 4 * i);
  }
}
