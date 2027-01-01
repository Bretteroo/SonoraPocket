// SPDX-License-Identifier: AGPL-3.0-only

//! Home: the rooms on a ring (ring.rs), as CR300 has them, and what the
//! ring shows, kept in step with the list beside it.

use super::*;
use crate::ring::{self, Middle, RingOf, View};

/// How long the wheel rests on a room before it is the room in hand
/// (CR300's SELECT_REST_MS).
pub(super) const SELECT_REST: f32 = 0.16;

/// The mark of the player's own settings on the ring.
pub(super) const SETTINGS_MARK: &str = "settings";

/// The mark of the scenes on the ring, once there are any.
pub(super) const SCENES_MARK: &str = "scenes";

/// The glyph of a mark that is a thing of the house, not a room.
fn house_glyph(mark: &str) -> Option<&'static str> {
    match mark {
        SETTINGS_MARK => Some("Gear"),
        SCENES_MARK => Some("Sparkle"),
        _ => None,
    }
}

impl App {
    /// Home is the ring, and it is on the screen.
    pub(crate) fn ring_shown(&self) -> bool {
        matches!(self.top(), Screen::List(l) if l.kind == Kind::Rooms)
    }

    pub(super) fn generation_of(&self, coordinator: &str) -> &str {
        self.state.households.iter().find(|h| h.zone_uuids.iter().any(|u| u == coordinator)).map_or("", |h| h.generation.as_str())
    }

    /// The same, and nothing where the house has only one of the two.
    pub(super) fn generation_beside(&self, coordinator: &str) -> &str {
        let mut all = self.state.households.iter().map(|h| h.generation.as_str());
        let first = all.next();
        if all.any(|other| Some(other) != first) { self.generation_of(coordinator) } else { "" }
    }

    /// Whether Home has two rings: S1 and S2 rooms are both in the house, and
    /// the owner has asked for it.
    pub(crate) fn rings_split(&self) -> bool {
        let mut speakers = self.state.groups.iter().filter(|g| g.coordinator != LOCAL_UUID && self.zone(&g.coordinator).is_some());
        self.settings.split_rings && speakers.next().is_some_and(|first| {
            let s2 = |g: &model::Group| self.generation_of(&g.coordinator) == "S2";
            speakers.any(|g| s2(g) != s2(first))
        })
    }

    /// The groups in the order Home lists them. With two rings, the player's
    /// own room first, then the S1 rooms, then the S2 rooms.
    pub(super) fn home_groups(&self) -> (Vec<&model::Group>, bool) {
        // Groups of two or more rooms come before the rooms playing alone.
        let known: Vec<&model::Group> = self.state.groups.iter().filter(|g| self.zone(&g.coordinator).is_some()).collect();
        let every: Vec<&model::Group> = known.iter().copied().filter(|g| g.members.len() > 1).chain(known.iter().copied().filter(|g| g.members.len() <= 1)).collect();
        let local = |g: &&model::Group| g.coordinator == LOCAL_UUID;
        if !self.settings.split_rings {
            return (self.by_name(every), false);
        }
        let s2 = |g: &&model::Group| self.generation_of(&g.coordinator) == "S2";
        if !self.rings_split() {
            return (every, false);
        }
        let mut order: Vec<&model::Group> = every.iter().copied().filter(local).collect();
        order.extend(every.iter().copied().filter(|g| !local(g) && !s2(g)));
        order.extend(every.iter().copied().filter(|g| !local(g) && s2(g)));
        (order, true)
    }

    /// One ring's rooms in the order of their names, whichever system each
    /// is of: the backend lists one system's rooms and then the other's.
    /// Groups stay ahead of rooms playing alone, and the player's own room
    /// stays where it was.
    fn by_name<'a>(&self, every: Vec<&'a model::Group>) -> Vec<&'a model::Group> {
        let key = |g: &&model::Group| (g.members.len() <= 1, natural_key(self.zone(&g.coordinator).map_or("", |z| z.name.as_str())));
        let mut speakers: Vec<&model::Group> = every.iter().copied().filter(|g| g.coordinator != LOCAL_UUID).collect();
        speakers.sort_by_cached_key(key);
        let mut speakers = speakers.into_iter();
        every.into_iter().map(|g| if g.coordinator == LOCAL_UUID { g } else { speakers.next().unwrap_or(g) }).collect()
    }

    /// The mark the wheel is on: its room's coordinator, or a thing of the
    /// house.
    fn ring_focus(&self) -> String {
        let Screen::List(list) = self.top() else { return String::new() };
        match list.focused().map(|e| &e.action) {
            Some(Action::Room(uuid)) => uuid.clone(),
            Some(Action::Open(Kind::Settings, _)) => SETTINGS_MARK.to_owned(),
            Some(Action::Open(Kind::Scenes, _)) => SCENES_MARK.to_owned(),
            _ => String::new(),
        }
    }

    /// The zone whose cover and volume the ring shows: the room the wheel
    /// is on, else the room in hand.
    pub(super) fn ring_zone(&self) -> Option<&Zone> {
        let focus = self.ring_focus();
        self.zone(&focus).or_else(|| house_glyph(&focus).is_none().then(|| self.controlled()).flatten())
    }

    /// What the ring shows now.
    pub(crate) fn ring_view(&self) -> View {
        let (groups, split) = self.home_groups();
        let mark = |g: &model::Group| {
            let zone = self.zone(&g.coordinator);
            ring::Mark {
                key: g.coordinator.clone(),
                rooms: g.members.len().max(1),
                playing: zone.is_some_and(|z| crate::now_lines::sounding(&z.transport)),
                glyph: None,
            }
        };
        // The things of the house after the rooms, as on the list: the
        // scenes once there are any, then the settings.
        let scenes = self.scenes.get("scenes").and_then(|v| v.as_array()).is_some_and(|s| !s.is_empty());
        let house: Vec<ring::Mark> = scenes
            .then_some(SCENES_MARK)
            .into_iter()
            .chain([SETTINGS_MARK])
            .map(|key| ring::Mark { key: key.to_owned(), rooms: 0, playing: false, glyph: house_glyph(key) })
            .collect();
        let rings = if split {
            let s2 = |g: &&&model::Group| self.generation_of(&g.coordinator) == "S2";
            let mut inner: Vec<ring::Mark> = groups.iter().filter(|g| !s2(g)).map(|g| mark(g)).collect();
            inner.extend(house);
            let outer = groups.iter().filter(|g| s2(g)).map(|g| mark(g)).collect();
            vec![RingOf { id: "S1", radius: ring::RING_IN, marks: inner }, RingOf { id: "S2", radius: ring::RING_OUT, marks: outer }]
        } else {
            let mut marks: Vec<ring::Mark> = groups.iter().map(|g| mark(g)).collect();
            marks.extend(house);
            vec![RingOf { id: "all", radius: ring::RING, marks }]
        };
        let shown = self.ring_focus();
        let zone = self.ring_zone();
        // A room with no music has the note, whatever cover its speaker still
        // names.
        let middle = match (house_glyph(&shown), zone) {
            (Some(glyph), _) => Middle::Glyph(glyph, 56.0),
            (_, Some(z)) if z.transport.source == "tv" => Middle::Glyph("Tv", crate::ring::TV),
            (_, Some(z)) if model::has_music(&z.transport) => Middle::Cover(self.cover_in(z)),
            _ => Middle::Glyph("Note", 56.0),
        };
        let level = house_glyph(&shown).is_none().then_some(zone).flatten().filter(|z| z.uuid != LOCAL_UUID).map(|z| {
            if z.group_members.len() > 1 {
                (z.group_volume, z.group_muted)
            } else {
                (z.volume, z.muted)
            }
        });
        View { rings, shown, middle, level }
    }

    /// Each tick while the ring is on the screen: turn it, ready its
    /// pictures, and hand over the room the wheel has rested on. True if
    /// the screen changed.
    pub(super) fn tick_ring(&mut self, dt: f32) -> bool {
        if !self.ring_shown() {
            return false;
        }
        let view = self.ring_view();
        // Dimmed, the halo holds still.
        let mut dirty = self.home.follow(&view, if self.dimmed { 0.0 } else { dt });
        dirty |= !self.dimmed && self.home.halo_due(&view).is_some_and(|due| due <= 0.0);
        let style = self.icon_colors();
        self.home.prepare(&view, &style, &mut self.images);
        // The room the wheel is turned to and rests on is the room in hand:
        // the volume keys and the status line go to it. A turn through the
        // list does not hand each one over on the way, nothing is handed over
        // while the speakers are still being looked for, and a list that
        // changes by itself never does it.
        if self.home_turned && self.wheel_run.2 >= SELECT_REST && !self.connecting_shown() && self.zone(&view.shown).is_some() {
            self.home_turned = false;
            if view.shown != self.room {
                self.set_room(view.shown);
                dirty = true;
            }
        }
        dirty
    }

    /// Where Back goes when it is held at Home: to the first row whose room
    /// or group plays. None if there is none, or the wheel is on it.
    fn row_that_plays(&self) -> Option<usize> {
        let Screen::List(list) = self.top() else { return None };
        list.entries.iter().position(|row| row.mark == Mark::Playing).filter(|at| *at != list.drum.focus())
    }

    /// Back held at Home would go nowhere. It does nothing at all then, so it
    /// is neither heard nor felt.
    pub(super) fn home_stays(&self) -> bool {
        self.ring_shown() && !self.locked && !self.reach_shown() && !self.connecting_shown() && self.row_that_plays().is_none()
    }

    /// Put the wheel on that row, with its room in hand from then on. The
    /// volume bar goes, since it was for the room before.
    pub(super) fn go_to_playing(&mut self) {
        let Some(at) = self.row_that_plays() else { return };
        let Some(Screen::List(list)) = self.stack.last_mut() else { return };
        let was = list.drum.focus();
        list.glide(at);
        let Some(Action::Room(uuid)) = list.focused().map(|row| row.action.clone()) else { return };
        if let Some(engine) = &mut self.motion {
            engine.pass(at as i32 - was as i32);
        }
        if self.controlled().is_none_or(|room| room.uuid != uuid) {
            self.set_room(uuid);
        }
        self.volume_shown = 0.0;
        self.dirty = true;
    }

    /// The cover the ring wants: the room in view's.
    pub(super) fn ring_art(&self) -> Vec<String> {
        if !self.ring_shown() || house_glyph(&self.ring_focus()).is_some() {
            return Vec::new();
        }
        match self.ring_zone() {
            Some(zone) if zone.transport.source != "tv" && model::has_music(&zone.transport) => self.covers_in_turn(zone),
            _ => Vec::new(),
        }
    }
}

/// A name's place in a list read by a person: letters without their case,
/// and a run of digits as its number, so Room 2 comes before Room 10.
fn natural_key(name: &str) -> Vec<(u64, String)> {
    let mut parts = Vec::new();
    let mut chars = name.chars().flat_map(char::to_lowercase).peekable();
    while let Some(&c) = chars.peek() {
        let digits = c.is_ascii_digit();
        let mut run = String::new();
        while let Some(&c) = chars.peek().filter(|c| c.is_ascii_digit() == digits) {
            run.push(c);
            chars.next();
        }
        parts.push(if digits { (run.parse().unwrap_or(u64::MAX), String::new()) } else { (u64::MAX, run) });
    }
    parts
}
