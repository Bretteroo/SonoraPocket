// SPDX-License-Identifier: AGPL-3.0-only

//! Sonora Pocket on a Linux player: the main loop and everything a
//! player of that kind shares (the panel through DRM and OpenGL ES 2.0,
//! keys from evdev, sound through ALSA, Wi-Fi through wpa_supplicant,
//! Sonora's backend as a child process, playback on the player itself,
//! Doom, and updates). What is a player's own comes from its crate under
//! `devices/`, through `Device`.
//!
//! Started with no arguments it is the player's foreground app: it starts
//! the Sonora backend installed beside it, answers the system's sleep and
//! health questions where it asks them, and turns the screen off when left
//! alone. Dark, it stays on the network, ready to control the speakers, for
//! as long as the owner chose; then, on battery with nothing playing here,
//! it asks the system to sleep, which takes the Wi-Fi down.
//!
//!   --backend URL     use this backend and start none
//!   --port N          the port for the backend this app starts (default 50205)
//!   --demo            show a made-up household and talk to no backend
//!   --read-only       look, but send no commands
//!   --no-platform     take no platform duties (for a run beside tests)
//!   --root DIR        where the app is installed (default: the player's)
//!   --settings FILE   where settings are kept
//!   --wifi            open the Wi-Fi screen at the start
//!   --update-now      look for a newer version at once and install it
//!   --start-backend   start the installed backend, unless one is running,
//!                     and exit; the app started later takes it over. Run
//!                     early in the player's start-up, so that the backend
//!                     loads while the radio and the rest come up.
//!   --style ID        start in this style (basic-black, city-lights, ...)
//!   --seconds S       stop after this long and print frame timings
//!   --frame-times     with --seconds or --keys: report the spread of each
//!                     frame's work and of the gaps between moving frames
//!   --sleep-rules     with --seconds or --keys: dim and darken the screen
//!                     as the settings say, which such runs otherwise skip
//!   --snapshot FILE   write the last frame drawn, as the GPU drew it, to a
//!                     PNG when stopping
//!   --keys LIST       press these keys, one each `--settle` seconds, then
//!                     stop: d u s m b h p n r + -. Sends no commands
//!                     unless --send is given too.
//!                     A step `=Title` turns to the row of that title, and
//!                     stops the run if there is none.
//!   --tuner [KHZ]     try the player's FM tuner without the interface, and
//!                     exit: with no frequency, search the band and list
//!                     what is found; with one, play it quietly for
//!                     --seconds (default 5)
//!   --room NAME       take the room of this name in hand before the first
//!                     scripted key; a command that names another room is
//!                     not sent. A scripted --send needs it.
//!
//! A player may add flags of its own (`Device::command`).

pub mod device;
pub mod audio;
pub mod backend;
mod beat;
pub mod bluetooth;
pub mod doom;
pub mod fm;
pub mod foreground;
pub mod local;
pub mod gfx;
pub mod haptics;
pub mod hls;
mod installed;
pub mod jack;
pub mod keys;
pub mod linux;
mod looks;
pub mod mixer;
pub mod panel;
mod usage;
pub mod wifi;

use std::os::fd::RawFd;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use serde_json::json;
use sonora_client::{host, Client};
use sonora_update as update;
use sonora_ui::app::{App, Shade};
use sonora_ui::draw::DrawList;
use sonora_ui::gpu::Tessellator;
use sonora_ui::input::Input;
use sonora_ui::list::HostAction;
use sonora_ui::model::{Event, Request};
use sonora_ui::sample;
use sonora_ui::text::Fonts;

use beat::Beat;
use device::{Ask, Device, Panel, Platform};

/// How often to look at the battery when nothing happens.
const LOOK_EVERY: Duration = Duration::from_secs(20);
/// How often the cable is looked at while the screen is lit, so that its
/// mark comes and goes with the plug.
const CABLE_EVERY: Duration = Duration::from_secs(1);
/// The longest the loop sleeps, so an announced shutdown is seen in time.
const IDLE_WAKE: Duration = Duration::from_secs(2);

/// A sleep that was prepared and then never restored is given up on once
/// the platform's helper is gone and this long has passed.
const PREPARED_LIMIT: Duration = Duration::from_secs(15);
/// The platform asks to sleep while the screen is lit only by mistake or
/// by a race with a key press; refuse if a key was pressed this recently.
const WAKE_GUARD: Duration = Duration::from_secs(30);
/// How long the app's end may wait for the backend to take its last word.
const LAST_WORDS: Duration = Duration::from_secs(1);

/// The player runs with 50 ms of timer slack to save power, which is far too
/// loose to pace frames. Tighten it only while something moves.
const PRECISE_SLACK_NS: libc::c_ulong = 500_000;
const LAZY_SLACK_NS: libc::c_ulong = 50_000_000;

static STOP: AtomicBool = AtomicBool::new(false);

extern "C" fn on_signal(_signal: libc::c_int) {
    STOP.store(true, Ordering::Relaxed);
}

/// Set by SIGUSR1: the screen is wanted as a picture (`screen.png` in the
/// player's scratch folder), so that the app can be looked at while it runs.
static LOOK: AtomicBool = AtomicBool::new(false);

extern "C" fn on_look(_signal: libc::c_int) {
    LOOK.store(true, Ordering::Relaxed);
}

/// Where a following player listens for the nudge, and what it is.
const NUDGE_PORT: u16 = 50207;
const NUDGE: &[u8] = b"sonora-pocket look";

/// A pipe other threads write to so the main loop's `poll` returns.

fn wake_pipe() -> (RawFd, RawFd) {
    let mut ends = [0; 2];
    unsafe {
        libc::pipe2(ends.as_mut_ptr(), libc::O_NONBLOCK | libc::O_CLOEXEC);
    }
    (ends[0], ends[1])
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
        "o" => Input::Power,
        "O" => Input::PowerHeld,
        _ => return None,
    })
}

/// The moments of a start, written to the log once each with the seconds
/// since the system started, so that a slow start shows where it waited.
#[derive(Default)]
struct StartLog {
    online: bool,
    network: bool,
    search: bool,
    rooms: bool,
}

impl StartLog {
    fn note(done: &mut bool, what: &str) {
        if !*done {
            *done = true;
            let uptime = std::fs::read_to_string("/proc/uptime").ok().and_then(|t| t.split_whitespace().next().map(str::to_owned)).unwrap_or_default();
            eprintln!("start: {what} at {uptime} s");
        }
    }
}

/// Pass on what the app wants sent. Without a backend, the made-up
/// household answers reads and everything else is dropped.
fn send(app: &mut App, client: &Option<Client>, read_only: bool, only: Option<&str>, log: &mut StartLog) {
    for request in app.take_requests() {
        if matches!(&request, Request::PostFor { path, .. } if path == "/api/refresh") {
            StartLog::note(&mut log.search, "asked the backend to look for speakers");
        }
        // Held to one room: a command whose path names another is dropped.
        let elsewhere = match (&request, only) {
            (Request::Post { path, .. } | Request::Delete { path } | Request::Put { path, .. } | Request::PostFor { path, .. } | Request::PutFor { path, .. } | Request::DeleteFor { path, .. }, Some(uuid)) => !path.contains(uuid),
            _ => false,
        };
        if elsewhere {
            if let Request::Post { path, .. } | Request::Delete { path } | Request::Put { path, .. } | Request::PostFor { path, .. } | Request::PutFor { path, .. } | Request::DeleteFor { path, .. } = &request {
                eprintln!("not sent, another room: {path}");
            }
            continue;
        }
        match (client, request) {
            (Some(_), Request::Post { path, body }) if read_only => {
                eprintln!("not sent: POST {path} {body}");
                app.event(Event::Answered { path, body, taken: true });
            }
            (Some(_), Request::Delete { path }) if read_only => eprintln!("not sent: DELETE {path}"),
            (Some(_), Request::Put { path, body }) if read_only => eprintln!("not sent: PUT {path} {body}"),
            (Some(_), Request::PostFor { path, body, .. }) if read_only => eprintln!("not sent: POST {path} {body}"),
            (Some(_), Request::PutFor { path, body, .. }) if read_only => eprintln!("not sent: PUT {path} {body}"),
            (Some(_), Request::DeleteFor { path, body, .. }) if read_only => eprintln!("not sent: DELETE {path} {body}"),
            (Some(client), request) => client.send(request),
            (None, Request::Get { token, path }) => app.event(Event::Reply { token, result: sample::reply(&path) }),
            (None, Request::Art { id, .. }) => app.event(Event::Art { id, image: None }),
            (None, Request::Lyrics { token, .. }) => app.event(Event::Reply { token, result: Ok(sample::lyrics()) }),
            (None, Request::Post { path, body }) => app.event(Event::Answered { path, body, taken: true }),
            (None, _) => {}
        }
    }
}

/// The screen and what follows from it being dark.
struct Screen {
    lit: bool,
    /// The platform has been told the app is ready to sleep.
    prepared: Option<Instant>,
    last_input: Instant,
    /// On, at the lowest brightness (Now Playing, left alone).
    dimmed: bool,
}

impl Screen {
    fn off(&mut self, display: &mut gfx::Display, panel: &dyn Panel, platform: Option<&dyn Platform>) {
        if self.lit {
            panel.set_backlight(false);
            display.sleep();
            self.lit = false;
            if let Some(platform) = platform {
                platform.awake("recent_activity");
            }
        }
    }

    /// Mark the screen as wanted. The frame that follows turns it on.
    fn on(&mut self, app: &mut App, platform: Option<&dyn Platform>) {
        self.last_input = Instant::now();
        if !self.lit {
            self.lit = true;
            app.redraw();
            if let Some(platform) = platform {
                platform.awake("screen_on");
            }
        }
    }
}

/// Tell the app whether power comes in by cable, and pass it on.
fn tell_charging(app: &mut App, panel: &dyn Panel) -> bool {
    let docked = panel.charging();
    if docked && !app.docked() && panel.resumed() {
        app.cable_was_in();
    }
    app.set_charging(docked);
    docked
}

/// Run the app on `device`, with the command line's arguments.
pub fn run(device: impl Device) -> Result<(), Box<dyn std::error::Error>> {
    let device = Arc::new(device);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let value = |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1));
    let flag = |flag: &str| args.iter().any(|a| a == flag);
    if flag("--start-backend") {
        let root = PathBuf::from(value("--root").map_or(device.install_root(), |s| s.as_str()));
        let port: u16 = value("--port").map(|v| v.parse()).transpose()?.unwrap_or(backend::DEFAULT_PORT);
        // Its own session: it outlives this process, recorded for the app.
        if let Some(mut backend) = backend::Backend::find(&root, port) {
            backend.look();
        }
        return Ok(());
    }
    if flag("--default-settings") {
        // A system's settings reset asks the foreground app for its
        // defaults. This app keeps its settings in its own file.
        return Ok(());
    }
    if let Some(done) = device.command(&args) {
        return done;
    }
    if let Some(at) = args.iter().position(|a| a == "--tuner") {
        let khz = args.get(at + 1).and_then(|v| v.parse().ok());
        let seconds = value("--seconds").and_then(|v| v.parse().ok()).unwrap_or(5.0);
        return fm::check(&*device, khz, seconds);
    }
    let profile = device.profile();
    let panel = device.panel();
    let other_app = device.other_app();
    let seconds: Option<f32> = value("--seconds").map(|v| v.parse()).transpose()?;
    let settle: f32 = value("--settle").map(|v| v.parse()).transpose()?.unwrap_or(1.5);
    let snapshot = value("--snapshot").cloned();
    // Scripted keys send nothing unless told to: a script that lands on
    // the wrong row would otherwise play something.
    let read_only = flag("--read-only") || (value("--keys").is_some() && !flag("--send"));
    // A step is a key, or `=Title`: turn to the row of that title.
    let mut script: Vec<Result<Input, String>> = match value("--keys") {
        Some(list) => list
            .split(',')
            .map(|k| match k.trim().strip_prefix('=') {
                Some(title) => Ok(Err(title.to_owned())),
                None => key_for(k.trim()).map(Ok).ok_or(format!("unknown key {k:?}")),
            })
            .collect::<Result<_, _>>()?,
        None => Vec::new(),
    };
    script.reverse();
    let scripted = !script.is_empty();
    // A scripted or timed run keeps the screen lit, unless it is there to
    // watch the screen dim and go dark.
    let sleep_rules = flag("--sleep-rules");
    // Each frame's work, and the gap since the frame before, for a report
    // at the end.
    let frame_times = flag("--frame-times");
    let mut times: Vec<(f32, f32)> = Vec::new();
    let mut last_frame: Option<Instant> = None;
    let room_wanted = value("--room").cloned();
    if scripted && flag("--send") && room_wanted.is_none() {
        return Err("a scripted --send needs --room NAME".into());
    }
    // The room's id once it is in hand; until then no scripted key is pressed.
    let mut room_held: Option<String> = None;
    let platform = if flag("--no-platform") { None } else { device.platform() };
    let with_platform = platform.is_some();
    let platform_ref = || platform.as_deref();

    let on_signal = on_signal as extern "C" fn(libc::c_int) as libc::sighandler_t;
    unsafe {
        libc::signal(libc::SIGTERM, on_signal);
        libc::signal(libc::SIGINT, on_signal);
        libc::signal(libc::SIGPIPE, libc::SIG_IGN);
        libc::signal(libc::SIGUSR1, on_look as extern "C" fn(libc::c_int) as libc::sighandler_t);
    }

    let root = PathBuf::from(value("--root").map_or(device.install_root(), |s| s.as_str()));
    let scratch = PathBuf::from(device.scratch());
    let system = device.system();
    if with_platform {
        match update::guard_start(&root, system.as_ref()) {
            update::Start::Go => {}
            // The version before is back in place, and takes over this very
            // process: ending here would be one more failed start to a
            // supervisor that gives up after a few in a row, the update's
            // own restart and the failed starts among them.
            update::Start::RolledBack => {
                use std::os::unix::process::CommandExt;
                let error = std::process::Command::new(root.join("current").join(update::PROGRAM)).args(std::env::args_os().skip(1)).exec();
                eprintln!("the version before could not be started: {error}");
                std::process::exit(1)
            }
            // Better the player's own app than one that shows nothing.
            update::Start::GiveUp => {
                if other_app.as_ref().is_some_and(|other| other.put_in_front().is_ok()) {
                    backend::stop_recorded(&root);
                    unsafe {
                        libc::sync();
                    }
                    std::process::exit(1);
                }
            }
        }
    }
    let settings_file = value("--settings").map(PathBuf::from).unwrap_or_else(|| root.join("state/settings.json"));
    let mut settings = host::load_settings(&settings_file);
    if let Some(style) = value("--style") {
        settings.style = sonora_ui::style::index_of(style).ok_or_else(|| format!("no style {style}"))?;
    }
    let mut app = App::new(settings, profile);
    app.set_can_sleep(with_platform);
    // A scripted run or a snapshot looks at the app itself.
    if scripted || flag("--snapshot") {
        app.skip_boot();
    }
    // The moving pictures on most of the cores, leaving the rest for the
    // screen, the keys and the backend.
    app.draw_motion_apart(device.motion_threads());
    if let (Some(name), Some(system)) = (device.system_name(), &system) {
        app.set_system(format!("{name} {}", system.release));
    }
    // Only the app as its owner runs it asks about usage statistics, or
    // sends any.
    let counted = with_platform && !scripted && !read_only && seconds.is_none() && snapshot.is_none() && !flag("--demo");
    let mut reports = counted.then(|| usage::Reports::start(&root, &mut app));
    panel.set_brightness(app.settings().brightness);
    app.set_doom_program(doom::program().is_some());
    let mut game: Option<doom::Doom> = None;
    let mut game_lit = true;

    let (wake_read, wake_write) = wake_pipe();
    let wake = move || unsafe {
        libc::write(wake_write, [1u8].as_ptr().cast(), 1);
    };

    // The backend: one named on the command line, the one installed beside
    // the app (adopted if an app before this one left it running), or
    // another already serving on the port.
    let mut backend = None;
    let mut backend_url = String::new();
    let client = if flag("--demo") {
        app.event(Event::Online(true));
        app.event(Event::Snapshot(Box::new(sample::state())));
        None
    } else {
        let url = match value("--backend") {
            Some(url) => url.clone(),
            None => {
                let port: u16 = value("--port").map(|v| v.parse()).transpose()?.unwrap_or(backend::DEFAULT_PORT);
                backend = backend::Backend::find(&root, port);
                if backend.is_none() && !backend::already_running(port) {
                    eprintln!("no backend is running and none is installed under {}", root.display());
                }
                format!("http://{}:{port}", backend::HOST)
            }
        };
        backend_url = url.clone();
        Some(Client::start(&url, wake))
    };
    // The player as a room, where there is a backend to resolve sources.
    // Its FM tuner, if it has one, plays there too.
    let radio = device.tuner().map(fm::Radio::new);
    let mut player = client.as_ref().map(|_| local::Player::new(&backend_url, radio.clone()));
    if player.is_some() {
        app.set_local_player();
        if radio.is_some() {
            app.set_tuner();
        }
    }
    let (radio_news_tx, radio_news) = std::sync::mpsc::channel::<fm::News>();
    let mut last_report = Instant::now();
    let mut streaming: Option<*const audio::Stream> = None;
    if let Some(backend) = &mut backend {
        backend.look();
    }

    // Wi-Fi, where there is a supplicant to ask.
    let network = device.network().filter(|n| !flag("--demo") && std::path::Path::new(n.supplicant()).parent().is_some_and(|d| d.exists()));
    let wifi = network.clone().map(|n| wifi::start(n, device.scratch(), wake));
    let mut address_look = Instant::now();
    if wifi.is_some() {
        app.expect_wifi();
    }
    if flag("--wifi") {
        app.open_wifi();
    }
    let mut wifi_watching = false;
    let mut wifi_resting = false;
    // Bluetooth, where the player has it, and where its sound goes.
    let bluetooth = device.bluetooth().filter(|_| !flag("--demo")).map(|radio| bluetooth::start(radio, wake));
    let mut bt_often = false;
    let mut output: Option<sonora_ui::bluetooth::Output> = None;
    // Wired headphones going in and out, where the player can tell.
    let jack = device.headphones().map(|jack| jack::watch(jack, wake));

    let (news_in, news) = std::sync::mpsc::channel();
    let updater = update::Updater::new(&root, profile.id, system.clone(), news_in, wake);
    let mut installed = false;
    let update_now = flag("--update-now");
    // The releases are looked at once a week, and what is found is offered
    // to the owner, who chooses whether to install it. A player being
    // worked on can besides be told to follow a computer on its network:
    // `update-every` beside `update-url` names how many seconds apart to
    // look there, and what is there is installed without asking (it is
    // still checked against the release key).
    let follow = std::fs::read_to_string(root.join("update-every")).ok().and_then(|s| s.trim().parse::<u64>().ok()).map(|s| Duration::from_secs(s.max(15)));
    // A player that follows a computer also listens for that computer's
    // nudge (scripts/push-wifi.sh), so a new build arrives at once. The
    // nudge only says "look now": where to look stays what update-url
    // says, and what is found is still checked against the release key.
    let nudged = std::sync::Arc::new(AtomicBool::new(false));
    if follow.is_some() {
        match std::net::UdpSocket::bind(("0.0.0.0", NUDGE_PORT)) {
            Ok(socket) => {
                let (nudged, wake) = (nudged.clone(), wake.clone());
                std::thread::spawn(move || {
                    let mut buf = [0u8; 64];
                    while let Ok((n, _)) = socket.recv_from(&mut buf) {
                        if &buf[..n] == NUDGE {
                            nudged.store(true, Ordering::SeqCst);
                            wake();
                        }
                    }
                });
            }
            Err(err) => eprintln!("update: cannot listen for nudges: {err}"),
        }
    }
    let mut follow_look = follow.map(|every| Instant::now() + every);
    let mut looks = looks::Looks::new(&root, SystemTime::now());
    if update_now {
        updater.follow();
        updater.check();
    }
    let card = device.sound();
    let audio = audio::Audio::start(card.clone());
    let mut healthy = false;
    let mut start_log = StartLog::default();

    let questions = if let Some(platform) = &platform {
        match platform.listen(Box::new(wake)) {
            Ok(questions) => Some(questions),
            Err(error) => {
                eprintln!("control socket: {error}");
                None
            }
        }
    } else {
        None
    };

    let mut display = gfx::Display::open(device.splash())?;
    let mut keys = keys::Keys::open(device.keys());
    let mut fonts = Fonts::new();
    let fallbacks = host::add_fallback_fonts(&mut fonts);
    eprintln!("display {}x{} on {}; {} input devices; {fallbacks} fallback fonts", display.width, display.height, display.renderer, keys.count());

    let mut list = DrawList::default();
    let mut frame = Tessellator::new();
    let mut inputs = Vec::new();

    let started = Instant::now();
    let mut beat = Beat::new(started, display.refresh());
    let mut last_rest = started;
    let mut last_look = started - LOOK_EVERY;
    let mut last_cable = started;
    let mut next_key = started + Duration::from_secs_f32(settle * 2.0);
    let mut precise = false;
    let mut screen = Screen { lit: true, prepared: None, last_input: started, dimmed: false };
    let mut kept = false;
    let mut ready_written = false;
    let mut untidy = Some(device.clone());
    let mut shutdown: Option<String> = None;
    let (mut frames, mut build_time, mut draw_time, mut present_time) = (0u32, Duration::ZERO, Duration::ZERO, Duration::ZERO);
    let (mut fps_count, mut fps_since) = (0u32, started);

    while !STOP.load(Ordering::Relaxed) {
        let now = Instant::now();
        if seconds.is_some_and(|s| (now - started).as_secs_f32() >= s) {
            break;
        }

        // The clock, which goes on to the next minute as it comes.
        if screen.lit {
            let (hour, minute) = host::local_time(app.utc_offset());
            app.set_time(hour, minute);
        }
        // The battery, and the backend's health.
        if now - last_look >= LOOK_EVERY {
            last_look = now;
            app.set_battery(panel.battery());
            tell_charging(&mut app, panel.as_ref());
            if let Some(backend) = &mut backend {
                backend.look();
            }
        }
        if now - last_cable >= CABLE_EVERY {
            last_cable = now;
            // A cable put in or taken out has a hand on it, and brings the
            // other pair of times with it: the wait starts over.
            let was = app.docked();
            let docked = tell_charging(&mut app, panel.as_ref());
            if docked != was {
                screen.last_input = now;
            }
            app.set_filling(docked && panel.filling());
            if app.wants_power() {
                app.set_power(panel.power());
            }
        }

        // An announced shutdown: go dark, say so, and stop.
        if let Some(platform) = &platform {
            if let Some(id) = platform.pending_shutdown() {
                shutdown = Some(id);
                break;
            }
        }

        // Input: the scripted keys if there are any, then the real ones.
        inputs.clear();
        if let (Some(name), None) = (&room_wanted, &room_held) {
            room_held = app.choose_room_named(name);
            if let Some(uuid) = &room_held {
                eprintln!("room in hand: {name} ({uuid})");
                next_key = now + Duration::from_secs_f32(settle);
            } else if now - started > Duration::from_secs(60) {
                eprintln!("no room named {name:?}");
                break;
            }
        }
        // Keys wait for the household too: the first snapshot moves the
        // rooms list to the room in hand, under a script that had begun.
        let room_ready = (room_wanted.is_none() || room_held.is_some()) && (client.is_none() || app.has_state());
        if scripted && room_ready && now >= next_key {
            match script.pop() {
                Some(Ok(input)) => inputs.push((input, None)),
                Some(Err(title)) => {
                    // A row that is not there stops the run: the keys after
                    // it would land somewhere else.
                    if !app.focus_named(&title) {
                        eprintln!("no row titled {title:?}; stopping (rows: {:?})", app.row_titles());
                        break;
                    }
                }
                None => break,
            }
            next_key = now + Duration::from_secs_f32(settle);
        }
        keys.game = app.wants_pad();
        keys.read(&mut inputs);
        // What the timers add are long presses and keys held repeating.
        let pressed = inputs.len();
        let key_timer = keys.timers(&mut inputs);
        for (n, (input, at)) in inputs.drain(..).enumerate() {
            let repeat = n >= pressed && matches!(input, Input::VolumeUp | Input::VolumeDown);
            if screen.prepared.is_some() {
                // Asleep as far as the platform knows: the wake itself
                // brings the screen back.
                continue;
            }
            match input {
                Input::Power if screen.lit => screen.off(&mut display, panel.as_ref(), platform_ref()),
                // In the dark the power key and OK light the screen; every
                // other key is ignored. OK only lights it: the press does
                // nothing else, and held it opens no menu.
                Input::Power | Input::Select | Input::Menu if !screen.lit => screen.on(&mut app, platform_ref()),
                // Held, from dark or dimmed too: the screen comes on with
                // the power key's menu, or unlocked.
                Input::PowerHeld => {
                    if !screen.lit {
                        screen.on(&mut app, platform_ref());
                    }
                    screen.last_input = now;
                    app.input(Input::PowerHeld);
                }
                _ if !screen.lit => {}
                // Locked, the other keys do nothing, and don't keep the
                // screen on either.
                _ if app.locked => {}
                // Dimmed, a key brings the screen back up and does nothing
                // else, as it would waking a dark one.
                _ if screen.dimmed => screen.last_input = now,
                input if repeat => {
                    screen.last_input = now;
                    app.input_repeated(input);
                }
                input => {
                    screen.last_input = now;
                    app.input_at(input, at);
                }
            }
        }

        // The platform's questions.
        let mut drain = [0u8; 64];
        while unsafe { libc::read(wake_read, drain.as_mut_ptr().cast(), drain.len()) } > 0 {}
        if let Some(questions) = &questions {
            for question in questions.try_iter() {
                let answer = match question.ask {
                    Ask::Status => Ok(json!({
                        "healthy": true,
                        "overall": "ok",
                        "app": "sonora-pocket",
                        "version": env!("CARGO_PKG_VERSION"),
                        "uptime_seconds": started.elapsed().as_secs(),
                        "graphics": {"available": true},
                    })),
                    Ask::SleepPrepare => {
                        if screen.lit && now - screen.last_input < WAKE_GUARD {
                            Err("wake_event_in_progress".to_owned())
                        } else {
                            screen.off(&mut display, panel.as_ref(), platform_ref());
                            screen.prepared = Some(now);
                            Ok(json!({"sleep_ready": true, "screen_off": true}))
                        }
                    }
                    Ask::SleepRestore { dark } => {
                        // This can be asked twice for one sleep.
                        if screen.prepared.take().is_some() {
                            // The press that woke the player does nothing
                            // more when it is let go.
                            keys.reset();
                            // The network is back shortly; the old event
                            // stream died with it.
                            if let Some(client) = &client {
                                client.reconnect();
                            }
                            if let Some((commands, _)) = &wifi {
                                let _ = commands.send(wifi::Command::Woke);
                            }
                            app.woke();
                            looks.woke(SystemTime::now());
                            if let Some(reports) = &mut reports {
                                reports.woke(SystemTime::now());
                            }
                            last_look = now - LOOK_EVERY;
                        }
                        if !dark {
                            screen.on(&mut app, platform_ref());
                        }
                        Ok(json!({"sleep_ready": true, "screen_off": !screen.lit}))
                    }
                };
                let _ = question.answer.send(answer);
            }
        }
        // A sleep whose helper died without restoring us.
        if screen.prepared.is_some_and(|at| now - at > PREPARED_LIMIT) && !platform.as_ref().is_some_and(|p| p.sleep_in_progress()) {
            screen.prepared = None;
            keys.reset();
            if let Some(client) = &client {
                client.reconnect();
            }
            if let Some((commands, _)) = &wifi {
                let _ = commands.send(wifi::Command::Woke);
            }
            app.woke();
        }

        // Wi-Fi.
        if let Some((commands, states)) = &wifi {
            for state in states.try_iter() {
                if state.connected.is_some() {
                    StartLog::note(&mut start_log.network, "on Wi-Fi");
                }
                app.set_wifi(state);
            }
            for request in app.take_wifi_requests() {
                // The system knows at once what the radio can take seconds to
                // say.
                if let (sonora_ui::wifi::Request::Look(number), Some(has)) = (&request, network.as_ref().and_then(|n| n.has_address())) {
                    app.set_looked(*number, has);
                }
                let _ = commands.send(match request {
                    sonora_ui::wifi::Request::Scan => wifi::Command::Scan,
                    sonora_ui::wifi::Request::Join { name, password, hidden } => wifi::Command::Join { name, password, hidden },
                    sonora_ui::wifi::Request::Forget { name } => wifi::Command::Forget(name),
                    sonora_ui::wifi::Request::Look(number) => wifi::Command::Look(number),
                });
            }
            // The system may know of an address before the radio finds the
            // time to say so. What this player plays itself may wait for that
            // in the dark as well.
            let awaited = screen.lit || app.local_waits();
            if let (Some(every), Some(network)) = (app.address_every(), &network) {
                if awaited && address_look.elapsed().as_secs_f32() >= every {
                    address_look = Instant::now();
                    app.set_address(network.has_address() == Some(true));
                }
            }
            let resting = !awaited;
            if resting != wifi_resting {
                wifi_resting = resting;
                let _ = commands.send(wifi::Command::Rest(resting));
            }
            let watching = app.wants_networks() && screen.lit;
            if watching != wifi_watching {
                wifi_watching = watching;
                let _ = commands.send(wifi::Command::Watch(watching));
            }
        }

        // The updater.
        if nudged.swap(false, Ordering::SeqCst) {
            eprintln!("update: nudged");
            updater.follow();
        }
        if let (Some(at), Some(every)) = (follow_look, follow) {
            if with_platform && screen.prepared.is_none() && Instant::now() >= at {
                follow_look = Some(Instant::now() + every);
                updater.follow();
            }
        }
        if with_platform && screen.prepared.is_none() && looks.due(SystemTime::now()) {
            app.offer_again();
            updater.check();
        }
        for item in news.try_iter() {
            match item {
                update::News::State(state) => {
                    looks.came(&state, SystemTime::now());
                    if let sonora_ui::app::Update::Failed(why) = &state {
                        eprintln!("update: {why}");
                    }
                    if update_now {
                        eprintln!("update: {state:?}");
                        match state {
                            sonora_ui::app::Update::Available(_) => updater.install(),
                            sonora_ui::app::Update::Working(_) => {}
                            _ => STOP.store(true, Ordering::Relaxed),
                        }
                    }
                    app.set_update(state)
                }
                update::News::Changes(changes) => app.set_update_changes(changes),
                update::News::Followed(manifest) => {
                    eprintln!("update: following, installing");
                    updater.install_it(manifest);
                }
                update::News::Installed => installed = true,
            }
        }
        looks.settle(app.offer_open(), SystemTime::now());
        if let Some(reports) = reports.as_mut().filter(|_| screen.prepared.is_none()) {
            let seen = usage::Seen {
                used: screen.last_input,
                // Not what was read before a sleep that has just ended.
                draining: app.battery().filter(|_| screen.lit && !app.docked() && now - last_look < LOOK_EVERY),
                backend_crashes: backend.as_mut().map_or(0, backend::Backend::take_crashes),
            };
            reports.pass(&mut app, || device.clock(), seen);
        }
        if installed {
            break;
        }
        // A minute of running is taken as running well.
        if with_platform && !healthy && now - started > Duration::from_secs(60) {
            healthy = true;
            update::mark_healthy(&root, system.as_ref());
        }

        // The backend.
        if let Some(client) = &client {
            for event in client.events.try_iter() {
                if matches!(event, Event::Online(true)) {
                    StartLog::note(&mut start_log.online, "reached the backend");
                }
                app.event(event);
            }
        }
        if app.speakers_known() {
            StartLog::note(&mut start_log.rooms, "speakers shown");
        }
        send(&mut app, &client, read_only, room_wanted.as_ref().map(|_| room_held.as_deref().unwrap_or("\u{0}")), &mut start_log);
        // The wheel can be turned at any moment while the screen is on.
        let listening = screen.lit && !screen.dimmed && app.clicks();
        if listening != kept {
            kept = listening;
            audio.keep(kept);
        }
        let gain = app.sound_gain();
        for sound in app.take_sounds() {
            audio.play(sound, gain);
        }
        for action in app.take_host_actions() {
            match action {
                HostAction::Brightness(level) => panel.set_brightness(level),
                HostAction::PowerOff => {
                    if let Some(platform) = &platform {
                        platform.request_shutdown(false);
                    }
                }
                HostAction::Restart => {
                    if let Some(platform) = &platform {
                        platform.request_shutdown(true);
                    }
                }
                HostAction::Wake => screen.on(&mut app, platform_ref()),
                HostAction::Rumble(ms, strength) => {
                    if let Some(motor) = device.haptics() {
                        haptics::rumble(motor, ms, strength);
                    }
                }
                HostAction::DoomStart => match doom::Doom::start(&root.join("data"), &scratch, app.doom_gain()) {
                    Ok(started) => {
                        game_lit = true;
                        game = Some(started);
                    }
                    Err(error) => {
                        eprintln!("doom: {error}");
                        app.doom_ended();
                    }
                },
                HostAction::DoomStop => game = None,
                HostAction::CheckUpdate => updater.check(),
                HostAction::InstallUpdate => updater.install(),
            }
        }
        // The game: its newest frame, the app's messages, and its end.
        if let Some(running) = &mut game {
            // Dark, the game stops and its sound closes, so the player
            // may sleep; lit again, both come back.
            if screen.lit != game_lit {
                game_lit = screen.lit;
                app.doom_screen(game_lit);
            }
            running.sound.set_gain(app.doom_gain());
            running.send(&app.take_doom_messages());
            if let Some((image, state, name)) = running.frame() {
                app.doom_frame(image, state, &name);
            }
            if running.ended() {
                game = None;
                app.doom_ended();
            }
        }
        // Headphones in or out. Where the sound goes is chosen when the
        // output opens, so it is opened again (below, once what plays has
        // been paused if it is to be).
        let mut reroute = false;
        if let Some(states) = &jack {
            for state in states.try_iter() {
                eprintln!("headphones: {}", match state {
                    Some(true) => "in",
                    Some(false) => "out",
                    None => "not known",
                });
                app.set_headphones(state);
                reroute = true;
            }
        }
        // Bluetooth: what the system has, and what the app asks of it.
        if let Some((commands, states)) = &bluetooth {
            for state in states.try_iter() {
                app.set_bluetooth(state);
            }
            for request in app.take_bluetooth_requests() {
                eprintln!("bluetooth: {}", match &request {
                    sonora_ui::bluetooth::Request::Power(on) => format!("power {on}"),
                    sonora_ui::bluetooth::Request::Scan(_) => "search".into(),
                    sonora_ui::bluetooth::Request::Pair(_) => "pair".into(),
                    sonora_ui::bluetooth::Request::Connect(_) => "connect".into(),
                    sonora_ui::bluetooth::Request::Disconnect(_) => "disconnect".into(),
                    sonora_ui::bluetooth::Request::Forget(_) => "forget".into(),
                    sonora_ui::bluetooth::Request::Confirm(yes) => format!("confirm {yes}"),
                });
                let _ = commands.send(bluetooth::Command::Ask(request));
            }
            let often = app.wants_bluetooth() && screen.lit;
            if often != bt_often {
                bt_often = often;
                let _ = commands.send(bluetooth::Command::Often(often));
            }
        }
        // The tuner: a search asked for or given up, and what its threads say.
        if let Some(radio) = &radio {
            for request in app.take_fm_requests() {
                match request {
                    sonora_ui::fm::Request::Scan => radio.scan(radio_news_tx.clone(), wake),
                    sonora_ui::fm::Request::StopScan => radio.stop_scan(),
                }
            }
            let played = player.as_mut().map(|p| p.take_news()).unwrap_or_default();
            for news in radio_news.try_iter().chain(played) {
                match news {
                    fm::News::Progress(progress) => app.fm_scan_progress(progress),
                    fm::News::Scanned(result) => app.fm_scanned(result),
                    fm::News::Tuned(khz) => app.fm_tuned(khz),
                    fm::News::Failed(fault) => app.fm_failed(fault),
                }
            }
        }
        // The player's own output: what the app asks of it, how far it has
        // got, and its end.
        if let Some(player) = &mut player {
            let outs = app.take_local_out();
            for out in outs.iter().filter(|out| !matches!(out, sonora_ui::app::LocalOut::Gain(_))) {
                eprintln!("player: {out:?}");
            }
            player.apply_all(outs);
            if player.went_on() {
                eprintln!("player: on to what was ready");
                app.local_went_on();
            }
            if player.settle() {
                app.local_played_out();
            }
            if let Some(end) = player.take_end() {
                // With crossfade its last seconds are still to be heard.
                let lasts = player.lasts();
                eprintln!("player: {end:?}{}", if lasts { ", but for its last seconds" } else { "" });
                if end == local::End::Broke {
                    app.local_broke(player.spent());
                }
                if lasts { app.local_ending() } else { app.local_ended(end == local::End::Unplayed) }
                if player.playing() {
                    last_report = now;
                    app.local_progress(player.position(), player.length(), true);
                }
            } else if player.playing() && now - last_report >= Duration::from_millis(500) {
                last_report = now;
                app.local_progress(player.position(), player.length(), true);
            } else if !player.playing() && player.lasts() {
                app.local_says_length(player.length());
            }
            if let Some(dry) = player.dry() {
                app.local_dry(dry.seconds, dry.begun, dry.live);
            }
        }
        // Where the sound goes: a change moves what plays at once.
        let wanted = app.output();
        if output.as_ref() != Some(&wanted) {
            let first = output.is_none();
            card.choose(&wanted);
            output = Some(wanted);
            reroute |= !first;
        }
        // One stream at a time reaches the card: a game in front, else
        // what the player itself plays.
        let want = match &game {
            Some(running) => game_lit.then(|| running.sound.clone()),
            None => player.as_ref().filter(|p| p.playing()).map(|p| p.sound.clone()),
        };
        if want.as_ref().map(Arc::as_ptr) != streaming {
            streaming = want.as_ref().map(Arc::as_ptr);
            audio.stream(want);
        }
        // After the stream is taken away, if it was: a stream paused
        // because its headphones went is not opened for on the speaker.
        if reroute {
            audio.reopen();
        }
        let playing_here = player.as_ref().is_some_and(|p| p.playing());
        if app.take_settings_changed() {
            // A scripted run tries the screens and leaves the owner's
            // settings as they were.
            if !scripted {
                if let Err(error) = host::save_settings(&settings_file, app.settings()) {
                    eprintln!("settings not saved: {error}");
                }
            }
            // The time zone may be what changed.
            let (hour, minute) = host::local_time(app.utc_offset());
            app.set_time(hour, minute);
        }

        // Left alone, the screen dims or goes dark, as the app says for
        // what is on it.
        let shade = if (scripted || seconds.is_some()) && !sleep_rules { Shade::Lit } else { app.shade((now - screen.last_input).as_secs_f32()) };
        if screen.lit {
            match shade {
                Shade::Dim if !screen.dimmed => {
                    panel.set_brightness(1);
                    screen.dimmed = true;
                }
                Shade::Lit if screen.dimmed => {
                    panel.set_brightness(app.settings().brightness);
                    screen.dimmed = false;
                }
                Shade::Dark => {
                    screen.off(&mut display, panel.as_ref(), platform_ref());
                    // Dark, the level goes back to the owner's, for the next wake.
                    if screen.dimmed {
                        panel.set_brightness(app.settings().brightness);
                        screen.dimmed = false;
                    }
                }
                _ => {}
            }
        }
        // Dark, nothing moves either: a style's picture drawn for no one
        // would keep the player from resting.
        app.set_dimmed(screen.dimmed || !screen.lit);

        // Dark for long enough, the player itself sleeps. The system
        // refuses while a cable is in, so then it is not asked.
        if let Some(platform) = platform.as_ref().filter(|_| !scripted && seconds.is_none()) {
            let free = !screen.lit && screen.prepared.is_none() && streaming.is_none() && !playing_here && !app.local_waits() && !platform.on_cable();
            let passed = std::mem::replace(&mut last_rest, now);
            if app.rest((now - passed).as_secs_f32(), free) {
                eprintln!("asking to sleep");
                platform.awake("requested");
                platform.request_sleep();
            }
        }

        // Frames drawn in each second, for the Debug setting's counter.
        if now - fps_since >= Duration::from_secs(1) {
            app.set_fps(fps_count as f32 / (now - fps_since).as_secs_f32());
            fps_count = 0;
            fps_since = now;
        }
        // A frame for each refresh of the panel at the most, or for each few
        // of them, as the owner wants.
        let each = beat.each(app.settings().frame_rate);
        let mut draw = false;
        if let Some(dt) = beat.tick(now, each) {
            app.set_clock(sonora_client::host::now_utc());
            app.set_refresh(beat.every());
            draw = app.tick(dt);
        }
        // The tick may have asked for pictures or list pages.
        send(&mut app, &client, read_only, room_wanted.as_ref().map(|_| room_held.as_deref().unwrap_or("\u{0}")), &mut start_log);
        if draw && screen.lit {
            let t0 = Instant::now();
            fonts.trim();
            app.draw(&mut list, &mut fonts);
            frame.build(&list, &fonts);
            let t1 = Instant::now();
            display.draw(&mut frame, app.images());
            let t2 = Instant::now();
            let came = display.present()?;
            let t3 = Instant::now();
            beat.shown(came, t3);
            // The backlight follows the picture, so the panel never shows
            // a stale frame.
            panel.set_backlight(true);
            if let Some(platform) = platform.as_ref().filter(|_| !ready_written) {
                ready_written = true;
                platform.awake("screen_on");
                if let Err(error) = platform.ready() {
                    eprintln!("ready record: {error}");
                }
            }
            if let Some(device) = untidy.take() {
                std::thread::spawn(move || device.tidy());
            }
            if frame_times {
                let gap = last_frame.map_or(0.0, |l| (t0 - l).as_secs_f32() * 1000.0);
                times.push(((t3 - t0).as_secs_f32() * 1000.0, gap));
                last_frame = Some(t0);
            }
            frames += 1;
            fps_count += 1;
            build_time += t1 - t0;
            draw_time += t2 - t1;
            present_time += t3 - t2;
        }

        if LOOK.swap(false, Ordering::Relaxed) {
            app.draw(&mut list, &mut fonts);
            frame.build(&list, &fonts);
            display.draw(&mut frame, app.images());
            // Under another name until it is whole.
            let (part, whole) = (format!("{}/screen.part", device.scratch()), format!("{}/screen.png", device.scratch()));
            if let Err(error) = write_png(&part, display.width, display.height, &display.read_pixels()).and_then(|()| Ok(std::fs::rename(&part, &whole)?)) {
                eprintln!("screen picture: {error}");
            }
        }

        // Sleep until input or an event arrives, a held key comes due, or
        // the app has something to do.
        let wake = app.wake_in().filter(|_| screen.lit);
        let moving = wake.is_some_and(|w| w < 0.1);
        let mut wait = match wake {
            Some(seconds) => beat.wait(Instant::now(), seconds, each),
            None => IDLE_WAKE,
        };
        if let Some(timer) = key_timer {
            wait = wait.min(timer);
        }
        if playing_here {
            wait = wait.min(Duration::from_millis(250));
        }
        // The next song is shown as it is heard.
        if let Some(next) = player.as_ref().filter(|player| player.playing()).and_then(|player| player.next_in()) {
            wait = wait.min(next.max(Duration::from_millis(5)));
        }
        if let Some(every) = app.address_every().filter(|_| (screen.lit || app.local_waits()) && network.is_some()) {
            wait = wait.min(Duration::from_secs_f32(every));
        }
        // The cable is looked at every second, the screen lit or not, so
        // a charger plugged in is felt at once.
        wait = wait.min(CABLE_EVERY);
        if screen.lit {
            // (Two clocks are read, and one may be a little behind.)
            wait = wait.min(host::next_minute() + Duration::from_millis(5));
        }
        if scripted {
            wait = wait.min(next_key.saturating_duration_since(Instant::now()));
        }
        if moving != precise {
            precise = moving;
            unsafe {
                libc::prctl(libc::PR_SET_TIMERSLACK, if precise { PRECISE_SLACK_NS } else { LAZY_SLACK_NS });
            }
        }
        let mut fds: Vec<libc::pollfd> = keys.fds().chain([wake_read]).map(|fd| libc::pollfd { fd, events: libc::POLLIN, revents: 0 }).collect();
        unsafe {
            // (None at all where the next frame is due already.)
            libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, if wait.is_zero() { 0 } else { wait.as_millis().max(1) as libc::c_int });
        }
    }

    if let Some(path) = &snapshot {
        // Draw once more so the picture is of the current back buffer.
        app.draw(&mut list, &mut fonts);
        frame.build(&list, &fonts);
        display.draw(&mut frame, app.images());
        write_png(path, display.width, display.height, &display.read_pixels())?;
    }
    if frames > 0 && (seconds.is_some() || scripted) {
        let ms = |d: Duration| d.as_secs_f64() * 1000.0 / frames as f64;
        eprintln!(
            "{frames} frames in {:.1} s ({:.1} fps): build {:.2} ms, draw {:.2} ms, present {:.2} ms a frame",
            started.elapsed().as_secs_f32(),
            frames as f32 / started.elapsed().as_secs_f32(),
            ms(build_time),
            ms(draw_time),
            ms(present_time),
        );
    }

    if frame_times && !times.is_empty() {
        let spread = |mut v: Vec<f32>| -> String {
            if v.is_empty() {
                return "none".to_owned();
            }
            v.sort_by(|a, b| a.total_cmp(b));
            let at = |q: f32| v[((v.len() - 1) as f32 * q).round() as usize];
            format!("{} frames, median {:.1} ms, 95% {:.1} ms, worst {:.1} ms", v.len(), at(0.5), at(0.95), at(1.0))
        };
        eprintln!("frame work: {}", spread(times.iter().map(|t| t.0).collect()));
        // Gaps under a tenth of a second are frames of something moving.
        eprintln!("gaps while moving: {}", spread(times.iter().map(|t| t.1).filter(|g| *g > 0.0 && *g < 100.0).collect()));
        if let Some((count, period)) = app.motion_pace() {
            eprintln!("the style's picture: {count} frames, the last after {:.0} ms", period * 1000.0);
        }
    }

    // Leave the panel dark and the socket gone. The backend keeps running
    // for the next app, unless the player goes to another app or off.
    if !scripted {
        // Where the player's own room is, so a start soon after takes it up.
        app.local_leaving();
        let _ = host::save_settings(&settings_file, app.settings());
        // What was heard here is told of while the backend is still there.
        let told = Instant::now() + LAST_WORDS;
        loop {
            send(&mut app, &client, read_only, None, &mut start_log);
            if !app.local_telling() || Instant::now() >= told {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
            for event in client.iter().flat_map(|client| client.events.try_iter()) {
                app.event(event);
            }
        }
    }
    if let Some(reports) = &mut reports {
        reports.end(&mut app, || device.clock());
    }
    if let Some(platform) = &platform {
        panel.set_backlight(false);
        display.sleep();
        platform.stop();
    }
    if shutdown.is_some() {
        if let Some(backend) = &mut backend {
            backend.stop();
        }
    }
    if let (Some(id), Some(platform)) = (shutdown, &platform) {
        platform.acknowledge_shutdown(&id);
    }
    // Ended in good order, however soon: not a start that failed.
    if with_platform && !installed {
        update::ended_well(&root);
    }
    if installed {
        // Anything but success, so the supervisor starts the app again:
        // the new version.
        unsafe {
            libc::sync();
        }
        std::process::exit(75);
    }
    Ok(())
}

fn write_png(path: &str, w: u32, h: u32, rgb: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
    let file = std::io::BufWriter::new(std::fs::File::create(path)?);
    let mut encoder = png::Encoder::new(file, w, h);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(rgb)?;
    Ok(())
}
