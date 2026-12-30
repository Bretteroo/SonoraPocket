// SPDX-License-Identifier: AGPL-3.0-only

//! The order the room's list plays in: which track has its turn after the
//! one playing, in the list's own order or a shuffled one, and what an edit
//! of the list leaves of those turns (after Sonora's localOut.js).

use std::collections::HashMap;

use crate::model::Item;

use super::Local;

impl Local {
    pub(super) fn shuffled(&self) -> bool {
        self.mode.starts_with("SHUFFLE")
    }

    /// 0 off, 1 the whole list, 2 one track, as `Transport::repeat`.
    pub(super) fn repeat(&self) -> u8 {
        match self.mode.as_str() {
            "REPEAT_ALL" | "SHUFFLE" => 1,
            "REPEAT_ONE" | "SHUFFLE_REPEAT_ONE" => 2,
            _ => 0,
        }
    }

    /// A number drawn from the room's own sequence, below `n`: xorshift, as
    /// no two draws need be alike, only unpredictable enough to listen to.
    pub(super) fn draw(&mut self, n: usize) -> usize {
        let mut x = self.seed | 1;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.seed = x;
        (x % n.max(1) as u64) as usize
    }

    fn mix(&mut self, mut places: Vec<usize>) -> Vec<usize> {
        for i in (1..places.len()).rev() {
            let other = self.draw(i + 1);
            places.swap(i, other);
        }
        places
    }

    /// Where a press goes on from: the track that is on its way, or else the
    /// one playing.
    pub(super) fn place(&self) -> Option<usize> {
        self.goes_to().or(self.index)
    }

    /// Draw an order for the list, the track playing first.
    pub(super) fn reshuffle(&mut self) {
        let playing = self.place().filter(|i| *i < self.queue.len());
        let rest = self.mix((0..self.queue.len()).filter(|i| Some(*i) != playing).collect());
        if self.after.is_some() {
            self.after = Some(rest.first().copied().unwrap_or(self.queue.len()));
        }
        self.order = playing.into_iter().chain(rest).collect();
    }

    /// The list plays in an order drawn for it.
    fn drawn(&self) -> bool {
        self.shuffled() && self.order.len() == self.queue.len()
    }

    pub(super) fn turns(&self) -> Vec<usize> {
        if self.drawn() { self.order.clone() } else { (0..self.queue.len()).collect() }
    }

    /// The first of the turns to come.
    fn coming(&self) -> Option<usize> {
        self.turn_after(self.place())
    }

    /// The turn after that of the track at `place`, which is one past the
    /// last at the end of the list. None where the room is nowhere in it.
    fn turn_after(&self, place: Option<usize>) -> Option<usize> {
        let count = self.queue.len();
        let turn = |place: usize| if self.drawn() { self.order.iter().position(|i| *i == place) } else { Some(place).filter(|p| *p < count) };
        match (place, self.after) {
            (Some(at), _) => turn(at).map(|turn| turn + 1),
            (None, Some(next)) => Some(turn(next).unwrap_or(count)),
            (None, None) => None,
        }
    }

    /// The list has somewhere to go from the track at `place`.
    pub(super) fn goes_on(&self, place: Option<usize>) -> bool {
        self.turn_after(place).is_some_and(|turn| turn < self.queue.len() || (self.repeat() == 1 && !self.queue.is_empty()))
    }

    /// The place of the track that comes after the one at `place`, where that
    /// is known: a shuffled list goes round in an order not drawn until then.
    pub(super) fn next_place(&self, place: Option<usize>) -> Option<usize> {
        let turn = self.turn_after(place)?;
        if turn < self.queue.len() {
            return Some(if self.drawn() { self.order[turn] } else { turn });
        }
        (self.repeat() == 1 && !self.drawn() && !self.queue.is_empty()).then_some(0)
    }

    /// The places the list goes to from here, those after the first for when
    /// that can't be played: on to its end, and round from its start where
    /// it repeats. A track repeated on itself comes again, unless the room
    /// is to `move_on` from it.
    pub(super) fn next_turns(&mut self, move_on: bool) -> Vec<usize> {
        if let Some(at) = self.place().filter(|_| self.repeat() == 2 && !move_on) {
            return vec![at];
        }
        let Some(from) = self.coming() else { return Vec::new() };
        let round = self.repeat() == 1;
        if round && self.drawn() && from >= self.queue.len() {
            // Round again in a new order, which does not open with the
            // track just played.
            self.order = self.mix((0..self.queue.len()).collect());
            if self.order.len() > 1 && Some(self.order[0]) == self.place() {
                let other = 1 + self.draw(self.order.len() - 1);
                self.order.swap(0, other);
            }
            return self.order.clone();
        }
        let mut before = self.turns();
        let mut next = before.split_off(from);
        if round {
            next.append(&mut before);
        }
        next
    }

    /// The places of the tracks that had their turn before the one playing,
    /// the last of them first.
    pub(super) fn previous_turns(&self) -> Vec<usize> {
        let mut turns = self.turns();
        let at = self.place().and_then(|at| turns.iter().position(|i| *i == at)).unwrap_or(0);
        turns.truncate(at);
        turns.reverse();
        turns
    }

    /// A track picked by hand takes the next turn of the shuffled order, and
    /// the tracks not yet played keep theirs, one that was still on its way
    /// included.
    pub(super) fn pull(&mut self, index: usize) {
        if !self.drawn() || self.index == Some(index) {
            return;
        }
        let Some(was) = self.order.iter().position(|i| *i == index) else { return };
        let to = self.turn_after(self.index).unwrap_or(0);
        self.order.remove(was);
        self.order.insert(if was < to { to - 1 } else { to }, index);
    }

    /// The backend has edited the list, and says where in it the last track
    /// played from it is, or, with `playing` false, the track before one that
    /// has been taken out of it.
    pub(super) fn edited(&mut self, rows: Vec<Item>, index: Option<i64>, playing: Option<bool>) {
        let place = |i: i64| usize::try_from(i).ok();
        let (index, after) = match (self.in_list, playing) {
            // Something else plays, or nothing.
            (false, _) => (None, None),
            (true, Some(false)) => (None, index.and_then(|i| place(i + 1))),
            (true, _) => (index.map_or(self.index, place), None),
        };
        self.relist(rows, index, after);
    }

    /// The list as it now is, with the track playing at `index`, or taken out
    /// of it from before the place `after`. A shuffled one keeps the turns of
    /// the tracks still in it. One put straight after the track playing has
    /// the next turn, and any other new one a turn at random among those to
    /// come.
    pub(super) fn relist(&mut self, rows: Vec<Item>, index: Option<usize>, after: Option<usize>) {
        let index = index.filter(|i| *i < rows.len());
        if let Some(row) = self.index.filter(|_| after.is_some()).and_then(|at| self.queue.get(at)) {
            self.apart = Some(row.clone());
        }
        if !self.shuffled() || self.order.is_empty() {
            (self.queue, self.index, self.after) = (rows, index, after);
            self.order.clear();
            if self.shuffled() {
                self.reshuffle();
            }
            return;
        }
        let mut past = self.turns();
        let mut ahead = past.split_off(self.turn_after(self.index).unwrap_or(0));
        let mut new = vec![true; rows.len()];
        if let Some(at) = index {
            new[at] = false;
        }
        {
            let (was, now) = (told_apart(&self.queue), told_apart(&rows));
            let places: HashMap<_, usize> = now.into_iter().enumerate().map(|(place, row)| (row, place)).collect();
            for turns in [&mut past, &mut ahead] {
                turns.retain(|i| Some(*i) != self.index);
                *turns = turns.iter().filter_map(|i| places.get(&was[*i]).copied()).filter(|place| std::mem::take(&mut new[*place])).collect();
            }
        }
        let straight = index.map(|at| at + 1).or(after).filter(|place| new.get(*place) == Some(&true));
        for place in (0..rows.len()).filter(|place| new[*place] && Some(*place) != straight) {
            let turn = self.draw(ahead.len() + 1);
            ahead.insert(turn, place);
        }
        if let Some(place) = straight {
            ahead.insert(0, place);
        }
        self.after = after.filter(|_| index.is_none()).map(|_| ahead.first().copied().unwrap_or(rows.len()));
        self.order = past.into_iter().chain(index).chain(ahead).collect();
        self.queue = rows;
        self.index = index;
    }
}

/// What finds each row of a list again once the list has been edited. The
/// same track twice is two rows, told apart by which of them it is.
fn told_apart(rows: &[Item]) -> Vec<(&str, &str, usize)> {
    let mut seen: HashMap<(&str, &str), usize> = HashMap::new();
    rows.iter()
        .map(|row| {
            let track = if row.uri.is_empty() { (row.title.as_str(), row.artist.as_str()) } else { (row.uri.as_str(), "") };
            let before = seen.entry(track).or_default();
            *before += 1;
            (track.0, track.1, *before)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn songs(titles: &str) -> Vec<Item> {
        titles.chars().map(|c| Item { title: c.to_string(), uri: format!("tr:{c}"), ..Item::default() }).collect()
    }

    fn list(titles: &str, mode: &str, playing: usize) -> Local {
        let mut local = Local { queue: songs(titles), index: Some(playing), in_list: true, mode: mode.to_owned(), seed: 7, ..Local::default() };
        if local.shuffled() {
            local.reshuffle();
        }
        local
    }

    /// The songs at these places.
    fn named(local: &Local, places: &[usize]) -> String {
        places.iter().map(|i| local.queue[*i].title.as_str()).collect()
    }

    fn sorted(mut places: Vec<usize>) -> Vec<usize> {
        places.sort_unstable();
        places
    }

    #[test]
    fn a_shuffled_list_goes_round_in_a_new_order_that_does_not_open_with_the_song_just_played() {
        for seed in 0..60 {
            let mut local = list("abcd", "SHUFFLE", 0);
            local.seed = seed;
            local.reshuffle();
            local.index = local.order.last().copied();
            assert_eq!(local.next_place(local.index), None, "not known until it is drawn");
            assert!(local.goes_on(local.index));
            let was = local.order.clone();
            let round = local.next_turns(false);
            assert_ne!(Some(round[0]), local.index, "{was:?}, then {round:?}");
            assert_eq!(sorted(round), [0, 1, 2, 3]);
        }
        // Not half as often as it plays on.
        let mut local = list("abcd", "SHUFFLE_NOREPEAT", 2);
        assert_eq!(local.next_turns(false).len(), 3);
        local.index = local.order.last().copied();
        assert!(!local.goes_on(local.index) && local.next_turns(false).is_empty());
    }

    #[test]
    fn an_edit_leaves_a_shuffled_list_its_turns() {
        for seed in 0..60 {
            let mut local = list("abcdefgh", "SHUFFLE_NOREPEAT", 3);
            local.seed = seed;
            local.reshuffle();
            local.index = Some(local.order[2]);
            let (before, after) = (named(&local, &local.order[..2]), named(&local, &local.order[3..]));
            let playing = named(&local, &[local.index.unwrap()]);
            let turns = |local: &Local| (named(local, &local.previous_turns()).chars().rev().collect::<String>(), named(local, &local.clone_next()));
            assert_eq!(turns(&local), (before.clone(), after.clone()));

            // Sorted the other way round, each still has its turn.
            let rows = songs("hgfedcba");
            let at = rows.iter().position(|row| row.title == playing);
            local.relist(rows, at, None);
            assert_eq!(turns(&local), (before.clone(), after.clone()));

            // One taken out, and one put straight after the song playing,
            // with another at the end.
            let out = after.chars().nth(1).unwrap();
            let mut rows: Vec<Item> = songs("hgfedcba").into_iter().filter(|row| row.title != out.to_string()).collect();
            let at = rows.iter().position(|row| row.title == playing).unwrap();
            rows.insert(at + 1, songs("x").remove(0));
            rows.extend(songs("y"));
            local.relist(rows, Some(at), None);
            let (was, next) = turns(&local);
            assert_eq!((was, next.chars().next()), (before, Some('x')));
            let kept: String = next.chars().filter(|c| !"xy".contains(*c)).collect();
            assert_eq!(kept, after.replace(out, ""));
            assert!(next.contains('y'));
        }
    }

    #[test]
    fn the_same_song_twice_has_two_turns() {
        let mut local = list("abab", "SHUFFLE_NOREPEAT", 0);
        let turns = local.order.clone();
        local.relist(songs("ababc"), Some(0), None);
        assert_eq!(local.order.iter().copied().filter(|i| *i < 4).collect::<Vec<_>>(), turns);
        assert_eq!(sorted(local.order.clone()), [0, 1, 2, 3, 4]);
    }

    #[test]
    fn a_song_picked_by_hand_takes_the_next_turn() {
        let mut local = list("abcdefgh", "SHUFFLE_NOREPEAT", 3);
        local.index = Some(local.order[2]);
        let (heard, last) = (local.order[0], local.order[7]);
        local.pull(last);
        assert_eq!((local.order[2], local.order[3]), (local.index.unwrap(), last));
        // One that had its turn has another.
        local.pull(heard);
        assert_eq!((local.order[1], local.order[2]), (local.index.unwrap(), heard));
        assert_eq!(sorted(local.order.clone()), (0..8).collect::<Vec<_>>());
    }

    impl Local {
        fn clone_next(&self) -> Vec<usize> {
            let turns = self.turns();
            self.coming().map_or(Vec::new(), |from| turns[from..].to_vec())
        }
    }
}
