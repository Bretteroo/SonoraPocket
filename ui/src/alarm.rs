// SPDX-License-Identifier: AGPL-3.0-only

//! An alarm being made or changed: Sonora's alarm form (lib/useAlarms.js)
//! and the definition the speakers take, whole, each time.

use crate::model::{json_string, Alarm};

pub const CHIME: &str = "x-rincon-buzzer:0";

/// How long an alarm plays: the lengths the controller offers.
pub const LENGTHS: [&str; 5] = ["00:15", "00:30", "00:45", "01:00", "02:00"];

#[derive(Clone, Debug, PartialEq)]
pub struct Form {
    /// The speakers' id, or None for a new alarm.
    pub id: Option<String>,
    pub enabled: bool,
    /// "HH:MM".
    pub time: String,
    pub room: String,
    pub music_title: String,
    pub scene: String,
    pub program_uri: String,
    pub program_metadata: String,
    pub once: bool,
    /// Days it sounds on, 0 = Sunday.
    pub days: Vec<u8>,
    pub volume: i32,
    pub no_limit: bool,
    /// "HH:MM".
    pub duration: String,
    pub linked: bool,
    pub shuffle: bool,
    /// The clock comes up on this player when it sounds. This player's
    /// own answer, not the speakers'.
    pub show_clock: bool,
}

impl Form {
    /// A new alarm: every day ticked and Once Only clear, as both of Sonos'
    /// desktop apps open Add Alarm, in the room in hand.
    pub fn new(room: &str) -> Form {
        Form {
            id: None,
            enabled: true,
            time: "07:00".into(),
            room: room.to_owned(),
            music_title: String::new(),
            scene: String::new(),
            program_uri: CHIME.into(),
            program_metadata: String::new(),
            once: false,
            days: (0..7).collect(),
            volume: 25,
            no_limit: false,
            duration: "02:00".into(),
            linked: false,
            shuffle: false,
            show_clock: true,
        }
    }

    pub fn from_alarm(alarm: &Alarm) -> Form {
        let rec = if alarm.recurrence.is_empty() { "ONCE" } else { alarm.recurrence.as_str() };
        let days: Vec<u8> = match rec {
            "DAILY" => (0..7).collect(),
            "WEEKDAYS" => vec![1, 2, 3, 4, 5],
            "WEEKENDS" => vec![0, 6],
            _ => rec.strip_prefix("ON_").map(|d| d.bytes().filter(u8::is_ascii_digit).map(|b| b - b'0').collect()).unwrap_or_default(),
        };
        let program_uri = if alarm.program_uri.is_empty() { CHIME.to_owned() } else { alarm.program_uri.clone() };
        let music_title = if !alarm.scene_name.is_empty() {
            alarm.scene_name.clone()
        } else if program_uri != CHIME {
            if alarm.program_title.is_empty() { program_uri.clone() } else { alarm.program_title.clone() }
        } else {
            String::new()
        };
        Form {
            id: Some(alarm.id.clone()),
            enabled: alarm.is_enabled(),
            time: alarm.start_time.get(..5).unwrap_or("07:00").to_owned(),
            room: alarm.room_uuid.clone(),
            music_title,
            scene: alarm.scene.clone(),
            program_uri,
            program_metadata: alarm.program_metadata.clone(),
            once: rec == "ONCE",
            days,
            // A scene alarm is saved silent; set back to music, it starts
            // from the usual level.
            volume: if alarm.scene.is_empty() { alarm.volume.parse().unwrap_or(25) } else { 25 },
            no_limit: alarm.duration.is_empty(),
            duration: if alarm.duration.is_empty() { "02:00".into() } else { alarm.duration.get(..5).unwrap_or("02:00").to_owned() },
            linked: alarm.include_linked_zones == "1",
            shuffle: alarm.play_mode.contains("SHUFFLE"),
            show_clock: true,
        }
    }

    /// "ONCE", "DAILY", "WEEKDAYS", "WEEKENDS" or "ON_<days>".
    pub fn recurrence(&self) -> String {
        if self.once || self.days.is_empty() {
            return "ONCE".into();
        }
        let mut days = self.days.clone();
        days.sort_unstable();
        days.dedup();
        match days.as_slice() {
            [0, 1, 2, 3, 4, 5, 6] => "DAILY".into(),
            [1, 2, 3, 4, 5] => "WEEKDAYS".into(),
            [0, 6] => "WEEKENDS".into(),
            _ => format!("ON_{}", days.iter().map(|d| d.to_string()).collect::<String>()),
        }
    }

    /// The definition the backend's alarm routes take, for `zone`.
    pub fn definition(&self, zone: &str) -> String {
        format!(
            "{{\"zone\":{},\"start_time\":{},\"duration\":{},\"recurrence\":{},\"enabled\":{},\"room_uuid\":{},\"program_uri\":{},\"program_metadata\":{},\"play_mode\":{},\"volume\":{},\"include_linked_zones\":{},\"scene\":{}}}",
            json_string(zone),
            json_string(&format!("{}:00", self.time)),
            json_string(&if self.no_limit { String::new() } else { format!("{}:00", self.duration) }),
            json_string(&self.recurrence()),
            self.enabled,
            json_string(&self.room),
            json_string(&self.program_uri),
            json_string(&self.program_metadata),
            json_string(if self.shuffle { "SHUFFLE_NOREPEAT" } else { "NORMAL" }),
            self.volume,
            self.linked,
            json_string(&self.scene),
        )
    }

    /// The hour and minute.
    pub fn hour_minute(&self) -> (u32, u32) {
        let h = self.time.get(..2).and_then(|h| h.parse().ok()).unwrap_or(7);
        let m = self.time.get(3..5).and_then(|m| m.parse().ok()).unwrap_or(0);
        (h, m)
    }
}

/// Minutes in an "HH:MM" length.
/// The speakers' own number for an alarm, which is what a sounding room
/// reports. Sonora's list may put the system before it: "system|number".
pub fn own_id(id: &str) -> &str {
    id.rsplit('|').next().unwrap_or(id)
}

pub fn minutes(hhmm: &str) -> u32 {
    let h: u32 = hhmm.get(..2).and_then(|h| h.parse().ok()).unwrap_or(0);
    let m: u32 = hhmm.get(3..5).and_then(|m| m.parse().ok()).unwrap_or(0);
    h * 60 + m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recurrence_follows_sonoras_names() {
        let mut form = Form::new("RINCON_SAMPLE01");
        assert_eq!(form.recurrence(), "DAILY");
        form.days = vec![5, 1, 2, 3, 4];
        assert_eq!(form.recurrence(), "WEEKDAYS");
        form.days = vec![6, 0];
        assert_eq!(form.recurrence(), "WEEKENDS");
        form.days = vec![3, 1, 5];
        assert_eq!(form.recurrence(), "ON_135");
        form.once = true;
        assert_eq!(form.recurrence(), "ONCE");
    }

    #[test]
    fn an_alarm_read_back_gives_the_same_definition() {
        let alarm = Alarm {
            id: "4".into(),
            start_time: "06:45:00".into(),
            duration: "".into(),
            recurrence: "ON_135".into(),
            enabled: serde_json::Value::String("1".into()),
            room_uuid: "RINCON_SAMPLE02".into(),
            program_uri: "x-sample:fav1".into(),
            program_title: "Morning Coffee".into(),
            volume: "18".into(),
            play_mode: "SHUFFLE_NOREPEAT".into(),
            include_linked_zones: "1".into(),
            ..Default::default()
        };
        let form = Form::from_alarm(&alarm);
        assert_eq!((form.time.as_str(), form.no_limit, form.days.clone(), form.volume, form.music_title.as_str()), ("06:45", true, vec![1, 3, 5], 18, "Morning Coffee"));
        let def = form.definition("RINCON_SAMPLE02");
        assert!(def.contains("\"start_time\":\"06:45:00\",\"duration\":\"\",\"recurrence\":\"ON_135\""), "{def}");
        assert!(def.contains("\"play_mode\":\"SHUFFLE_NOREPEAT\",\"volume\":18,\"include_linked_zones\":true"), "{def}");
    }
}
