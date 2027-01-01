// SPDX-License-Identifier: AGPL-3.0-only

//! Usage statistics: the question that asks the owner whether this player
//! may be counted, the page under Advanced Settings that changes the answer,
//! and what a report holds.
//!
//! `usage_facts` is the only list of what is sent. The report is made from
//! it, and so is What Gets Sent?, a line for each, so the page cannot leave
//! out something the player sends. The one thing besides is the version this
//! player was counted as, which it tells of after an update (`usage_update`),
//! and the page says so.
//!
//! The question is put once. It opens by itself, as the offer of a new
//! version does, and is guarded the same way (`offer.rs`): it waits until
//! the keys have been left alone, and takes no answer until it has been in
//! sight for a moment. Leaving it with Back or Home is a no.
//!
//! Nothing here reaches the network or the disk. The host keeps `Usage` from
//! one start to the next, and sends `usage_report` when the owner says yes
//! and once a week from then on, and `usage_update` after an update.

use std::collections::BTreeMap;

use serde_json::{json, Map, Value};

use super::offer::QUIET;
use super::*;

/// The app's name in a report. The collector takes reports from more apps
/// than this one.
const APP: &str = "pocket";
const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Seconds the rooms have been there to use before the question may come up.
const SETTLED: f32 = 60.0;
/// What happened within this many days is in the report.
const RECENT: i64 = 7;
/// How many days are kept.
const DAYS_KEPT: usize = 10;
/// Seconds the screen has to have been on with no cable in before the report
/// says what that takes from the battery, which is known in whole percents.
const MEASURED: u32 = 1800;
/// The most crashes a report tells. With more than that, it says this many.
const MOST_CRASHES: u32 = 99;
/// An update that did not install, and one the player went back from.
pub(super) const FAILED: &str = "update-failed";
const UNDONE: &str = "update-undone";

/// What the host keeps from one start to the next.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Usage {
    /// The owner's answer, once there is one.
    pub share: Option<bool>,
    /// The style has been changed by hand.
    pub restyled: bool,
    /// The last day of each thing a report can say was done in its week, in
    /// days since 1970. The days stay on the player, and a no erases them.
    pub days: BTreeMap<String, i64>,
    /// What each of the last few days had, by the days since 1970. A no
    /// erases these too.
    pub daily: BTreeMap<i64, Day>,
}

/// What a day had of the things a report adds up over its week.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Day {
    /// Someone used the player.
    pub used: bool,
    /// How many times the app crashed, and its backend.
    pub app_crashes: u32,
    pub backend_crashes: u32,
    /// Seconds the screen was on with no cable in, and how much of the
    /// battery went in them, in percent.
    pub lit: u32,
    pub drained: u32,
}

impl Day {
    pub fn add(&mut self, more: Day) {
        self.used |= more.used;
        self.app_crashes = self.app_crashes.saturating_add(more.app_crashes);
        self.backend_crashes = self.backend_crashes.saturating_add(more.backend_crashes);
        self.lit = self.lit.saturating_add(more.lit);
        self.drained = self.drained.saturating_add(more.drained);
    }
}

/// Something a report can say was used. Its `id` is what is sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Feature {
    ThisDevice,
    FmRadio,
    Bluetooth,
    Doom,
    Scenes,
    Alarms,
    SleepTimer,
    Lyrics,
    Search,
    Grouping,
}

impl Feature {
    const ALL: [Feature; 10] = [Feature::ThisDevice, Feature::FmRadio, Feature::Bluetooth, Feature::Doom, Feature::Scenes, Feature::Alarms, Feature::SleepTimer, Feature::Lyrics, Feature::Search, Feature::Grouping];

    fn id(self) -> &'static str {
        match self {
            Feature::ThisDevice => "this-device",
            Feature::FmRadio => "fm-radio",
            Feature::Bluetooth => "bluetooth",
            Feature::Doom => "doom",
            Feature::Scenes => "scenes",
            Feature::Alarms => "alarms",
            Feature::SleepTimer => "sleep-timer",
            Feature::Lyrics => "lyrics",
            Feature::Search => "search",
            Feature::Grouping => "grouping",
        }
    }

    /// The feature a request to the backend shows in use, if any.
    fn of(request: &Request) -> Option<Feature> {
        let (path, change) = match request {
            Request::Lyrics { .. } => return Some(Feature::Lyrics),
            Request::Art { .. } => return None,
            Request::Get { path, .. } => (path, false),
            Request::Post { path, .. } | Request::Put { path, .. } | Request::Delete { path } | Request::PostFor { path, .. } | Request::PutFor { path, .. } | Request::DeleteFor { path, .. } => (path, true),
        };
        let (route, query) = path.split_once('?').unwrap_or((path, ""));
        let parts: Vec<&str> = route.trim_start_matches('/').split('/').skip(1).collect();
        match (change, parts.as_slice()) {
            (true, ["scenes", ..]) => Some(Feature::Scenes),
            (true, ["alarms", ..] | ["zones", _, "alarm", ..]) => Some(Feature::Alarms),
            (true, ["zones", _, "sleep"]) => Some(Feature::SleepTimer),
            (true, ["zones", _, "group" | "delegate"]) => Some(Feature::Grouping),
            // With nothing to look for, it asks what can be searched.
            (false, ["services", _, "search"]) if query.split('&').any(|q| q.strip_prefix("term=").is_some_and(|term| !term.is_empty())) => Some(Feature::Search),
            _ => None,
        }
    }
}

/// One thing a report holds, and how What Gets Sent? says it.
struct Fact {
    field: &'static str,
    value: Value,
    name: &'static str,
    shown: String,
}

impl Fact {
    fn new(field: &'static str, value: impl Into<Value>, name: &'static str, shown: impl Into<String>) -> Fact {
        Fact { field, value: value.into(), name, shown: shown.into() }
    }
}

#[derive(Default)]
pub(super) struct Statistics {
    /// What the host keeps. A host that neither keeps it nor sends reports
    /// (a demo, a scripted run) gives none, and then there is no question
    /// and no row in Settings.
    kept: Option<Usage>,
    /// It has changed since the host last took it.
    changed: bool,
    /// The owner may be asked.
    may_ask: bool,
    /// The question was up at the last tick.
    asking: bool,
    /// Seconds the rooms have been there to use.
    settled: f32,
    /// The day Sonora Pocket was installed, `2026-12-31`, if it is known.
    installed: Option<String>,
    /// The week of the last report, `2026-W53`, if there has been one.
    reported: Option<String>,
    /// The style chosen, as of the last tick.
    style: usize,
}

impl App {
    /// What the host kept. `may_ask` lets the question come up, where it has
    /// not been answered.
    pub fn set_usage(&mut self, kept: Usage, may_ask: bool) {
        self.usage.kept = Some(kept);
        self.usage.may_ask = may_ask;
        self.usage.style = self.settings.style;
        self.refresh(|_| false);
    }

    /// The day this player was given Sonora Pocket, `2026-12-31`; none while
    /// it is not known.
    pub fn set_installed(&mut self, day: Option<String>) {
        self.usage.installed = day;
    }

    /// The week this player last reported in, `2026-W53`; none before its
    /// first report.
    pub fn set_reported(&mut self, week: Option<String>) {
        self.usage.reported = week;
    }

    /// Add to what a day, in days since 1970, has had. Nothing is, once the
    /// owner has said no.
    pub fn add_usage(&mut self, day: i64, more: Day) {
        let Some(kept) = self.usage.kept.as_mut().filter(|k| k.share != Some(false) && more != Day::default()) else { return };
        let day = kept.daily.entry(day).or_default();
        let was = *day;
        day.add(more);
        self.usage.changed |= *day != was;
        while kept.daily.len() > DAYS_KEPT {
            kept.daily.pop_first();
        }
    }

    /// What is to be kept, once after each change.
    pub fn take_usage_changed(&mut self) -> Option<&Usage> {
        std::mem::take(&mut self.usage.changed).then_some(self.usage.kept.as_ref()).flatten()
    }

    /// When the player last went back from an update that did not run, in
    /// seconds since 1970.
    pub fn set_update_undone(&mut self, at: i64) {
        self.usage_noted(UNDONE, at.div_euclid(86_400));
    }

    /// Whether the owner lets this player be counted.
    pub fn usage_shared(&self) -> bool {
        self.usage.kept.as_ref().is_some_and(|k| k.share == Some(true))
    }

    /// The report to send, if the owner lets this player be counted.
    pub fn usage_report(&self) -> Option<String> {
        if !self.usage_shared() {
            return None;
        }
        let mut report = Map::from_iter([("app".to_owned(), json!(APP))]);
        report.extend(self.usage_facts().into_iter().map(|fact| (fact.field.to_owned(), fact.value)));
        Some(Value::Object(report).to_string())
    }

    /// What to send after an update in a week that has had its report, if
    /// the owner lets this player be counted: the version it was counted as,
    /// and the one it has now. The server moves one player from that
    /// version's total to this one's, where a second report would count this
    /// player twice.
    pub fn usage_update(&self, week: &str, was: &str) -> Option<String> {
        self.usage_shared().then(|| json!({ "app": APP, "week": week, "was": was, "version": VERSION }).to_string())
    }

    /// Everything a report says of this player.
    fn usage_facts(&self) -> Vec<Fact> {
        let t = |key| self.t(key);
        let yes_or_no = |field, is: bool, name| Fact::new(field, is, name, t(if is { Key::Yes } else { Key::No }));
        let recent = |what: &str| {
            let today = self.today();
            self.usage.kept.as_ref().and_then(|k| k.days.get(what)).is_some_and(|day| (today - RECENT + 1..=today).contains(day))
        };

        let mut facts = vec![Fact::new("model", self.device.id, t(Key::UsageModel), self.device.name), Fact::new("version", VERSION, "Sonora Pocket", VERSION)];
        facts.extend(self.system.as_deref().map(|system| Fact::new("system", system, t(Key::UsageSystem), system)));
        let style = &style::ALL[self.settings.style % style::ALL.len()];
        facts.extend([
            Fact::new("style", style.id, t(Key::Style), style.name),
            yes_or_no("style_changed", self.restyled(), t(Key::UsageStyleChanged)),
            Fact::new("language", LOCALES[self.locale()], t(Key::Language), strings::LOCALE_NAMES[self.locale()]),
        ]);
        // Not said while no speakers are known.
        let mut sonos: Vec<&str> = self.state.households.iter().map(|h| h.generation.as_str()).filter(|g| matches!(*g, "S1" | "S2")).collect();
        sonos.sort_unstable();
        sonos.dedup();
        facts.extend(sonos.first().map(|first| Fact::new("sonos", if sonos.len() > 1 { "both" } else { *first }, t(Key::UsageSonos), sonos.join(", "))));
        facts.push(match self.usage.installed.as_deref() {
            Some(day) => Fact::new("installed", day, t(Key::UsageInstalled), format!("{day} (UTC)")),
            None => Fact::new("installed", "unknown", t(Key::UsageInstalled), t(Key::UsageUnknown)),
        });
        let last_days = || self.usage.kept.iter().flat_map(|k| k.daily.range(self.today() - RECENT + 1..=self.today())).map(|(_, day)| *day);
        let mut week = Day::default();
        last_days().for_each(|day| week.add(day));
        let days_used = last_days().filter(|day| day.used).count();
        let crashes = |field, count: u32, name| Fact::new(field, count.min(MOST_CRASHES), name, count.min(MOST_CRASHES).to_string());
        facts.extend([
            match self.usage.reported.as_deref() {
                Some(reported) => Fact::new("last_report", reported, t(Key::UsageLast), reported),
                None => Fact::new("last_report", "none", t(Key::UsageLast), t(Key::UsageNever)),
            },
            Fact::new("days_used", days_used, t(Key::UsageDays), days_used.to_string()),
        ]);
        let used: Vec<Feature> = Feature::ALL.into_iter().filter(|f| recent(f.id())).collect();
        let names: Vec<&str> = used.iter().map(|f| self.feature_name(*f)).collect();
        facts.extend([
            Fact::new("used", used.iter().map(|f| f.id()).collect::<Vec<_>>(), t(Key::UsageUsed), if names.is_empty() { t(Key::UsageNone).to_owned() } else { names.join(", ") }),
            if week.lit >= MEASURED {
                // To the nearest whole percent.
                let battery = ((u64::from(week.drained) * 3600 + u64::from(week.lit) / 2) / u64::from(week.lit)).min(100);
                Fact::new("battery", battery, t(Key::UsageBattery), format!("{battery}%"))
            } else {
                Fact::new("battery", "unknown", t(Key::UsageBattery), t(Key::UsageUnmeasured))
            },
            crashes("app_crashes", week.app_crashes, t(Key::UsageCrashes)),
            crashes("backend_crashes", week.backend_crashes, t(Key::UsageServiceCrashes)),
            yes_or_no("update_failed", recent(FAILED), t(Key::UsageFailed)),
            yes_or_no("update_undone", recent(UNDONE), t(Key::UsageUndone)),
        ]);
        facts
    }

    fn feature_name(&self, feature: Feature) -> &'static str {
        self.t(match feature {
            Feature::ThisDevice => Key::LocalName,
            Feature::FmRadio => Key::FmRadio,
            Feature::Bluetooth => Key::BluetoothWords,
            Feature::Doom => return crate::doom::TITLE,
            Feature::Scenes => Key::Scenes,
            Feature::Alarms => Key::Alarms,
            Feature::SleepTimer => Key::SleepTimer,
            Feature::Lyrics => Key::Lyrics,
            Feature::Search => Key::Search,
            Feature::Grouping => Key::GroupRooms,
        })
    }

    /// The style has been changed: seen as it was, or told from the style
    /// itself, where it is not one that any version began with.
    fn restyled(&self) -> bool {
        self.usage.kept.as_ref().is_some_and(|k| k.restyled) || ![style::RUNNING_NEON, style::BASIC_BLACK].contains(&self.settings.style)
    }

    /// What Gets Sent?: every fact of the report on a line of its own, then
    /// what goes after an update, and the country, which the server adds.
    pub(super) fn usage_sent(&self) -> String {
        let facts = self.usage_facts().into_iter().map(|fact| format!("{}: {}", fact.name, fact.shown));
        let besides = [(Key::UsageUpdated, Key::SayUsageUpdated), (Key::UsageCountry, Key::UsageCountrySay)].map(|(name, says)| format!("{}: {}", self.t(name), self.t(says)));
        std::iter::once(self.t(Key::UsageHow).to_owned()).chain(facts).chain(besides).chain([self.t(Key::UsageLog).to_owned()]).collect::<Vec<_>>().join("\n")
    }

    /// The row in Advanced Settings, where there are statistics at all.
    pub(super) fn usage_row(&self) -> Option<Entry> {
        self.usage.kept.as_ref()?;
        Some(Entry::opens(self.t(Key::UsageStatistics), Kind::Usage).value(self.on_off(self.usage_shared())))
    }

    /// The rows of the question, and of the page in Settings.
    pub(super) fn usage_rows(&self, kind: &Kind) -> Vec<Entry> {
        let sent = Entry::opens(self.t(Key::UsageSent), Kind::UsageSent);
        if *kind == Kind::UsageAsk {
            return vec![sent, Entry::new(self.t(Key::UsageShare), Action::Usage(true)), Entry::new(self.t(Key::UsageDontShare), Action::Usage(false))];
        }
        let share = self.usage_shared();
        vec![sent, Entry::new(self.t(Key::UsageCount), Action::Usage(!share)).value(self.on_off(share)).lit(share)]
    }

    /// The owner's answer, to the question or in Settings.
    pub(super) fn usage_answer(&mut self, share: bool) {
        if matches!(self.top(), Screen::List(l) if l.kind == Kind::UsageAsk) {
            self.pop();
        }
        if let Some(kept) = self.usage.kept.as_mut().filter(|k| k.share != Some(share)) {
            kept.share = Some(share);
            if !share {
                kept.days.clear();
                kept.daily.clear();
            }
            self.usage.changed = true;
        }
        self.refresh(|_| false);
    }

    /// Put the question now.
    pub fn ask_usage(&mut self) {
        self.usage.asking = true;
        self.push(Kind::UsageAsk, self.t(Key::UsageStatistics).to_owned(), None);
    }

    /// Something was used.
    pub(super) fn usage_used(&mut self, feature: Feature) {
        self.usage_note(feature.id());
    }

    /// Something a report can hold happened today.
    pub(super) fn usage_note(&mut self, what: &str) {
        self.usage_noted(what, self.today());
    }

    /// Nothing is noted once the owner has said no.
    fn usage_noted(&mut self, what: &str, day: i64) {
        let Some(kept) = self.usage.kept.as_mut().filter(|k| k.share != Some(false)) else { return };
        self.usage.changed |= kept.days.insert(what.to_owned(), day) != Some(day);
    }

    /// Requests are on their way to the backend.
    pub(super) fn usage_asked(&mut self, requests: &[Request]) {
        for feature in requests.iter().filter_map(Feature::of) {
            self.usage_used(feature);
        }
    }

    /// The host is told what to do with the player's own sound.
    pub(super) fn usage_heard(&mut self, out: &[LocalOut]) {
        for step in out {
            self.usage_used(match step {
                LocalOut::Play(_) | LocalOut::Follow(_) | LocalOut::Ready(Some(_)) | LocalOut::Resume => Feature::ThisDevice,
                LocalOut::Tune(_) => Feature::FmRadio,
                _ => continue,
            });
            if self.output().bluetooth.is_some() {
                self.usage_used(Feature::Bluetooth);
            }
        }
    }

    /// The question is on the screen, or under What Gets Sent?.
    pub(super) fn usage_asking(&self) -> bool {
        self.stack.iter().any(|s| matches!(s, Screen::List(l) if l.kind == Kind::UsageAsk))
    }

    /// The question is still to be put, and nothing else is to be answered
    /// first.
    fn usage_due(&self) -> bool {
        let unanswered = self.usage.kept.as_ref().is_some_and(|k| k.share.is_none());
        let ready = !self.connecting() && self.boot.is_none() && self.setup.is_none();
        self.usage.may_ask && unanswered && ready && !self.usage_asking() && !self.offer_open() && !matches!(self.update, Update::Working(_))
    }

    /// Once a tick: note a change of style, take the question's leaving for
    /// an answer, and bring it up once it is due.
    pub(super) fn tick_usage(&mut self, real_dt: f32, untouched: f32) -> bool {
        if self.usage.kept.is_none() {
            return false;
        }
        if std::mem::replace(&mut self.usage.style, self.settings.style) != self.settings.style {
            if let Some(kept) = self.usage.kept.as_mut().filter(|k| !k.restyled) {
                kept.restyled = true;
                self.usage.changed = true;
            }
        }
        // It went without an answer. After a key it was left, which is a no;
        // otherwise something else took it away, and it will come up again.
        let up = self.usage_asking();
        if std::mem::replace(&mut self.usage.asking, up) && !up && untouched <= real_dt && self.usage.kept.as_ref().is_some_and(|k| k.share.is_none()) {
            self.usage_answer(false);
        }
        if !self.usage_due() {
            self.usage.settled = 0.0;
            return false;
        }
        self.usage.settled += real_dt;
        if self.usage.settled < SETTLED || untouched < QUIET || !self.offer_fits() {
            return false;
        }
        self.ask_usage();
        true
    }

    /// Seconds until `tick_usage` has something to do.
    pub(super) fn usage_wake(&self, untouched: f32) -> Option<f32> {
        (self.usage_due() && self.offer_fits()).then(|| (SETTLED - self.usage.settled).max(QUIET - untouched).max(0.01))
    }

    /// Days since 1970, UTC.
    fn today(&self) -> i64 {
        self.now_utc.div_euclid(86_400)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draw::DrawList;
    use crate::model::Event;
    use crate::sample;
    use crate::text::Fonts;

    /// 2027-01-15.
    const NOW: i64 = 1_800_000_000;
    const DAY: i64 = 86_400;

    /// The app with its rooms, as a host starts it that kept `kept`.
    fn started(kept: Usage, may_ask: bool) -> App {
        started_on(crate::device::TEST, kept, may_ask)
    }

    fn started_on(device: crate::device::Profile, kept: Usage, may_ask: bool) -> App {
        let mut app = App::new(Settings { haptics: "off".into(), ..Default::default() }, device);
        app.skip_boot();
        app.set_system("Madeup OS 1.2.3".into());
        app.set_usage(kept, may_ask);
        app.set_installed(Some("2026-12-23".into()));
        app.set_reported(Some("2026-W52".into()));
        app.set_clock(NOW);
        app.event(Event::Online(true));
        app.event(Event::Snapshot(Box::new(sample::state())));
        app.tick(0.0);
        app.take_requests();
        app
    }

    fn sharing() -> App {
        started(Usage { share: Some(true), ..Default::default() }, true)
    }

    fn asked(app: &App) -> bool {
        matches!(app.top(), Screen::List(l) if l.kind == Kind::UsageAsk)
    }

    /// The player left alone, a second at a time.
    fn wait(app: &mut App, seconds: usize) {
        for _ in 0..seconds {
            app.tick(1.0);
        }
    }

    /// The question up, and in sight long enough to be answered.
    fn question() -> App {
        let mut app = started(Usage::default(), true);
        wait(&mut app, 60);
        assert!(asked(&app));
        look(&mut app);
        app
    }

    fn look(app: &mut App) {
        for _ in 0..12 {
            app.tick(0.1);
        }
    }

    fn press(app: &mut App, keys: &[Input]) {
        for key in keys {
            app.input(*key);
            app.tick(0.1);
        }
    }

    fn report(app: &App) -> Value {
        serde_json::from_str(&app.usage_report().expect("a report")).unwrap()
    }

    /// The lines of What Gets Sent? that are facts of the report: all but
    /// the first and the last three.
    fn facts<'a>(lines: &[&'a str]) -> Vec<&'a str> {
        lines[1..lines.len() - 3].to_vec()
    }

    /// The rows of the page in front.
    fn rows(app: &App) -> Vec<String> {
        app.row_titles().split_off(1)
    }

    fn post(path: &str) -> Request {
        Request::Post { path: path.into(), body: String::new() }
    }

    #[test]
    fn the_question_waits_until_the_rooms_have_been_there_a_while_and_the_keys_rest() {
        let mut app = started(Usage::default(), true);
        wait(&mut app, 58);
        assert!(!asked(&app));
        assert!(app.offer_wake().is_some_and(|t| t <= 2.0), "the host is told when to come back");
        app.input(Input::WheelClockwise);
        wait(&mut app, 4);
        assert!(!asked(&app), "someone is using the player");
        wait(&mut app, 1);
        assert!(asked(&app));
        assert_eq!(app.usage_report(), None, "nothing is sent before a yes");
        assert_eq!(rows(&app), ["What Gets Sent?", "Share", "Don't Share"]);
        let Screen::List(list) = app.top() else { unreachable!() };
        assert!(app.side_words(list).starts_with("May this player be counted?"), "the question stays in sight beside What Gets Sent?");
    }

    #[test]
    fn it_is_not_put_where_it_cannot_be_answered_for_good() {
        // Not on a host that may not ask, nor on one that keeps nothing.
        let mut app = started(Usage::default(), false);
        wait(&mut app, 120);
        assert!(!asked(&app));
        let mut app = App::new(Settings::default(), crate::device::TEST);
        app.skip_boot();
        app.event(Event::Snapshot(Box::new(sample::state())));
        wait(&mut app, 120);
        assert!(!asked(&app));
        app.act(Action::Open(Kind::ControllerAdvanced, "Advanced Settings".into()), Kind::Controller);
        assert_eq!(rows(&app), ["Sonos Account", "Language (English (US))", "Debug", "Turn Off Controller", "Restart Controller"]);
        // Nor before there are speakers: setting up comes first.
        let mut app = App::new(Settings::default(), crate::device::TEST);
        app.skip_boot();
        app.set_usage(Usage::default(), true);
        wait(&mut app, 120);
        assert!(!asked(&app));
    }

    #[test]
    fn a_stray_press_is_no_answer() {
        let mut app = started(Usage::default(), true);
        wait(&mut app, 60);
        assert!(asked(&app));
        for key in [Input::Select, Input::Menu, Input::Back, Input::Home] {
            press(&mut app, &[key]);
            assert!(asked(&app), "{key:?} came too soon to be meant for it");
        }
        look(&mut app);
        // The row under the wheel only shows what is sent.
        press(&mut app, &[Input::Select]);
        assert!(matches!(app.top(), Screen::List(l) if l.kind == Kind::UsageSent));
        press(&mut app, &[Input::Back, Input::Back]);
        assert!(asked(&app), "the second press came before the question was in sight again");
        assert_eq!(app.take_usage_changed(), None);
    }

    #[test]
    fn a_yes_is_kept_and_a_report_can_go() {
        let mut app = question();
        press(&mut app, &[Input::WheelClockwise, Input::Select]);
        assert!(!asked(&app));
        assert_eq!(app.take_usage_changed().and_then(|k| k.share), Some(true));
        assert_eq!(app.take_usage_changed(), None, "once");
        assert_eq!(report(&app)["app"], "pocket");
        wait(&mut app, 300);
        assert!(!asked(&app));
    }

    #[test]
    fn leaving_the_question_is_a_no() {
        for key in [Input::Back, Input::Home] {
            let mut app = question();
            press(&mut app, &[key]);
            assert!(!asked(&app));
            assert_eq!(app.take_usage_changed().and_then(|k| k.share), Some(false), "{key:?}");
            assert_eq!(app.usage_report(), None);
        }
        let mut app = question();
        press(&mut app, &[Input::WheelClockwise, Input::WheelClockwise, Input::Select]);
        assert_eq!(app.take_usage_changed().and_then(|k| k.share), Some(false));
    }

    #[test]
    fn once_answered_it_never_comes_back_with_a_new_version_or_without() {
        for share in [true, false] {
            // What an earlier version wrote, with something in it that this
            // one does not know.
            let kept: Usage = serde_json::from_str(&format!(r#"{{"share":{share},"later":1}}"#)).unwrap();
            let mut app = started(kept, true);
            wait(&mut app, 600);
            assert!(!asked(&app));
            assert_eq!(app.usage_report().is_some(), share);
        }
    }

    #[test]
    fn a_question_that_something_else_took_away_comes_up_again() {
        let mut app = question();
        // The player's Wi-Fi changed hands, say: no key was pressed.
        wait(&mut app, 3);
        app.stack.truncate(1);
        app.tick(1.0);
        assert_eq!(app.take_usage_changed(), None);
        assert!(!asked(&app));
        wait(&mut app, 60);
        assert!(asked(&app));
    }

    #[test]
    fn the_offer_of_an_update_and_the_question_never_come_together() {
        let mut app = started(Usage::default(), true);
        app.set_update(Update::Available("9.9.9".into()));
        wait(&mut app, 120);
        assert!(matches!(app.top(), Screen::List(l) if l.kind == Kind::UpdateOffer));
        look(&mut app);
        press(&mut app, &[Input::Back]);
        wait(&mut app, 58);
        assert!(!asked(&app), "not right after it either");
        wait(&mut app, 3);
        assert!(asked(&app));
        // An update found meanwhile waits for the answer.
        app.set_update(Update::Available("9.9.10".into()));
        wait(&mut app, 60);
        assert!(asked(&app));
        look(&mut app);
        press(&mut app, &[Input::Back]);
        wait(&mut app, 6);
        assert!(matches!(app.top(), Screen::List(l) if l.kind == Kind::UpdateOffer));
    }

    #[test]
    fn settings_turns_it_off_at_once_and_forgets_what_was_used() {
        let mut app = sharing();
        app.usage_asked(&[post("/api/scenes/sc1/apply")]);
        assert_eq!(report(&app)["used"], json!(["scenes"]));
        app.act(Action::Open(Kind::Settings, "Settings".into()), Kind::Rooms);
        assert!(!rows(&app).iter().any(|t| t == "Usage Statistics"));
        app.act(Action::Open(Kind::Controller, "Controller Settings".into()), Kind::Settings);
        app.act(Action::Open(Kind::ControllerAdvanced, "Advanced Settings".into()), Kind::Controller);
        assert_eq!(rows(&app), ["Sonos Account", "Language (English (US))", "Usage Statistics", "Debug", "Turn Off Controller", "Restart Controller"]);
        app.tick(1.0);
        press(&mut app, &[Input::WheelClockwise, Input::WheelClockwise, Input::Select]);
        assert_eq!(rows(&app), ["What Gets Sent?", "Count This Player"]);
        app.tick(1.0);
        press(&mut app, &[Input::WheelClockwise, Input::Select]);
        assert_eq!(app.usage_report(), None);
        assert_eq!(app.take_usage_changed(), Some(&Usage { share: Some(false), ..Default::default() }));
        // Off, nothing is noted.
        app.usage_asked(&[post("/api/scenes/sc1/apply")]);
        app.set_update(Update::Working(1));
        app.set_update(Update::Failed(NO_ROOM.into()));
        assert_eq!(app.take_usage_changed(), None);
        // On again, it starts with nothing used.
        press(&mut app, &[Input::Select]);
        assert_eq!(report(&app)["used"], json!([]));
        assert_eq!(report(&app)["update_failed"], false);
    }

    #[test]
    fn whats_sent_shows_every_fact_of_the_report_and_the_country_the_server_adds() {
        let mut app = sharing();
        app.usage_used(Feature::Doom);
        app.act(Action::Open(Kind::UsageSent, "What Gets Sent?".into()), Kind::Usage);
        let Screen::List(list) = app.top() else { unreachable!() };
        assert!(list.entries.is_empty(), "nothing on it to choose");
        let words = app.prose(list);
        let lines: Vec<&str> = words.lines().collect();
        assert_eq!(
            facts(&lines),
            [
                "Player: Test player",
                &format!("Sonora Pocket: {VERSION}"),
                "System: Madeup OS 1.2.3",
                "Style: Running Neon",
                "Style changed: No",
                "Language: English (US)",
                "Sonos system: S2",
                "Installed: 2026-12-23 (UTC)",
                "Week of last report: 2026-W52",
                "Days used in the last week: 0",
                "Used in the last week: Doom",
                "Battery per hour, screen on: Not measured yet",
                "App crashes in the last week: 0",
                "Background service crashes in the last week: 0",
                "Update failed: No",
                "Update undone: No",
            ]
        );
        // As many as the report holds, less the app's own name.
        assert_eq!(report(&app).as_object().unwrap().len() - 1, facts(&lines).len());
        assert!(lines[lines.len() - 3].starts_with("After an update: The player also sends the version it had"));
        assert!(lines[lines.len() - 2].starts_with("Country: The player doesn't send this."));
        assert!(!app.usage_report().unwrap().contains("ountry"));
        // Without a day to give, it says so.
        app.set_installed(None);
        assert_eq!(report(&app)["installed"], "unknown");
        assert!(app.usage_sent().contains("Installed: Unknown"));
        // Nor before its first report.
        app.set_reported(None);
        assert_eq!(report(&app)["last_report"], "none");
        assert!(app.usage_sent().contains("Week of last report: None yet"));
    }

    #[test]
    fn after_an_update_only_the_two_versions_are_told() {
        let mut app = sharing();
        let update: Value = serde_json::from_str(&app.usage_update("2027-W02", "0.0.9").unwrap()).unwrap();
        assert_eq!(update, json!({ "app": "pocket", "week": "2027-W02", "was": "0.0.9", "version": VERSION }));
        app.usage_answer(false);
        assert_eq!(app.usage_update("2027-W02", "0.0.9"), None);
        // Nor before there is an answer.
        assert_eq!(started(Usage::default(), true).usage_update("2027-W02", "0.0.9"), None);
    }

    #[test]
    fn a_report_adds_up_the_last_seven_days() {
        let mut app = sharing();
        let said = |app: &App| {
            let report = report(app);
            ["days_used", "battery", "app_crashes", "backend_crashes"].map(|field| report[field].clone())
        };
        let day = Day { used: true, app_crashes: 1, backend_crashes: 0, lit: 1500, drained: 5 };
        app.add_usage(app.today(), day);
        app.add_usage(app.today(), Day { used: true, backend_crashes: 2, ..Day::default() });
        assert_eq!(said(&app), [json!(1), json!("unknown"), json!(1), json!(2)], "25 minutes with the screen on say little of the battery");
        app.set_clock(NOW + 3 * DAY);
        app.add_usage(app.today(), Day { lit: 1700, drained: 6, ..day });
        // 11 percent in 3200 seconds.
        assert_eq!(said(&app), [json!(2), json!(12), json!(2), json!(2)]);
        assert!(app.usage_sent().contains("Battery per hour, screen on: 12%"));
        app.set_clock(NOW + 6 * DAY);
        assert_eq!(said(&app)[0], json!(2));
        app.set_clock(NOW + 7 * DAY);
        assert_eq!(said(&app), [json!(1), json!("unknown"), json!(1), json!(0)], "the first day is a week ago");
        app.add_usage(app.today(), Day { app_crashes: 500, ..Day::default() });
        assert_eq!(said(&app)[2], json!(99));
        // It keeps no more days than it needs.
        for days in 8..60 {
            app.set_clock(NOW + days * DAY);
            app.add_usage(app.today(), day);
        }
        assert_eq!(said(&app)[0], json!(7));
        assert_eq!(app.usage.kept.as_ref().unwrap().daily.len(), DAYS_KEPT);
        // And it outlives a restart.
        let text = serde_json::to_string(app.take_usage_changed().unwrap()).unwrap();
        assert_eq!(serde_json::from_str::<Usage>(&text).unwrap(), *app.usage.kept.as_ref().unwrap());
        // A no forgets it, and nothing is noted after one.
        app.usage_answer(false);
        app.add_usage(app.today(), day);
        assert!(app.usage.kept.as_ref().unwrap().daily.is_empty());
    }

    #[test]
    fn whats_sent_wraps_and_scrolls_to_its_end_in_every_language() {
        let mut fonts = Fonts::new();
        for locale in LOCALES {
            let mut app = sharing();
            app.settings_mut().locale = locale.to_owned();
            for feature in Feature::ALL {
                app.usage_used(feature);
            }
            app.act(Action::Open(Kind::UsageSent, app.t(Key::UsageSent).to_owned()), Kind::Usage);
            let mut draw = DrawList::default();
            app.draw(&mut draw, &mut fonts);
            let Screen::List(list) = app.top() else { unreachable!() };
            let (lines, fit) = list.lines.get();
            assert!(fit > 5 && lines > fit, "{locale}: {lines} lines, {fit} shown");
            press(&mut app, &vec![Input::WheelClockwise; lines]);
            let mut draw = DrawList::default();
            app.draw(&mut draw, &mut fonts);
            let Screen::List(list) = app.top() else { unreachable!() };
            assert_eq!(list.scroll + list.lines.get().1, lines, "{locale}: the last line is reached");
        }
    }

    /// At the size and width the page is set in. The list of what was used
    /// may take more lines, as may the sentences before and after the facts.
    #[test]
    fn each_fact_has_one_line_in_every_language() {
        let mut fonts = Fonts::new();
        let text = crate::text::TextStyle { size: 17.0, weight: 400, color: style::ALL[0].ink };
        let longest = (0..style::ALL.len()).max_by(|a, b| fonts.width(style::ALL[*a].name, text).total_cmp(&fonts.width(style::ALL[*b].name, text))).unwrap();
        let mut over = Vec::new();
        for locale in LOCALES {
            let mut app = sharing();
            app.set_system("Y2Linux 1.0.0-beta.9.3.71".into());
            app.settings_mut().locale = locale.to_owned();
            app.settings_mut().style = longest;
            for used in std::iter::once(None).chain(Feature::ALL.into_iter().map(Some)) {
                app.usage.kept.as_mut().unwrap().days.clear();
                if let Some(feature) = used {
                    app.usage_used(feature);
                }
                let words = app.usage_sent();
                let lines: Vec<&str> = words.lines().collect();
                over.extend(facts(&lines).into_iter().map(|line| {
                    // Chinese, Japanese, and Korean letters come from the
                    // player's own fonts, and are as wide as they are tall.
                    let (square, others): (String, String) = line.chars().partition(|c| *c >= '\u{2e80}');
                    (square.chars().count() as f32 * text.size + fonts.width(&others, text), locale, line.to_string())
                }).filter(|(width, ..)| *width > 446.0));
            }
        }
        assert!(over.is_empty(), "{over:#?}");
    }

    #[test]
    fn what_was_used_is_told_from_what_is_asked_of_the_speakers_and_of_the_player() {
        let get = |path: &str| Request::Get { token: 1, path: path.into() };
        assert_eq!(Feature::of(&post("/api/scenes/sc1/apply")), Some(Feature::Scenes));
        assert_eq!(Feature::of(&get("/api/scenes")), None, "looked at by the app itself");
        assert_eq!(Feature::of(&Request::Delete { path: "/api/alarms/3?zone=RINCON_SAMPLE05".into() }), Some(Feature::Alarms));
        assert_eq!(Feature::of(&post("/api/zones/RINCON_SAMPLE01/alarm/snooze")), Some(Feature::Alarms));
        assert_eq!(Feature::of(&post("/api/zones/RINCON_SAMPLE01/sleep")), Some(Feature::SleepTimer));
        assert_eq!(Feature::of(&post("/api/zones/RINCON_SAMPLE01/group")), Some(Feature::Grouping));
        assert_eq!(Feature::of(&get("/api/services/254/search?zone=RINCON_SAMPLE01&term=")), None);
        assert_eq!(Feature::of(&get("/api/services/254/search?zone=RINCON_SAMPLE01&term=jazz&count=6")), Some(Feature::Search));
        assert_eq!(Feature::of(&post("/api/zones/RINCON_SAMPLE01/transport/play")), None);

        let mut app = sharing();
        app.requests.push(post("/api/zones/RINCON_SAMPLE01/sleep"));
        assert_eq!(app.take_requests().len(), 1, "seen on its way");
        app.usage_heard(&[LocalOut::Gain(0.5), LocalOut::Tune(98_500)]);
        assert_eq!(report(&app)["used"], json!(["fm-radio", "sleep-timer"]));
        app.usage_heard(&[LocalOut::Play("/x".into())]);
        assert_eq!(report(&app)["used"], json!(["this-device", "fm-radio", "sleep-timer"]));
        // Nothing in the report but the feature's name.
        assert!(!app.usage_report().unwrap().contains("RINCON"));
    }

    #[test]
    fn a_thing_is_reported_for_a_week_after_it_was_last_done() {
        let mut app = sharing();
        app.usage_used(Feature::Lyrics);
        app.set_update(Update::Working(40));
        app.set_update(Update::Failed("the download was cut short".into()));
        app.set_clock(NOW + 6 * DAY);
        assert_eq!(report(&app)["used"], json!(["lyrics"]));
        assert_eq!((&report(&app)["update_failed"], &report(&app)["update_undone"]), (&json!(true), &json!(false)));
        app.set_update_undone(NOW + 5 * DAY);
        app.set_clock(NOW + 7 * DAY);
        assert_eq!(report(&app)["used"], json!([]));
        assert_eq!((&report(&app)["update_failed"], &report(&app)["update_undone"]), (&json!(false), &json!(true)));
        // A look for updates that fails is not an update that failed.
        app.set_update(Update::Checking);
        app.set_update(Update::Failed(UNREACHED.into()));
        assert_eq!(report(&app)["update_failed"], false);
    }

    #[test]
    fn a_style_is_changed_once_the_owner_picks_one() {
        let mut app = sharing();
        assert_eq!(report(&app)["style_changed"], false);
        // The style that versions before Running Neon began with.
        app.act(Action::Style(style::BASIC_BLACK), Kind::Styles);
        app.tick(0.1);
        assert_eq!(report(&app)["style_changed"], true);
        assert!(app.take_usage_changed().is_some_and(|k| k.restyled));
        // Found so at the start, it says nothing of a change, and any other
        // style does.
        let mut app = started(Usage { share: Some(true), ..Default::default() }, true);
        for (style, changed) in [(style::BASIC_BLACK, false), (style::CITY_LIGHTS, true)] {
            app.settings_mut().style = style;
            app.usage.style = style;
            assert_eq!(report(&app)["style_changed"], changed);
        }
    }

    /// The program that counts the reports is not in this repository, and is
    /// tested with the report in this file. After a change to the report, run
    /// this test with SONORA_POCKET_WRITE_REPORT=1, and see that the new one
    /// is accepted there.
    #[test]
    fn the_report_is_the_one_the_collector_is_tested_with() {
        let mut app = started_on(crate::device::ALL[0], Usage { share: Some(true), ..Default::default() }, true);
        app.settings_mut().locale = "de-DE".into();
        app.set_installed(Some("2026-12-18".into()));
        app.set_reported(Some("2026-W51".into()));
        app.add_usage(app.today(), Day { used: true, app_crashes: 1, backend_crashes: 2, lit: 4000, drained: 12 });
        for feature in Feature::ALL {
            app.usage_used(feature);
        }
        let mut report = report(&app);
        report["version"] = json!("0.0.5");
        let made = serde_json::to_string_pretty(&report).unwrap() + "\n";
        let file = concat!(env!("CARGO_MANIFEST_DIR"), "/src/app/usage-report.json");
        if std::env::var_os("SONORA_POCKET_WRITE_REPORT").is_some() {
            std::fs::write(file, &made).unwrap();
        }
        assert_eq!(std::fs::read_to_string(file).unwrap_or_default(), made);
    }
}
