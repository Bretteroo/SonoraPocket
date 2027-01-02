// SPDX-License-Identifier: AGPL-3.0-only

//! Sending the usage report (`sonora_ui`'s `app/usage.rs` makes it): as soon
//! as the owner says yes, and then once in each calendar week.
//!
//! The week last reported is kept in a file that updates leave alone, so a
//! player that has reported does not report again in the same week under a
//! newer version. The collector knows no player from another and could not
//! tell, so everything here leans to one side: the week is written down
//! before the report goes, and taken back only if it certainly was not
//! counted. A report that may have arrived counts as sent.
//!
//! The version it was counted as is kept beside the week. Once the player
//! runs another one, after an update or after going back from one, it says
//! so (`Due::Update`), and the collector moves one player from the one
//! version's total to the other's. That goes the way a report does, and only
//! within that week: the next one's report says the version anyway.
//!
//! A yes is no exception: turned off and on again in a week that has had its
//! report, a player sends no second one.
//!
//! Weeks run from Sunday to Saturday, in UTC, as the collector counts them. Up
//! to version 0.1.2 they ran from Monday to Sunday under the same numbers, and
//! the collector knows those versions by what they report. A player that
//! reported in the week before leaves a new one's first hour alone, since a
//! collector whose clock is a little behind would count the report in the
//! week that has had one.
//!
//! A report goes at once after a yes, and otherwise not right after a start
//! or after waking, as with the look for updates (`looks.rs`). With no
//! network it is tried again, soon at first and then less and less often. It
//! never wakes the player, keeps it from sleeping, or switches Wi-Fi on.
//!
//! When a report can't be sent, or the collector fails, the owner sees no
//! sign of it: nothing is shown, and nothing goes to the log.
//!
//! What a report adds up over its week is seen here too (`Seen`), and given
//! to the app a day at a time (`Day`): whether the player was used, what the
//! lit screen takes from the battery, and crashes. The app has crashed if
//! the one before it, in the same boot of the player, never came to its end,
//! where it takes back a mark it made at its start.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::Value;
use sonora_ui::app::{App, Day, Usage};
use sonora_ui::zones::{date_of, days};
use sonora_update::VERSION;

use crate::device::Clock;
use crate::installed::Installed;
use crate::linux::boot_id;

/// Where reports go. `SONORA_POCKET_COLLECTOR` names another collector when
/// Sonora Pocket is built, and the file `usage-url` under the root one for a
/// player being worked on.
const COLLECTOR: &str = match option_env!("SONORA_POCKET_COLLECTOR") {
    Some(url) => url,
    None => "https://stats.sonoracontroller.com/v1/report",
};
/// How soon after the player starts or wakes: at first it is not on its
/// network yet.
const FIRST: Duration = Duration::from_secs(90);
/// How soon to try again with no network, twice as long after each try up to
/// the longest, and after the collector would not count the report.
const AGAIN: Duration = Duration::from_secs(30);
const AGAIN_LONGEST: Duration = Duration::from_secs(3600);
const AGAIN_REFUSED: Duration = Duration::from_secs(24 * 3600);
/// How often to look whether a report is due, and whether the clock is right
/// yet.
const LOOK: Duration = Duration::from_secs(30);
/// How long a new week is left alone after one that had a report.
const EDGE: Duration = Duration::from_secs(3600);

/// The week last reported, under the root.
const REPORTED: &str = "state/usage-reported";
/// The version this player was counted as, after that week, `2026-W53
/// 0.1.3`, under the root. It is a file of its own because versions up to
/// 0.1.2, which an update may be undone to, take all of the other file for
/// the week. They don't write this one, so once one of them has reported,
/// the two name different weeks.
const COUNTED_AS: &str = "state/usage-counted";
/// The owner's answer and what was used, under the root.
const KEPT: &str = "state/usage.json";
/// The app's mark while it runs, under the root: how many crashes are not in
/// any day yet, and the boot it runs in.
const RUNNING: &str = "state/running";
/// How long what the lit screen took from the battery is held before it goes
/// into the day, which writes a file.
const LIT: f32 = 900.0;

/// What came of sending a report.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Sent {
    /// It was counted, or may have been.
    Counted,
    /// It never left, for want of a network.
    Unreached,
    /// The collector would not count it, or the week could not be written
    /// down first.
    Refused,
}

/// What is to be sent.
enum Due<'a> {
    /// The week's report.
    Report,
    /// Only that this player, counted as the version `was` in the week under
    /// way, has another one now.
    Update { week: &'a str, was: &'a str },
}

/// What the collector has of this player: the week it last reported in,
/// `2026-W53`, and the version it is counted as there, if that is known.
#[derive(Clone, Debug, Default, PartialEq)]
struct Counted {
    week: Option<String>,
    version: Option<String>,
}

impl Counted {
    fn read(root: &Path) -> Counted {
        let read = |name| fs::read_to_string(root.join(name)).ok().map(|text| text.trim().to_owned()).filter(|text| !text.is_empty());
        let week = read(REPORTED);
        let version = week.as_ref().and_then(|week| {
            let kept = read(COUNTED_AS).and_then(|text| text.strip_prefix(week.as_str())?.strip_prefix(' ').map(str::to_owned));
            // With none kept for that week, the report came from a version
            // that keeps none: the one before this.
            kept.or_else(|| sonora_update::version_before(root))
        });
        Counted { week, version }
    }

    /// Write it down. The version goes first, since a week without one is
    /// taken for the report of the version before this.
    fn keep(&self, root: &Path) -> io::Result<()> {
        let version = self.week.as_ref().zip(self.version.as_ref()).map(|(week, version)| format!("{week} {version}"));
        for (name, text) in [(COUNTED_AS, &version), (REPORTED, &self.week)] {
            let file = root.join(name);
            match text {
                Some(text) => keep(&file, text)?,
                None if file.exists() => fs::remove_file(&file)?,
                None => (),
            }
        }
        Ok(())
    }
}

/// What a pass sees of the player.
pub struct Seen {
    /// When someone last used it.
    pub used: Instant,
    /// The battery's charge, 0 to 1, while the screen is on and no cable is
    /// in.
    pub draining: Option<f32>,
    /// How many times the backend has died since the pass before.
    pub backend_crashes: u32,
}

/// What the battery loses while the screen is on.
#[derive(Default)]
struct Drain {
    /// When it was last looked at, and the charge the next loss is told
    /// from, in percent.
    last: Option<(Instant, u32)>,
    lit: f32,
    drained: u32,
}

impl Drain {
    fn pass(&mut self, now: Instant, charge: Option<f32>) {
        let charge = charge.map(|charge| (charge * 100.0).round() as u32);
        self.last = charge.map(|charge| {
            let Some((then, from)) = self.last else { return (now, charge) };
            self.lit += (now - then).as_secs_f32();
            // The charge is read every few seconds, in which it cannot lose
            // two percent: more than one, either way, is the gauge putting
            // itself right. One percent up is only its last digit.
            self.drained += u32::from(charge + 1 == from);
            (now, if charge == from + 1 { from } else { charge })
        });
    }

    /// All there is so far, for the day, if the screen went dark or there is
    /// much of it.
    fn take(&mut self) -> Day {
        if self.lit < 1.0 || (self.last.is_some() && self.lit < LIT) {
            return Day::default();
        }
        let day = Day { lit: self.lit as u32, drained: self.drained, ..Day::default() };
        (self.lit, self.drained) = (0.0, 0);
        day
    }
}

/// Mark that the app runs from here on, in this boot of the player. Returns
/// how many have crashed that are in no day's number yet: with a mark from
/// the same boot still there, the one before this did.
fn begin(root: &Path, boot: &str) -> u32 {
    let text = fs::read_to_string(root.join(RUNNING)).unwrap_or_default();
    let mut words = text.split_whitespace();
    let before: u32 = words.next().and_then(|count| count.parse().ok()).unwrap_or(0);
    let crashes = before + u32::from(words.next().is_some_and(|was| was == boot));
    mark(root, crashes, Some(boot));
    crashes
}

/// Make the mark, or, with no boot to name, take it back.
fn mark(root: &Path, crashes: u32, boot: Option<&str>) {
    let file = root.join(RUNNING);
    let _ = match boot {
        None if crashes == 0 => fs::remove_file(file),
        boot => fs::write(file, format!("{crashes} {}", boot.unwrap_or_default())),
    };
}

pub struct Reports {
    root: PathBuf,
    /// Where they go; none on a program that must not send any.
    to: Option<String>,
    installed: Installed,
    /// This program's own.
    version: &'static str,
    counted: Counted,
    /// The owner let this player be counted, as of the pass before.
    shares: bool,
    /// When to look next whether a report is due, and at the clock for the
    /// day of installation.
    next: SystemTime,
    day_next: SystemTime,
    /// How long to wait after the next try that finds no network.
    again: Duration,
    /// A report or an update on its way, with what was counted before it.
    under_way: Option<(Receiver<Sent>, Counted)>,
    /// What today has had that the app has not been given yet, and when to
    /// look next whether the clock is right for that.
    today: Day,
    today_next: SystemTime,
    /// When the player was last used, as of the pass before.
    used: Option<Instant>,
    drain: Drain,
    /// This boot of the player.
    boot: String,
    /// The week the app has been told this player last reported in.
    told: Option<String>,
}

impl Reports {
    /// Read what was kept, and hand the app its part. To be called before
    /// this run writes anything else under the root (`Installed::read`).
    pub fn start(root: &Path, app: &mut App) -> Reports {
        app.set_usage(kept(&fs::read_to_string(root.join(KEPT)).unwrap_or_default()), true);
        // A version that did not run was given up, and its number written
        // down, by the one before it.
        if let Some(at) = fs::metadata(root.join("state/refused")).and_then(|m| m.modified()).ok().and_then(|at| at.duration_since(UNIX_EPOCH).ok()) {
            app.set_update_undone(at.as_secs() as i64);
        }
        let program = std::env::current_exe().unwrap_or_default();
        let mut reports = Reports::new(root, destination(root, &program), SystemTime::now());
        app.set_installed(reports.installed.day().map(str::to_owned));
        reports.shares = app.usage_shared();
        reports.tell_week(app);
        reports.boot = boot_id();
        reports.today.app_crashes = begin(root, &reports.boot);
        reports
    }

    fn new(root: &Path, to: Option<String>, now: SystemTime) -> Reports {
        Reports { root: root.to_owned(), to, installed: Installed::read(root), version: VERSION, counted: Counted::read(root), shares: false, next: now + FIRST, day_next: now, again: AGAIN, under_way: None, today: Day::default(), today_next: now, used: None, drain: Drain::default(), boot: String::new(), told: None }
    }

    /// The player woke, and is not back on its network yet.
    pub fn woke(&mut self, now: SystemTime) {
        self.next = self.next.max(now + FIRST);
    }

    /// Keep what the app has changed.
    pub fn save(&self, app: &mut App) {
        if let Some(kept) = app.take_usage_changed() {
            if let Err(error) = serde_json::to_string_pretty(kept).map_err(io::Error::from).and_then(|text| keep(&self.root.join(KEPT), &text)) {
                eprintln!("usage: {error}");
            }
        }
    }

    /// The app ends in good order.
    pub fn end(&mut self, app: &mut App, clock: impl Fn() -> Clock) {
        self.drain.pass(Instant::now(), None);
        self.today.add(self.drain.take());
        self.add_today(app, clock);
        self.save(app);
        mark(&self.root, self.today.app_crashes, None);
    }

    /// Give the app what today has had, if the clock knows what day it is.
    fn add_today(&mut self, app: &mut App, clock: impl Fn() -> Clock) {
        if self.today == Day::default() || !clock().right {
            return;
        }
        // (By the clock itself: the app is told the time later in a pass, and
        // at its first has not been told any.)
        let day = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_secs() / 86_400);
        let more = std::mem::take(&mut self.today);
        app.add_usage(day as i64, more);
        if more.app_crashes > 0 {
            self.save(app);
            mark(&self.root, 0, Some(&self.boot));
        }
    }

    /// Once a pass while the player is awake: see what it is used for, and
    /// send a report if one is due.
    pub fn pass(&mut self, app: &mut App, clock: impl Fn() -> Clock, seen: Seen) {
        self.save(app);
        let now = SystemTime::now();
        // A yes sends a report at once, with all that is otherwise looked at
        // only now and then.
        if !std::mem::replace(&mut self.shares, app.usage_shared()) && self.shares {
            (self.next, self.day_next, self.today_next, self.again) = (now, now, now, AGAIN);
        }
        self.today.used |= self.used.replace(seen.used).is_some_and(|before| before != seen.used);
        self.today.backend_crashes += seen.backend_crashes;
        self.drain.pass(Instant::now(), seen.draining);
        self.today.add(self.drain.take());
        if self.today != Day::default() && come(&mut self.today_next, now) {
            self.add_today(app, &clock);
        }
        if self.installed.open() && come(&mut self.day_next, now) {
            self.installed.settle(clock(), now);
            app.set_installed(self.installed.day().map(str::to_owned));
        }
        self.send_due(now, clock, |due| match due {
            Due::Report => app.usage_report(),
            Due::Update { week, was } => app.usage_update(week, was),
        });
        self.tell_week(app);
    }

    fn tell_week(&mut self, app: &mut App) {
        if self.told != self.counted.week {
            self.told.clone_from(&self.counted.week);
            app.set_reported(self.told.clone());
        }
    }

    /// Send what `say` gives for it, if something is due and the owner lets
    /// it be said.
    fn send_due(&mut self, now: SystemTime, clock: impl Fn() -> Clock, say: impl Fn(Due) -> Option<String>) {
        if let Some((news, before)) = &self.under_way {
            let sent = match news.try_recv() {
                Ok(sent) => sent,
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => Sent::Counted,
            };
            if sent != Sent::Counted {
                self.counted = before.clone();
            }
            (self.next, self.again) = match sent {
                Sent::Counted => (self.next, AGAIN),
                Sent::Unreached => (now + self.again, (self.again * 2).min(AGAIN_LONGEST)),
                Sent::Refused => (now + AGAIN_REFUSED, AGAIN),
            };
            self.under_way = None;
        }
        let Some(to) = self.to.as_ref().filter(|_| come(&mut self.next, now)) else { return };
        let week = week_of(now);
        let due = match &self.counted {
            Counted { week: Some(last), version: Some(was) } if *last == week && was != self.version => Due::Update { week: last, was },
            Counted { week: Some(last), .. } if *last >= week_of(now - EDGE) => return,
            _ => Due::Report,
        };
        // The day of installation is found out first, for the report to say.
        if self.installed.open() || !clock().right {
            return;
        }
        let Some(text) = say(due) else { return };
        let counted = Counted { week: Some(week), version: Some(self.version.to_owned()) };
        let before = std::mem::replace(&mut self.counted, counted.clone());
        let (news_in, news) = channel();
        let (to, root, taken_back) = (to.clone(), self.root.clone(), before.clone());
        std::thread::spawn(move || {
            let sent = if counted.keep(&root).is_ok() { send(&to, &text) } else { Sent::Refused };
            if sent != Sent::Counted {
                let _ = taken_back.keep(&root);
            }
            let _ = news_in.send(sent);
        });
        self.under_way = Some((news, before));
    }
}

/// Whether `next` has come. If it has, the one after it is a while off. No
/// wait here is longer than a day: a clock that is set back would otherwise
/// leave the next look out of reach.
fn come(next: &mut SystemTime, now: SystemTime) -> bool {
    let come = now >= *next;
    *next = if come { now + LOOK } else { (*next).min(now + AGAIN_REFUSED) };
    come
}

/// Where this program sends its reports. Only a released version, started
/// from the folder it was installed in, sends them to the collector the
/// totals come from. A build a developer sends to a player lies in a folder
/// numbered with the time it was made (`0.1.0+20261213153000`), which the
/// program itself does not know, and one tried by hand lies in no version's
/// folder.
fn destination(root: &Path, program: &Path) -> Option<String> {
    let folder = root.join("versions").join(VERSION);
    let released = !VERSION.contains('+') && program.parent().is_some_and(|at| fs::canonicalize(&folder).is_ok_and(|folder| at == folder));
    let elsewhere = fs::read_to_string(root.join("usage-url")).ok().map(|url| url.trim().to_owned()).filter(|url| !url.is_empty());
    let to = elsewhere.unwrap_or_else(|| COLLECTOR.to_owned());
    (released || host(&to) != host(COLLECTOR)).then_some(to)
}

/// The host a URL names, whatever its scheme, port, and letters.
fn host(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    let host = authority.rsplit('@').next().unwrap_or(authority).split(':').next().unwrap_or(authority);
    host.trim_end_matches('.').to_lowercase()
}

/// The week a moment is in, in UTC: `2026-W53`. It began on a Sunday, and has
/// the number that ISO 8601 gives the week that begins a day later, on its
/// Monday: a week is numbered in the year its Thursday is in.
fn week_of(at: SystemTime) -> String {
    let day = (at.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() / 86_400) as i64;
    // The first of January 1970 was a Thursday.
    let thursday = day - (day + 4).rem_euclid(7) + 4;
    let year = date_of(thursday * 86_400).0;
    format!("{year:04}-W{:02}", (thursday - days(year, 1, 1)) / 7 + 1)
}

/// Post a report or an update. The collector says `{"counted":true}` or
/// `{"counted":false}`; whatever else comes back may mean either.
fn send(to: &str, text: &str) -> Sent {
    // No version in the name: the web host's own log keeps it beside the
    // address the report came from.
    let agent = ureq::AgentBuilder::new().user_agent("Sonora-Pocket").redirects(0).timeout_connect(Duration::from_secs(15)).timeout(Duration::from_secs(45)).build();
    let response = match agent.post(to).set("Content-Type", "application/json").send_string(text) {
        Ok(response) | Err(ureq::Error::Status(_, response)) => response,
        Err(ureq::Error::Transport(error)) => {
            // The name was not found, or no connection was made: nothing had
            // been sent.
            return if matches!(error.kind(), ureq::ErrorKind::Dns | ureq::ErrorKind::ConnectionFailed) { Sent::Unreached } else { Sent::Counted };
        }
    };
    let status = response.status();
    let mut answer = String::new();
    let _ = response.into_reader().take(4096).read_to_string(&mut answer);
    let counted = serde_json::from_str::<Value>(&answer).ok().and_then(|a| a.get("counted")?.as_bool());
    // A redirection and a request the server calls wrong are not counted by
    // anyone.
    if counted == Some(false) || (counted.is_none() && (300..500).contains(&status)) {
        return Sent::Refused;
    }
    Sent::Counted
}

/// What the file `KEPT` says. The owner is asked only once, so the answer
/// counts even where another version wrote the rest in a way this one can't
/// read.
fn kept(text: &str) -> Usage {
    serde_json::from_str(text).unwrap_or_else(|_| {
        let file: Value = serde_json::from_str(text).unwrap_or_default();
        Usage { share: file["share"].as_bool(), ..Usage::default() }
    })
}

/// Write a small file so that a power cut leaves the old one or the new one,
/// whole, and the new one once this returns.
pub fn keep(file: &Path, text: &str) -> io::Result<()> {
    let folder = file.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(folder)?;
    let scratch = file.with_extension("next");
    let mut out = File::create(&scratch)?;
    out.write_all(text.as_bytes())?;
    out.sync_all()?;
    fs::rename(&scratch, file)?;
    File::open(folder)?.sync_all()
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    use sonora_ui::app::Settings;
    use sonora_ui::input::Input;
    use sonora_ui::model::Event;

    use super::*;

    const DAY: Duration = Duration::from_secs(24 * 3600);
    const RIGHT: Clock = Clock { right: true, starts_at: None };
    const WRONG: Clock = Clock { right: false, starts_at: None };
    const COUNTED: &str = "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n{\"counted\":true,\"week\":\"2027-W02\"}";
    const REFUSED: &str = "HTTP/1.1 400 Bad Request\r\nConnection: close\r\n\r\n{\"counted\":false,\"why\":\"model\"}";

    fn root(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("sonora-usage-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("state")).unwrap();
        root
    }

    /// Eight in the morning, so many days after the Tuesday of the second
    /// week of 2027.
    fn tuesday(days: u32) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(1_799_712_000 + 8 * 3600) + days * DAY
    }

    /// Stands in for the collector: it gives each answer once and keeps the
    /// reports it is sent. With no answers left, it hangs up.
    fn collector(answers: &[&'static str]) -> (String, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let to = format!("http://{}/v1/report", listener.local_addr().unwrap());
        let came = Arc::new(Mutex::new(Vec::new()));
        let (kept, answers) = (came.clone(), answers.to_vec());
        std::thread::spawn(move || {
            let mut answers = answers.into_iter();
            for stream in listener.incoming() {
                let mut stream = BufReader::new(stream.unwrap());
                let mut length = 0;
                loop {
                    let mut line = String::new();
                    stream.read_line(&mut line).unwrap();
                    if let Some(value) = line.to_lowercase().strip_prefix("content-length:") {
                        length = value.trim().parse().unwrap();
                    }
                    if line.trim().is_empty() {
                        break;
                    }
                }
                let mut report = vec![0; length];
                stream.read_exact(&mut report).unwrap();
                kept.lock().unwrap().push(String::from_utf8(report).unwrap());
                let _ = stream.get_mut().write_all(answers.next().unwrap_or("").as_bytes());
            }
        });
        (to, came)
    }

    /// Look as often as the player does, for `minutes` from `at`, as this
    /// version, and give each report all the time it needs. Returns the
    /// looks that sent one. A report is the version alone here, and an
    /// update both of them: `0.11>0.12`.
    fn run(reports: &mut Reports, at: SystemTime, minutes: u32, version: &'static str) -> Vec<u32> {
        reports.version = version;
        let say = |due: Due| {
            Some(match due {
                Due::Report => version.to_owned(),
                Due::Update { week, was } => {
                    assert_eq!(week, week_of(at));
                    format!("{was}>{version}")
                }
            })
        };
        let mut sent = Vec::new();
        for look in 0..=minutes * 2 {
            let now = at + look * LOOK;
            reports.send_due(now, || RIGHT, say);
            if reports.under_way.is_some() {
                sent.push(look);
            }
            while reports.under_way.is_some() {
                std::thread::sleep(Duration::from_millis(2));
                reports.send_due(now, || RIGHT, say);
            }
        }
        sent
    }

    /// The week and the version kept under the root.
    fn kept_under(root: &Path) -> [String; 2] {
        [REPORTED, COUNTED_AS].map(|name| fs::read_to_string(root.join(name)).unwrap_or_default())
    }

    /// A player whose day of installation is known, started at `now`.
    fn started(root: &Path, to: &str, now: SystemTime) -> Reports {
        fs::write(root.join("state/installed"), "2026-12-23").unwrap();
        Reports::new(root, Some(to.to_owned()), now)
    }

    #[test]
    fn a_player_reports_once_a_week_and_tells_of_an_update_in_between() {
        let root = root("weekly");
        let (to, came) = collector(&[COUNTED; 8]);
        let mut reports = started(&root, &to, tuesday(0));
        run(&mut reports, tuesday(0), 1, "0.11");
        assert!(came.lock().unwrap().is_empty(), "it has only just started");
        run(&mut reports, tuesday(0), 600, "0.11");
        assert_eq!(*came.lock().unwrap(), ["0.11"]);
        assert_eq!(kept_under(&root), ["2027-W02", "2027-W02 0.11"]);
        // Two days later it is updated, and starts again as another version.
        let mut reports = started(&root, &to, tuesday(2));
        assert_eq!(run(&mut reports, tuesday(2), 600, "0.12"), [3], "not before it is back on its network");
        run(&mut reports, tuesday(4), 60, "0.12");
        run(&mut started(&root, &to, tuesday(4)), tuesday(4), 60, "0.12");
        assert_eq!(*came.lock().unwrap(), ["0.11", "0.11>0.12"], "it has reported this week, and told of the update");
        assert_eq!(kept_under(&root), ["2027-W02", "2027-W02 0.12"]);
        // The next week comes, on the Sunday, with another start in it.
        run(&mut reports, tuesday(5), 60, "0.12");
        assert_eq!(kept_under(&root), ["2027-W03", "2027-W03 0.12"]);
        let mut reports = started(&root, &to, tuesday(7));
        run(&mut reports, tuesday(7), 600, "0.12");
        assert_eq!(came.lock().unwrap()[2..], ["0.12"]);
        // Weeks later, and updated meanwhile: one report, for the week it is,
        // none to make up, and nothing to tell besides.
        let mut reports = started(&root, &to, tuesday(40));
        run(&mut reports, tuesday(40), 600, "0.13");
        assert_eq!(came.lock().unwrap()[3..], ["0.13"]);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn going_back_from_an_update_is_told_too() {
        let root = root("undone");
        let (to, came) = collector(&[COUNTED; 4]);
        for (day, version) in [(0, "0.11"), (1, "0.12"), (1, "0.11"), (2, "0.13")] {
            run(&mut started(&root, &to, tuesday(day)), tuesday(day), 10, version);
        }
        assert_eq!(*came.lock().unwrap(), ["0.11", "0.11>0.12", "0.12>0.11", "0.11>0.13"]);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_version_that_did_not_say_what_it_was_counted_as_is_the_one_before() {
        // As the versions up to 0.1.2 leave it, and as one of them leaves it
        // that an update was undone to.
        for (at, kept) in [None, Some("2027-W01 0.12")].into_iter().enumerate() {
            let root = root(&format!("before-{at}"));
            fs::write(root.join(REPORTED), "2027-W02").unwrap();
            if let Some(kept) = kept {
                fs::write(root.join(COUNTED_AS), kept).unwrap();
            }
            let (to, came) = collector(&[COUNTED; 2]);
            // With no version before this one, there is nothing to tell.
            run(&mut started(&root, &to, tuesday(0)), tuesday(0), 10, "0.13");
            assert!(came.lock().unwrap().is_empty());
            std::os::unix::fs::symlink("versions/0.11+20270112080000", root.join("previous")).unwrap();
            run(&mut started(&root, &to, tuesday(0)), tuesday(0), 10, "0.13");
            run(&mut started(&root, &to, tuesday(1)), tuesday(1), 10, "0.13");
            assert_eq!(*came.lock().unwrap(), ["0.11>0.13"]);
            assert_eq!(kept_under(&root), ["2027-W02", "2027-W02 0.13"]);
            fs::remove_dir_all(&root).unwrap();
        }
    }

    #[test]
    fn an_update_that_did_not_arrive_is_told_again_but_only_in_its_week() {
        let root = root("late");
        let old = || {
            fs::write(root.join(REPORTED), "2027-W02").unwrap();
            fs::write(root.join(COUNTED_AS), "2027-W02 0.11").unwrap();
        };
        // No network, and then a collector that will not have it.
        old();
        let nowhere = format!("http://{}/v1/report", TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap());
        let mut reports = started(&root, &nowhere, tuesday(0));
        assert_eq!(run(&mut reports, tuesday(0), 20, "0.12"), [3, 4, 6, 10, 18, 34]);
        assert_eq!(kept_under(&root), ["2027-W02", "2027-W02 0.11"], "still to be told");
        let (to, came) = collector(&[REFUSED, COUNTED, COUNTED]);
        reports.to = Some(to.clone());
        run(&mut reports, tuesday(1), 600, "0.12");
        assert_eq!(*came.lock().unwrap(), ["0.11>0.12"]);
        assert_eq!(kept_under(&root), ["2027-W02", "2027-W02 0.11"], "still to be told");
        run(&mut reports, tuesday(2), 600, "0.12");
        assert_eq!(*came.lock().unwrap(), ["0.11>0.12"; 2]);
        assert_eq!(kept_under(&root), ["2027-W02", "2027-W02 0.12"]);
        // The week is over before it could be told: the report says it. The
        // new week's first hour has neither.
        old();
        let sunday = tuesday(5) - Duration::from_secs(8 * 3600);
        let mut reports = started(&root, &to, sunday - FIRST);
        assert!(run(&mut reports, sunday, 59, "0.12").is_empty());
        run(&mut reports, sunday + EDGE, 10, "0.12");
        assert_eq!(came.lock().unwrap()[2..], ["0.12"]);
        // One that may have arrived is not told again.
        let (to, came) = collector(&[""]);
        let mut reports = started(&root, &to, tuesday(8));
        run(&mut reports, tuesday(8), 600, "0.13");
        run(&mut started(&root, &to, tuesday(9)), tuesday(9), 600, "0.13");
        assert_eq!(*came.lock().unwrap(), ["0.12>0.13"]);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_yes_sends_a_report_at_once_but_never_a_second_one_in_a_week() {
        let root = root("yes");
        let (to, came) = collector(&[REFUSED, COUNTED, COUNTED]);
        fs::write(root.join("usage-url"), to).unwrap();
        let mut app = App::new(Settings::default(), sonora_ui::device::ALL[0]);
        app.skip_boot();
        app.event(Event::Online(true));
        app.event(Event::Snapshot(Box::new(sonora_ui::sample::state())));
        app.set_clock(SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() as i64);
        let mut reports = Reports::start(&root, &mut app);
        let mut used = Instant::now();
        // The owner answers. Returns whether that sent a report, once it has
        // arrived.
        let mut answer = |share: bool| {
            app.ask_usage();
            for _ in 0..12 {
                app.tick(0.1);
            }
            // Share is the second row, and Don't Share the third.
            for key in std::iter::repeat_n(Input::WheelClockwise, if share { 1 } else { 2 }).chain([Input::Select]) {
                app.input(key);
                app.tick(0.1);
            }
            used += Duration::from_secs(1);
            let mut sent = false;
            loop {
                reports.pass(&mut app, || RIGHT, Seen { used, draining: None, backend_crashes: 0 });
                if reports.under_way.is_none() {
                    return sent;
                }
                sent = true;
                std::thread::sleep(Duration::from_millis(2));
            }
        };
        assert!(!answer(false));
        // Right after a start, and with the day of installation still to be
        // found out.
        assert!(answer(true));
        assert!(!answer(false));
        // The last one was refused, and the next was a day off.
        assert!(answer(true));
        assert!(!answer(false));
        assert!(!answer(true), "this week has had its report");
        let came: Vec<Value> = came.lock().unwrap().iter().map(|report| serde_json::from_str(report).unwrap()).collect();
        assert_eq!(came.len(), 2);
        for report in came {
            assert_eq!(report["days_used"], 1, "the player is in use as its owner answers");
            assert_ne!(report["installed"], "unknown");
        }
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn nothing_is_sent_without_a_yes_or_a_right_clock() {
        let root = root("held");
        let (to, came) = collector(&[COUNTED; 2]);
        let mut reports = started(&root, &to, tuesday(0));
        for look in 0..100 {
            reports.send_due(tuesday(0) + look * LOOK, || RIGHT, |_| None);
            reports.send_due(tuesday(1) + look * LOOK, || WRONG, |_| Some("0.11".into()));
        }
        assert!(reports.under_way.is_none() && came.lock().unwrap().is_empty());
        assert!(!root.join(REPORTED).exists(), "the week is still to be reported");
        run(&mut reports, tuesday(2), 1, "0.11");
        assert_eq!(came.lock().unwrap().len(), 1);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_player_waits_after_waking_until_it_is_back_on_its_network() {
        let root = root("woke");
        let (to, came) = collector(&[COUNTED; 2]);
        let mut reports = started(&root, &to, tuesday(0));
        reports.woke(tuesday(1));
        run(&mut reports, tuesday(1), 1, "0.11");
        assert!(came.lock().unwrap().is_empty());
        run(&mut reports, tuesday(1) + FIRST, 1, "0.11");
        assert_eq!(came.lock().unwrap().len(), 1);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn with_no_network_it_tries_again_soon_and_then_less_and_less_often() {
        let root = root("offline");
        // A port nothing listens on.
        let to = format!("http://{}/v1/report", TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap());
        let mut reports = started(&root, &to, tuesday(0));
        // Two looks are a minute.
        assert_eq!(run(&mut reports, tuesday(0), 200, "0.11"), [3, 4, 6, 10, 18, 34, 66, 130, 250, 370]);
        assert!(!root.join(REPORTED).exists() && !root.join(COUNTED_AS).exists(), "the week is still to be reported");
        assert_eq!(reports.counted, Counted::default());
        let (to, came) = collector(&[COUNTED; 2]);
        reports.to = Some(to);
        assert_eq!(run(&mut reports, tuesday(1), 200, "0.11"), [0]);
        assert_eq!(came.lock().unwrap().len(), 1);
        assert_eq!(reports.again, AGAIN);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_report_that_was_not_counted_goes_again_the_next_day() {
        let refusals = [
            REFUSED,
            "HTTP/1.1 503 Service Unavailable\r\nConnection: close\r\n\r\n{\"counted\":false,\"why\":\"storage\"}",
            "HTTP/1.1 404 Not Found\r\nConnection: close\r\n\r\n<h1>Not Found</h1>",
            "HTTP/1.1 301 Moved Permanently\r\nLocation: http://127.0.0.1:9/\r\nConnection: close\r\n\r\n",
        ];
        for (at, refusal) in refusals.into_iter().enumerate() {
            let root = root(&format!("refused-{at}"));
            fs::write(root.join(REPORTED), "2027-W01").unwrap();
            let (to, came) = collector(&[refusal, COUNTED]);
            let mut reports = started(&root, &to, tuesday(0));
            run(&mut reports, tuesday(0), 600, "0.11");
            assert_eq!(came.lock().unwrap().len(), 1, "{refusal}");
            assert_eq!(fs::read_to_string(root.join(REPORTED)).unwrap(), "2027-W01", "{refusal}");
            run(&mut reports, tuesday(1) + FIRST, 600, "0.11");
            assert_eq!(came.lock().unwrap().len(), 2, "{refusal}");
            assert_eq!(fs::read_to_string(root.join(REPORTED)).unwrap(), "2027-W02", "{refusal}");
            fs::remove_dir_all(&root).unwrap();
        }
    }

    #[test]
    fn a_report_that_may_have_been_counted_is_not_sent_twice() {
        // No answer at all, one that says nothing, and one cut short.
        for (at, answer) in ["", "HTTP/1.1 500 Internal Server Error\r\nConnection: close\r\n\r\n", "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n{\"coun"].into_iter().enumerate() {
            let root = root(&format!("perhaps-{at}"));
            let (to, came) = collector(&[answer, COUNTED]);
            let mut reports = started(&root, &to, tuesday(0));
            run(&mut reports, tuesday(0), 600, "0.11");
            run(&mut started(&root, &to, tuesday(3)), tuesday(3), 600, "0.11");
            assert_eq!(came.lock().unwrap().len(), 1, "{answer:?}");
            fs::remove_dir_all(&root).unwrap();
        }
    }

    #[test]
    fn the_week_is_written_down_before_the_report_goes() {
        let root = root("first");
        let (to, came) = collector(&[COUNTED]);
        // Where the week cannot be written down, nothing is sent: the player
        // would forget that it had been.
        fs::create_dir_all(root.join(REPORTED)).unwrap();
        fs::write(root.join(REPORTED).join("in-the-way"), "").unwrap();
        let mut reports = started(&root, &to, tuesday(0));
        run(&mut reports, tuesday(0), 600, "0.11");
        assert!(came.lock().unwrap().is_empty());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_day_of_installation_is_found_out_before_the_first_report() {
        let root = root("day");
        let (to, came) = collector(&[COUNTED; 2]);
        let mut reports = Reports::new(&root, Some(to), tuesday(0));
        run(&mut reports, tuesday(0), 10, "0.11");
        assert!(came.lock().unwrap().is_empty());
        reports.installed.settle(RIGHT, tuesday(0));
        assert_eq!(reports.installed.day(), Some("2027-01-12"));
        run(&mut reports, tuesday(0) + 10 * FIRST, 10, "0.11");
        assert_eq!(came.lock().unwrap().len(), 1);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn weeks_begin_on_sunday_and_have_the_number_of_their_monday() {
        let day = |text: &str| {
            let part = |at: std::ops::Range<usize>| text[at].parse::<i64>().unwrap();
            UNIX_EPOCH + Duration::from_secs(days(part(0..4), part(5..7), part(8..10)) as u64 * 86_400)
        };
        for (date, week) in [
            ("2026-12-26", "2026-W52"),
            ("2026-12-27", "2026-W53"),
            ("2026-12-28", "2026-W53"),
            ("2027-01-02", "2026-W53"),
            ("2027-01-03", "2027-W01"),
            ("2027-01-04", "2027-W01"),
            ("2024-12-29", "2025-W01"),
            ("2022-12-31", "2022-W52"),
            ("2023-01-01", "2023-W01"),
            ("2028-01-01", "2027-W52"),
        ] {
            assert_eq!(week_of(day(date)), week, "{date}");
            assert_eq!(week_of(day(date) + DAY - Duration::from_secs(1)), week, "{date}");
        }
    }

    #[test]
    fn a_new_week_is_left_alone_for_an_hour_after_one_that_had_a_report() {
        // Midnight between two weeks, where two clocks may not agree.
        let sunday = tuesday(0) - 2 * DAY - Duration::from_secs(8 * 3600);
        let before = sunday - Duration::from_secs(60);
        for (last, now, week) in [
            ("2027-W01", before, None),
            ("2027-W01", sunday, None),
            ("2027-W01", sunday + EDGE - Duration::from_secs(1), None),
            ("2027-W01", sunday + EDGE, Some("2027-W02")),
            // Nothing holds back a player that has reported in neither.
            ("2026-W53", before, Some("2027-W01")),
            ("2026-W53", sunday, Some("2027-W02")),
            ("", before, Some("2027-W01")),
            ("", sunday, Some("2027-W02")),
        ] {
            let root = root("turn");
            fs::write(root.join(REPORTED), last).unwrap();
            let (to, came) = collector(&[COUNTED]);
            run(&mut started(&root, &to, now - FIRST), now, 0, "0.11");
            assert_eq!(came.lock().unwrap().len(), usize::from(week.is_some()), "{last} {now:?}");
            assert_eq!(fs::read_to_string(root.join(REPORTED)).unwrap(), week.unwrap_or(last), "{last} {now:?}");
            fs::remove_dir_all(&root).unwrap();
        }
    }

    #[test]
    fn a_clock_set_back_does_not_put_the_next_look_out_of_reach() {
        let mut next = tuesday(300);
        assert!(!come(&mut next, tuesday(0)));
        assert!(come(&mut next, tuesday(1)));
        assert!(!come(&mut next, tuesday(1)));
        assert!(come(&mut next, tuesday(1) + LOOK));
    }

    #[test]
    fn only_a_released_version_run_from_its_own_folder_reports_to_the_collector() {
        let root = fs::canonicalize(root("destination")).unwrap();
        let folder = |name: &str| {
            let folder = root.join("versions").join(name);
            fs::create_dir_all(&folder).unwrap();
            folder.join("sonora-pocket")
        };
        let released = folder(VERSION);
        let sent_by_a_developer = folder(&format!("{VERSION}+20261213153000"));
        assert_eq!(destination(&root, &released).as_deref(), Some(COLLECTOR));
        for program in [&sent_by_a_developer, &root.join("sonora-pocket"), Path::new("/usr/bin/reborn"), Path::new("")] {
            assert_eq!(destination(&root, program), None, "{}", program.display());
        }
        // Told of another collector, any of them reports there; but no
        // spelling of the real one's address brings a development build in.
        fs::write(root.join("usage-url"), "http://192.0.2.7:8080/v1/report\n").unwrap();
        assert_eq!(destination(&root, &sent_by_a_developer).as_deref(), Some("http://192.0.2.7:8080/v1/report"));
        assert_eq!(destination(&root, &released).as_deref(), Some("http://192.0.2.7:8080/v1/report"));
        let real = host(COLLECTOR);
        for url in [COLLECTOR.to_owned(), format!("http://{real}:443/other"), format!("HTTPS://{}./", real.to_uppercase()), format!("https://me@{real}?x")] {
            fs::write(root.join("usage-url"), &url).unwrap();
            assert_eq!(destination(&root, &sent_by_a_developer), None, "{url}");
        }
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_answer_and_what_was_used_outlive_the_program() {
        let root = root("kept");
        let mut app = App::new(Settings::default(), sonora_ui::device::ALL[0]);
        let reports = Reports::start(&root, &mut app);
        assert_eq!(reports.to, None, "a test is not a released version");
        assert_eq!(app.usage_report(), None);
        reports.save(&mut app);
        assert!(!root.join(KEPT).exists(), "nothing to keep yet");
        fs::write(root.join(KEPT), r#"{"share":true,"days":{"doom":20834}}"#).unwrap();
        let mut app = App::new(Settings::default(), sonora_ui::device::ALL[0]);
        app.set_clock(20_835 * 86_400);
        let reports = Reports::start(&root, &mut app);
        let report: Value = serde_json::from_str(&app.usage_report().unwrap()).unwrap();
        assert_eq!(report["used"], serde_json::json!(["doom"]));
        assert_eq!(report["update_undone"], false);
        reports.save(&mut app);
        // A version given up an hour ago: the one before it says so.
        fs::write(root.join("state/refused"), "9.9.9").unwrap();
        let mut app = App::new(Settings::default(), sonora_ui::device::ALL[0]);
        app.set_clock(SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() as i64);
        Reports::start(&root, &mut app);
        let report: Value = serde_json::from_str(&app.usage_report().unwrap()).unwrap();
        assert_eq!(report["update_undone"], true);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_answer_is_remembered_whichever_version_wrote_the_file() {
        // As the first versions that asked have it, and as others may.
        let first = r#""restyled":true,"days":{"doom":20834},"daily":{"20834":{"used":true,"app_crashes":0,"backend_crashes":1,"lit":900,"drained":3}}"#;
        for (rest, known) in [(first, true), (r#""restyled":2,"days":["doom"],"daily":null"#, false)] {
            for said in [true, false] {
                let kept = kept(&format!(r#"{{"share":{said},{rest}}}"#));
                assert_eq!((kept.share, kept.restyled, kept.days.len(), kept.daily.len()), (Some(said), known, known.into(), known.into()));
            }
        }
        assert_eq!((kept("").share, kept("{}").share), (None, None), "nobody was asked");
    }

    #[test]
    fn a_run_that_never_came_to_its_end_is_a_crash() {
        let root = root("crash");
        assert_eq!(begin(&root, "boot-1"), 0);
        // Twice the app is started again with the mark still there, before
        // the clock is right and the crash can go into a day.
        assert_eq!(begin(&root, "boot-1"), 1);
        assert_eq!(begin(&root, "boot-1"), 2);
        // The player is turned off with the app running, which is no crash.
        assert_eq!(begin(&root, "boot-2"), 2);
        // It ends in good order, with those two still in no day.
        mark(&root, 2, None);
        assert_eq!(begin(&root, "boot-2"), 2);
        mark(&root, 0, None);
        assert!(!root.join(RUNNING).exists());
        assert_eq!(begin(&root, "boot-2"), 0);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_battery_counts_while_the_screen_is_on_and_no_cable_is_in() {
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        let mut drain = Drain::default();
        for (seconds, charge) in [(0, 0.80), (300, 0.79), (310, 0.80), (320, 0.79), (600, 0.78)] {
            drain.pass(at(seconds), Some(charge));
        }
        assert_eq!(drain.take(), Day::default(), "it waits for the screen to go dark");
        drain.pass(at(601), None);
        assert_eq!(drain.take(), Day { lit: 600, drained: 2, ..Day::default() });
        // What went in the dark, or while charging, is not counted.
        drain.pass(at(9000), Some(0.60));
        drain.pass(at(9060), Some(0.60));
        drain.pass(at(9061), None);
        assert_eq!(drain.take(), Day { lit: 60, ..Day::default() });
        // A screen that stays on for hours is told of as it goes.
        for step in 0..=3 {
            drain.pass(at(10_000 + step * LIT as u64 / 3), Some(0.60 - step as f32 / 100.0));
        }
        assert_eq!(drain.take(), Day { lit: LIT as u32, drained: 3, ..Day::default() });
        drain.pass(at(10_100 + LIT as u64), Some(0.56));
        drain.pass(at(10_101 + LIT as u64), None);
        assert_eq!(drain.take(), Day { lit: 100, drained: 1, ..Day::default() });
        // The gauge jumps, as it does after a sleep or a charge, and goes on
        // from there.
        for (seconds, charge) in [(20_000, 0.59), (20_020, 0.28), (20_040, 0.17), (20_060, 0.21), (20_080, 0.20), (20_100, 0.19), (20_101, 0.19)] {
            drain.pass(at(seconds), Some(charge));
        }
        drain.pass(at(20_102), None);
        assert_eq!(drain.take(), Day { lit: 101, drained: 2, ..Day::default() });
    }

    #[test]
    fn what_the_day_had_is_told_once_the_clock_is_right() {
        let root = root("had");
        fs::write(root.join(KEPT), r#"{"share":true}"#).unwrap();
        fs::write(root.join(REPORTED), "2026-W52").unwrap();
        let start = || {
            let mut app = App::new(Settings::default(), sonora_ui::device::ALL[0]);
            let reports = Reports::start(&root, &mut app);
            (app, reports)
        };
        // The app is told the time only once the reports have had their pass.
        let told = |app: &mut App| {
            app.set_clock(SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() as i64);
            let report: Value = serde_json::from_str(&app.usage_report().unwrap()).unwrap();
            ["last_report", "days_used", "app_crashes", "backend_crashes"].map(|fact| report[fact].to_string())
        };
        let same = |app: &mut App, wanted: [&str; 4]| assert_eq!(told(app), wanted);
        // This one never ends.
        same(&mut start().0, ["\"2026-W52\"", "0", "0", "0"]);
        let (mut app, mut reports) = start();
        let begun = Instant::now();
        let seen = |after, backend_crashes| Seen { used: begun + Duration::from_secs(after), draining: None, backend_crashes };
        reports.pass(&mut app, || RIGHT, seen(0, 0));
        same(&mut app, ["\"2026-W52\"", "0", "1", "0"]);
        reports.today_next = UNIX_EPOCH;
        reports.pass(&mut app, || WRONG, seen(5, 2));
        same(&mut app, ["\"2026-W52\"", "0", "1", "0"]);
        reports.today_next = UNIX_EPOCH;
        reports.pass(&mut app, || RIGHT, seen(5, 0));
        same(&mut app, ["\"2026-W52\"", "1", "1", "2"]);
        // Ended in good order, all of it is there at the next start.
        reports.end(&mut app, || RIGHT);
        let (mut app, mut reports) = start();
        same(&mut app, ["\"2026-W52\"", "1", "1", "2"]);
        reports.counted.week = Some("2026-W53".into());
        reports.pass(&mut app, || RIGHT, seen(0, 0));
        same(&mut app, ["\"2026-W53\"", "1", "1", "2"]);
        fs::remove_dir_all(&root).unwrap();
    }

    /// Sends one report, as the player would, to the collector whose address
    /// is in SONORA_POCKET_COLLECTOR_AT, and has it counted. Another player
    /// is counted there as an earlier version, and then tells of its update.
    #[test]
    #[ignore]
    fn a_running_collector_counts_the_report() {
        let to = std::env::var("SONORA_POCKET_COLLECTOR_AT").expect("the collector's address in SONORA_POCKET_COLLECTOR_AT");
        let root = root("live");
        fs::write(root.join(KEPT), r#"{"share":true}"#).unwrap();
        fs::write(root.join("state/installed"), "2026-12-23").unwrap();
        fs::write(root.join("usage-url"), &to).unwrap();
        let mut app = App::new(Settings::default(), sonora_ui::device::ALL[0]);
        app.set_system("Madeup OS 1.2.3".into());
        app.set_clock(SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() as i64);
        let mut reports = Reports::start(&root, &mut app);
        assert_eq!(reports.to.as_deref(), Some(to.as_str()));
        reports.next = SystemTime::now();
        let report = app.usage_report().unwrap();
        reports.pass(&mut app, || RIGHT, Seen { used: Instant::now(), draining: None, backend_crashes: 0 });
        let (news, _) = reports.under_way.take().expect("a report on its way");
        assert_eq!(news.recv().unwrap(), Sent::Counted);
        // Counted for certain: the collector says so to the same report.
        assert_eq!(send(&to, &report.replace(VERSION, "0.0.9")), Sent::Counted);
        assert_eq!(send(&to, r#"{"app":"nothing"}"#), Sent::Refused);
        fs::write(root.join(COUNTED_AS), format!("{} 0.0.9", week_of(SystemTime::now()))).unwrap();
        let mut reports = Reports::start(&root, &mut app);
        reports.next = SystemTime::now();
        reports.pass(&mut app, || RIGHT, Seen { used: Instant::now(), draining: None, backend_crashes: 0 });
        let (news, _) = reports.under_way.take().expect("an update on its way");
        assert_eq!(news.recv().unwrap(), Sent::Counted);
        assert!(app.usage_update("2020-W01", "0.0.9").is_some_and(|update| send(&to, &update) == Sent::Refused), "a week long over");
        fs::remove_dir_all(&root).unwrap();
    }
}
