// SPDX-License-Identifier: AGPL-3.0-only

//! The player's own sleep: left alone in the dark, it asks the system to
//! suspend it. Asleep it is off the network and the backend stands still,
//! so before it asks, it looks for what the backend has yet to do by the
//! clock: an alarm that sets a scene, a scene that ends on its own, or a
//! scene's group still waiting to start. The speakers keep everything else
//! (their alarms and sleep timers) themselves.

use super::*;
use serde_json::Value;

/// How long after a refusal, or after finding something still to be done,
/// the question is put again.
const AGAIN: f32 = 600.0;

/// The lengths offered, in seconds; 0 never sleeps.
pub(super) const DEVICE_SLEEP: [u32; 8] = [300, 600, 900, 1800, 3600, 7200, 14400, 0];

/// Where the player stands with going to sleep.
#[derive(Default)]
pub(super) struct Rest {
    /// The system can put the player to sleep.
    offered: bool,
    /// Seconds in the dark with nothing to stay awake for.
    idle: f32,
    /// What was asked of the backend: the alarms, then the scenes. An
    /// answer takes its token away.
    asked: Option<[Option<u64>; 2]>,
    /// One of the answers was a reason to stay awake.
    hold: bool,
}

impl App {
    /// Say that the system can put this player to sleep, which gives the
    /// setting its row.
    pub fn set_can_sleep(&mut self, can: bool) {
        self.rest.offered = can;
    }

    pub(super) fn can_sleep(&self) -> bool {
        self.rest.offered
    }

    /// Count `dt` seconds toward the player's sleep. `free` says the host
    /// has no reason to stay awake: the screen is dark, no cable is in, and
    /// nothing plays here. True when the player should be put to sleep now.
    pub fn rest(&mut self, dt: f32, free: bool) -> bool {
        let sleeps = self.rests(dt, free);
        if sleeps {
            self.local_heard_out();
        }
        sleeps
    }

    fn rests(&mut self, dt: f32, free: bool) -> bool {
        let after = self.settings.device_sleep as f32;
        if !free || !self.rest.offered || after <= 0.0 || matches!(self.update, Update::Working(_)) {
            self.rest = Rest { offered: self.rest.offered, ..Default::default() };
            return false;
        }
        self.rest.idle += dt;
        if self.rest.idle < after {
            return false;
        }
        match self.rest.asked {
            // With no speakers in reach there is nothing the backend
            // could do to them.
            None if self.connecting() || (self.wifi_known && self.wifi.connected.is_none()) => self.rest_again(),
            None => {
                let Some(reader) = self.alarm_readers().into_iter().next() else { return self.rest_again() };
                let (alarms, scenes) = (self.next_id, self.next_id + 1);
                self.next_id += 2;
                self.rest.asked = Some([Some(alarms), Some(scenes)]);
                self.requests.push(Request::Get { token: alarms, path: format!("/api/alarms?zone={}", encode(&reader)) });
                self.requests.push(Request::Get { token: scenes, path: "/api/scenes".to_owned() });
                false
            }
            Some([None, None]) => {
                let hold = self.rest.hold;
                self.rest_again();
                !hold
            }
            // An answer that never comes is asked for again.
            Some(_) => {
                if self.rest.idle > after + AGAIN {
                    self.rest_again();
                }
                false
            }
        }
    }

    /// Wait before asking anything again. True, for the caller to pass on.
    fn rest_again(&mut self) -> bool {
        let after = self.settings.device_sleep as f32;
        self.rest = Rest { offered: true, idle: after - AGAIN, ..Default::default() };
        true
    }

    /// Take the answer to one of `rest`'s questions; false if it is not one.
    pub(super) fn rest_reply(&mut self, token: u64, result: &Result<String, String>) -> bool {
        let Some(asked) = &mut self.rest.asked else { return false };
        let Some(which) = asked.iter().position(|t| *t == Some(token)) else { return false };
        asked[which] = None;
        let value = result.as_ref().ok().and_then(|body| serde_json::from_str::<Value>(body).ok());
        // Not known is a reason to stay awake.
        self.rest.hold |= value.is_none_or(|v| if which == 0 { scene_alarm_set(&v) } else { scene_under_way(&v) });
        true
    }
}

/// Whether an alarm that sets a scene is on. Those are the backend's own,
/// where the rest are the speakers'.
fn scene_alarm_set(alarms: &Value) -> bool {
    alarms["alarms"].as_array().is_some_and(|all| all.iter().any(|a| a["scene"].as_str().is_some_and(|s| !s.is_empty()) && a["Enabled"].as_str() == Some("1")))
}

/// Whether a scene that is on will end by itself, or has a group that
/// starts later than the rest and is not due yet.
fn scene_under_way(scenes: &Value) -> bool {
    let now = scenes["now"].as_f64().unwrap_or(0.0);
    let Some(active) = scenes["active"].as_object() else { return false };
    active.iter().any(|(id, on)| {
        let delay = scenes["scenes"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|s| s["id"].as_str() == Some(id))
            .flat_map(|s| s["groups"].as_array().into_iter().flatten())
            .filter_map(|g| g["delay"].as_f64())
            .fold(0.0, f64::max);
        let started = on["started"].as_f64().or_else(|| on["at"].as_f64()).unwrap_or(now);
        on["ends"].as_f64().is_some_and(|ends| ends > now) || (delay > 0.0 && started + delay * 60.0 > now)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Event;
    use crate::sample;

    fn app() -> App {
        let mut app = App::new(Settings { device_sleep: 1800, ..Default::default() }, crate::device::TEST);
        app.skip_boot();
        app.event(Event::Online(true));
        app.event(Event::Snapshot(Box::new(sample::state())));
        app.set_can_sleep(true);
        app.take_requests();
        app
    }

    /// Reach the end of the wait and answer what is asked.
    fn answered(app: &mut App, alarms: Result<&str, &str>, scenes: Result<&str, &str>) -> bool {
        assert!(!app.rest(1800.0, true), "it asks first");
        let asked: Vec<(u64, String)> = app
            .take_requests()
            .into_iter()
            .filter_map(|r| match r {
                Request::Get { token, path } => Some((token, path)),
                _ => None,
            })
            .collect();
        assert_eq!(asked.len(), 2);
        assert!(asked[0].1.starts_with("/api/alarms?zone="));
        assert_eq!(asked[1].1, "/api/scenes");
        for ((token, _), result) in asked.into_iter().zip([alarms, scenes]) {
            assert!(!app.rest(1.0, true), "it waits for both");
            app.event(Event::Reply { token, result: result.map(str::to_owned).map_err(str::to_owned) });
        }
        app.rest(1.0, true)
    }

    const NO_ALARMS: &str = r#"{"alarms":[{"ID":"1","Enabled":"1","RoomUUID":"r"}]}"#;
    const NO_SCENES: &str = r#"{"scenes":[],"active":{},"now":1000}"#;

    #[test]
    fn it_sleeps_once_the_wait_is_over_and_waits_before_asking_again() {
        let mut app = app();
        assert!(!app.rest(1799.0, true));
        app.rest(0.0, false);
        assert!(answered(&mut app, Ok(NO_ALARMS), Ok(NO_SCENES)), "a speaker's own alarm needs no player");
        assert!(!app.rest(AGAIN - 5.0, true));
        assert!(app.take_requests().is_empty());
        app.rest(10.0, true);
        assert_eq!(app.take_requests().len(), 2, "refused, it asks again later");
    }

    #[test]
    fn a_reason_to_stay_awake_starts_the_wait_over() {
        let mut app = app();
        app.rest(1799.0, true);
        assert!(!app.rest(1.0, false));
        assert!(!app.rest(1799.0, true));
        assert!(app.take_requests().is_empty());
        app.set_update(Update::Working(10));
        assert!(!app.rest(5000.0, true), "never in the middle of an update");
        assert!(app.take_requests().is_empty());
    }

    #[test]
    fn what_the_backend_has_yet_to_do_keeps_it_awake() {
        let alarm = r#"{"alarms":[{"ID":"sa_1","Enabled":"1","scene":"s1"}]}"#;
        assert!(!answered(&mut app(), Ok(alarm), Ok(NO_SCENES)));
        let off = r#"{"alarms":[{"ID":"sa_1","Enabled":"0","scene":"s1"}]}"#;
        assert!(answered(&mut app(), Ok(off), Ok(NO_SCENES)));
        let ends = r#"{"scenes":[],"active":{"s1":{"at":900,"ends":2000}},"now":1000}"#;
        assert!(!answered(&mut app(), Ok(NO_ALARMS), Ok(ends)));
        let later = r#"{"scenes":[{"id":"s1","groups":[{"delay":null},{"delay":5}]}],"active":{"s1":{"started":900}},"now":1000}"#;
        assert!(!answered(&mut app(), Ok(NO_ALARMS), Ok(later)));
        assert!(answered(&mut app(), Ok(NO_ALARMS), Ok(&later.replace("1000", "1300"))), "all its groups have started");
        assert!(!answered(&mut app(), Err("no answer"), Ok(NO_SCENES)), "not known");
    }

    #[test]
    fn off_or_unsupported_it_never_sleeps_and_away_from_the_speakers_it_does_not_ask() {
        let mut off = app();
        off.settings.device_sleep = 0;
        assert!(!off.rest(100_000.0, true));
        let mut cannot = app();
        cannot.set_can_sleep(false);
        assert!(!cannot.rest(100_000.0, true));
        assert!(off.take_requests().is_empty() && cannot.take_requests().is_empty());
        let mut away = App::new(Settings { device_sleep: 1800, ..Default::default() }, crate::device::TEST);
        away.skip_boot();
        away.set_can_sleep(true);
        away.take_requests();
        assert!(away.rest(1800.0, true));
    }
}
