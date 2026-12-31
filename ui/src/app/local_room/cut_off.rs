// SPDX-License-Identifier: AGPL-3.0-only

//! What was cut off goes on by itself: a song from where it was, a station
//! with what it sends by then, and a list with its next song (after Sonora's
//! localOut.js).
//!
//! A failure says nothing of a song while the player is off its network. So
//! the network is looked at first, and without one the room waits for it.
//! With one, the address is gone back to, where the host has not done that by
//! itself, and then the source is asked for a new one. Each is done once, and
//! only then is anyone told.

use super::*;

/// The look at the network is not waited for longer than this, in seconds.
const SEEN_WITHIN: f32 = 2.0;
/// The room waits this long to go on by itself. After that it keeps its place
/// for Play: nothing should begin in a pocket long after.
const WAITS_FOR: f32 = 180.0;
/// A backend that is not there is asked again this often.
const ASKS_EVERY: f32 = 2.0;
/// What nobody pressed for is asked for once more this long after it was
/// refused, since the network may have been gone for a moment.
const ASKS_TWICE: f32 = 3.0;
/// Played on this many seconds past where it was cut off, a song or a station
/// has all of its chances again.
const PAST: f32 = 10.0;
/// With nothing to be heard for this long, the network is looked at.
const SILENT_FOR: f32 = 1.0;
/// A connection that has given nothing for this long is as good as gone.
const STALLED_FOR: f32 = 8.0;

/// How the host is getting on with what the room has.
#[derive(Default)]
pub(super) struct Host {
    /// It was good once: something of it has been heard, or it was taken up
    /// after a pause.
    pub good: bool,
    /// Where in it the host was last told to begin.
    from: f32,
    /// It gave out partway, which the host says before the end that this makes
    /// of it. With whether going back to its address may help.
    broke: Option<bool>,
    /// Nothing is heard for the moment, though it plays.
    silent: bool,
    /// What has been done for it since it was cut off: its address gone back
    /// to, or a station's next one tried (1), or its source asked for another
    /// (2).
    tried: u8,
    /// It came to its end, and what follows it could not be asked for. Play
    /// goes on to that.
    pub over: bool,
}

impl Host {
    /// Where in it the host was last told to begin.
    pub fn from(&self) -> f32 {
        self.from
    }

    /// Something of it is heard, which has got to `position`.
    pub fn sounds(&self, position: f32) -> bool {
        !self.silent && position > self.from
    }
}

/// What was cut off, and what the room waits for before it goes on.
pub(super) struct Cut {
    what: What,
    until: Until,
}

enum What {
    /// The sound of what the room has. With whether going back to its address
    /// may help.
    Sound(bool),
    /// The answer to the question about what to play (`Local::question`).
    Answer(u64, Result<String, String>),
}

#[derive(Clone, Copy)]
enum Until {
    /// The look at the network with this number is taken, which says whether
    /// the player is on it. With the seconds it has been waited for.
    Seen(u32, f32),
    /// The player is back on its network.
    Back,
    /// So many seconds have gone by.
    Later(f32),
}

impl Local {
    /// The sound is cut off, and the room is to go on with it by itself.
    pub(super) fn cut_short(&self) -> bool {
        matches!(&self.cut, Some(Cut { what: What::Sound(_), .. }))
    }

    /// The host has nothing of it any more, and it keeps its place.
    pub(super) fn cut_out(&mut self) {
        self.put_down();
        self.lost = true;
    }

    /// Nothing is waited for any more, nor an answer that was to be asked for
    /// again.
    pub(super) fn waits_no_more(&mut self) {
        if let Some(What::Answer(token, _)) = self.cut.take().map(|cut| cut.what) {
            self.tokens.remove(&token);
            self.steps.remove(&token);
        }
        self.waited = 0.0;
    }

    /// Paused: what was cut off waits for Play.
    pub(super) fn rests(&mut self) {
        let Some(What::Sound(again)) = self.cut.take_if(|cut| matches!(cut.what, What::Sound(_))).map(|cut| cut.what) else { return };
        // Where its last seconds are still heard, it is seen to after them.
        self.host.broke = self.playing.then_some(again);
    }

    /// It gave out partway, which its end is about to say.
    pub(super) fn gave_out(&self) -> bool {
        self.host.broke.is_some()
    }

    /// The host goes on to the next address of the same station. Where the one
    /// before was good and has `failed`, that is in place of going back to it.
    pub(super) fn next_begins(&mut self, failed: bool) {
        let Host { good, tried, .. } = self.host;
        self.host = Host { good, tried: if failed && good { tried.max(1) } else { tried }, ..Host::default() };
    }

    /// The host is given something else to play, or the same `anew`.
    pub(super) fn begins(&mut self, anew: bool) {
        self.host = Host { good: anew, tried: if anew { 2 } else { 0 }, ..Host::default() };
    }

    /// It begins at this place, and not at its top.
    pub(super) fn begins_at(&mut self, seconds: f32) {
        self.host.from = seconds;
    }

    /// The owner has moved to this place in it.
    pub(super) fn moves_to(&mut self, seconds: f32) {
        self.host = Host { good: self.host.good, from: seconds, ..Host::default() };
        if self.held && self.cut_short() {
            self.cut = None;
        }
    }

    /// The host has got this far.
    pub(super) fn heard_to(&mut self, position: f32) {
        if position <= self.host.from {
            return;
        }
        (self.host.good, self.host.silent) = (true, false);
        (self.failures, self.waited) = (0, 0.0);
        // (What comes before a station says nothing of the station.)
        if position > self.host.from + PAST && self.rest.is_empty() {
            self.host.tried = 0;
        }
    }

    /// `token` asks what the room is to play next, or once more what it has.
    /// (Not what is to begin under the end of a song: that is asked for again
    /// after it.)
    fn asks_what(&self, token: u64) -> bool {
        let plays = match self.tokens.get(&token) {
            Some(Ask::Stream) => true,
            Some(Ask::Rebuilt) => self.then.iter().any(|asked| asked.step.goes()),
            _ => false,
        };
        plays && self.question.as_ref().is_some_and(|(asked, _)| *asked == token) && self.awaited.as_ref().is_some_and(|awaited| !awaited.early || awaited.over)
    }
}

impl App {
    /// What plays has a length, and so a place to go back to. (A station's song
    /// may have one that only the host knows.)
    pub(super) fn local_timed(&self) -> bool {
        let measured = self.local.as_ref().is_some_and(|local| local.program.is_some() && local.measured > 0.0);
        measured || self.zone(LOCAL_UUID).and_then(|zone| model::parse_time(&zone.transport.track_duration)).is_some_and(|length| length > 0.0)
    }

    /// The host is about to say that what plays is over, or that only its last
    /// seconds are left, because it gave out partway and could not be taken up
    /// again. `spent`: going back to its address is of no use.
    pub fn local_broke(&mut self, spent: bool) {
        if let Some(local) = &mut self.local {
            local.host.broke = Some(!spent);
        }
    }

    /// What plays has had nothing to be heard for so many seconds. `begun`:
    /// something of it was heard since the host was last told to fetch it.
    /// `live`: it is a playlist without an end, and the host goes on asking for
    /// its next piece by itself.
    pub fn local_dry(&mut self, seconds: f32, begun: bool, live: bool) {
        let off = self.off_wifi();
        let Some(local) = self.local.as_mut().filter(|local| local.playing && seconds >= SILENT_FOR) else { return };
        if !std::mem::replace(&mut local.host.silent, true) && self.wifi_known && !off {
            self.look_at_wifi();
        }
        let Some(local) = self.local.as_mut().filter(|local| local.cut.is_none() && local.awaited.is_none()) else { return };
        if off {
            local.cut_out();
            local.out.push(LocalOut::Stop);
            local.cut = Some(Cut { what: What::Sound(true), until: Until::Back });
            self.local_mark(None);
        } else if begun && !live && seconds >= STALLED_FOR {
            local.cut_out();
            local.out.push(LocalOut::Stop);
            self.local_gave_out(true);
        }
    }

    /// What plays has come to its end. True if it is for the room to go on
    /// from by itself: it `failed`, or gave out partway.
    pub(super) fn local_failed(&mut self, failed: bool) -> bool {
        let timed = self.local_timed();
        let Some(local) = &mut self.local else { return false };
        let broke = local.host.broke.take();
        // It is seen to already, and its last seconds have been heard.
        if local.cut_short() {
            local.cut_out();
            self.local_mark(None);
            return true;
        }
        if !(failed || broke.is_some()) || local.awaited.is_some() {
            return false;
        }
        // The host goes back by itself to what has a length, and a station's
        // own song gives way to the next.
        let again = !timed && !local.station && broke.unwrap_or(true);
        local.cut_out();
        self.local_cut_off(What::Sound(again));
        true
    }

    /// Only the last seconds of what plays are left to be heard. True if that
    /// is because it gave out: then it is seen to under them.
    pub(super) fn local_gives_out(&mut self) -> bool {
        let Some(local) = self.local.as_mut().filter(|local| local.playing && local.awaited.is_none()) else { return false };
        if local.host.broke.take().is_none() {
            return false;
        }
        self.local_cut_off(What::Sound(false));
        true
    }

    /// Something has failed. Whether that is the network's doing is found out
    /// first, where there is one that the player can lose.
    fn local_cut_off(&mut self, what: What) {
        let until = if self.off_wifi() {
            Until::Back
        } else {
            Until::Seen(if self.wifi_known { self.look_at_wifi() } else { 0 }, 0.0)
        };
        if let Some(local) = &mut self.local {
            local.cut = Some(Cut { what, until });
        }
        if self.wifi_known { self.local_mark(None) } else { self.local_seen() }
    }

    /// The network has been looked at. Off it, the room waits for it; on it,
    /// what failed has failed.
    fn local_seen(&mut self) {
        let off = self.off_wifi();
        let Some(local) = &mut self.local else { return };
        let Some(cut) = &mut local.cut else { return };
        if off {
            cut.until = Until::Back;
            return self.local_mark(None);
        }
        let answer = matches!(cut.what, What::Answer(..));
        if let Some(awaited) = local.awaited.as_mut().filter(|awaited| answer && awaited.follows && !awaited.refused) {
            awaited.refused = true;
            cut.until = Until::Later(ASKS_TWICE);
            return;
        }
        match local.cut.take().map(|cut| cut.what) {
            Some(What::Sound(again)) => self.local_gave_out(again),
            Some(What::Answer(token, result)) => {
                self.local_reply(token, &result);
            }
            None => {}
        }
    }

    /// What the room has gave out, and the network is not why. `again`: going
    /// back to its address may help.
    fn local_gave_out(&mut self, again: bool) {
        let Some(local) = &mut self.local else { return };
        // A dead entry of a station's playlist gives way to the next before
        // anything is called a failure.
        if !local.rest.is_empty() {
            return self.local_next_address(true, false);
        }
        // A station's song put back after a start gives way to the station's
        // next one, and nothing is said.
        let retaken = std::mem::take(&mut local.retaken);
        let (good, tried) = (local.host.good, local.host.tried);
        if good && again && tried == 0 && !retaken {
            local.host.tried = 1;
            return self.local_same_again();
        }
        local.host.tried = 2;
        // (Only one that has a say can be asked for the same song again.)
        let station = local.station && local.program.is_none();
        if (retaken || (good && tried < 2)) && (if station { self.local_next(Onward::Failed) } else { self.local_anew() }) {
            return self.local_mark(None);
        }
        if self.local.as_ref().is_some_and(|local| local.program.is_some()) { self.local_passes_by() } else { self.local_cannot_go_on() }
    }

    /// The host goes back to the address of what the room has: from where it
    /// was, or for a broadcast, with what is on by now.
    fn local_same_again(&mut self) {
        let timed = self.local_timed();
        let Some(local) = &mut self.local else { return };
        let at = if timed && local.position > BACK_TO { local.position } else { 0.0 };
        local.put_down();
        (local.playing, local.held) = (true, true);
        local.begins_at(at);
        local.ahead_goes();
        local.out.push(LocalOut::Play(local.url.clone()));
        if at > 0.0 {
            local.out.push(LocalOut::SeekTo(at));
        }
        self.local_mark(Some(at));
    }

    /// What the room has can't be had from its address any more: its source is
    /// asked for a new one, and it goes on from where it was. False for a song
    /// that has been taken out of the list, which nothing can be asked for.
    fn local_anew(&mut self) -> bool {
        let Some(local) = &mut self.local else { return false };
        let place = local.index.filter(|at| local.in_list && *at < local.queue.len());
        if local.in_list && place.is_none() {
            return false;
        }
        local.want(Awaited { shown: true, anew: true, follows: true, ..Awaited::default() });
        let program = local.program.is_some();
        match place {
            Some(at) => self.local_do(Asked { step: Step::Turns(vec![at]), why: Onward::Failed, again: false }),
            None if program => self.local_do(Asked { step: Step::Next, why: Onward::Anew, again: false }),
            None => self.local_source_again(false),
        }
        true
    }

    /// What the room has can't be played, or not to its end. That is said, and
    /// what follows it plays. With nothing to follow, a song that was heard
    /// keeps its place for Play.
    fn local_cannot_go_on(&mut self) {
        let timed = self.local_timed();
        let (title, service) = self.zone(LOCAL_UUID).map(|zone| (zone.transport.title.clone(), zone.transport.service_name.clone())).unwrap_or_default();
        let Some(local) = &mut self.local else { return };
        let (good, going) = (local.host.good, local.in_list);
        local.failures += 1;
        local.lost = good && timed;
        if good || going {
            self.local_unplayed(&Unplayed { title, service: if good { service } else { String::new() }, ..Unplayed::default() }, going);
        } else {
            let detail = self.t(Key::PlayerCannotPlay).to_owned();
            self.local_refused(detail);
        }
        if self.local_next(Onward::Failed) {
            return;
        }
        if !(good && timed) {
            return self.local_stopped();
        }
        self.local_mark(None);
        self.local_remember();
    }

    /// Whether the answer to `token` is not to be taken yet. The backend was
    /// not there to hear the question, which is asked again until it is. Or it
    /// names nothing to play, and that may only be the network's doing.
    pub(in crate::app) fn local_doubts(&mut self, token: u64, result: &Result<String, String>, failure: Option<&model::Failure>) -> bool {
        let known = self.wifi_known;
        let Some(local) = self.local.as_mut().filter(|local| local.asks_what(token)) else { return false };
        if failure.is_some_and(|failure| failure.status == 0 && failure.message == model::NOT_REACHED) {
            local.cut = Some(Cut { what: What::Answer(token, result.clone()), until: Until::Later(ASKS_EVERY) });
            self.local_mark(None);
            return true;
        }
        let nothing = match result {
            Ok(body) => {
                let answer: Answer = serde_json::from_str(body).unwrap_or_default();
                answer.url.is_empty() && answer.session.is_empty() && matches!(answer.reason.as_str(), "" | "unknown" | "service-refused")
            }
            // (The first time, its session may only have been let go.)
            Err(_) => local.steps.get(&token).is_none_or(|asked| asked.again),
        };
        if !known || !nothing {
            return false;
        }
        self.local_cut_off(What::Answer(token, result.clone()));
        true
    }

    /// The backend is there again, and is asked at once.
    pub(in crate::app) fn local_heard_again(&mut self) {
        if let Some(Cut { until: Until::Later(left), .. }) = self.local.as_mut().and_then(|local| local.cut.as_mut()) {
            *left = 0.0;
        }
    }

    /// The room waits for the network, or for the backend, and goes on by
    /// itself once that is there. Until then the player is not to sleep, and
    /// it has to know of the network in the dark as well.
    pub fn local_waits(&self) -> bool {
        let Some(local) = &self.local else { return false };
        let held_back = || self.off_wifi() || (!self.reaches() && self.requests.iter().any(reach::for_own_room));
        !local.comes_in_paused() && (local.cut.is_some() || (local.awaited.is_some() && held_back()))
    }

    /// The screen is to say what the room waits for: nothing is heard until
    /// then, or something was asked for that waits as well.
    pub(in crate::app) fn local_held_up(&self) -> bool {
        let Some(local) = &self.local else { return false };
        // What comes by itself is not missed while something is heard, nor in
        // a room that is paused.
        let unasked = local.awaited.as_ref().is_some_and(|awaited| awaited.follows || awaited.paused);
        let unmissed = |request: &Request| {
            let token = reach::token_of(request);
            local.asks_ahead(token) || (unasked && token == local.question.as_ref().map(|(token, _)| *token))
        };
        ((!local.playing || local.host.silent) && self.local_waits()) || self.requests.iter().any(|request| reach::for_own_room(request) && !unmissed(request))
    }

    /// Time passing for a room that waits.
    pub(super) fn local_wait(&mut self, dt: f32) {
        let (off, seen, waits, now) = (self.off_wifi(), self.wifi.look, self.local_waits(), self.now_utc);
        let Some(local) = &mut self.local else { return };
        // (Once the room waits, what a question takes on its way counts too.)
        let asks = local.waited > 0.0 && local.awaited.as_ref().is_some_and(|awaited| !awaited.paused);
        if waits || asks {
            if local.sleep_at.take_if(|at| now >= *at).is_some() {
                return self.local_stopped();
            }
            let began = local.waited == 0.0;
            local.waited += dt;
            if waits && local.waited >= WAITS_FOR {
                return self.local_gives_up();
            }
            if began {
                self.local_mark(None);
            }
        }
        let Some(cut) = self.local.as_mut().and_then(|local| local.cut.as_mut()) else { return };
        let due = match &mut cut.until {
            Until::Seen(look, age) => {
                *age += dt;
                if seen >= *look || *age >= SEEN_WITHIN {
                    self.local_seen();
                }
                return;
            }
            Until::Back => !off,
            Until::Later(left) => {
                *left -= dt;
                *left <= 0.0 && !off
            }
        };
        if due {
            self.local_goes_on_again();
        }
    }

    /// Seconds until something here is due.
    pub(in crate::app) fn local_wake(&self) -> Option<f32> {
        match self.local.as_ref()?.cut.as_ref()?.until {
            Until::Seen(_, age) => Some((SEEN_WITHIN - age).max(0.0)),
            Until::Back => None,
            Until::Later(left) => Some(left.max(0.0)),
        }
    }

    /// What was waited for is there.
    fn local_goes_on_again(&mut self) {
        let Some(local) = &mut self.local else { return };
        match local.cut.take().map(|cut| cut.what) {
            Some(What::Sound(_)) => self.local_same_again(),
            Some(What::Answer(..)) => self.requests.extend(local.question.clone().map(|(_, request)| request)),
            None => {}
        }
    }

    /// It has taken too long. The room says what it could not play, and keeps
    /// its place for Play.
    fn local_gives_up(&mut self) {
        let title = self.local_coming_title();
        let Some(local) = &mut self.local else { return };
        // What came before it is over, and Play has nothing to go back to there.
        let over = local.awaited.as_ref().is_some_and(|awaited| awaited.over || (awaited.follows && !awaited.anew));
        let asked = local.question.as_ref().map(|(token, _)| *token);
        local.let_go();
        if !local.held && !local.playing {
            (local.lost, local.host.over) = (!local.url.is_empty(), over);
        }
        self.local_mark(None);
        self.local_remember();
        if let Some(asked) = asked {
            self.own_song_answered(asked, self.next_id, true);
        }
        self.local_unplayed(&Unplayed { title, ..Unplayed::default() }, false);
    }

    /// The title of what is on its way, or else of what the room has.
    pub(super) fn local_coming_title(&self) -> String {
        let Some(local) = &self.local else { return String::new() };
        let next = local.goes_to().and_then(|place| local.queue.get(place)).or(local.fresh.as_ref().map(|fresh| &fresh.1));
        next.map(|item| item.title.clone()).filter(|title| !title.is_empty()).or_else(|| self.zone(LOCAL_UUID).map(|zone| zone.transport.title.clone())).unwrap_or_default()
    }

    /// The player has slept. What the room waited for then does not begin by
    /// itself any more.
    pub(in crate::app) fn local_slept(&mut self) {
        if self.local_waits() {
            self.local_hold();
        }
        self.local_heard_out();
    }
}
