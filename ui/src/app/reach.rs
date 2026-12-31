// SPDX-License-Identifier: AGPL-3.0-only

//! Whether the speakers can be reached, and what the screen says while they
//! can't be.
//!
//! A player that wakes is off the network for a few seconds, and what it
//! shows of the speakers is as old as its sleep. A press in that time would
//! fail, and one for the volume could set a level worked out from an old
//! one. So from the wake on, and while Wi-Fi is gone in use, nothing goes to
//! the speakers, and the screen says what is being waited for, over any page
//! that is about them: the network first, and then the room in hand, which is
//! read from its speaker anew. Back puts the words away, for what the player
//! does by itself, and a press meant for a speaker brings them up again.
//!
//! Once the page is back it stays. Another room taken in hand soon after is
//! read as well before anything is sent to it, but the screen says so only
//! where a press has to wait for that.

use super::*;

/// Off the network in use for less than this, nothing is said: the player
/// may only have gone from one access point to the next.
const GONE_FOR: f32 = 1.5;
/// Off the network for this long, the screen says how to go on without it. A
/// wake is mostly over by then.
const HINT_AFTER: f32 = 7.0;
/// Reading a room is mostly over before the words need to change for it.
const READ_SAID: f32 = 0.4;
/// Rooms are read before anything is sent to them until the network has been
/// back for this long. By then the stream of events has told of all of them,
/// and one that has not answered, which has four seconds for each of the two
/// steps of that, is let be: it may be switched off.
const READ_FOR: f32 = 10.0;
/// A room that gave no answer is asked again after this long.
const ASK_AGAIN: f32 = 0.5;
/// A command no speaker answered waits no longer than this for the look at
/// the network that may say why.
const DOUBT: f32 = 2.0;
/// The words come and go over this long.
const FADE: f32 = 0.2;
/// For this long, an address is looked for often.
const ADDRESS_SOON: f32 = 20.0;

/// The backend's name for a speaker that gave no answer.
const SILENT: &str = "speaker_silent";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Stage {
    /// The speakers can be reached, as far as is known.
    #[default]
    Here,
    /// The player is off its network.
    Network,
    /// It is on it again, and what is in hand is being read.
    Rooms,
}

#[derive(Default)]
pub(super) struct Reach {
    stage: Stage,
    /// Seconds in this stage, and how many of them go by before the screen
    /// says so.
    age: f32,
    due: f32,
    /// The words were put away, until the speakers can be reached again.
    away: bool,
    /// A press meant for a speaker brought them up, over whatever page is in
    /// front.
    called: bool,
    /// The words, and how much of them is seen, 0 to 1.
    words: Vec<Key>,
    seen: f32,
    /// How many looks at the network have been asked for, and which of them
    /// was the one as the player woke, or as it was found to have no address:
    /// what the radio said before that is over.
    looks: u32,
    since: u32,
    /// The player has an address on its network, though the radio has not
    /// said yet that it is on one.
    address: bool,
    /// Seconds since the network came back, while rooms are read for that,
    /// and those that have been.
    back: Option<f32>,
    read: Vec<String>,
    /// The read under way: its token and its room.
    asked: Option<(u64, String)>,
    /// Seconds until the next.
    wait: f32,
    doubt: Option<Doubt>,
}

/// A command no speaker answered, the look at the network it waits for, and
/// for how long it has.
struct Doubt {
    failure: model::Failure,
    look: u32,
    age: f32,
}

fn path_of(request: &Request) -> &str {
    match request {
        Request::Get { path, .. } | Request::Post { path, .. } | Request::PostFor { path, .. } | Request::Put { path, .. } | Request::PutFor { path, .. } | Request::Delete { path } | Request::DeleteFor { path, .. } | Request::Art { path, .. } => path,
        Request::Lyrics { .. } => "",
    }
}

/// What the answer to a request will be known by.
pub(super) fn token_of(request: &Request) -> Option<u64> {
    match request {
        Request::Get { token, .. } | Request::PostFor { token, .. } | Request::PutFor { token, .. } | Request::DeleteFor { token, .. } | Request::Lyrics { token, .. } => Some(*token),
        Request::Post { .. } | Request::Put { .. } | Request::Delete { .. } | Request::Art { .. } => None,
    }
}

/// Needs no network, or is the question whether a room can be reached.
fn goes_anyway(request: &Request) -> bool {
    let path = path_of(request);
    if let Request::PostFor { body, .. } = request {
        // The backend holds the list this player plays. Only what is added to
        // it, or begins it, has to be asked of a service.
        if path.starts_with("/api/stream/") && path.ends_with("/queue") {
            return path != "/api/stream/queue" && !body.contains(r#""action":"add""#);
        }
    }
    path.starts_with("/api/doom") || (path.starts_with("/api/zones/") && path.ends_with("/refresh"))
}

/// Something this player's own room needs from the network to play on, or
/// was told to do there. What it only shows can wait unsaid.
pub(super) fn for_own_room(request: &Request) -> bool {
    let path = path_of(request);
    let shown = ["title", "format", "item-metadata"].iter().any(|what| path.strip_prefix("/api/stream/").is_some_and(|rest| rest.starts_with(what)));
    // (Nor does it wait for what a service is told of the listening.)
    path.starts_with("/api/stream") && !shown && !path.ends_with("/played") && !goes_anyway(request)
}

impl App {
    /// The player has woken from sleep. It was off the network for it,
    /// whatever was last heard of that.
    pub fn woke(&mut self) {
        self.local_slept();
        if !self.wifi_known {
            return;
        }
        self.look_at_wifi();
        let looks = self.reach.looks;
        self.reach = Reach { stage: Stage::Network, looks, since: looks, ..Default::default() };
        self.wifi = off_network(std::mem::take(&mut self.wifi));
        self.let_go_levels();
        self.volume_shown = 0.0;
        self.volume_rise = 0.0;
        // The first frame has the words already: what is under them is old.
        self.reach.words = self.reach_words();
        self.reach.seen = if self.reach_shown() { 1.0 } else { 0.0 };
        self.refresh(|_| false);
    }

    /// Have the host look at the network now, and give the number of the look.
    pub(super) fn look_at_wifi(&mut self) -> u32 {
        self.reach.looks += 1;
        self.wifi_requests.push(wifi::Request::Look(self.reach.looks));
        self.reach.looks
    }

    /// What was seen before the player woke, or before it was found to have no
    /// address, says nothing of the network it is on now.
    pub(super) fn wifi_since(&self, wifi: Wifi) -> Wifi {
        if wifi.look < self.reach.since { off_network(wifi) } else { wifi }
    }

    /// Whether the player has an address, as its system says at once to look
    /// `number`. The radio's own answer follows, and can take some seconds.
    pub fn set_looked(&mut self, number: u32, has: bool) {
        self.set_address(has);
        let mut wifi = Wifi { look: number, ..self.wifi.clone() };
        if !has {
            self.reach.since = number;
            wifi = off_network(wifi);
        }
        self.set_wifi(wifi);
    }

    /// How often the host is to say whether the player has an address
    /// (`set_address`): often at first, and not while the radio says which
    /// network the player is on.
    pub fn address_every(&self) -> Option<f32> {
        let unknown = self.wifi_known && self.wifi.connected.is_none();
        unknown.then_some(if self.reach.age < ADDRESS_SOON { 0.1 } else { 1.0 })
    }

    /// Whether the player has an address on a network. That is known some
    /// seconds before the radio, busy with joining, says which one it is.
    pub fn set_address(&mut self, has: bool) {
        self.reach.address = has && self.wifi.connected.is_none() && self.forgotten.is_none();
    }

    /// The player is off its network.
    pub(super) fn off_wifi(&self) -> bool {
        self.wifi_known && self.wifi.connected.is_none() && !self.reach.address
    }

    /// Nothing is held back from the speakers.
    pub(super) fn reaches(&self) -> bool {
        self.reach.stage == Stage::Here
    }

    /// Something can't be done now, as those who have to hear of it can't.
    pub(super) fn out_of_reach(&self, tells: Tells) -> bool {
        let speaker = match tells {
            Tells::Nobody => false,
            Tells::Room => !self.is_local(),
            Tells::Speakers => true,
        };
        speaker && !self.reaches()
    }

    // ---- the words ----

    /// The page in front is about the player itself.
    fn page_of_player(&self) -> bool {
        match self.top() {
            Screen::List(l) => l.kind.of_player(),
            Screen::Entry(e) => e.purpose.of_player(),
            Screen::Slider(s) => matches!(s.slide, Slide::SoundVolume | Slide::Brightness),
            Screen::Clock | Screen::Game => true,
            Screen::Now | Screen::Picker(_) => false,
        }
    }

    /// The page in front is where a network is chosen.
    fn choosing_network(&self) -> bool {
        self.wants_networks() || matches!(self.top(), Screen::List(l) if matches!(l.kind, Kind::NetworkMenu(_) | Kind::ForgetNetworkAsk(_)))
    }

    /// The words are up, and the page under them hears nothing.
    pub(crate) fn reach_shown(&self) -> bool {
        let r = &self.reach;
        if r.stage == Stage::Here || r.away || self.locked || self.connecting_shown() {
            return false;
        }
        let waits = || !self.is_local() || self.local_held_up();
        r.called || (r.age >= r.due && !self.page_of_player() && waits())
    }

    /// How much of the words is seen, and what they are: what is going on,
    /// and then what can be done.
    pub(crate) fn reach_said(&self) -> (f32, &[Key]) {
        (self.reach.seen, &self.reach.words)
    }

    /// The words are coming or going.
    pub(super) fn reach_fading(&self) -> bool {
        self.reach.seen != if self.reach_shown() { 1.0 } else { 0.0 }
    }

    fn reach_words(&self) -> Vec<Key> {
        if self.reach.stage == Stage::Rooms {
            return vec![Key::ReconnectingSpeakers];
        }
        // With no network to look for, there is one to choose.
        let mut words = vec![if self.wifi.fresh { Key::NotConnected } else { Key::ReconnectingWifi }];
        let offered = self.network_offered();
        if offered {
            words.push(if self.wifi.fresh { Key::ChooseNetworkWords } else { Key::OtherNetworkWords });
        }
        if offered || self.reach.age >= HINT_AFTER {
            words.push(Key::WithoutWifi);
        }
        words
    }

    /// Bring the words up, but not over the networks to choose from.
    fn reach_call(&mut self) {
        if !self.choosing_network() {
            self.reach.called = true;
            self.reach.away = false;
            self.volume_shown = 0.0;
            self.dirty = true;
        }
    }

    // ---- keys ----

    /// Whether a key does anything while the words are up.
    pub(super) fn reach_takes(&self, input: Input) -> bool {
        match input {
            Input::Back | Input::Home => true,
            Input::Select | Input::Menu => self.network_offered(),
            // What this player plays itself can be paused or left meanwhile.
            Input::PlayPause | Input::Next | Input::Previous => self.is_local(),
            _ => false,
        }
    }

    /// A key while the words are up. False if the page is to hear of it too.
    pub(super) fn reach_input(&mut self, input: Input) -> bool {
        if !self.reach_takes(input) {
            return true;
        }
        self.reach.called = false;
        if matches!(input, Input::PlayPause | Input::Next | Input::Previous) {
            return false;
        }
        if matches!(input, Input::Select | Input::Menu) {
            self.wifi_shown = Some(self.stack.len());
            self.open_wifi();
        } else {
            self.reach.away = true;
            if input == Input::Home && self.stack.len() > 1 {
                return false;
            }
        }
        self.sound(Sound::Key);
        true
    }

    /// The power key's menu comes up over everything.
    pub(super) fn reach_under_menu(&mut self) {
        self.reach.called = false;
    }

    /// Asked before a press does what only a speaker can: true, and the words
    /// are up, while none can be reached.
    pub(super) fn reach_holds(&mut self, tells: Tells) -> bool {
        let holds = self.out_of_reach(tells);
        if holds {
            self.reach_call();
        }
        holds
    }

    /// The same for an action.
    pub(super) fn reach_holds_action(&mut self, action: &Action) -> bool {
        self.reach_holds(match action {
            // While the queue is edited, a song's row opens a page.
            Action::Jump(_) if self.queue_edit => Tells::Nobody,
            // The timer may be that of another room.
            Action::Sleep(_) => self.sleep_for.as_deref().map_or(Tells::Room, tells_room),
            action => action.tells(),
        })
    }

    /// After a key: where what it led to has to wait for the network, the
    /// screen says so. `from` is how many requests there were before it.
    pub(super) fn reach_waits(&mut self, from: usize) {
        // While a room is read, a page has what it needs all the same.
        if self.reach.stage != Stage::Network || self.reach_shown() {
            return;
        }
        let empty = !self.page_of_player() && matches!(self.top(), Screen::List(l) if l.waiting());
        if self.requests.iter().skip(from).any(|r| for_own_room(r) || (empty && !goes_anyway(r))) {
            self.reach_call();
        }
    }

    // ---- what goes out ----

    /// What can go out now. The rest waits, in its order, until the speakers
    /// can be reached.
    pub(super) fn reach_lets_go(&mut self) -> Vec<Request> {
        // A page that stays while a room is read goes on being read itself, and
        // what this player plays does not wait for a speaker.
        let on = self.reach.stage == Stage::Rooms;
        let reads = on && !self.reach_shown();
        let read = |r: &Request| matches!(r, Request::Get { .. } | Request::Art { .. } | Request::Lyrics { .. });
        let mut requests = std::mem::take(&mut self.requests);
        // What its room has let go of since is not asked any more.
        requests.retain(|r| !for_own_room(r) || token_of(r).is_none_or(|token| self.local_wants(token)));
        if self.reaches() {
            return requests;
        }
        let (go, wait) = requests.into_iter().partition(|r| goes_anyway(r) || (on && for_own_room(r)) || (reads && read(r)));
        self.requests = wait;
        go
    }

    /// Take the answer to the read of a room; false if it is not one.
    pub(super) fn reach_reply(&mut self, token: u64, result: &Result<String, String>, failure: Option<&model::Failure>) -> bool {
        let Some((_, room)) = self.reach.asked.take_if(|(asked, _)| *asked == token) else { return false };
        self.reach.wait = 0.0;
        if result.is_err() && failure.is_none_or(|f| f.status == 0 || f.error == SILENT) {
            self.reach.wait = ASK_AGAIN;
            return true;
        }
        // A refusal is an answer as well: the room is gone, or the backend
        // has no such question.
        let zone = result.as_ref().ok().and_then(|body| serde_json::from_str::<Zone>(body).ok());
        if let Some(zone) = zone.filter(|z| z.uuid == room) {
            self.apply_zone(Box::new(zone));
        }
        self.reach.read.push(room);
        true
    }

    /// A command no speaker answered. It may be the player that is out of
    /// reach, and has not noticed: it looks, and then says what is so. True if
    /// there is nothing to say yet.
    pub(super) fn reach_doubts(&mut self, failure: &model::Failure) -> bool {
        if !self.wifi_known || failure.error != SILENT {
            return false;
        }
        if self.reach.stage == Stage::Network {
            self.reach_call();
        } else if let Some(doubt) = &mut self.reach.doubt {
            doubt.failure = failure.clone();
        } else {
            self.look_at_wifi();
            self.reach.doubt = Some(Doubt { failure: failure.clone(), look: self.reach.looks, age: 0.0 });
        }
        true
    }

    /// The host has said how Wi-Fi stands.
    pub(super) fn reach_wifi(&mut self) {
        self.reach.address &= self.wifi.connected.is_none();
        if self.reach.doubt.as_ref().is_some_and(|d| self.wifi.look >= d.look) {
            self.settle_doubt();
        }
    }

    fn settle_doubt(&mut self) {
        let Some(doubt) = self.reach.doubt.take() else { return };
        if !self.off_wifi() {
            return self.say_failure(doubt.failure);
        }
        if self.reach.stage != Stage::Network {
            self.reach_turn(Stage::Network);
        }
        self.reach_call();
    }

    // ---- time ----

    /// Into another stage. That the network is gone is said once it has lasted
    /// a while, or at once where the words are up already. That a room is read
    /// is said only there: words never come over a page for it by themselves.
    fn reach_turn(&mut self, stage: Stage) {
        let due = match stage {
            _ if self.reach_shown() => 0.0,
            Stage::Here => 0.0,
            Stage::Network => GONE_FOR,
            Stage::Rooms => f32::INFINITY,
        };
        let r = &mut self.reach;
        (r.stage, r.age, r.due, r.wait) = (stage, 0.0, due, 0.0);
        if stage == Stage::Here {
            (r.away, r.called) = (false, false);
        }
        self.dirty = true;
    }

    /// The first room not read since the player came back to its network, of
    /// those a key here goes to: the one in hand, the one that leads it, and
    /// on the page of a group's volumes the others in it.
    fn unread(&self) -> Option<String> {
        self.reach.back?;
        let hand = self.zone(&self.room).filter(|z| z.uuid != LOCAL_UUID)?;
        let lead = self.controlled().map(|z| &z.uuid);
        let volumes = matches!(self.top(), Screen::List(l) if l.kind == Kind::Mixer);
        let others = hand.group_members.iter().filter(|u| volumes || Some(*u) == lead);
        std::iter::once(&hand.uuid).chain(others).find(|u| !self.reach.read.contains(u)).cloned()
    }

    /// On the network: what is to be read is, and then the speakers can be
    /// reached.
    fn reach_on(&mut self) {
        let stage = if self.unread().is_some() { Stage::Rooms } else { Stage::Here };
        if stage != self.reach.stage {
            self.reach_turn(stage);
        }
    }

    /// Another room has been taken in hand.
    pub(super) fn reach_hand(&mut self) {
        if self.reaches() {
            self.reach_on();
        }
    }

    /// Back on the network, after long enough for things to have changed.
    fn reach_back(&mut self) {
        // Speakers still being looked for are new as they come.
        self.reach.back = (!self.connecting()).then_some(0.0);
        self.reach.read.clear();
        // What was asked as the network went came to nothing: a room, pictures,
        // and the pages that say so.
        self.reach.asked = None;
        self.ask_for_pictures_again();
        let failed = |screen: &Screen| match screen {
            Screen::List(l) if l.failed => Some(l.kind.clone()),
            _ => None,
        };
        let failed: Vec<Kind> = self.stack.iter().filter_map(failed).collect();
        self.refresh(|kind| failed.contains(kind));
        self.fresh_slider();
    }

    /// A slider for something of the speakers' shows how that is now. What it
    /// was turned to before is not sent.
    fn fresh_slider(&mut self) {
        let theirs = |screen: &mut Screen| matches!(screen, Screen::Slider(s) if s.slide.tells() != Tells::Nobody);
        if let Some(Screen::Slider(slider)) = self.stack.pop_if(theirs) {
            self.open_slider(slider.slide);
        }
    }

    /// Move on by `dt` seconds. True if the screen should be drawn again.
    pub(super) fn tick_reach(&mut self, dt: f32) -> bool {
        let off = self.off_wifi();
        self.reach.age += dt;
        self.reach.back = self.reach.back.map(|t| t + dt).filter(|t| *t < READ_FOR);
        match self.reach.stage {
            Stage::Network if off => {}
            _ if off => self.reach_turn(Stage::Network),
            Stage::Here => self.reach_on(),
            Stage::Network => {
                if self.reach.age >= self.reach.due || self.reach.called {
                    self.reach_back();
                }
                self.reach_on();
            }
            Stage::Rooms => self.read_rooms(dt),
        }
        if let Some(doubt) = &mut self.reach.doubt {
            doubt.age += dt;
            if doubt.age >= DOUBT {
                self.settle_doubt();
            }
        }
        let shown = self.reach_shown();
        // The first words stay for as long as reading a room mostly takes.
        if shown && (self.reach.seen == 0.0 || self.reach.stage != Stage::Rooms || self.reach.age >= READ_SAID) {
            self.volume_shown = 0.0;
            let words = self.reach_words();
            self.dirty |= words != self.reach.words;
            self.reach.words = words;
        }
        if !self.reach_fading() {
            return false;
        }
        let step = dt / FADE;
        self.reach.seen = if shown { (self.reach.seen + step).min(1.0) } else { (self.reach.seen - step).max(0.0) };
        true
    }

    /// Read the rooms that are to be, one after another.
    fn read_rooms(&mut self, dt: f32) {
        self.reach.wait = (self.reach.wait - dt).max(0.0);
        let Some(room) = self.unread() else {
            self.fresh_slider();
            return self.reach_turn(Stage::Here);
        };
        if self.reach.wait == 0.0 && self.reach.asked.as_ref().is_none_or(|(_, of)| *of != room) {
            let token = self.next_id;
            self.next_id += 1;
            self.requests.push(Request::PostFor { token, path: format!("/api/zones/{}/refresh", encode(&room)), body: String::new() });
            self.reach.asked = Some((token, room));
        }
    }

    /// Seconds until something here is due.
    pub(super) fn reach_wake(&self) -> Option<f32> {
        let r = &self.reach;
        let doubt = r.doubt.as_ref().map(|d| DOUBT - d.age);
        let said = (r.stage != Stage::Here && r.age < r.due && r.due.is_finite()).then(|| r.due - r.age);
        let read = (r.stage == Stage::Rooms).then(|| if r.wait > 0.0 || r.asked.is_none() { r.wait } else { READ_FOR - r.back.unwrap_or(READ_FOR) });
        [doubt, said, read].into_iter().flatten().map(|t| t.max(0.0)).min_by(f32::total_cmp)
    }
}

fn off_network(wifi: Wifi) -> Wifi {
    Wifi { connected: None, link: None, signal: 0, needed: false, ..wifi }
}
