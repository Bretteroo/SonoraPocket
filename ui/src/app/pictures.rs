// SPDX-License-Identifier: AGPL-3.0-only

//! How far the pictures a page names have come, and when one that would not
//! come is asked for again (Sonora's Art.jsx). What stands in for it stays up
//! meanwhile.

use super::*;
use crate::image::{Arrival, Cover};

/// How long a picture that would not come is left before it is asked for
/// again, each time it fails. After the last it is given up on, until its
/// page is opened again.
const AGAIN: [f32; 4] = [3.0, 10.0, 30.0, 60.0];

/// The pictures that would not come.
#[derive(Default)]
pub(super) struct Failing {
    tries: HashMap<ImageId, Tries>,
    /// The page they were last asked for on.
    page: Option<u64>,
}

#[derive(Default)]
struct Tries {
    failed: usize,
    /// How long until it is asked for again; none once it is given up on.
    wait: Option<f32>,
    /// Asked for again, and not answered yet.
    asked: bool,
}

impl Failing {
    pub(super) fn failed(&mut self, id: ImageId) {
        let tries = self.tries.entry(id).or_default();
        tries.wait = AGAIN.get(tries.failed).copied();
        tries.failed += 1;
        tries.asked = false;
    }

    /// It came, or it is no longer kept.
    pub(super) fn forget(&mut self, id: ImageId) {
        self.tries.remove(&id);
    }

    /// The page that is shown. On another one than before, each is asked for
    /// anew, as soon as it is wanted there.
    pub(super) fn turn_to(&mut self, page: u64) {
        if self.page.replace(page) == Some(page) {
            return;
        }
        for tries in self.tries.values_mut() {
            (tries.failed, tries.wait) = (0, Some(0.0));
        }
    }

    /// Whether it is time to ask for this one again. It is taken as asked for
    /// then.
    pub(super) fn due(&mut self, id: ImageId) -> bool {
        let Some(tries) = self.tries.get_mut(&id) else { return false };
        let due = !tries.asked && tries.wait.is_some_and(|wait| wait <= 0.0);
        tries.asked |= due;
        due
    }

    /// Time has passed. True once one of them may be asked for again.
    pub(super) fn pass(&mut self, dt: f32) -> bool {
        let mut due = false;
        for tries in self.tries.values_mut().filter(|tries| !tries.asked) {
            if let Some(wait) = tries.wait.as_mut().filter(|wait| **wait > 0.0) {
                *wait -= dt;
                due |= *wait <= 0.0;
            }
        }
        due
    }

    /// How long until the next of them may be asked for again.
    pub(super) fn wake(&self) -> Option<f32> {
        self.tries.values().filter(|tries| !tries.asked).filter_map(|tries| tries.wait).filter(|wait| *wait > 0.0).min_by(f32::total_cmp)
    }
}

/// How long a cover takes to fade into the next (Sonora's crossfade.js), and
/// so does a highlight taken from it.
pub(super) const COVER_FADE: f32 = 0.45;

/// How long the best cover of a song may take before the next best is asked
/// for as well, to stand in for it.
const COVER_SLOW: f32 = 3.0;

/// The cover on the page. The last one stays until the next has come, and
/// then fades into it, as long as the room is the same.
#[derive(Default)]
pub(super) struct Covers {
    /// The room it is of; none where the page has something else there.
    room: Option<String>,
    shown: Arrival,
    /// The one it takes the place of, and how long that has left.
    before: Option<(Arrival, f32)>,
    /// The best one there is of what plays, and how long that has been on its
    /// way.
    best: Option<ImageId>,
    waited: f32,
}

/// What there is to show: the room, the best cover of what plays there with
/// whether that is on its way, and the one to show now.
struct Cue {
    room: String,
    best: Option<ImageId>,
    coming: bool,
    cover: Arrival,
}

impl Covers {
    pub(super) fn fading(&self) -> bool {
        self.before.is_some()
    }

    /// Whether the best one of what this room plays is slow to come.
    fn slow(&self, room: &str) -> bool {
        self.waited >= COVER_SLOW && self.room.as_deref() == Some(room)
    }

    /// How long until the best one is slow, while it is on its way.
    pub(super) fn wake(&self) -> Option<f32> {
        (self.waited > 0.0 && self.waited < COVER_SLOW).then_some(COVER_SLOW - self.waited)
    }

    /// The pictures it is drawn with.
    pub(super) fn ids(&self) -> impl Iterator<Item = ImageId> + use<> {
        [self.shown.here(), self.before.and_then(|before| before.0.here())].into_iter().flatten()
    }

    /// A step on; `seen` is false on a dark screen, where nothing fades. True
    /// if there is something to draw or to ask for.
    fn follow(&mut self, now: Option<Cue>, dt: f32, seen: bool) -> bool {
        let Some(Cue { room, best, coming, cover }) = now else {
            return std::mem::take(self).room.is_some();
        };
        if self.room.as_ref() != Some(&room) {
            *self = Covers { room: Some(room), shown: cover, best, ..Default::default() };
            return true;
        }
        let waited = if coming && self.best == best { self.waited + dt } else { 0.0 };
        let slow = waited >= COVER_SLOW && self.waited < COVER_SLOW;
        (self.best, self.waited) = (best, waited);
        let was = self.shown;
        if cover != Arrival::Coming && cover != was {
            // Into an empty place it comes at once.
            self.before = (seen && was != Arrival::Coming).then_some((was, COVER_FADE));
            self.shown = cover;
            return true;
        }
        let Some((_, left)) = &mut self.before else { return slow };
        *left -= dt;
        if *left <= 0.0 || !seen {
            self.before = None;
        }
        true
    }
}

impl App {
    /// How far the picture at a path has come.
    pub(crate) fn arrival(&self, path: &str) -> Arrival {
        let id = Self::art_id(path);
        match self.art.get(&id) {
            _ if self.images.contains(id) => Arrival::Here(id),
            Some((Art::Failed, _)) => Arrival::Failed,
            _ => Arrival::Coming,
        }
    }

    /// Of the pictures there are of one thing, the best first: those to ask
    /// for. The first that has not failed is one, and so is each before it,
    /// which is asked for again in its time.
    pub(super) fn in_turn(&self, paths: Vec<String>) -> Vec<String> {
        self.first_good(paths, 1)
    }

    /// The same up to so many that have not failed.
    fn first_good(&self, mut paths: Vec<String>, many: usize) -> Vec<String> {
        let good = paths.iter().enumerate().filter(|(_, path)| self.arrival(path) != Arrival::Failed).nth(many - 1);
        if let Some((last, _)) = good {
            paths.truncate(last + 1);
        }
        paths
    }

    /// The covers of what a room plays to ask for: the best, and the next one
    /// to stand in for it once it is slow.
    pub(super) fn covers_in_turn(&self, zone: &Zone) -> Vec<String> {
        self.first_good(self.cover_paths(zone), if self.covers.slow(&zone.uuid) { 2 } else { 1 })
    }

    /// The network or the backend is back: what failed without them is asked
    /// for again, and is on its way until then.
    pub(super) fn ask_for_pictures_again(&mut self) {
        self.art.retain(|_, (art, _)| *art != Art::Failed);
        self.failing = Default::default();
        self.covers.waited = 0.0;
    }

    /// The page in front, for what is said to be shown on it.
    pub(super) fn page_in_front(&self) -> u64 {
        match self.top() {
            Screen::List(list) => list.id,
            _ => u64::MAX,
        }
    }

    /// The picture Info & Options shows: the item's own or, where it names
    /// none, the one its service gives for it. None on the page about what
    /// plays, which has the cover.
    pub(super) fn info_picture(&self) -> Option<String> {
        let info = self.info.as_ref().filter(|info| !info.playing)?;
        let given = info.meta.get("art").and_then(|art| art.as_str()).unwrap_or("");
        let art = if info.art.is_empty() { given } else { info.art.as_str() };
        (!art.is_empty()).then(|| art_path(art, PREVIEW_ART))
    }

    /// The same as it is drawn, or that cover.
    pub(crate) fn info_art(&self) -> Cover {
        match &self.info {
            Some(info) if !info.playing => Cover { now: self.info_picture().map_or(Arrival::Failed, |path| self.arrival(&path)), before: None },
            _ => self.cover(),
        }
    }

    /// How far the cover of what a room plays has come. One there is none of
    /// has failed.
    fn cover_of(&self, zone: &Zone) -> Arrival {
        let mut covers = self.cover_paths(zone).into_iter().map(|path| self.arrival(&path)).filter(|cover| *cover != Arrival::Failed);
        match covers.next() {
            Some(Arrival::Coming) if self.covers.slow(&zone.uuid) => covers.find(|cover| cover.here().is_some()).unwrap_or(Arrival::Coming),
            best => best.unwrap_or(Arrival::Failed),
        }
    }

    /// The cover of what a room plays, as it is drawn.
    pub(super) fn cover_in(&self, zone: &Zone) -> Cover {
        if self.covers.room.as_ref() != Some(&zone.uuid) {
            return Cover { now: self.cover_of(zone), before: None };
        }
        // (CSS's ease-in-out, over the whole of its time.)
        let before = self.covers.before.map(|(cover, left)| (cover, 1.0 - crate::ease::ease_in_out(1.0 - left / COVER_FADE)));
        Cover { now: self.covers.shown, before }
    }

    /// The same for the room in hand.
    pub(crate) fn cover(&self) -> Cover {
        self.controlled().map_or(Cover { now: Arrival::Failed, before: None }, |zone| self.cover_in(zone))
    }

    /// Each tick: the cover on the page, at Home that of the room in view.
    pub(super) fn follow_covers(&mut self, dt: f32) -> bool {
        let zone = if self.ring_shown() { self.ring_zone().filter(|zone| model::has_music(&zone.transport)) } else { self.controlled() };
        let now = zone.filter(|zone| zone.transport.source != "tv").map(|zone| {
            let best = self.cover_paths(zone).into_iter().find(|path| self.arrival(path) != Arrival::Failed);
            let coming = best.as_ref().is_some_and(|path| self.arrival(path) == Arrival::Coming);
            Cue { room: zone.uuid.clone(), best: best.map(|path| Self::art_id(&path)), coming, cover: self.cover_of(zone) }
        });
        self.covers.follow(now, dt, !self.dimmed)
    }
}
