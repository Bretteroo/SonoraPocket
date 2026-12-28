// SPDX-License-Identifier: AGPL-3.0-only

//! Volumes set here, shown until the speakers have caught up.
//!
//! A speaker reports each level as it gets there, so the reports of a turn
//! of the wheel come in while the wheel has already moved on. Shown as they
//! came they would pull the slider back, and the next step would be counted
//! from an old level. A level set here is therefore shown over the reports
//! until the speaker has taken it, which one with a poor connection can be
//! long about, and for a while after that. The rule, and the way a group's
//! rooms move along with it, are Sonora's (its `lib/store.jsx`). But a level
//! that a speaker did not take goes again at once, and so does a mute, which is
//! shown as soon as it is set too.

use super::*;

/// A level the speaker took is shown for this long at least, as reports of
/// the steps before it may still be on their way.
const HOLD: f32 = 1.5;
/// It is shown for this long at most, where the speakers settle on another.
const WAIT: f32 = 3.0;
/// The longest a level waits for its answer. The backend gives one well
/// before this, even for a speaker that says nothing.
const LOST: f32 = 60.0;
/// The speakers move a group's rooms from the levels they had when the
/// change began, and begin a new one after this long without any.
const TURN: f32 = 1.5;

#[derive(Default)]
pub(super) struct Levels {
    held: Vec<Held>,
    turn: Option<GroupTurn>,
    mutes: Vec<Muted>,
}

/// A mute set here, until it is answered: its command (path and body), and
/// what each of its rooms was before, by itself and as a group, where the
/// speakers have said nothing of that room since.
struct Muted {
    asked: (String, String),
    was: Vec<(String, bool, bool)>,
}

/// A level set here: a room's own, or its group's (`group`), which goes by
/// the group's leader.
struct Held {
    uuid: String,
    group: bool,
    level: i32,
    /// What the speakers last said it was.
    told: i32,
    /// The command that set it (its path and body), until that is answered.
    /// The rooms of a group have the group's.
    asked: Option<(String, String)>,
    /// Seconds since it was last set, or since it was taken.
    age: f32,
}

/// A group's volume being changed: what it was when that began, and what
/// each of its rooms was.
struct GroupTurn {
    leader: String,
    from: i32,
    rooms: Vec<(String, i32)>,
    /// Seconds since the last change.
    age: f32,
}

impl Held {
    fn over(&self) -> bool {
        match self.asked {
            Some(_) => self.age >= LOST,
            None => self.age >= WAIT || (self.age >= HOLD && self.told == self.level),
        }
    }
}

fn level_of(zone: &mut Zone, group: bool) -> &mut i32 {
    if group { &mut zone.group_volume } else { &mut zone.volume }
}

/// Where a room at `was` goes when its group goes from `from` to `level`: up,
/// it covers the same share of what it has left as the group does; down, it
/// keeps its share of the group's level.
fn moved(was: i32, from: i32, level: i32) -> i32 {
    let (was, from, level) = (was as f32, from as f32, level as f32);
    let to = if level < from {
        was * level / from
    } else if from < 100.0 {
        was + (100.0 - was) * (level - from) / (100.0 - from)
    } else {
        was
    };
    (to + 0.5).floor().clamp(0.0, 100.0) as i32
}

impl App {
    /// Set the volume of a room, or of a group by its leader, and show it.
    pub(super) fn set_level(&mut self, uuid: &str, group: bool, level: i32) {
        let body = if group { format!("{{\"level\":{level},\"group\":true}}") } else { format!("{{\"level\":{level}}}") };
        // This player's own room is at its new level at once.
        if uuid == LOCAL_UUID {
            return self.local_command("volume", &body);
        }
        let asked = (format!("/api/zones/{}/volume", encode(uuid)), body);
        if group {
            self.hold_rooms_of(uuid, level, &asked);
        }
        self.hold_one(uuid, group, level, &asked);
        self.post(asked.0, asked.1);
    }

    /// A volume or mute command was answered. A level set since then waits for
    /// an answer of its own.
    pub(super) fn level_answered(&mut self, path: &str, body: &str, taken: bool) {
        for held in self.levels.held.iter_mut().filter(|h| h.asked.as_ref().is_some_and(|(p, b)| p == path && b == body)) {
            held.asked = None;
            held.age = if taken { 0.0 } else { WAIT };
        }
        self.mute_answered(path, body, taken);
    }

    /// The player has slept since: what the speakers say is shown again.
    pub(super) fn let_go_levels(&mut self) {
        for held in &mut self.levels.held {
            (held.asked, held.age) = (None, WAIT);
        }
    }

    fn hold_one(&mut self, uuid: &str, group: bool, level: i32, asked: &(String, String)) {
        let Some(zone) = self.state.zones.iter_mut().find(|z| z.uuid == uuid) else { return };
        let told = std::mem::replace(level_of(zone, group), level);
        match self.levels.held.iter_mut().find(|h| h.uuid == uuid && h.group == group) {
            Some(held) => (held.level, held.asked, held.age) = (level, Some(asked.clone()), 0.0),
            None => self.levels.held.push(Held { uuid: uuid.to_owned(), group, level, told, asked: Some(asked.clone()), age: 0.0 }),
        }
    }

    /// Move the rooms of a group to where the speakers will put them.
    fn hold_rooms_of(&mut self, leader: &str, level: i32, asked: &(String, String)) {
        let Some(zone) = self.zone(leader) else { return };
        let from = zone.group_volume;
        let rooms: Vec<(String, i32)> = zone.group_members.iter().filter_map(|m| self.zone(m)).filter(|z| !z.fixed_output).map(|z| (z.uuid.clone(), z.volume)).collect();
        if rooms.len() < 2 {
            return;
        }
        let same = |t: &GroupTurn| t.leader == leader && t.age <= TURN && t.rooms.iter().map(|r| &r.0).eq(rooms.iter().map(|r| &r.0));
        let mut turn = match self.levels.turn.take().filter(same) {
            Some(turn) => turn,
            None => GroupTurn { leader: leader.to_owned(), from, rooms, age: 0.0 },
        };
        turn.age = 0.0;
        for (uuid, was) in &turn.rooms {
            self.hold_one(uuid, false, moved(*was, turn.from, level), asked);
        }
        self.levels.turn = Some(turn);
    }

    /// Mute a room, or a group by its leader, or let it be heard again, and
    /// show it.
    pub(super) fn set_mute(&mut self, uuid: &str, group: bool, muted: bool) {
        // This player's own room mutes itself.
        if uuid == LOCAL_UUID {
            self.local_command("mute", &format!("{{\"muted\":{muted}}}"));
            return self.refresh(|_| false);
        }
        let members = self.zone(uuid).filter(|_| group).map(|z| z.group_members.clone()).unwrap_or_default();
        let mut was = Vec::new();
        for zone in self.state.zones.iter_mut().filter(|z| z.uuid == uuid || members.contains(&z.uuid)) {
            was.push((zone.uuid.clone(), zone.muted, zone.group_muted));
            zone.muted = muted;
            zone.group_muted = if group { muted } else { zone.group_muted };
        }
        let asked = (format!("/api/zones/{}/mute", encode(uuid)), format!("{{\"muted\":{muted},\"group\":{group}}}"));
        self.levels.mutes.push(Muted { asked: asked.clone(), was });
        self.post(asked.0, asked.1);
        self.refresh(|_| false);
    }

    /// A mute was answered. Where the speakers did not take it, the rooms are
    /// shown as they were before it, but for one set again since then.
    fn mute_answered(&mut self, path: &str, body: &str, taken: bool) {
        let Some(at) = self.levels.mutes.iter().position(|m| m.asked.0 == path && m.asked.1 == body) else { return };
        let was = self.levels.mutes.remove(at).was;
        if taken {
            return;
        }
        for room in was {
            let mut since = self.levels.mutes[at..].iter_mut().flat_map(|m| &mut m.was);
            if let Some(later) = since.find(|(uuid, ..)| *uuid == room.0) {
                *later = room;
            } else if let Some(zone) = self.state.zones.iter_mut().find(|z| z.uuid == room.0) {
                (zone.muted, zone.group_muted) = (room.1, room.2);
            }
        }
        self.refresh(|_| false);
    }

    /// The speakers' word on one room has come in, or on all of them: keep
    /// it for later, and go on showing what was set here.
    pub(super) fn keep_levels(&mut self, of: Option<&str>) {
        for muted in &mut self.levels.mutes {
            muted.was.retain(|(room, ..)| of.is_some_and(|uuid| room != uuid));
        }
        for held in self.levels.held.iter_mut().filter(|h| of.is_none_or(|uuid| h.uuid == uuid)) {
            if let Some(zone) = self.state.zones.iter_mut().find(|z| z.uuid == held.uuid) {
                held.told = std::mem::replace(level_of(zone, held.group), held.level);
            }
        }
    }

    /// Count `dt` seconds toward the speakers' own levels. True if one of
    /// them changed what is shown.
    pub(super) fn tick_levels(&mut self, dt: f32) -> bool {
        if let Some(turn) = &mut self.levels.turn {
            turn.age += dt;
        }
        for held in &mut self.levels.held {
            held.age += dt;
        }
        let (over, held): (Vec<Held>, Vec<Held>) = std::mem::take(&mut self.levels.held).into_iter().partition(Held::over);
        self.levels.held = held;
        let mut changed = false;
        for held in over.iter().filter(|h| h.told != h.level) {
            if let Some(zone) = self.state.zones.iter_mut().find(|z| z.uuid == held.uuid) {
                *level_of(zone, held.group) = held.told;
                changed = true;
            }
        }
        if changed {
            self.refresh(|_| false);
        }
        changed
    }

    /// Seconds until a level held may be over.
    pub(super) fn levels_wake(&self) -> Option<f32> {
        let left = |h: &Held| match h.asked {
            Some(_) => LOST - h.age,
            None if h.age < HOLD => HOLD - h.age,
            None => WAIT - h.age,
        };
        self.levels.held.iter().map(left).min_by(f32::total_cmp)
    }
}

#[cfg(test)]
mod tests {
    use super::moved;

    #[test]
    fn a_room_moves_by_its_share_of_the_groups_change() {
        assert_eq!(moved(30, 27, 27), 30);
        assert_eq!(moved(30, 27, 100), 100, "all the way up together");
        assert_eq!(moved(30, 27, 0), 0, "and down");
        assert_eq!(moved(0, 20, 60), 50);
        assert_eq!(moved(40, 80, 40), 20);
        assert_eq!(moved(90, 100, 100), 90);
        assert_eq!(moved(7, 0, 0), 7, "a group at nothing already");
    }
}
