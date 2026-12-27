// SPDX-License-Identifier: AGPL-3.0-only

// The rows of silk (../src/pictures/silk.rs says how they are laid out). How
// steep the cloth is comes in 16384ths of straight up and down being one, across
// the folds and along them, which is as good as over the screen and down it.

#include "more.h"

// Across them: how far round a wave is at every eighth point, and how steep it is.
struct across { struct even turned; int16_t steep; };
struct silk {
  // Along the folds, place after place: how far each wave is pushed aside, in
  // 65536ths of a round, and how steeply it runs, as a part of one.
  const int16_t *turned[3], *steep[3];
  const int16_t *weave[2][2];
  // How much of its light each point keeps, if some don't keep all; and how
  // much there is there of the rings that go out from a cover, if any is.
  const int16_t *shade, *rings;
  struct across across[3];
  // In the dark, how much more where it is lit, where it is turned away, of the
  // sheen, and of the rings.
  int16_t colors[5][3];
  // How far the row is from one place along the folds to the next, and from one
  // row of the weave to the next.
  int16_t on, down;
};

void sonora_silk(const uint8_t *restrict shown, const struct bound *restrict bound, const struct silk *restrict s, int nodes, int16_t *restrict room, int n, uint8_t *restrict rgba) {
  // What the row's points go by, at every eighth of them.
  int16_t *const turned[3] = {room, room + nodes, room + 2 * nodes}, *const steep[3] = {room + 3 * nodes, room + 4 * nodes, room + 5 * nodes}, *const weave[2] = {room + 6 * nodes, room + 7 * nodes};
  for (int k = 0; k < 3; k++) {
    const struct even round = s->across[k].turned;
    const w8i by = w8_even_by(round);
    w8_rows_between(s->turned[k], s->turned[k] + 1, s->on, nodes, turned[k]);
    w8_rows_between(s->steep[k], s->steep[k] + 1, s->on, nodes, steep[k]);
    for (int e = 0; e < nodes; e += 8) w8_keep(turned[k] + e, w8_load(turned[k] + e) + w8_even(round, by, e));
  }
  for (int k = 0; k < 2; k++) w8_rows_between(s->weave[k][0], s->weave[k][1], s->down, nodes, weave[k]);

  const w8i whole = w8(32767), none[3] = {w8(0), w8(0), w8(0)};
  for (int e = 0; e < n / 8; e++, rgba += 32) {
    w8i across = w8_eighth(weave[0], e), along = w8_eighth(weave[1], e);
    for (int k = 0; k < 3; k++) {
      const w8i wave = w8_cosine(w8_eighth(turned[k], e));
      across += w8_times_by(wave, s->across[k].steep);
      along += w8_times(wave, w8_eighth(steep[k], e));
    }
    // One over how long a way is that goes so far aside for one up: by half of
    // that times itself.
    const w8i aside = w8_squared(across) + w8_squared(along), x = w8_more(aside, aside);
    const w8i up = w8(P15(0.99895)) - w8_times(x, w8(P15(0.94088)) - w8_times(x, w8(P15(0.95042)) - w8_by(x, 0.46906f)));
    // How much of the light it faces, and how nearly it throws that this way.
    const w8i lit = w8_times(up, w8(P14(0.6017)) + w8_by(across, 0.0679f) + w8_by(along, 0.7958f));
    const w8i to = w8_times(up, w8(P14(0.8949)) + w8_by(across, 0.03789f) + w8_by(along, 0.4446f)), face = w8_more(to, to);
    const w8i f2 = w8_times(face, face), f4 = w8_times(f2, f2), f8 = w8_times(f4, f4), f16 = w8_times(f8, f8), sheen = w8_times(w8_times(f16, f8), f2);
    const w8i much = w8_ease(w8_part(lit, 1638, 13926));
    const w8i gone = whole - up, edge = w8_greatest(w8_times(gone, w8(P15(0.0795)) + w8_times(gone, w8(32767) - w8_by(gone, 0.8539f))), w8(0));
    w8i col[3];
    for (int c = 0; c < 3; c++) {
      const w8i cloth = w8(s->colors[0][c]) + w8_times_by(much, s->colors[1][c]);
      col[c] = w8_more(cloth + w8_times(w8(s->colors[2][c]) - cloth, edge), w8_times_by(sheen, s->colors[3][c]));
      if (s->shade) col[c] = w8_times(col[c], w8_load(s->shade + 8 * e));
      if (s->rings) col[c] = w8_more(col[c], w8_times_by(w8_load(s->rings + 8 * e), s->colors[4][c]));
    }
    w8_put(shown, bound, col, none, rgba);
  }
}
