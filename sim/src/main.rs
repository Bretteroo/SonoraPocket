// SPDX-License-Identifier: AGPL-3.0-only

//! The Sonora Pocket interface in a desktop window, at the screen size of
//! one of the players it runs on (`--device`; the first by id unless told).
//!
//! With no arguments it shows a made-up household and sends nothing
//! anywhere. With `--backend URL` it controls a real Sonora backend, and
//! every key press that plays, pauses or changes volume is a real command.
//!
//! Keys: Up and Down turn the wheel, Enter is Select (Shift+Enter holds
//! it), Escape is Back (Shift+Escape holds it), Space is play/pause, Left
//! and Right are previous and next, + and - are the volume keys, O holds
//! the power key, Q quits.
//!
//!   --device ID       draw for this player, by its folder under devices/
//!   --backend URL     talk to a backend, such as http://localhost:50205
//!   --read-only       with --backend: look, but send no commands
//!   --no-wifi         start with no Wi-Fi connection and made-up networks;
//!                     the made-up household is found once one is joined
//!   --firmware STEP   the radio has no firmware yet: missing, arriving,
//!                     installing, rejected or no-room
//!   --headphones in|out  wired headphones are in the jack, or not (unsaid:
//!                     a player that cannot tell)
//!   --bluetooth none  Bluetooth is on with nothing connected, or with
//!                     `empty` nothing paired either (unsaid:
//!                     made-up headphones are connected)
//!   --fm              the player has an FM tuner, and "This device" to
//!                     play it in: a search finds made-up stations at once
//!   --fm-slow         the same, with a search that stays part way
//!   --usage on        the owner shares usage statistics (unsaid: does not),
//!                     or with `ask` the question whether to is in front.
//!                     Nothing is ever sent from here
//!   --settings FILE   keep settings in this file
//!   --style ID        start in this style (basic-black, city-lights, ...)
//!   --locale TAG      start in this language
//!   --system TEXT     the system the player says it runs, for the About pages
//!   --snapshot FILE   write one frame to a PNG and exit, opening no window;
//!                     sends no commands unless --send is given too
//!   --keys LIST       with --snapshot: press these first, comma separated:
//!                     d u (wheel) s m (select, held) b h (back, held)
//!                     p n r (play/pause, next, previous) + - (volume)
//!                     P (play/pause, held) O (power, held)
//!                     =Title (turn to the first row of that title)
//!                     `wake` is the player waking from sleep, off its
//!                     network, `joined` is it on the network again, `off` is
//!                     it losing the network in use, `alone` is it finding
//!                     none for so long that it offers another, and w3 lets
//!                     three seconds go by
//!   --push JSON       with --snapshot and no backend: a message from the
//!                     backend's stream, given once the household is in,
//!                     before the keys ({"type":"sceneQuiet",...})
//!   --at SECONDS     with --snapshot: the frame this long after the last
//!                    key, drawn a frame at a time at sixty a second
//!   --settle SECONDS  with --snapshot: how long to wait for the backend
//!                     after each key (default 1.5)
//!   --clock SECONDS   with --snapshot or --film, and no backend: the moment it
//!                     is, after 1970 began in UTC, for a style that goes by
//!                     the sun (unsaid: 21:41:30 on a Sunday at home)
//!   --boot-at SECONDS with --snapshot: show the screen coming on, this
//!                     long after it starts
//!   --film FOLDER     with --snapshot's --keys: write numbered frames, thirty
//!                     a second, instead of one. Keys before a `|` are
//!                     pressed first and not filmed, and `w60` there lets
//!                     a minute go by. After it, a key is
//!                     pressed at once, `w1.5` films that many seconds,
//!                     `wake`, `joined`, `off` and `alone` are as with
//!                     --snapshot,
//!                     `boot` starts the screen coming on, `firmware`
//!                     puts in what --firmware says is missing, `found`
//!                     joins a network and finds the household, `empty`
//!                     joins one with no Sonos devices, and
//!                     `~zones.Study.volume=40` changes the made-up
//!                     household (a JSON value; a list is entered by a
//!                     number or by the `name` of one of its items)
//!   --stage FILE      with --film or --snapshot: a JSON object of answers to
//!                     give in place of the made-up household's: the start of
//!                     the path asked for, and the answer as a string, written
//!                     as the made-up household's own are. `state` is the
//!                     household itself, `file:PATH` as the answer for a
//!                     picture is that picture, and an empty answer is one
//!                     that does not come
//!   --charging        the cable in, and the battery filling
//!   --update VERSION  a version found to offer, with made-up notes, or with
//!                     --notes FILE those in the file (a `## VERSION`, then
//!                     the release's own words)
//!   --split-rings     S1 and S2 rooms on rings of their own

mod cover;

use std::num::NonZeroU32;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use sonora_client::{host, Client};
use sonora_ui::app::{App, Settings};
use sonora_ui::draw::DrawList;
use sonora_ui::input::Input;
use sonora_ui::model::{Event, Request};
use sonora_ui::raster::Canvas;
use sonora_ui::sample;
use sonora_ui::text::Fonts;
use sonora_ui::wifi::{self, Network, Security, Wifi};
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::{ElementState, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::window::{Window, WindowId};

/// The player redraws at about this rate while something moves.
const FRAME: Duration = Duration::from_millis(16);
const WINDOW_SCALE: u32 = 2;
/// The moment it is for the made-up household in a picture or a film, so its
/// frames are the same each time: 21:41:30 on a Sunday.
const MOMENT: i64 = 1_797_198_090;

/// The app and where its requests go.
struct Host {
    app: App,
    client: Option<Client>,
    read_only: bool,
    settings_file: Option<PathBuf>,
    /// The made-up Wi-Fi, when the simulator starts without a connection.
    wifi: Option<Wifi>,
    /// The last look at Wi-Fi the app asked for.
    look: u32,
    bluetooth: Option<sonora_ui::bluetooth::Bluetooth>,
    /// The made-up tuner's search never ends.
    fm_slow: bool,
    /// Answers of the made-up household put in its place for a film: the
    /// start of a path, and the body to answer with.
    staged: Vec<(String, String)>,
    /// The moment a snapshot or a film is of, without a backend.
    moment: i64,
}

impl Host {
    /// The made-up household, or the one staged in its place.
    fn household(&self) -> Result<sonora_ui::model::State, serde_json::Error> {
        match self.staged.iter().find(|(path, _)| path == "state") {
            Some((_, state)) => serde_json::from_str(state),
            None => Ok(sample::state()),
        }
    }

    /// The player's sleep and its network, by the steps a script has for
    /// them. False for any other step.
    fn network_step(&mut self, step: &str) -> bool {
        match step {
            "wake" => self.app.woke(),
            "joined" => {
                self.pump();
                self.app.set_wifi(Wifi { look: self.look, ..joined() });
            }
            "off" | "alone" => {
                self.pump();
                self.app.set_wifi(Wifi { connected: None, link: None, signal: 0, needed: step == "alone", look: self.look, ..joined() });
            }
            _ => return false,
        }
        true
    }

    /// The answer staged for a path, if any.
    fn staged(&self, path: &str) -> Option<&str> {
        self.staged.iter().find(|(start, _)| path.starts_with(start.as_str())).map(|(_, body)| body.as_str())
    }

    /// The made-up answer to a command that has one. A room read anew is as
    /// the household has it.
    fn answer(&self, path: &str) -> Option<String> {
        if let Some(body) = self.staged(path) {
            return Some(body.to_owned()).filter(|b| !b.is_empty());
        }
        let Some(uuid) = path.strip_prefix("/api/zones/").and_then(|p| p.strip_suffix("/refresh")) else { return sample::post_reply(path) };
        let state: serde_json::Value = serde_json::from_str(self.staged("state").unwrap_or(sample::STATE)).ok()?;
        state["zones"].as_array()?.iter().find(|z| z["uuid"] == uuid).cloned().map(cover::zone)
    }

    /// Move events in and requests out. Returns true if anything arrived.
    fn pump(&mut self) -> bool {
        let mut any = false;
        if let Some(client) = &self.client {
            for event in client.events.try_iter() {
                self.app.event(event);
                any = true;
            }
        }
        for request in self.app.take_requests() {
            match (&self.client, request) {
                (Some(_), Request::Post { path, body }) if self.read_only => {
                    eprintln!("not sent: POST {path} {body}");
                    self.app.event(Event::Answered { path, body, taken: true });
                }
                (Some(_), Request::Delete { path }) if self.read_only => eprintln!("not sent: DELETE {path}"),
                (Some(_), Request::Put { path, body }) if self.read_only => eprintln!("not sent: PUT {path} {body}"),
                (Some(_), Request::PostFor { path, body, .. }) if self.read_only => eprintln!("not sent: POST {path} {body}"),
                (Some(_), Request::PutFor { path, body, .. }) if self.read_only => eprintln!("not sent: PUT {path} {body}"),
                (Some(_), Request::DeleteFor { path, body, .. }) if self.read_only => eprintln!("not sent: DELETE {path} {body}"),
                (Some(client), request) => client.send(request),
                // The made-up household answers reads, takes every level
                // without a word of it, and ignores the rest.
                (None, Request::Post { path, body }) => self.app.event(Event::Answered { path, body, taken: true }),
                (None, Request::Get { token, path }) => {
                    let staged = self.staged(&path).map(|body| Ok(body.to_owned()));
                    if matches!(&staged, Some(Ok(body)) if body.is_empty()) {
                        continue;
                    }
                    self.app.event(Event::Reply { token, result: staged.unwrap_or_else(|| sample::reply(&path)).map(cover::reply) });
                    any = true;
                }
                (None, Request::Art { id, path, size, square }) => {
                    let staged = self.staged(&path);
                    if staged.is_some_and(|body| body.is_empty()) {
                        continue;
                    }
                    let image = match staged.and_then(|body| body.strip_prefix("file:")) {
                        Some(file) => std::fs::read(file).ok().and_then(|bytes| sonora_client::decode_art(&bytes, size, square)),
                        None => cover::picture(&path, size),
                    };
                    self.app.event(Event::Art { id, image });
                    any = true;
                }
                (None, Request::PostFor { token, path, .. } | Request::PutFor { token, path, .. }) => {
                    if let Some(answer) = self.answer(&path) {
                        self.app.event(Event::Reply { token, result: Ok(answer) });
                        any = true;
                    }
                }
                (None, Request::Lyrics { token, .. }) => self.app.event(Event::Reply { token, result: Ok(sample::lyrics()) }),
                (None, _) => {}
            }
        }
        for request in self.app.take_wifi_requests() {
            if let wifi::Request::Look(number) = request {
                self.look = number;
            }
            let Some(wifi) = &mut self.wifi else { continue };
            match request {
                wifi::Request::Scan => {
                    wifi.networks = vec![
                        Network { name: "Harbor House".into(), bars: 4, security: Security::Password, saved: false },
                        Network { name: "Lighthouse Guest".into(), bars: 3, security: Security::Open, saved: false },
                        Network { name: "Old Mill".into(), bars: 2, security: Security::Password, saved: true },
                        Network { name: "Dockside Office".into(), bars: 1, security: Security::Unsupported, saved: false },
                    ];
                }
                wifi::Request::Forget { name } => {
                    for network in wifi.networks.iter_mut().filter(|n| n.name == name) {
                        network.saved = false;
                    }
                    if wifi.connected.as_deref() == Some(name.as_str()) {
                        wifi.connected = None;
                    }
                }
                wifi::Request::Join { name, .. } => {
                    wifi.connected = Some(name);
                    wifi.needed = false;
                    // The made-up household is found once there is a network.
                    if self.client.is_none() && !self.app.has_state() {
                        self.app.event(Event::Online(true));
                        self.app.event(Event::Snapshot(Box::new(cover::state(sample::state()))));
                    }
                }
                wifi::Request::Look(number) => wifi.look = number,
            }
            self.app.set_wifi(wifi.clone());
            any = true;
        }
        // Made-up Bluetooth: what is asked happens at once.
        for request in self.app.take_bluetooth_requests() {
            use sonora_ui::bluetooth::{Device, Request as Bt};
            let bt = self.bluetooth.get_or_insert_with(Default::default);
            let at = |bt: &sonora_ui::bluetooth::Bluetooth, a: &str| bt.devices.iter().position(|d| d.address == a);
            match request {
                Bt::Power(on) => bt.powered = on,
                Bt::Scan(_) => {
                    bt.found = Some(1);
                    if at(bt, "66:77:88:99:AA:BB").is_none() {
                        bt.devices.push(Device { address: "66:77:88:99:AA:BB".into(), name: "Desk Speaker".into(), audio: true, ..Default::default() });
                    }
                }
                Bt::Pair(a) | Bt::Connect(a) => {
                    if let Some(n) = at(bt, &a) {
                        bt.devices[n].paired = true;
                        bt.devices[n].connected = true;
                    }
                }
                Bt::Disconnect(a) => {
                    if let Some(n) = at(bt, &a) {
                        bt.devices[n].connected = false;
                    }
                }
                Bt::Forget(a) => bt.devices.retain(|d| d.address != a),
                Bt::Confirm(_) => bt.pairing = None,
            }
            let bt = bt.clone();
            self.app.set_bluetooth(bt);
            any = true;
        }
        // The made-up tuner: a search finds the same stations each time,
        // some of them twice over, and nothing is heard.
        for request in self.app.take_fm_requests() {
            if request == sonora_ui::fm::Request::Scan {
                if self.fm_slow {
                    self.app.fm_scan_progress(40);
                } else {
                    self.app.fm_scanned(Ok(vec![(88_100, -72), (90_700, -63), (93_100, -58), (93_200, -84), (95_500, -56), (98_700, -63), (101_100, -57), (104_300, -62), (107_500, -71)]));
                }
                any = true;
            }
        }
        for out in self.app.take_local_out() {
            eprintln!("this device: {out:?}");
        }
        for action in self.app.take_host_actions() {
            eprintln!("host action: {action:?}");
            if action == sonora_ui::list::HostAction::CheckUpdate {
                // The simulator has nothing to update.
                self.app.set_update(sonora_ui::app::Update::UpToDate);
            }
        }
        if self.app.take_settings_changed() {
            if let Some(path) = &self.settings_file {
                if let Err(error) = host::save_settings(path, self.app.settings()) {
                    eprintln!("settings not saved: {error}");
                }
            }
        }
        let (hour, minute) = host::local_time(self.app.utc_offset());
        self.app.set_time(hour, minute);
        any
    }
}

/// On the made-up network, as the radio reports it.
fn joined() -> Wifi {
    let link = wifi::Link { ip: "192.0.2.9".into(), mac: "02:00:00:00:00:aa".into(), bssid: "02:00:00:00:00:01".into(), frequency: 2437, rssi: -61, speed: 72, security: "WPA2-PSK".into() };
    let networks = vec![Network { name: "Harbor House".into(), bars: 3, security: Security::Password, saved: true }];
    Wifi { connected: Some("Harbor House".into()), signal: 3, link: Some(link), networks, ..Default::default() }
}

fn key_for(letter: &str) -> Option<Input> {
    Some(match letter {
        "d" => Input::WheelClockwise,
        "u" => Input::WheelCounterclockwise,
        "s" => Input::Select,
        "m" => Input::Menu,
        "b" => Input::Back,
        "h" => Input::Home,
        "p" => Input::PlayPause,
        "P" => Input::PlayPauseHeld,
        "n" => Input::Next,
        "r" => Input::Previous,
        "+" => Input::VolumeUp,
        "-" => Input::VolumeDown,
        "O" => Input::PowerHeld,
        _ => return None,
    })
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let value = |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1));
    let flag = |flag: &str| args.iter().any(|a| a == flag);

    let settings_file = value("--settings").map(PathBuf::from);
    let mut settings = settings_file.as_deref().map(host::load_settings).unwrap_or_else(|| Settings { room_name: "Study".into(), ..Default::default() });
    if let Some(style) = value("--style") {
        settings.style = sonora_ui::style::index_of(style).ok_or_else(|| format!("no style {style}"))?;
    }
    if let Some(locale) = value("--locale") {
        settings.locale = locale.clone();
    }
    settings.split_rings |= flag("--split-rings");
    let device = match value("--device") {
        Some(id) => sonora_ui::device::by_id(id).ok_or_else(|| format!("no player {id}; known: {}", sonora_ui::device::ALL.iter().map(|p| p.id).collect::<Vec<_>>().join(", ")))?,
        None => sonora_ui::device::ALL[0],
    };
    let mut host = Host { app: App::new(settings, device), client: None, read_only: flag("--read-only") || (flag("--snapshot") && !flag("--send")), settings_file, wifi: None, look: 0, bluetooth: None, fm_slow: flag("--fm-slow"), staged: Vec::new(), moment: MOMENT };
    if let Some(moment) = value("--clock") {
        host.moment = moment.parse()?;
        host.app.set_clock(host.moment);
    }
    host.app.set_can_sleep(true);
    if let Some(file) = value("--stage") {
        let map: std::collections::BTreeMap<String, String> = serde_json::from_str(&std::fs::read_to_string(file)?)?;
        // The longest start first, so the closest match answers.
        host.staged = map.into_iter().rev().collect();
        host.household()?;
    }
    // A snapshot looks at the app itself, not at it coming on (--boot-at
    // brings that back just before the frame is taken).
    if let Some(system) = value("--system") {
        host.app.set_system(system.to_owned());
    }
    if flag("--snapshot") {
        host.app.skip_boot();
    }
    if let Some(step) = value("--firmware") {
        let step = match step.as_str() {
            "missing" => wifi::Step::Missing,
            "arriving" => wifi::Step::Arriving,
            "installing" => wifi::Step::Installing,
            "rejected" => wifi::Step::Rejected,
            "no-room" => wifi::Step::NoRoom,
            other => return Err(format!("no step {other}").into()),
        };
        let wifi = Wifi { firmware: Some(wifi::Firmware { step, file: "system.img".into(), folder: "Firmware".into() }), ..Default::default() };
        host.app.set_wifi(wifi.clone());
        host.wifi = Some(wifi);
    } else if flag("--no-wifi") {
        let wifi = Wifi { needed: true, fresh: true, scanning: true, ..Default::default() };
        host.app.set_wifi(wifi.clone());
        host.wifi = Some(wifi);
    } else {
        host.app.set_wifi(joined());
    }
    // Paired headphones, connected unless told otherwise.
    let connected = value("--bluetooth").map(String::as_str) != Some("none");
    let bt = sonora_ui::bluetooth::Bluetooth {
        ready: true,
        powered: true,
        devices: if value("--bluetooth").map(String::as_str) == Some("empty") { Vec::new() } else { vec![sonora_ui::bluetooth::Device { address: "00:11:22:33:44:55".into(), name: "Field Cans".into(), paired: true, connected, audio: true, busy: false }] },
        ..Default::default()
    };
    match value("--headphones").map(String::as_str) {
        Some("in") => host.app.set_headphones(Some(true)),
        Some("out") => host.app.set_headphones(Some(false)),
        Some(other) => return Err(format!("--headphones takes in or out, not {other}").into()),
        None => {}
    }
    if let Some(version) = value("--update") {
        host.app.set_update_changes(match value("--notes") {
            Some(file) => std::fs::read_to_string(file)?,
            None => format!("## {version}\n- Something new.\n- Something mended.\n"),
        });
        host.app.set_update(sonora_ui::app::Update::Available(version.clone()));
    }
    let usage = value("--usage").map(String::as_str);
    let share = match usage {
        Some("on") => Some(true),
        Some("ask") => None,
        None => Some(false),
        Some(other) => return Err(format!("--usage takes on or ask, not {other}").into()),
    };
    host.app.set_usage(sonora_ui::app::Usage { share, ..Default::default() }, true);
    host.app.set_installed(Some("2026-12-23".into()));
    if flag("--fm") || flag("--fm-slow") {
        host.app.set_local_player();
        host.app.set_tuner();
    }
    host.app.set_bluetooth(bt.clone());
    host.bluetooth = Some(bt);
    host.app.set_battery(Some(0.8));
    if flag("--charging") {
        host.app.set_charging(true);
        host.app.set_filling(true);
        host.app.set_power(Some(sonora_ui::app::Power { volts: 4.12, amps: 0.42 }));
    }
    let backend = value("--backend").cloned();

    if let Some(folder) = value("--film") {
        return film(host, folder, value("--keys").map(String::as_str).unwrap_or(""));
    }

    if let Some(path) = value("--snapshot") {
        let settle: f32 = value("--settle").map(|v| v.parse()).transpose()?.unwrap_or(1.5);
        let wait = |host: &mut Host, seconds: f32| {
            // With a backend, real time has to pass; without one, none does.
            let until = Instant::now() + Duration::from_secs_f32(if host.client.is_some() { seconds } else { 0.0 });
            loop {
                host.pump();
                if host.client.is_some() {
                    host.app.set_clock(sonora_client::host::now_utc());
                }
                host.app.tick(1.0 / 30.0);
                if Instant::now() >= until {
                    break;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            for _ in 0..60 {
                host.pump();
                host.app.tick(1.0 / 30.0);
            }
        };
        match &backend {
            Some(url) => host.client = Some(Client::start(url, || {})),
            None if host.wifi.is_some() => {}
            None => {
                host.app.event(Event::Online(true));
                host.app.event(Event::Snapshot(Box::new(cover::state(host.household()?))));
            }
        }
        wait(&mut host, settle * 2.0);
        if let Some(message) = value("--push").filter(|_| backend.is_none()) {
            let event = sonora_client::parse_message(message).ok_or_else(|| format!("not a message the app takes: {message}"))?;
            host.app.event(event);
            wait(&mut host, settle);
        }
        if usage == Some("ask") {
            host.app.ask_usage();
            wait(&mut host, settle);
        }
        let at: Option<f32> = value("--at").map(|v| v.parse()).transpose()?;
        let letters = value("--keys").map(|k| k.split(',').collect::<Vec<_>>()).unwrap_or_default();
        let count = letters.len();
        for (n, letter) in letters.into_iter().enumerate() {
            if let Some(title) = letter.trim().strip_prefix('=') {
                if !host.app.focus_named(title) {
                    return Err(format!("no row titled {title:?} (rows: {:?})", host.app.row_titles()).into());
                }
                wait(&mut host, settle);
                continue;
            }
            let passing = letter.trim().strip_prefix('w').and_then(|s| s.parse::<f32>().ok());
            if passing.is_some() || host.network_step(letter.trim()) {
                for _ in 0..(passing.unwrap_or(0.0) * 30.0).round() as u32 {
                    host.pump();
                    host.app.tick(1.0 / 30.0);
                }
                continue;
            }
            let input = key_for(letter.trim()).ok_or_else(|| format!("unknown key {letter:?}"))?;
            // The last press, with --at: drawn a frame at a time from just
            // before it, as the screen would be, and stopped that long after.
            if let (Some(at), true) = (at, n + 1 == count) {
                let mut fonts = Fonts::new();
                host::add_fallback_fonts(&mut fonts);
                let mut list = DrawList::default();
                host.app.draw(&mut list, &mut fonts);
                host.app.draw_motion_whole();
                host.app.input(input);
                let mut time = 0.0;
                loop {
                    host.app.draw(&mut list, &mut fonts);
                    if time + 1e-4 >= at {
                        break;
                    }
                    host.app.tick(1.0 / 60.0);
                    time += 1.0 / 60.0;
                }
                return snapshot_with(&host.app, path, fonts);
            }
            host.app.input(input);
            wait(&mut host, settle);
        }
        host.app.draw_motion_whole();
        // Drawn once, unseen: the light along a list's arc goes by the arc
        // in the frame before.
        let mut fonts = Fonts::new();
        host::add_fallback_fonts(&mut fonts);
        host.app.draw(&mut DrawList::default(), &mut fonts);
        for _ in 0..15 {
            host.pump();
            host.app.tick(1.0 / 30.0);
        }
        if !backend.is_some() {
            // A fixed moment, so the made-up household's frames are the
            // same each time: 21:41:30 on a Sunday.
            host.app.set_time(21, 41);
            host.app.set_clock(host.moment);
        }
        host.app.tick(0.0);
        if let Some(at) = value("--boot-at") {
            host.app.boot_at(at.parse()?);
        }
        return snapshot_with(&host.app, path, fonts);
    }

    let event_loop = EventLoop::<()>::with_user_event().build()?;
    match &backend {
        Some(url) => {
            let proxy = event_loop.create_proxy();
            host.client = Some(Client::start(url, move || {
                let _ = proxy.send_event(());
            }));
        }
        // Without Wi-Fi the made-up household waits for a network.
        None if host.wifi.is_some() => {}
        None => {
            host.app.event(Event::Online(true));
            host.app.event(Event::Snapshot(Box::new(cover::state(host.household()?))));
        }
    }
    let mut fonts = Fonts::new();
    host::add_fallback_fonts(&mut fonts);
    let mut sim = Sim {
        host,
        fonts,
        list: DrawList::default(),
        canvas: Canvas::new(sonora_ui::screen().0, sonora_ui::screen().1),
        window: None,
        surface: None,
        last_tick: Instant::now(),
        modifiers: ModifiersState::empty(),
    };
    event_loop.run_app(&mut sim)?;
    Ok(())
}

/// Frames of a scripted run with the made-up household, thirty a second.
fn film(mut host: Host, folder: &str, keys: &str) -> Result<(), Box<dyn std::error::Error>> {
    std::fs::create_dir_all(folder)?;
    let mut state: serde_json::Value = serde_json::from_str(host.staged.iter().find(|(path, _)| path == "state").map_or(sample::STATE, |(_, state)| state.as_str()))?;
    let send = |host: &mut Host, state: &serde_json::Value| -> Result<(), Box<dyn std::error::Error>> {
        host.app.event(Event::Snapshot(Box::new(cover::state(serde_json::from_value(state.clone())?))));
        Ok(())
    };
    host.app.event(Event::Online(true));
    // With no network the household is found later (`found`).
    if host.wifi.is_none() {
        send(&mut host, &state)?;
    }
    host.app.set_time(21, 41);
    host.app.set_clock(host.moment);
    let settle = |host: &mut Host| {
        for _ in 0..120 {
            host.pump();
            host.app.tick(1.0 / 30.0);
        }
    };
    settle(&mut host);
    let mut fonts = Fonts::new();
    host::add_fallback_fonts(&mut fonts);
    let (mut filming, mut frame) = (false, 0u32);
    for step in keys.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        if step == "|" {
            filming = true;
            // However busy this computer is, each frame has its own picture.
            host.app.draw_motion_whole();
            // A fixed moment, as a snapshot has.
            host.app.set_time(21, 41);
            host.app.set_clock(host.moment);
            host.app.tick(0.0);
        } else if step == "firmware" {
            let wifi = Wifi { needed: true, fresh: true, ..Default::default() };
            host.app.set_wifi(wifi.clone());
            host.wifi = Some(wifi);
        } else if step == "empty" {
            // On a network with no Sonos devices, long enough to say so.
            host.app.set_wifi(Wifi { connected: Some("Harbor House".into()), signal: 3, ..Default::default() });
            host.wifi = None;
            host.app.event(Event::Online(true));
            host.app.event(Event::Snapshot(Box::default()));
            for _ in 0..28 * 30 {
                host.app.tick(1.0 / 30.0);
            }
        } else if step == "found" {
            host.app.set_wifi(Wifi { connected: Some("Harbor House".into()), signal: 3, ..Default::default() });
            host.wifi = None;
            send(&mut host, &state)?;
        } else if host.network_step(step) {
            // Nothing more to do for it here.
        } else if step == "boot" {
            host.app.boot_at(0.0);
        } else if let Some(title) = step.strip_prefix('=') {
            if !host.app.focus_named(title) {
                return Err(format!("no row titled {title:?} (rows: {:?})", host.app.row_titles()).into());
            }
        } else if let Some(change) = step.strip_prefix('~') {
            let (path, json) = change.split_once('=').ok_or("a change is path=value")?;
            let mut at = &mut state;
            for part in path.split('.') {
                at = match at {
                    serde_json::Value::Array(items) => match part.parse::<usize>() {
                        Ok(n) => items.get_mut(n),
                        Err(_) => items.iter_mut().find(|i| i.get("name").and_then(|n| n.as_str()) == Some(part)),
                    }
                    .ok_or_else(|| format!("nothing at {part:?} in {path:?}"))?,
                    serde_json::Value::Object(map) => map.entry(part).or_insert(serde_json::Value::Null),
                    _ => return Err(format!("nothing at {part:?} in {path:?}").into()),
                };
            }
            *at = serde_json::from_str(json).map_err(|e| format!("{json:?}: {e}"))?;
            send(&mut host, &state)?;
        } else if let Some(seconds) = step.strip_prefix('w').and_then(|s| s.parse::<f32>().ok()) {
            for _ in 0..(seconds * 30.0).round() as u32 {
                if filming {
                    let name = format!("{folder}/{frame:05}.png");
                    frame += 1;
                    fonts = write_frame(&host.app, &name, fonts)?;
                }
                for _ in 0..2 {
                    host.pump();
                    host.app.tick(1.0 / 60.0);
                }
                // The same moment in every frame, as a snapshot has.
                host.app.set_time(21, 41);
            }
        } else {
            host.app.input(key_for(step).ok_or_else(|| format!("unknown step {step:?}"))?);
        }
        if !filming {
            settle(&mut host);
        }
    }
    Ok(())
}

/// One frame, drawn with fonts that have drawn the frames before it.
fn snapshot_with(app: &App, path: &str, fonts: Fonts) -> Result<(), Box<dyn std::error::Error>> {
    write_frame(app, path, fonts).map(|_| ())
}

/// Writes the frame and hands the fonts back for the next one.
fn write_frame(app: &App, path: &str, mut fonts: Fonts) -> Result<Fonts, Box<dyn std::error::Error>> {
    let mut list = DrawList::default();
    app.draw(&mut list, &mut fonts);
    let mut canvas = Canvas::new(sonora_ui::screen().0, sonora_ui::screen().1);
    canvas.draw(&list, &fonts, app.images());

    let mut bytes = Vec::with_capacity((sonora_ui::screen().0 * sonora_ui::screen().1 * 3) as usize);
    for y in 0..sonora_ui::screen().1 {
        for x in 0..sonora_ui::screen().0 {
            let rgb = canvas.rgb(x, y);
            bytes.extend_from_slice(&[(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8]);
        }
    }
    let file = std::io::BufWriter::new(std::fs::File::create(path)?);
    let mut encoder = png::Encoder::new(file, sonora_ui::screen().0, sonora_ui::screen().1);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(&bytes)?;
    Ok(fonts)
}

type Surface = softbuffer::Surface<Rc<Window>, Rc<Window>>;

struct Sim {
    host: Host,
    fonts: Fonts,
    list: DrawList,
    canvas: Canvas,
    window: Option<Rc<Window>>,
    surface: Option<Surface>,
    last_tick: Instant,
    modifiers: ModifiersState,
}

impl Sim {
    fn redraw(&mut self) {
        let (Some(window), Some(surface)) = (&self.window, &mut self.surface) else {
            return;
        };
        let size = window.inner_size();
        let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else {
            return;
        };

        self.fonts.trim();
        self.host.app.draw(&mut self.list, &mut self.fonts);
        self.canvas.draw(&self.list, &self.fonts, self.host.app.images());

        if surface.resize(w, h).is_err() {
            return;
        }
        let Ok(mut buffer) = surface.buffer_mut() else {
            return;
        };
        // Whole-number scaling, centered, so every panel pixel stays square.
        let scale = (size.width / sonora_ui::screen().0).min(size.height / sonora_ui::screen().1).max(1);
        let left = (size.width.saturating_sub(sonora_ui::screen().0 * scale)) / 2;
        let top = (size.height.saturating_sub(sonora_ui::screen().1 * scale)) / 2;
        for y in 0..size.height {
            let row = &mut buffer[(y * size.width) as usize..((y + 1) * size.width) as usize];
            let sy = y.wrapping_sub(top) / scale;
            for (x, out) in row.iter_mut().enumerate() {
                let sx = (x as u32).wrapping_sub(left) / scale;
                *out = if y >= top && x as u32 >= left && sx < sonora_ui::screen().0 && sy < sonora_ui::screen().1 { self.canvas.rgb(sx, sy) } else { 0x101010 };
            }
        }
        window.pre_present_notify();
        let _ = buffer.present();
    }

    /// Advance the app and decide when to wake next.
    fn step(&mut self, event_loop: &ActiveEventLoop) {
        self.host.pump();
        let now = Instant::now();
        let dt = (now - self.last_tick).as_secs_f32();
        self.last_tick = now;
        self.host.app.set_clock(sonora_client::host::now_utc());
        if self.host.app.tick(dt) {
            if let Some(window) = &self.window {
                window.request_redraw();
            }
        }
        self.host.pump();
        event_loop.set_control_flow(match self.host.app.wake_in() {
            Some(seconds) => ControlFlow::WaitUntil(now + Duration::from_secs_f32(seconds).max(FRAME)),
            // Nothing is due: sleep until input or an event, as the player
            // does, waking each half minute for the clock.
            None => ControlFlow::WaitUntil(now + Duration::from_secs(30)),
        });
    }
}

impl ApplicationHandler for Sim {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attributes = Window::default_attributes()
            .with_title(format!("Sonora Pocket on the {} (simulator)", self.host.app.device().name))
            .with_inner_size(PhysicalSize::new(sonora_ui::screen().0 * WINDOW_SCALE, sonora_ui::screen().1 * WINDOW_SCALE));
        let window = Rc::new(event_loop.create_window(attributes).expect("a window"));
        let context = softbuffer::Context::new(window.clone()).expect("a display connection");
        self.surface = Some(softbuffer::Surface::new(&context, window.clone()).expect("a window surface"));
        self.window = Some(window);
        self.last_tick = Instant::now();
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, _event: ()) {
        self.step(event_loop);
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let input = match event {
            WindowEvent::CloseRequested => {
                event_loop.exit();
                return;
            }
            WindowEvent::RedrawRequested => {
                self.redraw();
                return;
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                self.modifiers = modifiers.state();
                return;
            }
            WindowEvent::Resized(_) => {
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
                return;
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let lines = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32,
                };
                if lines < 0.0 {
                    Input::WheelClockwise
                } else if lines > 0.0 {
                    Input::WheelCounterclockwise
                } else {
                    return;
                }
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                let held = self.modifiers.shift_key();
                match event.logical_key.as_ref() {
                    Key::Named(NamedKey::ArrowDown) => Input::WheelClockwise,
                    Key::Named(NamedKey::ArrowUp) => Input::WheelCounterclockwise,
                    Key::Named(NamedKey::Enter) if held => Input::Menu,
                    Key::Named(NamedKey::Enter) => Input::Select,
                    Key::Named(NamedKey::Escape) | Key::Named(NamedKey::Backspace) if held => Input::Home,
                    Key::Named(NamedKey::Escape) | Key::Named(NamedKey::Backspace) => Input::Back,
                    Key::Named(NamedKey::Space) if held => Input::PlayPauseHeld,
                    Key::Named(NamedKey::Space) => Input::PlayPause,
                    Key::Named(NamedKey::ArrowRight) => Input::Next,
                    Key::Named(NamedKey::ArrowLeft) => Input::Previous,
                    Key::Character("+") | Key::Character("=") => Input::VolumeUp,
                    Key::Character("-") => Input::VolumeDown,
                    Key::Character("o") | Key::Character("O") => Input::PowerHeld,
                    Key::Character("q") | Key::Character("Q") => {
                        event_loop.exit();
                        return;
                    }
                    _ => return,
                }
            }
            _ => return,
        };
        self.host.app.input(input);
        self.step(event_loop);
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if self.last_tick.elapsed() >= FRAME {
            self.step(event_loop);
        }
    }
}
