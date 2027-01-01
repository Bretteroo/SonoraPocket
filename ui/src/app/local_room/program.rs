// SPDX-License-Identifier: AGPL-3.0-only

//! Stations whose service has a say in how they are heard: which of their
//! songs may be skipped or moved within, how long one may be paused, and what
//! it is to be told of the listening (`plays.rs`). The next song of one is
//! asked for shortly before the one playing ends, and made ready, so that
//! nothing comes between the two: some stations hand a song over in pieces
//! (after Sonora's localOut.js).

use super::*;

/// The next song is asked for this many seconds before the one playing ends.
const AHEAD: f32 = 12.0;
/// So many songs running that won't play are gone past, and no more: by then
/// it is no song's fault.
const PASSES: usize = 3;

/// What a service says of a song of its station: what may be done with it, and
/// what is to be reported.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default)]
pub(super) struct Program {
    /// The session it was handed over in.
    #[serde(skip)]
    pub session: String,
    /// What it is called in the questions and the reports.
    pub item: String,
    /// It has a title. An ad has none.
    pub named: bool,
    pub skip: bool,
    pub seek: bool,
    pub back: bool,
    /// The seconds it may be paused before the service is to say where to go
    /// on from; none for as long as one likes.
    pub pause: f32,
    /// When it is first told of, and how often after that, in milliseconds
    /// heard.
    pub first: Option<f64>,
    pub every: Option<f64>,
    /// Pause and Play are told of as well.
    pub presses: bool,
    /// It is the song that the room has.
    pub same: bool,
    /// It is a further piece of the song before it.
    pub part: bool,
}

impl Default for Program {
    fn default() -> Program {
        Program { session: String::new(), item: String::new(), named: true, skip: true, seek: true, back: false, pause: 0.0, first: None, every: None, presses: false, same: false, part: false }
    }
}

/// The song after the one playing, asked for before that one ends.
pub(super) struct Ahead {
    token: u64,
    answer: Option<Answer>,
    /// The host has been told of it.
    ready: bool,
}

impl Onward {
    /// The backend's word for it.
    fn said(self) -> &'static str {
        match self {
            Onward::Ending => "early",
            Onward::Ended | Onward::Failed => "next",
            Onward::Pressed => "skip",
            Onward::Anew => "again",
            Onward::Resumed => "resume",
            Onward::Back => "back",
        }
    }
}

impl Local {
    /// What plays is a station's that has a say, and it has not been stopped.
    fn on_program(&self) -> bool {
        self.program.is_some() && self.lapsed.is_none() && (self.held || self.playing || self.lost || self.cut_short())
    }

    /// Next does something on such a station.
    pub(super) fn skips(&self) -> bool {
        let coming = self.awaited.as_ref().is_some_and(|awaited| !awaited.early);
        (self.on_program() || coming) && self.program.as_ref().is_some_and(|program| program.skip)
    }

    /// Next is kept from what plays: nothing is on its way that it could count
    /// from, and the station won't have this song skipped, or has been stopped.
    pub(super) fn keeps_on(&self) -> bool {
        (self.program.is_some() || self.lapsed.is_some()) && self.awaited.as_ref().is_none_or(|awaited| awaited.early) && !self.skips()
    }

    /// Until when its station keeps the place of the song, in UTC seconds,
    /// where that is for a time only: from when it was paused, or from `now`.
    pub(super) fn keeps_until(&self, now: i64) -> Option<i64> {
        if self.url == REMEMBERED {
            return self.until;
        }
        let allowed = self.program.as_ref().filter(|_| !self.radio_session.is_empty()).map_or(0.0, |program| program.pause);
        (allowed > 0.0).then(|| self.paused_at.unwrap_or(now) + allowed.ceil() as i64)
    }

    /// It has been paused for longer than its station allows.
    pub(super) fn expired(&self, now: i64) -> bool {
        self.lapsed.is_some() || (self.paused_at.is_some() && self.keeps_until(now).is_some_and(|until| now > until))
    }

    /// When the room lets go of a song that waits for Play, in UTC seconds.
    /// (Not while it is still to go on by itself.)
    fn lapses_at(&self) -> Option<i64> {
        let waits = self.paused_at.is_some() || self.url == REMEMBERED;
        let goes_on = self.playing || self.awaited.is_some() || self.cut.is_some() || self.resume.is_some();
        self.keeps_until(0).filter(|_| waits && !goes_on && self.lapsed.is_none()).map(|until| until + 1)
    }

    /// Whether what the room has is heard.
    fn sound(&self) -> plays::Sound {
        if self.playing && self.host.sounds(self.position) {
            plays::Sound::Heard
        } else if self.paused_at.is_some() {
            plays::Sound::Paused
        } else if self.playing || self.cut.is_some() || self.awaited.as_ref().is_some_and(|awaited| !awaited.paused) {
            plays::Sound::Waits
        } else if self.lost || self.awaited.is_some() {
            plays::Sound::Paused
        } else {
            plays::Sound::Over
        }
    }

    /// The last song that Next was given, where it was pressed more than once.
    fn best(&self) -> Option<&Answer> {
        self.awaited.as_ref()?.best.as_ref()
    }

    /// The session a station's next song is asked of.
    pub(super) fn next_session(&self) -> &str {
        self.best().map(|best| best.session.as_str()).filter(|session| !session.is_empty()).unwrap_or(&self.radio_session)
    }

    /// The question for a station's next song. A station that has a say hears
    /// which song the room is on, and why it wants another.
    pub(super) fn next_path(&self, why: Onward) -> String {
        let program = match self.best() {
            Some(best) => best.program.as_ref(),
            None => self.program.as_ref(),
        };
        let on = program.filter(|program| !program.item.is_empty()).map(|program| format!("&why={}&at={}", why.said(), encode(&program.item))).unwrap_or_default();
        format!("/api/stream/next?session={}{on}", encode(self.next_session()))
    }

    /// The next song is not known any more. (The host is about to be told of
    /// something else, or to stop.)
    pub(super) fn drop_ahead(&mut self) {
        if let Some(ahead) = self.ahead.take() {
            self.tokens.remove(&ahead.token);
        }
    }

    /// The host is not to go on to the next song by itself, though that stays
    /// the next one where nothing comes in its place.
    pub(super) fn holds_ahead(&mut self) {
        if self.ahead_goes() {
            self.out.push(LocalOut::Ready(None));
        }
    }

    /// The host lets go of what it has ready, as it moves within what plays or
    /// begins that again. It is told again near the end. True if it had any.
    pub(super) fn ahead_goes(&mut self) -> bool {
        self.ahead.as_mut().is_some_and(|ahead| std::mem::replace(&mut ahead.ready, false))
    }

    /// Paused in the last moment of what played, the room has the song after it
    /// wait for Play as well.
    pub(super) fn ahead_waits(&mut self) {
        if let Some(next) = self.ahead.as_mut().and_then(|ahead| ahead.answer.as_mut()) {
            next.hold = true;
        }
    }

    /// `token` asks for the song after the one playing, which nobody misses
    /// yet.
    pub(super) fn asks_ahead(&self, token: Option<u64>) -> bool {
        token.is_some() && self.ahead.as_ref().map(|ahead| ahead.token) == token
    }

    /// How much of the song was in the pieces of it before the one that
    /// `answer` names, in seconds.
    pub(super) fn heard_before(&self, answer: &Answer, same: bool) -> f32 {
        match &answer.program {
            Some(_) if same => self.offset,
            Some(program) if program.part && self.program.is_some() => self.offset + if self.measured > 0.0 { self.measured } else { self.position },
            _ => 0.0,
        }
    }
}

impl App {
    /// Near the end of a station's song, the next one is asked for, and once
    /// it is known, the host makes it ready.
    pub(super) fn local_looks_ahead(&mut self) {
        let Some(local) = &mut self.local else { return };
        let goes = local.program.is_some() && local.playing && local.awaited.is_none() && local.cut.is_none() && local.rest.is_empty() && !local.radio_session.is_empty();
        let left = if local.measured > 0.0 { local.measured } else { local.stated } - local.position;
        if !goes || left <= 0.0 || left > AHEAD {
            return;
        }
        match &mut local.ahead {
            None => {
                let path = local.next_path(Onward::Ending);
                let token = self.next_id;
                local.ahead = Some(Ahead { token, answer: None, ready: false });
                self.local_ask(path, Ask::Ahead);
            }
            // (One that begins elsewhere than at its start, or is to wait for
            // a press, is begun once this one is over.)
            Some(Ahead { answer: Some(answer), ready, .. }) if !*ready && !answer.hold && answer.from <= BACK_TO => {
                *ready = true;
                local.out.push(LocalOut::Ready(Some(answer.url.clone())));
            }
            Some(_) => {}
        }
    }

    /// The song after the one playing. With no word of one, it is asked for
    /// again at the end, and nobody is told before that.
    pub(super) fn local_ahead_known(&mut self, token: u64, answer: Answer) {
        let Some(ahead) = self.local.as_mut().and_then(|local| local.ahead.as_mut()).filter(|ahead| ahead.token == token) else { return };
        ahead.answer = Some(answer).filter(|answer| !answer.url.is_empty());
        self.local_looks_ahead();
    }

    /// What plays has come to its end, and the song after it begins. False
    /// where that is not known.
    pub(super) fn local_takes_ahead(&mut self) -> bool {
        let Some(local) = &mut self.local else { return false };
        let Some(answer) = local.ahead.as_mut().and_then(|ahead| ahead.answer.take()) else { return false };
        self.local_take(answer, None, Begin::After);
        true
    }

    /// The host has gone on by itself, from the end of what played to what it
    /// had ready.
    pub fn local_went_on(&mut self) {
        let Some(local) = &mut self.local else { return };
        let Some(answer) = local.ahead.as_mut().and_then(|ahead| ahead.answer.take()) else { return };
        local.plays.ends(local.measured);
        self.local_take(answer, None, Begin::Already);
    }

    /// What the room says of the song it has, also while it shows only the
    /// station.
    pub(super) fn local_song(&mut self) -> &mut model::Transport {
        if self.local.as_ref().is_some_and(|local| local.lapsed.is_some()) {
            return self.local.as_mut().and_then(|local| local.lapsed.as_deref_mut()).expect("looked for");
        }
        &mut self.local_zone().transport
    }

    /// The seconds until the room lets go of a song that waits for Play.
    pub(in crate::app) fn local_lapses_in(&self) -> Option<f32> {
        let at = self.local.as_ref()?.lapses_at()?;
        Some((at - self.now_utc).max(0) as f32)
    }

    /// A song of a station waits for Play, and the station has kept its place
    /// for as long as it does. A speaker lets go of the song then, and shows
    /// the station by itself, stopped. So does this room, until the service
    /// has said where to go on from.
    pub(super) fn local_lapses(&mut self) {
        let now = self.now_utc;
        let Some(local) = self.local.as_ref().filter(|local| local.lapses_at().is_some_and(|at| now >= at)) else { return };
        let (name, art) = (local.asked.title.clone(), local.asked.art.clone());
        let t = &mut self.local_zone().transport;
        let song = Box::new(t.clone());
        (t.title, t.album_art_uri) = (name, art);
        for of_the_song in [&mut t.artist, &mut t.album, &mut t.stream_content, &mut t.track_duration] {
            of_the_song.clear();
        }
        (t.rel_time, t.position_age) = (clock(0.0), 0.0);
        clear_format(t);
        let pictured = !t.album_art_uri.is_empty();
        let mut station = None;
        if let Some(local) = &mut self.local {
            local.lapsed = Some(song);
            station = Some(crate::info::provider_id(&local.asked.uri));
        }
        self.local_mark(None);
        self.local_remember();
        // One begun from the page of its artist, say, came without a picture.
        if let Some(path) = station.filter(|_| !pictured).and_then(|id| self.local_item_path(&id)) {
            self.local_ask(path, Ask::Station);
        }
    }

    /// Its service has said more of the station that is all the room shows.
    pub(super) fn local_station_known(&mut self, said: &str) {
        let Some(home) = self.local.as_ref().filter(|local| local.lapsed.is_some()).map(|local| local.home.clone()) else { return };
        let said: serde_json::Value = serde_json::from_str(said).unwrap_or_default();
        let art = self.whole_art(said["art"].as_str().unwrap_or("").to_owned(), &home);
        if let Some(local) = &mut self.local {
            local.asked.art = art.clone();
        }
        self.local_zone().transport.album_art_uri = art;
        self.local_remember();
    }

    /// The room shows the song again that it had let go of, and nothing that
    /// was asked about its station matters any more.
    pub(super) fn local_has_its_song(&mut self) {
        if let Some(local) = &mut self.local {
            local.tokens.retain(|_, ask| *ask != Ask::Station);
        }
        if let Some(song) = self.local.as_mut().and_then(|local| local.lapsed.take()) {
            self.local_zone().transport = *song;
        }
    }

    /// Play, after a pause longer than the station allows: its service says
    /// where to go on from.
    pub(super) fn local_resumes(&mut self) {
        // (A key may come before time is looked at, as after a sleep.)
        self.local_lapses();
        let Some(local) = &mut self.local else { return };
        local.want(Awaited { shown: true, resumes: true, ..Awaited::default() });
        self.local_do(Asked { step: Step::Next, why: Onward::Resumed, again: false });
        self.local_mark(None);
    }

    /// Where to go on from after a long pause. `said`: the backend answered at
    /// all. The song that was paused goes on where it was, unless the service
    /// names another, or another place in it, or refuses.
    pub(super) fn local_resumed(&mut self, answer: Answer, said: bool) {
        let now = self.now_utc;
        let same = answer.program.as_ref().is_some_and(|program| program.same);
        if !answer.url.is_empty() && (!same || answer.from > 0.0) {
            return self.local_take(answer, None, Begin::Now);
        }
        let refused = said && answer.url.is_empty() && !matches!(answer.reason.as_str(), "" | "ended");
        let awaited = self.local_came_to_nothing();
        if refused {
            // The station is still all there is, and Play asks again.
            return self.local_unplayed(&Unplayed { title: String::new(), reason: answer.reason, service: answer.service }, false);
        }
        self.local_has_its_song();
        if let Some(local) = self.local.as_mut().filter(|local| local.held) {
            if awaited.paused {
                // The pause counts from here.
                local.paused_at = Some(now);
            } else {
                local.take_up();
            }
        }
        self.local_mark(None);
    }

    /// The song of such a station that the room has is asked for again: by a
    /// new address, or, `why` the app has started again, as what it had.
    pub(super) fn local_song_again(&mut self, awaited: Awaited, why: Onward) {
        let Some(local) = &mut self.local else { return };
        local.failures = 0;
        local.want(awaited);
        self.local_do(Asked { step: Step::Next, why, again: false });
    }

    /// A song of such a station won't play. The room goes on past it and says
    /// so, but for an ad, which has no title to be told of by. After too many
    /// of them it stops, or, where the song was heard, keeps its place.
    pub(super) fn local_passes_by(&mut self) {
        let timed = self.local_timed();
        let (title, service) = self.zone(LOCAL_UUID).map(|zone| (zone.transport.title.clone(), zone.transport.service_name.clone())).unwrap_or_default();
        let Some(local) = &mut self.local else { return };
        local.failures += 1;
        let (good, goes) = (local.host.good, local.failures <= PASSES);
        local.lost = good && timed;
        if !goes || local.program.as_ref().is_some_and(|program| program.named) {
            self.local_unplayed(&Unplayed { title, service: if good { service } else { String::new() }, ..Unplayed::default() }, goes);
        }
        if goes && self.local_next(Onward::Failed) {
            return;
        }
        if !(good && timed) {
            return self.local_stopped();
        }
        self.local_mark(None);
        self.local_remember();
    }

    /// How the room stands goes into what is told of the listening.
    pub(super) fn local_tells(&mut self) {
        let Some(local) = &mut self.local else { return };
        let sound = local.sound();
        let told = local.plays.follow(&plays::Stands { program: local.program.as_ref(), url: &local.url, sound, position: local.position, from: local.host.from(), skipped: local.skipped });
        self.local_reports(told);
    }

    fn local_reports(&mut self, told: Vec<plays::Report>) {
        for plays::Report { session, body } in told {
            self.local_post(format!("/api/stream/{}/played", encode(&session)), body, Ask::Told);
        }
    }

    /// Time passes for what is told of the listening.
    pub(super) fn local_plays_on(&mut self, dt: f32) {
        let told = self.local.as_mut().map(|local| local.plays.passes(dt)).unwrap_or_default();
        self.local_reports(told);
    }

    /// The app goes, or the player goes to sleep: the listening is over.
    pub(in crate::app) fn local_heard_out(&mut self) {
        let told = self.local.as_mut().map(|local| local.plays.over(false)).unwrap_or_default();
        self.local_reports(told);
    }

    /// A report of the listening is still on its way.
    pub fn local_telling(&self) -> bool {
        self.local.as_ref().is_some_and(|local| local.tokens.values().any(|ask| *ask == Ask::Told))
    }
}
