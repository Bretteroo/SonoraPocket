// SPDX-License-Identifier: AGPL-3.0-only

//! The commands on their way to the backend, which passes them on to the
//! speakers.
//!
//! They go out one after another, in the order they were asked for: a song
//! is chosen before it is played. But a speaker with a poor connection can
//! take half a minute to answer, and nothing else should have to wait for
//! that. So a command has the road to itself for a moment only, and then
//! holds up no more than what depends on it (`Whose::waits_for`).

use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use sonora_ui::model::Request;

/// How long a command has the road to itself. A speaker that is well
/// answers in a small part of this.
const ALONE: Duration = Duration::from_millis(500);
/// How long what depends on a command waits for its answer.
const HELD: Duration = Duration::from_secs(12);
/// How long Play, Pause, and Stop do. The backend shows a press as soon as it
/// hears of it, and someone is looking for that.
const PRESSED: Duration = Duration::from_secs(2);
/// How many can be under way at once. A room that gives no answer can have
/// several of them.
const THREADS: usize = 16;

pub struct Commands {
    shared: Arc<Shared>,
}

#[derive(Default)]
struct Shared {
    road: Mutex<Road>,
    change: Condvar,
}

#[derive(Default)]
struct Road {
    waiting: Vec<Request>,
    under_way: Vec<UnderWay>,
    sent: u64,
    closed: bool,
}

struct UnderWay {
    number: u64,
    whose: Whose,
    since: Instant,
}

impl Commands {
    /// Start the threads that send each command with `send`, which returns
    /// once it is answered.
    pub fn start(send: impl Fn(Request) + Send + Sync + 'static) -> Commands {
        let shared = Arc::new(Shared::default());
        let send = Arc::new(send);
        for _ in 0..THREADS {
            let (shared, send) = (shared.clone(), send.clone());
            thread::spawn(move || {
                while let Some((number, request)) = shared.wait() {
                    send(request);
                    shared.road.lock().unwrap().answered(number);
                    shared.change.notify_all();
                }
            });
        }
        Commands { shared }
    }

    pub fn send(&self, request: Request) {
        self.shared.road.lock().unwrap().add(request);
        self.shared.change.notify_all();
    }
}

impl Drop for Commands {
    fn drop(&mut self) {
        self.shared.road.lock().unwrap().closed = true;
        self.shared.change.notify_all();
    }
}

impl Shared {
    /// The next command, once one may go out, and its number. None when
    /// all have gone and there will be no more.
    fn wait(&self) -> Option<(u64, Request)> {
        let mut road = self.road.lock().unwrap();
        while !(road.closed && road.waiting.is_empty()) {
            let now = Instant::now();
            if let Some(next) = road.next(now) {
                return Some(next);
            }
            road = match road.eases(now) {
                Some(left) => self.change.wait_timeout(road, left).unwrap().0,
                None => self.change.wait(road).unwrap(),
            };
        }
        None
    }
}

impl Road {
    /// Of several levels for one room that wait, only the last matters.
    fn add(&mut self, request: Request) {
        self.waiting.retain(|earlier| !superseded(earlier, &request));
        self.waiting.push(request);
    }

    /// Takes the first command that may go out now.
    fn next(&mut self, now: Instant) -> Option<(u64, Request)> {
        let out = |u: &UnderWay| now.saturating_duration_since(u.since);
        if self.under_way.iter().any(|u| out(u) < ALONE) {
            return None;
        }
        let whose: Vec<Whose> = self.waiting.iter().map(Whose::of).collect();
        let i = (0..whose.len()).find(|&i| {
            let me = &whose[i];
            !self.under_way.iter().any(|u| me.waits_for(&u.whose, out(u))) && !whose[..i].iter().any(|w| me.waits_for(w, Duration::ZERO))
        })?;
        let request = self.waiting.remove(i);
        self.sent += 1;
        self.under_way.push(UnderWay { number: self.sent, whose: Whose::of(&request), since: now });
        Some((self.sent, request))
    }

    fn answered(&mut self, number: u64) {
        self.under_way.retain(|u| u.number != number);
    }

    /// How long until one of those under way holds up less than it does
    /// now. None when nothing waits for that.
    fn eases(&self, now: Instant) -> Option<Duration> {
        if self.waiting.is_empty() {
            return None;
        }
        let left = |u: &UnderWay| [ALONE, PRESSED, HELD].map(|d| d.saturating_sub(now.saturating_duration_since(u.since)));
        self.under_way.iter().flat_map(left).filter(|d| !d.is_zero()).min()
    }
}

/// What a command is about.
#[derive(Clone, Copy, Debug, PartialEq)]
enum About {
    /// How loud a room is.
    Sound,
    Play,
    /// Pause and Stop.
    Silence,
    /// Which rooms play together.
    Grouping,
    Rest,
}

/// Whom a command is for. All that names no room is for one more, without
/// a name.
#[derive(Debug, PartialEq)]
struct Whose {
    rooms: Vec<String>,
    about: About,
}

impl Whose {
    fn of(request: &Request) -> Whose {
        let (path, body) = match request {
            Request::Post { path, body } | Request::Put { path, body } => (path.as_str(), body.as_str()),
            Request::Delete { path } => (path.as_str(), ""),
            _ => ("", ""),
        };
        let mut parts = path.split('?').next().unwrap_or("").trim_start_matches("/api/").splitn(3, '/');
        let (kind, room, verb) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""), parts.next().unwrap_or(""));
        if !matches!(kind, "zones" | "queue") {
            return Whose { rooms: vec![String::new()], about: About::Rest };
        }
        let about = match verb {
            "volume" | "mute" => About::Sound,
            "transport/play" => About::Play,
            "transport/pause" | "transport/stop" => About::Silence,
            "group" | "delegate" | "stereo-pair" | "separate" => About::Grouping,
            _ => About::Rest,
        };
        let mut rooms = vec![room.to_owned()];
        if about == About::Grouping {
            let body: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
            rooms.extend(["coordinator", "heir", "right_uuid"].iter().filter_map(|k| body.get(k)?.as_str().map(str::to_owned)));
        }
        Whose { rooms, about }
    }

    /// Whether this has to wait for a command asked for before it, which
    /// went out so long ago.
    fn waits_for(&self, before: &Whose, out: Duration) -> bool {
        use About::{Grouping, Play, Silence, Sound};
        let same = self.rooms.iter().any(|room| before.rooms.contains(room));
        match (self.about, before.about) {
            // The last of two levels has to be the last to arrive, however
            // long the first is on its way.
            (Sound, Sound) => same,
            // A room is turned down or made silent at once. But it plays
            // only when it has been turned down.
            (Sound, _) | (Silence, Sound) => false,
            // The backend passes a room's presses on to its speaker in turn,
            // and leaves out those that another came after.
            (Play | Silence, Play | Silence) => false,
            (Play | Silence, _) => same && out < PRESSED,
            // Rooms join and leave one after another, as in Sonora.
            (Grouping, Grouping) => out < HELD,
            _ => same && out < HELD,
        }
    }
}

/// Whether `later` says all that `request` does: both are levels for one
/// room, or for one group. A group's goes by its leader's path, as the
/// leader's own does.
fn superseded(request: &Request, later: &Request) -> bool {
    let group = |body: &str| body.contains("\"group\":true");
    match (request, later) {
        (Request::Post { path, body }, Request::Post { path: p, body: b }) => path.ends_with("/volume") && p == path && group(b) == group(body),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{channel, RecvTimeoutError};

    fn post(path: &str) -> Request {
        Request::Post { path: format!("/api/{path}"), body: String::new() }
    }

    fn told(path: &str, body: &str) -> Request {
        Request::Post { path: format!("/api/{path}"), body: body.into() }
    }

    fn level(uuid: &str, level: u8, group: bool) -> Request {
        told(&format!("zones/{uuid}/volume"), &if group { format!("{{\"level\":{level},\"group\":true}}") } else { format!("{{\"level\":{level}}}") })
    }

    fn road(requests: impl IntoIterator<Item = Request>) -> Road {
        let mut road = Road::default();
        for request in requests {
            road.add(request);
        }
        road
    }

    /// What goes out by `now` while nothing is answered but what is quick:
    /// the commands not in `stuck`.
    fn out(road: &mut Road, now: Instant, stuck: &[&str]) -> Vec<String> {
        let mut all = Vec::new();
        while let Some((number, request)) = road.next(now) {
            let (Request::Post { path, body } | Request::Put { path, body }) = request else { panic!() };
            let path = path.trim_start_matches("/api/").to_owned();
            if stuck.contains(&path.as_str()) {
                all.push(format!("{path}{body}"));
                break;
            }
            road.answered(number);
            all.push(format!("{path}{body}"));
        }
        all
    }

    #[test]
    fn only_the_last_of_several_levels_is_sent_but_a_groups_is_not_its_leaders() {
        assert!(superseded(&level("A", 20, true), &level("A", 22, true)));
        assert!(!superseded(&level("A", 20, true), &level("B", 9, true)));
        assert!(!superseded(&level("A", 20, true), &level("A", 22, false)), "the leader's own level");
        assert!(!superseded(&level("A", 22, false), &level("A", 24, true)));
        assert!(superseded(&level("A", 22, false), &level("A", 24, false)));
        assert!(!superseded(&post("zones/A/transport/next"), &post("zones/A/transport/next")));
        let mut road = road([level("A", 20, false), post("zones/A/transport/next"), level("A", 21, false), level("A", 22, false)]);
        assert_eq!(out(&mut road, Instant::now(), &[]), ["zones/A/transport/next", "zones/A/volume{\"level\":22}"]);
    }

    #[test]
    fn commands_go_out_in_the_order_they_were_asked_for() {
        let paths = ["zones/A/seek", "zones/B/transport/play", "zones/A/transport/play", "refresh", "queue/A/save", "zones/A/mute", "scenes"];
        assert_eq!(out(&mut road(paths.map(post)), Instant::now(), &[]), paths);
    }

    #[test]
    fn a_room_that_does_not_answer_holds_up_only_itself() {
        let start = Instant::now();
        let mut road = road(["zones/A/seek", "zones/A/transport/play", "zones/B/transport/play", "queue/A/save", "refresh", "zones/A/mute"].map(post));
        assert_eq!(out(&mut road, start, &["zones/A/seek"]), ["zones/A/seek"]);
        assert!(out(&mut road, start + ALONE / 2, &[]).is_empty(), "it has the road to itself at first");
        assert_eq!(out(&mut road, start + ALONE, &[]), ["zones/B/transport/play", "refresh", "zones/A/mute"]);
        // Its own wait longer, but no longer than makes sense.
        assert_eq!(road.eases(start + ALONE), Some(PRESSED - ALONE));
        assert_eq!(out(&mut road, start + PRESSED, &[]), ["zones/A/transport/play"]);
        assert_eq!(road.eases(start + PRESSED), Some(HELD - PRESSED));
        assert_eq!(out(&mut road, start + HELD, &[]), ["queue/A/save"]);
        assert_eq!(road.eases(start + HELD), None);
    }

    #[test]
    fn a_press_does_not_wait_for_the_one_before_it() {
        let start = Instant::now();
        let mut road = road(["zones/A/transport/pause", "zones/A/transport/play", "zones/A/transport/pause", "zones/A/transport/next"].map(post));
        assert_eq!(out(&mut road, start, &["zones/A/transport/pause"]), ["zones/A/transport/pause"]);
        assert!(out(&mut road, start + ALONE / 2, &[]).is_empty(), "they are to reach the backend in order");
        assert_eq!(out(&mut road, start + ALONE, &[]), ["zones/A/transport/play", "zones/A/transport/pause"]);
        assert_eq!(out(&mut road, start + HELD, &[]), ["zones/A/transport/next"]);
    }

    #[test]
    fn a_level_on_its_way_holds_up_play_but_not_pause() {
        let start = Instant::now();
        let mut road = road([level("A", 9, false)]);
        assert_eq!(out(&mut road, start, &["zones/A/volume"]).len(), 1);
        for request in [post("zones/A/transport/pause"), post("zones/A/transport/play"), level("A", 8, false), level("A", 7, false), level("B", 5, false)] {
            road.add(request);
        }
        assert_eq!(out(&mut road, start + ALONE, &[]), ["zones/A/transport/pause", "zones/B/volume{\"level\":5}"]);
        assert_eq!(out(&mut road, start + PRESSED, &[]), ["zones/A/transport/play"]);
        // A later level never passes an earlier one, which would then be
        // the last to arrive.
        assert!(out(&mut road, start + HELD * 5, &[]).is_empty());
        road.answered(1);
        assert_eq!(out(&mut road, start + HELD * 5, &[]), ["zones/A/volume{\"level\":7}"]);
    }

    #[test]
    fn rooms_are_grouped_one_after_another() {
        let start = Instant::now();
        let mut road = road([
            told("zones/A/delegate", "{\"heir\":\"B\"}"),
            told("zones/C/group", "{\"coordinator\":\"B\"}"),
            post("zones/B/transport/play"),
            post("zones/C/transport/pause"),
            post("zones/D/transport/play"),
            told("zones/E/stereo-pair", "{\"right_uuid\":\"F\"}"),
            post("zones/F/transport/next"),
        ]);
        assert_eq!(out(&mut road, start, &["zones/A/delegate"]), ["zones/A/delegate{\"heir\":\"B\"}"]);
        assert_eq!(out(&mut road, start + ALONE, &[]), ["zones/D/transport/play"]);
        assert_eq!(out(&mut road, start + HELD, &[]).len(), 5);
        assert_eq!(Whose::of(&Request::Delete { path: "/api/zones/A/group".into() }), Whose { rooms: vec!["A".into()], about: About::Grouping });
        assert_eq!(Whose::of(&Request::Delete { path: "/api/alarms/3?zone=A".into() }), Whose { rooms: vec![String::new()], about: About::Rest });
        assert_eq!(Whose::of(&Request::Delete { path: "/api/queue/A".into() }), Whose { rooms: vec!["A".into()], about: About::Rest });
    }

    #[test]
    fn a_command_that_is_not_answered_lets_another_rooms_pass() {
        let (went, came) = channel();
        let (free, held) = channel::<()>();
        let held = Mutex::new(held);
        let commands = Commands::start(move |request| {
            let room = Whose::of(&request).rooms.remove(0);
            went.send(room.clone()).unwrap();
            if room == "A" {
                let _ = held.lock().unwrap().recv();
            }
        });
        let start = Instant::now();
        for path in ["zones/A/seek", "zones/B/transport/pause", "zones/A/transport/next", "zones/C/transport/pause"] {
            commands.send(post(path));
        }
        // What waits is still sent when the client goes.
        drop(commands);
        let next = || came.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(next(), "A");
        assert_eq!(next(), "B");
        assert!(start.elapsed() >= ALONE);
        assert_eq!(next(), "C");
        assert_eq!(came.recv_timeout(Duration::from_millis(200)), Err(RecvTimeoutError::Timeout));
        free.send(()).unwrap();
        assert_eq!(next(), "A");
        free.send(()).unwrap();
        // With the last of its threads gone, so is what they send with.
        assert_eq!(came.recv_timeout(Duration::from_secs(5)), Err(RecvTimeoutError::Disconnected));
    }
}
