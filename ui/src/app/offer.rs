// SPDX-License-Identifier: AGPL-3.0-only

//! The offer of a new version of this app: a page that opens by itself, over
//! whatever is in front, and that can install it.
//!
//! Nobody asked for the page, so a press meant for what it covers must not
//! answer it. It waits until the keys have been left alone for a while, and
//! takes no answer until it has been in sight for a moment. The question
//! about usage statistics (`usage.rs`) comes up under the same guard.
//!
//! Not Now is an answer until the next look on schedule, which offers the
//! version again. The host starts its week to that look once `offer_open`
//! says there is nothing left to answer, so a player that is restarted
//! before then looks again, and the offer is not lost.

use super::*;

/// Seconds the keys are left alone before an offer comes up.
pub(super) const QUIET: f32 = 5.0;
/// Seconds an offer is in sight before it takes an answer.
const SEEN: f32 = 1.0;
/// The most that one tick adds to that. Lighting a dark screen can hold the
/// first frame for half a second, in which nothing is in sight yet.
const SEEN_STEP: f32 = 0.1;

pub(super) struct Offer {
    /// The newest version offered.
    version: String,
    /// Its offer is yet to come up.
    waiting: bool,
    /// Seconds since a key was pressed or the screen came on.
    untouched: f32,
    /// Seconds the offer has been in front on a lit screen, once it is.
    seen: Option<f32>,
}

impl Default for Offer {
    fn default() -> Offer {
        // A player just started has been left alone.
        Offer { version: String::new(), waiting: false, untouched: QUIET, seen: None }
    }
}

impl App {
    /// The host's news about updating the app.
    pub fn set_update(&mut self, update: Update) {
        // A look that got no answer takes back nothing an earlier one found.
        if matches!((&self.update, &update), (Update::Available(_), Update::Failed(_))) {
            return;
        }
        if let Update::Available(version) = &update {
            if *version != self.offer.version {
                self.offer.version = version.clone();
                self.offer.waiting = true;
            }
        }
        if update == self.update {
            return;
        }
        if matches!((&self.update, &update), (Update::Working(_), Update::Failed(_))) {
            self.usage_note(usage::FAILED);
        }
        self.update = update;
        // The offer goes once there is nothing left to offer or to follow.
        if !matches!(self.update, Update::Available(_) | Update::Working(_) | Update::Failed(_)) && self.offer_in_front() {
            self.pop();
        }
        self.refresh(|_| false);
    }

    /// A look on schedule is about to be made: what it finds is offered,
    /// turned down before or not.
    pub fn offer_again(&mut self) {
        self.offer.version.clear();
    }

    /// A version found has not been answered: its offer waits, or is up.
    pub fn offer_open(&self) -> bool {
        self.offer.waiting || self.stack.iter().any(|s| matches!(s, Screen::List(l) if l.kind == Kind::UpdateOffer))
    }

    /// A key was pressed, or the screen came on for someone.
    pub(super) fn touched(&mut self) {
        self.offer.untouched = 0.0;
    }

    /// The offer is in front, but not for long enough that a press can be an
    /// answer to it.
    pub(super) fn offer_unseen(&self) -> bool {
        self.unasked_in_front() && self.offer.seen.is_none_or(|s| s < SEEN)
    }

    /// A page that opened by itself is in front.
    fn unasked_in_front(&self) -> bool {
        matches!(self.top(), Screen::List(l) if matches!(l.kind, Kind::UpdateOffer | Kind::UsageAsk))
    }

    fn offer_in_front(&self) -> bool {
        matches!(self.top(), Screen::List(l) if l.kind == Kind::UpdateOffer)
    }

    /// Nothing would be cut short by an offer: no game, keyboard or slider
    /// is in front, no question is being answered, no alarm sounds, the keys
    /// are not locked, the speakers are not being waited for, and Now Playing
    /// is not being kept on the screen, dimmed, which goes dark with any other
    /// page on it.
    pub(super) fn offer_fits(&self) -> bool {
        let busy = matches!(self.top(), Screen::Game | Screen::Entry(_) | Screen::Slider(_) | Screen::Picker(_)) || self.usage_asking();
        let kept = self.shade(self.offer.untouched) == Shade::Dim;
        !busy && !kept && !self.locked && self.reaches() && self.ringing().is_none()
    }

    /// Bring the offer up once it is due, and count how long it has been in
    /// sight.
    pub(super) fn tick_offer(&mut self, real_dt: f32) -> bool {
        self.offer.untouched += real_dt;
        // The tick that first finds it in sight holds the wait before it.
        self.offer.seen = (self.unasked_in_front() && !self.dimmed).then(|| self.offer.seen.map_or(0.0, |s| s + real_dt.min(SEEN_STEP)));
        if self.tick_usage(real_dt, self.offer.untouched) {
            return true;
        }
        if !self.offer.waiting || !matches!(self.update, Update::Available(_)) {
            // It may still come up after a look that is under way.
            self.offer.waiting &= matches!(self.update, Update::Checking);
            return false;
        }
        // The Updates page has shown it already.
        if self.stack.iter().any(|s| matches!(s, Screen::List(l) if matches!(l.kind, Kind::Updates | Kind::UpdateOffer))) {
            self.offer.waiting = false;
            return false;
        }
        if self.offer.untouched < QUIET || !self.offer_fits() {
            return false;
        }
        self.offer.waiting = false;
        self.push(Kind::UpdateOffer, self.t(Key::UpdateTitle).to_owned(), None);
        true
    }

    /// Seconds until `tick_offer` has something to do.
    pub(super) fn offer_wake(&self) -> Option<f32> {
        if self.offer_unseen() && !self.dimmed {
            return Some(self.offer.seen.map_or(0.01, |s| (SEEN - s).clamp(0.01, SEEN_STEP)));
        }
        let due = self.offer.waiting && matches!(self.update, Update::Available(_)) && self.offer_fits();
        due.then(|| (QUIET - self.offer.untouched).max(0.01)).or_else(|| self.usage_wake(self.offer.untouched))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Event;
    use crate::sample;

    /// The app with its rooms, and nothing else going on.
    fn app() -> App {
        let mut app = App::new(Settings { haptics: "off".into(), ..Default::default() }, crate::device::TEST);
        app.skip_boot();
        app.event(Event::Online(true));
        app.event(Event::Snapshot(Box::new(sample::state())));
        app.tick(0.0);
        app.take_host_actions();
        app
    }

    fn found(app: &mut App) {
        app.set_update(Update::Available("9.9.9".into()));
    }

    /// Long enough in sight to be read.
    fn look(app: &mut App) {
        for _ in 0..12 {
            app.tick(SEEN_STEP);
        }
    }

    fn installs(app: &mut App) -> bool {
        app.take_host_actions().contains(&HostAction::InstallUpdate)
    }

    #[test]
    fn an_offer_waits_until_the_keys_are_left_alone() {
        let mut app = app();
        app.input(Input::WheelClockwise);
        found(&mut app);
        app.tick(QUIET - 1.0);
        assert!(!app.offer_in_front() && app.offer_open(), "waiting");
        assert!(app.offer_wake().is_some_and(|t| t <= 1.0), "the host is told when to come back");
        // Another turn of the wheel starts the wait again.
        app.input(Input::WheelClockwise);
        app.tick(QUIET - 0.1);
        assert!(!app.offer_in_front());
        app.tick(0.2);
        assert!(app.offer_in_front());
    }

    #[test]
    fn a_press_meant_for_the_page_under_an_offer_is_no_answer_to_it() {
        let mut app = app();
        found(&mut app);
        app.tick(0.0);
        assert!(app.offer_in_front());
        for key in [Input::Select, Input::Menu, Input::Back, Input::Home] {
            app.input(key);
            app.tick(0.1);
            assert!(app.offer_in_front() && !installs(&mut app), "{key:?} came too soon to be meant for it");
        }
        assert!(app.offer_wake().is_some_and(|t| t <= SEEN));
        look(&mut app);
        assert_eq!(app.offer_wake(), None, "nothing more to wait for");
        app.input(Input::Select);
        assert!(installs(&mut app));
        assert!(!app.offer_open());
    }

    #[test]
    fn an_offer_found_in_the_dark_is_there_when_the_screen_comes_on_but_takes_no_hasty_answer() {
        let mut app = app();
        app.set_dimmed(true);
        found(&mut app);
        app.tick(1.0);
        assert!(app.offer_in_front());
        assert_eq!(app.offer_wake(), None, "nothing to do until someone looks");
        app.tick(3600.0);
        // OK lights the screen, whose first frame takes a while; a second
        // press right after is out of habit.
        app.set_dimmed(false);
        app.tick(1.0);
        app.tick(1.0);
        app.input(Input::Select);
        assert!(app.offer_in_front() && !installs(&mut app));
        look(&mut app);
        app.input(Input::Select);
        assert!(installs(&mut app));
    }

    #[test]
    fn an_offer_found_as_the_screen_comes_on_waits_like_any_other() {
        let mut app = app();
        app.set_dimmed(true);
        app.tick(3600.0);
        app.set_dimmed(false);
        found(&mut app);
        app.tick(0.1);
        assert!(!app.offer_in_front(), "someone has just picked the player up");
        app.tick(QUIET);
        assert!(app.offer_in_front());
    }

    #[test]
    fn an_offer_does_not_come_over_an_alarm_or_the_lock() {
        let mut app = app();
        let zone = app.zones().iter().find(|z| z.is_coordinator).unwrap().clone();
        let mut sounding = zone.clone();
        sounding.transport.alarm_running = true;
        app.event(Event::Zone(Box::new(sounding)));
        found(&mut app);
        app.tick(60.0);
        assert!(!app.offer_in_front(), "Snooze and Stop stay in reach");
        assert_eq!(app.offer_wake(), None);
        // It stops, but the keys are locked.
        app.event(Event::Zone(Box::new(zone)));
        app.locked = true;
        app.tick(60.0);
        assert!(!app.offer_in_front());
        app.locked = false;
        app.tick(0.0);
        assert!(app.offer_in_front());
    }

    #[test]
    fn an_offer_leaves_a_now_playing_kept_on_the_screen_alone() {
        let mut app = app();
        app.settings_mut().keep_now = 7200;
        let playing = app.zones().iter().find(|z| z.is_coordinator && z.transport.is_playing).unwrap().uuid.clone();
        app.set_room(playing);
        app.stack.push(Screen::Now);
        app.tick(0.0);
        let idle = 3600.0;
        assert_eq!(app.shade(idle), Shade::Dim);
        app.set_dimmed(true);
        found(&mut app);
        app.tick(idle);
        assert!(!app.offer_in_front() && app.offer_open());
        assert_eq!(app.shade(idle), Shade::Dim, "the screen stays on");
        // Someone picks the player up: it comes once they have rested.
        app.set_dimmed(false);
        app.tick(0.1);
        assert!(!app.offer_in_front());
        app.tick(QUIET);
        assert!(app.offer_in_front());
    }

    #[test]
    fn not_now_holds_until_the_next_look_on_schedule() {
        let mut app = app();
        found(&mut app);
        app.tick(0.0);
        look(&mut app);
        app.input(Input::Back);
        assert!(!app.offer_open(), "answered");
        // Found again by hand, it is not offered again.
        app.set_update(Update::Checking);
        found(&mut app);
        app.tick(60.0);
        assert!(!app.offer_open());
        // Found again a week later, it is, though nothing else has changed.
        app.offer_again();
        found(&mut app);
        app.tick(60.0);
        assert!(app.offer_in_front());
        // A look made while it is still up adds no second one.
        let depth = app.stack.len();
        app.offer_again();
        found(&mut app);
        app.tick(60.0);
        assert_eq!(app.stack.len(), depth);
    }

    #[test]
    fn a_look_that_fails_takes_no_offer_away() {
        let mut app = app();
        found(&mut app);
        app.tick(0.0);
        app.set_update(Update::Failed(UNREACHED.into()));
        app.tick(0.0);
        assert_eq!(app.row_titles()[1], "Update", "still offered, not told of a server out of reach");
        look(&mut app);
        app.input(Input::Select);
        assert!(installs(&mut app));
        // An install that fails is told.
        app.set_update(Update::Failed(NO_ROOM.into()));
        assert_eq!(app.update, Update::Failed(NO_ROOM.into()));
    }

    #[test]
    fn an_offer_seen_on_the_updates_page_is_not_made_again() {
        let mut app = app();
        app.act(Action::Open(Kind::Updates, "Online Updates".into()), Kind::Settings);
        found(&mut app);
        app.tick(60.0);
        assert!(!app.offer_open());
        app.input(Input::Back);
        app.tick(60.0);
        assert!(!app.offer_open());
    }
}
