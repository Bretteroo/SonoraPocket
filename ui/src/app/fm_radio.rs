// SPDX-License-Identifier: AGPL-3.0-only

//! FM Radio, in the Music menu of the player's own room on a player with a
//! tuner: the stations a search found, kept with the settings, and the
//! search itself. Wired headphones are the tuner's antenna, so without a
//! pair plugged in the page only asks for them, and becomes the stations
//! by itself when they go in. A station plays in the player's room
//! (`fm_play` in `local_room`).

use super::*;
use crate::fm::{self, Fault, Fm, Request as FmRequest};

/// The step of a search, in kHz.
const STEP: u32 = 100;

impl App {
    /// The player has an FM tuner: its row appears in the Music menu of
    /// the player's own room.
    pub fn set_tuner(&mut self) {
        if self.fm.is_none() {
            self.fm = Some(Fm::default());
            self.refresh(|_| false);
        }
    }

    pub(super) fn has_tuner(&self) -> bool {
        self.fm.is_some()
    }

    pub fn take_fm_requests(&mut self) -> Vec<FmRequest> {
        std::mem::take(&mut self.fm_requests)
    }

    /// A frequency as a row and Now Playing name it: "98.5 MHz".
    pub(super) fn fm_name(&self, khz: u32) -> String {
        strings::fill(self.t(Key::FmMhz), &[("n", &fm::mhz(khz, self.locale()))])
    }

    fn fm_page_shows(&self) -> bool {
        self.stack.iter().any(|s| matches!(s, Screen::List(l) if l.kind == Kind::FmRadio))
    }

    pub(super) fn fm_clear_fault(&mut self) {
        if let Some(fm) = &mut self.fm {
            fm.fault = None;
        }
    }

    pub(super) fn fm_entries(&self) -> Vec<Entry> {
        let t = |k| self.t(k).to_owned();
        let Some(fm) = &self.fm else { return Vec::new() };
        // No antenna: the words, and a way back.
        if self.headphones != Some(true) {
            return vec![Entry::new(t(Key::Ok), Action::Cancel)];
        }
        if let Some(progress) = fm.scanning {
            return vec![Entry::new(t(Key::FmScanning), Action::None).value(format!("{progress}%")).dim()];
        }
        let tuned = self.local_fm();
        let playing = self.local_fm_playing();
        let mut rows: Vec<Entry> = self
            .settings
            .fm_stations
            .iter()
            .map(|khz| {
                let mark = match tuned {
                    Some(at) if at == *khz => {
                        if playing {
                            Mark::Playing
                        } else {
                            Mark::Paused
                        }
                    }
                    _ => Mark::None,
                };
                Entry::new(self.fm_name(*khz), Action::FmPlay(*khz)).mark(mark)
            })
            .collect();
        rows.push(Entry::new(t(Key::FmScan), Action::FmScan));
        rows
    }

    /// What the page says at its left.
    pub(super) fn fm_prose(&self) -> String {
        let Some(fm) = &self.fm else { return String::new() };
        let key = if self.headphones != Some(true) {
            Key::FmAntenna
        } else if fm.scanning.is_some() {
            return String::new();
        } else if let Some(fault) = fm.fault {
            fault_key(fault)
        } else if !self.settings.fm_stations.is_empty() {
            return String::new();
        } else if fm.found_none {
            Key::FmNone
        } else {
            Key::FmEmpty
        };
        self.t(key).to_owned()
    }

    /// Search the band. The tuner cannot play while it searches, so what
    /// it plays is paused first.
    pub(super) fn fm_scan(&mut self) {
        if self.headphones != Some(true) || self.fm.as_ref().is_none_or(|fm| fm.scanning.is_some()) {
            return;
        }
        if self.local_fm_playing() {
            self.local_pause();
        }
        if let Some(fm) = &mut self.fm {
            fm.scanning = Some(0);
            fm.fault = None;
        }
        self.fm_requests.push(FmRequest::Scan);
        self.refresh(|_| false);
    }

    /// How far the host's search has got, 0 to 100.
    pub fn fm_scan_progress(&mut self, progress: u8) {
        let Some(fm) = &mut self.fm else { return };
        if fm.scanning.is_some() && fm.scanning != Some(progress.min(100)) {
            fm.scanning = Some(progress.min(100));
            self.refresh(|_| false);
        }
    }

    /// The host's search is over: each frequency found with its level in
    /// dBm, or why it could not search. A search given up changes nothing.
    pub fn fm_scanned(&mut self, result: Result<Vec<(u32, i32)>, Fault>) {
        let Some(fm) = &mut self.fm else { return };
        if fm.scanning.take().is_none() {
            return;
        }
        match result {
            Ok(found) => {
                let stations = fm::stations(&found, STEP);
                fm.found_none = stations.is_empty();
                if self.settings.fm_stations != stations {
                    self.settings.fm_stations = stations;
                    self.settings_dirty = true;
                }
            }
            Err(fault) => fm.fault = Some(fault),
        }
        self.refresh(|_| false);
    }

    /// The host's tuner would not play, or stopped: the room shows it
    /// paused and the owner is told why.
    pub fn fm_failed(&mut self, fault: Fault) {
        let Some(fm) = &mut self.fm else { return };
        fm.fault = Some(fault);
        self.fm_stopped();
        // The stations' page says it at its left; anywhere else, a page
        // of its own does.
        if !matches!(self.top(), Screen::List(l) if l.kind == Kind::FmRadio) {
            let title = self.t(Key::FmRadio).to_owned();
            let detail = self.t(fault_key(fault)).to_owned();
            self.push(Kind::LocalRefused(detail), title, None);
        }
        self.refresh(|_| false);
    }

    /// A search goes on only while its page shows and the antenna is in.
    pub(super) fn fm_watch(&mut self) {
        let scanning = self.fm.as_ref().is_some_and(|fm| fm.scanning.is_some());
        if scanning && (self.headphones != Some(true) || !self.fm_page_shows()) {
            if let Some(fm) = &mut self.fm {
                fm.scanning = None;
            }
            self.fm_requests.push(FmRequest::StopScan);
            self.refresh(|_| false);
        }
    }
}

fn fault_key(fault: Fault) -> Key {
    match fault {
        Fault::NoFirmware => Key::FmNoFirmware,
        Fault::Refused => Key::FmRefused,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        let mut app = App::new(Settings { haptics: "off".into(), ..Default::default() }, crate::device::TEST);
        app.skip_boot();
        app.set_local_player();
        app.set_tuner();
        app.set_room(LOCAL_UUID.to_owned());
        app.take_requests();
        app.take_local_out();
        app
    }

    fn open(app: &mut App) {
        let title = app.t(Key::FmRadio).to_owned();
        app.push(Kind::FmRadio, title, None);
    }

    fn titles(app: &App) -> Vec<String> {
        let Screen::List(list) = app.top() else { panic!("not a list") };
        list.entries.iter().map(|e| e.title.clone()).collect()
    }

    fn prose(app: &App) -> String {
        let Screen::List(list) = app.top() else { panic!("not a list") };
        app.prose(list)
    }

    #[test]
    fn fm_radio_is_in_the_music_menu_of_this_device_only_and_only_with_a_tuner() {
        let mut app = app();
        app.event(Event::Online(true));
        app.event(Event::Snapshot(Box::new(crate::sample::state())));
        app.set_room(LOCAL_UUID.to_owned());
        let has = |app: &App| app.music_rows().iter().any(|e| e.action == Action::Open(Kind::FmRadio, "FM Radio".into()));
        assert!(has(&app));
        let speaker = app.state.zones.iter().find(|z| z.uuid != LOCAL_UUID).unwrap().uuid.clone();
        app.set_room(speaker);
        assert!(!has(&app), "a speaker has no tuner");
        app.set_room(LOCAL_UUID.to_owned());
        app.fm = None;
        assert!(!has(&app), "nor a player without one");
    }

    #[test]
    fn without_headphones_the_page_asks_for_them_and_becomes_the_stations_when_they_go_in() {
        let mut app = app();
        app.settings.fm_stations = vec![98_500, 101_100];
        for state in [None, Some(false)] {
            app.set_headphones(state);
            open(&mut app);
            assert_eq!(titles(&app), ["OK"]);
            assert!(prose(&app).contains("antenna"), "{}", prose(&app));
            app.pop();
        }
        open(&mut app);
        app.set_headphones(Some(true));
        assert_eq!(titles(&app), ["98.5 MHz", "101.1 MHz", "Scan for Stations"]);
        assert_eq!(prose(&app), "");
        app.set_headphones(Some(false));
        assert_eq!(titles(&app), ["OK"]);
    }

    #[test]
    fn a_search_is_asked_of_the_host_shows_how_far_it_is_and_keeps_what_it_finds() {
        let mut app = app();
        app.set_headphones(Some(true));
        open(&mut app);
        assert_eq!(titles(&app), ["Scan for Stations"]);
        assert!(!prose(&app).is_empty(), "nothing saved yet: says to scan");
        app.input(Input::Select);
        assert_eq!(app.take_fm_requests(), vec![FmRequest::Scan]);
        app.fm_scan_progress(40);
        let Screen::List(list) = app.top() else { panic!() };
        assert!(list.entries[0].dim && list.entries[0].value == "40%");
        app.fm_scanned(Ok(vec![(101_100, -70), (98_500, -60), (98_600, -82)]));
        assert_eq!(titles(&app), ["98.5 MHz", "101.1 MHz", "Scan for Stations"]);
        assert_eq!(app.settings().fm_stations, vec![98_500, 101_100]);
        assert!(app.take_settings_changed());
        // A search that finds nothing says so.
        app.act(Action::FmScan, Kind::FmRadio);
        app.fm_scanned(Ok(Vec::new()));
        assert!(app.settings().fm_stations.is_empty());
        assert_eq!(prose(&app), app.t(Key::FmNone));
    }

    #[test]
    fn backing_out_of_a_search_stops_it_and_keeps_the_stations_there_were() {
        let mut app = app();
        app.set_headphones(Some(true));
        app.settings.fm_stations = vec![98_500];
        open(&mut app);
        app.act(Action::FmScan, Kind::FmRadio);
        app.take_fm_requests();
        app.input(Input::Back);
        app.tick(0.1);
        assert_eq!(app.take_fm_requests(), vec![FmRequest::StopScan]);
        app.fm_scanned(Ok(vec![(90_100, -60)]));
        assert_eq!(app.settings().fm_stations, vec![98_500]);
        // Headphones pulled during a search stop it too.
        open(&mut app);
        app.act(Action::FmScan, Kind::FmRadio);
        app.take_fm_requests();
        app.set_headphones(Some(false));
        app.tick(0.1);
        assert_eq!(app.take_fm_requests(), vec![FmRequest::StopScan]);
    }

    #[test]
    fn a_station_plays_in_this_device_and_now_playing_names_it() {
        let mut app = app();
        app.set_headphones(Some(true));
        app.settings.fm_stations = vec![98_500, 101_100];
        open(&mut app);
        app.input(Input::Select);
        assert_eq!(app.take_local_out(), vec![LocalOut::Tune(98_500)]);
        assert!(matches!(app.top(), Screen::Now));
        let t = &app.controlled().unwrap().transport;
        assert_eq!((t.title.as_str(), t.artist.as_str(), t.is_playing), ("FM Radio", "98.5 MHz", true));
        assert!(t.can_next && t.can_previous);
        // Pause stops the capture; Play tunes again, never a resume.
        app.input(Input::PlayPause);
        assert_eq!(app.take_local_out(), vec![LocalOut::Pause]);
        assert!(!app.controlled().unwrap().transport.is_playing);
        app.input(Input::PlayPause);
        assert_eq!(app.take_local_out(), vec![LocalOut::Tune(98_500)]);
        // Next and Previous go through the saved stations, round the band.
        app.input(Input::Next);
        assert_eq!(app.take_local_out(), vec![LocalOut::Tune(101_100)]);
        app.input(Input::Next);
        assert_eq!(app.take_local_out(), vec![LocalOut::Tune(98_500)]);
        app.input(Input::Previous);
        assert_eq!(app.take_local_out(), vec![LocalOut::Tune(101_100)]);
        assert_eq!(app.controlled().unwrap().transport.artist, "101.1 MHz");
        // The page marks the station that plays.
        app.input(Input::Back);
        let Screen::List(list) = app.top() else { panic!() };
        assert_eq!(list.entries[1].mark, Mark::Playing);
    }

    #[test]
    fn with_no_station_saved_next_asks_the_tuner_to_look_for_one() {
        let mut app = app();
        app.set_headphones(Some(true));
        app.fm_play(98_500);
        app.take_local_out();
        app.local_command("transport/next", "");
        assert_eq!(app.take_local_out(), vec![LocalOut::Seek(true)]);
        app.fm_tuned(99_300);
        assert_eq!(app.local_fm(), Some(99_300));
        assert_eq!(app.controlled().unwrap().transport.artist, "99.3 MHz");
        app.local_command("transport/previous", "");
        assert_eq!(app.take_local_out(), vec![LocalOut::Seek(false)]);
    }

    #[test]
    fn pulling_the_headphones_out_pauses_fm_whatever_the_output_and_play_asks_for_them() {
        use crate::bluetooth::{Bluetooth, Device};
        let mut app = app();
        let cans = Device { address: "00:11:22:33:44:55".into(), name: "Field Cans".into(), paired: true, connected: true, audio: true, busy: false };
        app.set_bluetooth(Bluetooth { ready: true, powered: true, devices: vec![cans], ..Default::default() });
        app.set_headphones(Some(true));
        app.fm_play(98_500);
        app.take_local_out();
        assert!(app.output().bluetooth.is_some(), "it plays to Bluetooth, the cable its antenna");
        app.set_headphones(Some(false));
        assert_eq!(app.take_local_out(), vec![LocalOut::Pause]);
        assert!(!app.controlled().unwrap().transport.is_playing);
        // Play without the antenna brings the page that asks for it.
        app.local_command("transport/play", "");
        assert!(app.take_local_out().is_empty());
        assert!(matches!(app.top(), Screen::List(l) if l.kind == Kind::FmRadio));
        assert!(prose(&app).contains("antenna"));
        app.set_headphones(Some(true));
        app.local_command("transport/play", "");
        assert_eq!(app.take_local_out(), vec![LocalOut::Tune(98_500)]);
    }

    #[test]
    fn fm_is_remembered_and_tuned_again_after_a_restart() {
        let mut app = app();
        app.set_headphones(Some(true));
        app.fm_play(101_100);
        let mut again = App::new(app.settings().clone(), crate::device::TEST);
        again.skip_boot();
        again.set_local_player();
        again.set_tuner();
        again.set_headphones(Some(true));
        again.set_room(LOCAL_UUID.to_owned());
        again.take_local_out();
        let t = &again.controlled().unwrap().transport;
        assert_eq!((t.title.as_str(), t.artist.as_str(), t.is_playing), ("FM Radio", "101.1 MHz", false));
        again.take_requests();
        again.local_command("transport/play", "");
        assert_eq!(again.take_local_out(), vec![LocalOut::Tune(101_100)]);
        assert!(again.take_requests().is_empty(), "nothing is asked of the backend");
    }

    #[test]
    fn a_tuner_that_will_not_start_is_explained_and_the_room_shows_paused() {
        let mut app = app();
        app.set_headphones(Some(true));
        app.fm_play(98_500);
        app.take_local_out();
        app.fm_failed(Fault::NoFirmware);
        assert!(!app.controlled().unwrap().transport.is_playing);
        assert!(matches!(app.top(), Screen::List(l) if matches!(&l.kind, Kind::LocalRefused(why) if why.contains("firmware"))));
        app.pop();
        open(&mut app);
        assert!(prose(&app).contains("firmware"));
        // A search that the tuner refuses says so on the page.
        app.act(Action::FmScan, Kind::FmRadio);
        assert_eq!(prose(&app), "");
        app.fm_scanned(Err(Fault::Refused));
        assert_eq!(prose(&app), app.t(Key::FmRefused));
    }

    #[test]
    fn the_sleep_timer_and_volume_work_on_fm_as_on_anything_the_room_plays() {
        let mut app = app();
        app.set_headphones(Some(true));
        app.fm_play(98_500);
        app.take_local_out();
        app.local_command("volume", r#"{"level":50}"#);
        assert_eq!(app.take_local_out(), vec![LocalOut::Gain(0.25)]);
        app.local_command("sleep", r#"{"duration":"0:01:00"}"#);
        app.now_utc += 61;
        app.local_progress(61.0, 0.0, true);
        assert_eq!(app.take_local_out(), vec![LocalOut::Pause]);
    }
}
