// SPDX-License-Identifier: AGPL-3.0-only

//! Where the player's own sound goes, and the Bluetooth headphones and
//! speakers it can go to: the Output and Bluetooth pages of the player's
//! settings. The host reports what Bluetooth has (`set_bluetooth`) and
//! whether wired headphones are plugged in (`set_headphones`), and carries
//! out what is asked (`take_bluetooth_requests`); the choice of output is
//! a setting, read by the host through `output`.
//!
//! The player's speaker is not a choice: it is where the sound goes when
//! neither wired headphones nor a Bluetooth device is connected. So that
//! it never starts by itself, what the player's room plays is paused when
//! the headphones or the Bluetooth device it played through goes away.

use super::*;
use crate::bluetooth::{Bluetooth, Output, Request as BtRequest};

/// The chosen output when the owner picked the jack over connected
/// Bluetooth headphones. It lasts while Bluetooth audio stays connected.
const JACK: &str = "jack";

impl App {
    /// What the system now says of Bluetooth. A player that never says
    /// anything has no Bluetooth rows.
    pub fn set_bluetooth(&mut self, bt: Bluetooth) {
        if self.bluetooth.as_ref() == Some(&bt) {
            return;
        }
        if let Some(address) = &bt.failed {
            let name = bt.devices.iter().find(|d| &d.address == address).map(|d| d.name.clone()).unwrap_or_else(|| address.clone());
            self.show_toast(strings::fill(self.t(Key::BluetoothFailed), &[("name", &name)]));
        }
        if self.settings.local_output == JACK && !bt.devices.iter().any(|d| d.connected && d.audio) {
            self.choose_output(String::new());
        }
        let asking = bt.pairing.clone();
        let before = self.output().bluetooth;
        self.bluetooth = Some(Bluetooth { failed: None, ..bt });
        // The device the sound went to is gone: what plays is paused, so
        // the speaker does not take it up.
        if before.is_some() && self.output().bluetooth != before {
            self.local_pause();
        }
        // The pairing question comes up over whatever shows, and goes
        // once it is answered or the pairing is over.
        let shown = self.stack.iter().any(|s| matches!(s, Screen::List(l) if l.kind == Kind::BtPairAsk));
        match asking {
            Some(pairing) if !shown => {
                let title = strings::fill(self.t(Key::BluetoothPairAsk), &[("name", &self.bt_name(&pairing.address))]);
                self.push(Kind::BtPairAsk, title, None);
            }
            None if shown => {
                if let Some(at) = self.stack.iter().position(|s| matches!(s, Screen::List(l) if l.kind == Kind::BtPairAsk)) {
                    self.stack.truncate(at.max(1));
                }
            }
            _ => {}
        }
        self.refresh(|_| false);
        self.dirty = true;
    }

    pub fn take_bluetooth_requests(&mut self) -> Vec<BtRequest> {
        std::mem::take(&mut self.bt_requests)
    }

    /// Whether wired headphones are in the player's jack, or none where
    /// the player cannot tell. Told at the start and at each change.
    pub fn set_headphones(&mut self, plugged: Option<bool>) {
        if self.headphones == plugged {
            return;
        }
        let pulled = self.headphones == Some(true) && plugged == Some(false);
        let on_jack = self.output().bluetooth.is_none();
        self.headphones = plugged;
        // The jack chosen over Bluetooth headphones lasts while a plug is in it.
        if plugged != Some(true) && self.settings.local_output == JACK {
            self.choose_output(String::new());
        }
        // Pulled out under what plays: paused, so the speaker does not
        // take it up. The tuner stops wherever its sound went, having
        // lost its antenna.
        if pulled && (on_jack || self.local_fm_playing()) {
            self.local_pause();
        }
        self.refresh(|_| false);
        self.dirty = true;
    }

    /// True while a Bluetooth page shows, when the host should look often.
    pub fn wants_bluetooth(&self) -> bool {
        matches!(self.top(), Screen::List(l) if matches!(l.kind, Kind::Bluetooth | Kind::Output | Kind::BtDevice(_) | Kind::BtPairAsk | Kind::BtForgetAsk(_)))
    }

    /// Where the player's sound goes now: the device chosen, while it is
    /// connected and ready; else whichever Bluetooth headphones or speaker
    /// are, unless the owner chose the jack over them; else the jack, or
    /// the speaker when nothing is plugged into it. The player's own
    /// speaker never plays while Bluetooth audio is connected, ready or
    /// not, so nothing meant for headphones comes out of it.
    pub fn output(&self) -> Output {
        let chosen = &self.settings.local_output;
        let devices = self.bluetooth.as_ref().map(|b| b.devices.as_slice()).unwrap_or_default();
        let bluetooth = if chosen == JACK {
            None
        } else {
            devices.iter().find(|d| &d.address == chosen && d.playable()).or_else(|| devices.iter().find(|d| d.playable())).map(|d| d.address.clone())
        };
        let headphones = devices.iter().any(|d| d.connected && d.audio);
        Output { bluetooth, speaker: !headphones }
    }

    /// The player has Bluetooth to show.
    pub(super) fn has_bluetooth(&self) -> bool {
        self.bluetooth.is_some()
    }

    /// The player has more than one place for its sound to go.
    pub(super) fn has_outputs(&self) -> bool {
        self.bluetooth.is_some() || self.headphones.is_some()
    }

    /// The sound comes out of the player's own speaker: nothing is in the
    /// jack and no Bluetooth device has it.
    fn on_speaker(&self) -> bool {
        let output = self.output();
        output.bluetooth.is_none() && output.speaker && self.headphones == Some(false)
    }

    fn bt_name(&self, address: &str) -> String {
        self.bluetooth.as_ref().and_then(|b| b.devices.iter().find(|d| d.address == address)).map(|d| d.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| address.to_owned())
    }

    /// The Output row's value: where the sound goes.
    pub(super) fn output_label(&self) -> String {
        match self.output().bluetooth {
            Some(address) => self.bt_name(&address),
            None if self.on_speaker() => self.t(Key::SpeakerWords).to_owned(),
            None => self.t(Key::HeadphoneJack).to_owned(),
        }
    }

    pub(super) fn bluetooth_label(&self) -> String {
        let on = self.bluetooth.as_ref().is_some_and(|b| b.powered);
        self.on_off(on).to_owned()
    }

    pub(super) fn bluetooth_entries(&self) -> Vec<Entry> {
        let t = |k| self.t(k).to_owned();
        let Some(bt) = &self.bluetooth else { return Vec::new() };
        if !bt.ready {
            return Vec::new();
        }
        let mut rows = vec![Entry::new(t(Key::BluetoothWords), Action::BtPower).value(self.on_off(bt.powered))];
        if !bt.powered {
            return rows;
        }
        let output = self.output().bluetooth;
        let mut devices: Vec<_> = bt.devices.iter().filter(|d| d.audio || d.paired).collect();
        devices.sort_by_key(|d| (!d.connected, !d.paired, d.name.to_lowercase()));
        for d in devices {
            let name = if d.name.is_empty() { d.address.clone() } else { d.name.clone() };
            let mut entry = if d.paired {
                Entry::opens(name.clone(), Kind::BtDevice(d.address.clone()))
            } else {
                Entry::new(name, Action::BtPair(d.address.clone()))
            };
            entry = entry.detail(if d.busy {
                t(Key::Connecting)
            } else if d.connected {
                t(Key::BluetoothConnected)
            } else if !d.paired {
                t(Key::BluetoothNotPaired)
            } else {
                String::new()
            });
            if output.as_deref() == Some(d.address.as_str()) {
                entry = entry.mark(Mark::Checked);
            }
            rows.push(entry);
        }
        rows.push(Entry { dim: bt.scanning, ..Entry::new(t(if bt.scanning { Key::BluetoothSearchingShort } else { Key::BluetoothSearch }), Action::BtScan) });
        rows
    }

    /// What the Bluetooth page says at its left.
    pub(super) fn bluetooth_prose(&self) -> String {
        let Some(bt) = &self.bluetooth else { return String::new() };
        let key = if !bt.ready {
            Key::BluetoothStarting
        } else if !bt.powered {
            Key::BluetoothOffWords
        } else if bt.scanning {
            Key::BluetoothSearchingWords
        } else if bt.found == Some(0) {
            Key::BluetoothNoneFound
        } else if !bt.devices.iter().any(|d| d.paired) {
            Key::BluetoothNone
        } else {
            return String::new();
        };
        self.t(key).to_owned()
    }

    pub(super) fn bt_device_entries(&self, address: &str) -> Vec<Entry> {
        let t = |k| self.t(k).to_owned();
        let Some(d) = self.bluetooth.as_ref().and_then(|b| b.devices.iter().find(|d| d.address == address)) else { return Vec::new() };
        let mut rows = vec![if d.connected {
            Entry::new(t(Key::BluetoothDisconnect), Action::BtDisconnect(address.to_owned()))
        } else {
            Entry { dim: d.busy, ..Entry::new(t(Key::BluetoothConnect), Action::BtConnect(address.to_owned())) }
        }];
        let title = t(Key::ForgetWords);
        rows.push(Entry::opens_plain(title.clone(), Kind::BtForgetAsk(address.to_owned())));
        rows
    }

    pub(super) fn bt_forget_prose(&self, address: &str) -> String {
        strings::fill(self.t(Key::BluetoothForgetAsk), &[("name", &self.bt_name(address))])
    }

    pub(super) fn bt_pair_prose(&self) -> String {
        let Some(pairing) = self.bluetooth.as_ref().and_then(|b| b.pairing.as_ref()) else { return String::new() };
        if pairing.code.is_empty() {
            return String::new();
        }
        strings::fill(self.t(Key::BluetoothPairCode), &[("name", &self.bt_name(&pairing.address)), ("code", &pairing.code)])
    }

    pub(super) fn output_entries(&self) -> Vec<Entry> {
        let t = |k| self.t(k).to_owned();
        let output = self.output();
        let mut rows = Vec::new();
        // The speaker is not chosen: it plays when nothing is connected,
        // and its row is there only to say so.
        let speaker = self.on_speaker();
        if speaker {
            rows.push(Entry::new(t(Key::SpeakerWords), Action::None).mark(Mark::Checked));
        }
        // The jack is always listed, and can be chosen only with a plug in
        // it. A player that cannot tell leaves it to the owner.
        let empty = self.headphones == Some(false);
        let jack = Entry::new(t(Key::HeadphoneJack), Action::OutputJack).mark(if output.bluetooth.is_none() && !speaker && !empty { Mark::Checked } else { Mark::None });
        rows.push(Entry { dim: empty, ..jack });
        if let Some(bt) = &self.bluetooth {
            for d in bt.devices.iter().filter(|d| d.playable()) {
                let mark = if output.bluetooth.as_deref() == Some(d.address.as_str()) { Mark::Checked } else { Mark::None };
                rows.push(Entry::new(d.name.clone(), Action::OutputBluetooth(d.address.clone())).detail(t(Key::BluetoothWords)).mark(mark));
            }
            // With nothing connected to choose, the way to connect something.
            if !bt.devices.iter().any(|d| d.playable()) {
                rows.push(Entry::opens(t(Key::BluetoothWords), Kind::Bluetooth).value(self.bluetooth_label()));
            }
        }
        rows
    }

    /// Carry out one of the Bluetooth and Output pages' actions.
    pub(super) fn bluetooth_act(&mut self, action: Action) {
        match action {
            Action::BtPower => {
                let on = !self.bluetooth.as_ref().is_some_and(|b| b.powered);
                self.bt_requests.push(BtRequest::Power(on));
            }
            Action::BtScan => self.bt_requests.push(BtRequest::Scan(true)),
            // A device paired or connected here is where the sound goes.
            Action::BtPair(address) => {
                self.bt_requests.push(BtRequest::Pair(address.clone()));
                self.choose_output(address);
            }
            Action::BtConnect(address) => {
                self.bt_requests.push(BtRequest::Connect(address.clone()));
                self.choose_output(address);
                self.pop();
            }
            Action::BtDisconnect(address) => {
                self.bt_requests.push(BtRequest::Disconnect(address));
                self.pop();
            }
            Action::BtForget(address) => {
                self.bt_requests.push(BtRequest::Forget(address.clone()));
                if self.settings.local_output == address {
                    self.choose_output(String::new());
                }
                while matches!(self.top(), Screen::List(l) if matches!(l.kind, Kind::BtDevice(_) | Kind::BtForgetAsk(_))) {
                    self.pop();
                }
            }
            Action::BtConfirm(accept) => {
                self.bt_requests.push(BtRequest::Confirm(accept));
                while matches!(self.top(), Screen::List(l) if l.kind == Kind::BtPairAsk) {
                    self.pop();
                }
            }
            Action::OutputJack if self.headphones == Some(false) => return,
            Action::OutputJack => {
                let headphones = self.bluetooth.as_ref().is_some_and(|b| b.devices.iter().any(|d| d.connected && d.audio));
                self.choose_output(if headphones { JACK.to_owned() } else { String::new() });
            }
            Action::OutputBluetooth(address) => self.choose_output(address),
            _ => return,
        }
        self.refresh(|_| false);
        self.dirty = true;
    }

    fn choose_output(&mut self, address: String) {
        self.settings.local_output = address;
        self.settings_dirty = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bluetooth::{Device, Pairing};

    fn headphones(connected: bool) -> Device {
        Device { address: "00:11:22:33:44:55".into(), name: "Field Cans".into(), paired: true, connected, audio: true, busy: false }
    }

    fn app() -> App {
        let mut app = App::new(Settings::default(), crate::device::TEST);
        app.set_bluetooth(Bluetooth { ready: true, powered: true, devices: vec![headphones(true)], ..Default::default() });
        app
    }

    #[test]
    fn a_player_that_says_nothing_of_bluetooth_shows_no_bluetooth() {
        let app = App::new(Settings::default(), crate::device::TEST);
        assert!(!app.has_bluetooth());
        assert_eq!(app.output(), Output { bluetooth: None, speaker: true });
    }

    #[test]
    fn connecting_headphones_here_sends_the_sound_to_them_while_they_are_ready() {
        let mut app = app();
        assert_eq!(app.output().bluetooth.as_deref(), Some("00:11:22:33:44:55"), "connected headphones get the sound unasked");
        app.bluetooth_act(Action::BtConnect("00:11:22:33:44:55".into()));
        assert_eq!(app.take_bluetooth_requests(), vec![BtRequest::Connect("00:11:22:33:44:55".into())]);
        assert_eq!(app.output().bluetooth.as_deref(), Some("00:11:22:33:44:55"));
        assert!(app.settings().local_output == "00:11:22:33:44:55", "kept for the next start");
        // Out of range: the jack, and the headphones again when they are back.
        app.set_bluetooth(Bluetooth { ready: true, powered: true, devices: vec![headphones(false)], ..Default::default() });
        assert_eq!(app.output().bluetooth, None);
        app.set_bluetooth(Bluetooth { ready: true, powered: true, devices: vec![headphones(true)], ..Default::default() });
        assert!(app.output().bluetooth.is_some());
        app.bluetooth_act(Action::OutputJack);
        assert_eq!(app.output().bluetooth, None);
    }

    #[test]
    fn the_speaker_never_plays_while_bluetooth_headphones_are_connected() {
        let mut app = app();
        assert!(!app.output().speaker, "the headphones have the sound");
        // Still being set up: not yet playable, and the speaker stays silent.
        let settling = Device { busy: true, ..headphones(true) };
        app.set_bluetooth(Bluetooth { ready: true, powered: true, devices: vec![settling], ..Default::default() });
        assert_eq!(app.output(), Output { bluetooth: None, speaker: false });
        // The jack chosen over them is wired headphones, never the speaker.
        app.set_bluetooth(Bluetooth { ready: true, powered: true, devices: vec![headphones(true)], ..Default::default() });
        app.bluetooth_act(Action::OutputJack);
        assert_eq!(app.output(), Output { bluetooth: None, speaker: false });
        // That choice ends with the connection: gone, the speaker may play;
        // back, they have the sound again.
        app.set_bluetooth(Bluetooth { ready: true, powered: true, devices: vec![headphones(false)], ..Default::default() });
        assert_eq!(app.output(), Output { bluetooth: None, speaker: true });
        app.set_bluetooth(Bluetooth { ready: true, powered: true, devices: vec![headphones(true)], ..Default::default() });
        assert_eq!(app.output().bluetooth.as_deref(), Some("00:11:22:33:44:55"));
    }

    fn rows(app: &App) -> Vec<(String, Mark, bool)> {
        app.output_entries().into_iter().map(|e| (e.title, e.mark, e.dim)).collect()
    }

    /// The player's room playing a track the host holds.
    fn playing(app: &mut App) {
        app.set_local_player();
        app.set_room(LOCAL_UUID.to_owned());
        app.local_command("source", r#"{"uri":"x-rincon-mp3radio://example.invalid/live"}"#);
        let token = app.take_requests().into_iter().find_map(|r| match r { Request::Get { token, .. } => Some(token), _ => None }).expect("a request");
        app.event(Event::Reply { token, result: Ok(r#"{"url":"http://example.invalid/live"}"#.to_owned()) });
        app.take_local_out();
        assert!(app.controlled().unwrap().transport.is_playing);
    }

    #[test]
    fn the_output_page_says_where_the_sound_goes_and_dims_the_jack_with_nothing_in_it() {
        // Nothing connected: the speaker, which is no choice, and the way
        // to connect Bluetooth.
        let mut app = App::new(Settings::default(), crate::device::TEST);
        app.set_bluetooth(Bluetooth { ready: true, powered: true, ..Default::default() });
        app.set_headphones(Some(false));
        assert_eq!(rows(&app), [("Speaker".to_owned(), Mark::Checked, false), ("Headphone Jack".to_owned(), Mark::None, true), ("Bluetooth".to_owned(), Mark::Opens, false)]);
        assert_eq!(app.output_entries()[0].action, Action::None);
        assert_eq!(app.output_label(), "Speaker");
        // Choosing the empty jack does nothing.
        app.bluetooth_act(Action::OutputJack);
        assert_eq!(app.settings().local_output, "");
        // Headphones in: the jack, checked, and no speaker row.
        app.set_headphones(Some(true));
        assert_eq!(rows(&app)[0], ("Headphone Jack".to_owned(), Mark::Checked, false));
        assert_eq!(rows(&app).len(), 2);
        assert_eq!(app.output_label(), "Headphone Jack");
        // Bluetooth headphones too: they have the sound, and the jack can
        // be chosen over them.
        app.set_bluetooth(Bluetooth { ready: true, powered: true, devices: vec![headphones(true)], ..Default::default() });
        assert_eq!(rows(&app), [("Headphone Jack".to_owned(), Mark::None, false), ("Field Cans".to_owned(), Mark::Checked, false)]);
        app.bluetooth_act(Action::OutputJack);
        assert_eq!(rows(&app)[0].1, Mark::Checked);
        // The plug pulled: the jack is dim, and the choice of it is over.
        app.set_headphones(Some(false));
        assert_eq!(rows(&app), [("Headphone Jack".to_owned(), Mark::None, true), ("Field Cans".to_owned(), Mark::Checked, false)]);
        assert_eq!(app.output().bluetooth.as_deref(), Some("00:11:22:33:44:55"));
    }

    #[test]
    fn a_player_that_cannot_tell_what_is_in_its_jack_leaves_the_jack_to_choose() {
        let app = app();
        assert_eq!(rows(&app)[0], ("Headphone Jack".to_owned(), Mark::None, false));
        let mut app = App::new(Settings::default(), crate::device::TEST);
        app.set_bluetooth(Bluetooth { ready: true, powered: true, ..Default::default() });
        assert_eq!(rows(&app)[0], ("Headphone Jack".to_owned(), Mark::Checked, false));
    }

    #[test]
    fn settings_kept_by_a_version_with_a_speaker_switch_still_load() {
        let old = r#"{"locale":"en-US","local_volume":35,"local_output":"","local_speaker":false}"#;
        let settings: Settings = serde_json::from_str(old).unwrap();
        assert_eq!(settings.local_volume, 35);
        assert!(App::new(settings, crate::device::TEST).output().speaker);
    }

    #[test]
    fn pulling_the_headphones_out_pauses_what_this_device_plays_through_them() {
        let mut app = App::new(Settings::default(), crate::device::TEST);
        app.set_headphones(Some(true));
        playing(&mut app);
        app.set_headphones(Some(false));
        assert_eq!(app.take_local_out(), vec![LocalOut::Pause]);
        assert!(!app.controlled().unwrap().transport.is_playing);
        // Play afterward takes it up where the sound now goes: the speaker.
        app.local_command("transport/play", "");
        assert_eq!(app.take_local_out(), vec![LocalOut::Resume]);
        assert!(app.output().speaker && app.output().bluetooth.is_none());
        // Plugging in under the speaker pauses nothing: the host moves the sound.
        app.set_headphones(Some(true));
        assert!(app.take_local_out().is_empty());
        assert!(app.controlled().unwrap().transport.is_playing);
    }

    #[test]
    fn headphones_pulled_while_bluetooth_has_the_sound_pause_nothing() {
        let mut app = app();
        app.set_headphones(Some(true));
        playing(&mut app);
        app.set_headphones(Some(false));
        assert!(app.take_local_out().is_empty());
        assert!(app.controlled().unwrap().transport.is_playing);
    }

    #[test]
    fn losing_the_bluetooth_device_in_use_pauses_what_this_device_plays() {
        let mut app = app();
        app.set_headphones(Some(false));
        playing(&mut app);
        app.set_bluetooth(Bluetooth { ready: true, powered: true, devices: vec![headphones(false)], ..Default::default() });
        assert_eq!(app.take_local_out(), vec![LocalOut::Pause]);
        assert!(!app.controlled().unwrap().transport.is_playing);
        // Nothing is connected now: Play plays through the speaker.
        assert_eq!(app.output(), Output { bluetooth: None, speaker: true });
        assert_eq!(app.output_label(), "Speaker");
    }

    #[test]
    fn a_phone_that_is_connected_does_not_silence_the_speaker() {
        let mut app = app();
        let phone = Device { address: "66:77:88:99:AA:BB".into(), name: "Phone".into(), paired: true, connected: true, audio: false, busy: false };
        app.set_bluetooth(Bluetooth { ready: true, powered: true, devices: vec![phone], ..Default::default() });
        assert_eq!(app.output(), Output { bluetooth: None, speaker: true });
    }

    #[test]
    fn forgetting_the_chosen_device_goes_back_to_the_jack() {
        let mut app = app();
        app.bluetooth_act(Action::OutputBluetooth("00:11:22:33:44:55".into()));
        app.bluetooth_act(Action::BtForget("00:11:22:33:44:55".into()));
        assert_eq!(app.settings().local_output, "");
    }

    #[test]
    fn the_pairing_question_comes_up_by_itself_and_goes_when_answered() {
        let mut app = app();
        let pairing = Pairing { address: "00:11:22:33:44:55".into(), code: "123456".into() };
        app.set_bluetooth(Bluetooth { ready: true, powered: true, devices: vec![headphones(false)], pairing: Some(pairing), ..Default::default() });
        assert!(matches!(app.top(), Screen::List(l) if l.kind == Kind::BtPairAsk));
        assert!(app.bt_pair_prose().contains("123456"));
        app.bluetooth_act(Action::BtConfirm(true));
        assert_eq!(app.take_bluetooth_requests(), vec![BtRequest::Confirm(true)]);
        assert!(!matches!(app.top(), Screen::List(l) if l.kind == Kind::BtPairAsk));
    }

    #[test]
    fn the_bluetooth_page_lists_devices_connected_first_and_says_when_nothing_was_found() {
        let mut app = app();
        let found = Device { address: "66:77:88:99:AA:BB".into(), name: "Desk Speaker".into(), audio: true, ..Default::default() };
        app.set_bluetooth(Bluetooth { ready: true, powered: true, found: Some(0), devices: vec![found, headphones(true)], ..Default::default() });
        let rows = app.bluetooth_entries();
        let titles: Vec<_> = rows.iter().map(|e| e.title.as_str()).collect();
        assert_eq!(titles[1..3], ["Field Cans", "Desk Speaker"]);
        assert!(matches!(rows[2].action, Action::BtPair(_)), "a new device pairs at once");
        app.set_bluetooth(Bluetooth { ready: true, powered: true, found: Some(0), ..Default::default() });
        assert!(!app.bluetooth_prose().is_empty());
    }
}
