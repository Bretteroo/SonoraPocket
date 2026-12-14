// SPDX-License-Identifier: AGPL-3.0-only

//! Sonora on the Innioasis Y2.
//!
//! Started with no arguments it is the player's foreground app: it starts
//! the Sonora backend installed beside it, answers the platform's sleep
//! and health questions, and turns the screen off and asks for sleep when
//! left alone.
//!
//!   --backend URL     use this backend and start none
//!   --port N          the port for the backend this app starts (default 50205)
//!   --demo            show a made-up household and talk to no backend
//!   --read-only       look, but send no commands
//!   --no-platform     take no platform duties (for a run beside tests)
//!   --root DIR        where the app is installed (default /data/apps/sonora)
//!   --settings FILE   where settings are kept
//!   --front APP       make `sonora` or `reborn` the app the player starts,
//!                     and exit; the supervisor is not restarted
//!   --watch-keys      run only the watcher that switches from Reborn to
//!                     Sonora when both volume keys are held three seconds
//!   --wifi            open the Wi-Fi screen at the start
//!   --update-now      look for a newer version at once and install it
//!   --style ID        start in this style (basic-black, city-lights, ...)
//!   --seconds S       stop after this long and print frame timings
//!   --snapshot FILE   write the last frame drawn, as the GPU drew it, to a
//!                     PNG when stopping
//!   --keys LIST       press these keys, one each `--settle` seconds, then
//!                     stop: d u s m b h p n r + -. Sends no commands
//!                     unless --send is given too.
//!                     A step `=Title` turns to the row of that title, and
//!                     stops the run if there is none.
//!   --room NAME       take the room of this name in hand before the first
//!                     scripted key; a command that names another room is
//!                     not sent. A scripted --send needs it.

mod audio;
mod backend;
mod gesture;
mod gfx;
mod keys;
mod panel;
mod platform;
mod wifi;

use std::os::fd::RawFd;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde_json::json;
use sonora_client::{host, Client};
use sonora_update as update;
use sonora_ui::app::App;
use sonora_ui::draw::DrawList;
use sonora_ui::gpu::Tessellator;
use sonora_ui::input::Input;
use sonora_ui::list::HostAction;
use sonora_ui::model::{Event, Request};
use sonora_ui::sample;
use sonora_ui::text::Fonts;

/// The shortest gap from one frame's start to the next: about 30 frames a
/// second while something changes, and while the hand makes something glide,
/// as fast as the panel refreshes (about 63 Hz; presenting waits for it, and
/// this floor only guards against a flip that returns early).
const FRAME: Duration = Duration::from_millis(33);
const GLIDE_FRAME: Duration = Duration::from_millis(12);
/// How often to look at the clock and the battery when nothing happens.
const LOOK_EVERY: Duration = Duration::from_secs(20);
/// The longest the loop sleeps, so an announced shutdown is seen in time.
const IDLE_WAKE: Duration = Duration::from_secs(2);
const DEFAULT_ROOT: &str = "/data/apps/sonora";

/// Dark this long with nothing pressed, and the player is asked to sleep.
const SLEEP_AFTER_DARK: Duration = Duration::from_secs(60);
/// After the Power key, sleep is asked for almost at once.
const SLEEP_AFTER_POWER: Duration = Duration::from_secs(2);
/// A refused sleep is asked for again after this long, then twice as long
/// each time up to the limit.
const SLEEP_RETRY_FIRST: Duration = Duration::from_secs(60);
const SLEEP_RETRY_MAX: Duration = Duration::from_secs(30 * 60);
/// A sleep that was prepared and then never restored is given up on once
/// the platform's helper is gone and this long has passed.
const PREPARED_LIMIT: Duration = Duration::from_secs(15);
/// The platform asks to sleep while the screen is lit only by mistake or
/// by a race with a key press; refuse if a key was pressed this recently.
const WAKE_GUARD: Duration = Duration::from_secs(30);

/// The player runs with 50 ms of timer slack to save power, which is far too
/// loose to pace frames. Tighten it only while something moves.
const PRECISE_SLACK_NS: libc::c_ulong = 500_000;
const LAZY_SLACK_NS: libc::c_ulong = 50_000_000;

static STOP: AtomicBool = AtomicBool::new(false);

extern "C" fn on_signal(_signal: libc::c_int) {
    STOP.store(true, Ordering::Relaxed);
}

/// A pipe other threads write to so the main loop's `poll` returns.
/// Where a following player listens for the nudge, and what it is.
const NUDGE_PORT: u16 = 50207;
const NUDGE: &[u8] = b"sonora-y2 look";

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
        "n" => Input::Next,
        "r" => Input::Previous,
        "+" => Input::VolumeUp,
        "-" => Input::VolumeDown,
        "o" => Input::Power,
        _ => return None,
    })
}

/// Pass on what the app wants sent. Without a backend, the made-up
/// household answers reads and everything else is dropped.
fn send(app: &mut App, client: &Option<Client>, read_only: bool, only: Option<&str>) {
    for request in app.take_requests() {
        // Held to one room: a command whose path names another is dropped.
        let elsewhere = match (&request, only) {
            (Request::Post { path, .. } | Request::Delete { path } | Request::Put { path, .. } | Request::PostFor { path, .. } | Request::DeleteFor { path, .. }, Some(uuid)) => !path.contains(uuid),
            _ => false,
        };
        if elsewhere {
            if let Request::Post { path, .. } | Request::Delete { path } | Request::Put { path, .. } | Request::PostFor { path, .. } | Request::DeleteFor { path, .. } = &request {
                eprintln!("not sent, another room: {path}");
            }
            continue;
        }
        match (client, request) {
            (Some(_), Request::Post { path, body }) if read_only => eprintln!("not sent: POST {path} {body}"),
            (Some(_), Request::Delete { path }) if read_only => eprintln!("not sent: DELETE {path}"),
            (Some(_), Request::Put { path, body }) if read_only => eprintln!("not sent: PUT {path} {body}"),
            (Some(_), Request::PostFor { path, body, .. }) if read_only => eprintln!("not sent: POST {path} {body}"),
            (Some(_), Request::DeleteFor { path, body, .. }) if read_only => eprintln!("not sent: DELETE {path} {body}"),
            (Some(client), request) => client.send(request),
            (None, Request::Get { token, path }) => app.event(Event::Reply { token, result: sample::reply(&path) }),
            (None, Request::Art { id, .. }) => app.event(Event::Art { id, image: None }),
            (None, Request::Lyrics { token, .. }) => app.event(Event::Reply { token, result: Ok(sample::lyrics()) }),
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
    /// When to ask the platform for sleep next, while dark.
    sleep_at: Option<Instant>,
    sleep_retry: Duration,
}

impl Screen {
    fn off(&mut self, display: &mut gfx::Display, sleep_in: Duration) {
        if self.lit {
            panel::set_backlight(false);
            display.sleep();
            self.lit = false;
            platform::write_awake("recent_activity");
        }
        self.sleep_at = Some(Instant::now() + sleep_in);
        self.sleep_retry = SLEEP_RETRY_FIRST;
    }

    /// Mark the screen as wanted. The frame that follows turns it on.
    fn on(&mut self, app: &mut App) {
        self.last_input = Instant::now();
        self.sleep_at = None;
        if !self.lit {
            self.lit = true;
            app.redraw();
            platform::write_awake("screen_on");
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let value = |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1));
    let flag = |flag: &str| args.iter().any(|a| a == flag);
    if flag("--default-settings") {
        // The platform's settings reset asks the foreground app for its
        // defaults. This app keeps its settings in its own file.
        return Ok(());
    }
    if flag("--watch-keys") {
        return gesture::watch();
    }
    let slot = update::foreground::Slot::under(std::path::Path::new("/"));
    if let Some(app) = value("--front") {
        match app.as_str() {
            "sonora" => {
                // Not in front of a Y2Linux whose app contract is another.
                if let Some(system) = update::platform::here().filter(|s| !s.runs(update::platform::API)) {
                    return Err(format!("Y2Linux {} has app contract {}; this Sonora was written for {}", system.release, system.api, update::platform::API).into());
                }
                slot.to_sonora()?
            }
            "reborn" => slot.to_reborn()?,
            other => return Err(format!("--front takes sonora or reborn, not {other}").into()),
        }
        unsafe {
            libc::sync();
        }
        return Ok(());
    }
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
    let room_wanted = value("--room").cloned();
    if scripted && flag("--send") && room_wanted.is_none() {
        return Err("a scripted --send needs --room NAME".into());
    }
    // The room's id once it is in hand; until then no scripted key is pressed.
    let mut room_held: Option<String> = None;
    let with_platform = !flag("--no-platform") && platform::present();

    let on_signal = on_signal as extern "C" fn(libc::c_int) as libc::sighandler_t;
    unsafe {
        libc::signal(libc::SIGTERM, on_signal);
        libc::signal(libc::SIGINT, on_signal);
        libc::signal(libc::SIGPIPE, libc::SIG_IGN);
    }

    let root = PathBuf::from(value("--root").map_or(DEFAULT_ROOT, |s| s.as_str()));
    let system = update::platform::here();
    if with_platform {
        match update::guard_start(&root, system.as_ref()) {
            update::Start::Go => {}
            // The version before is back in place; the supervisor starts it.
            update::Start::RolledBack => std::process::exit(1),
            // Better Reborn than a player that shows nothing.
            update::Start::GiveUp => {
                if slot.to_reborn().is_ok() {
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
    let mut app = App::new(settings);
    // The moving pictures on three of the four cores, leaving one for the
    // screen, the wheel and the backend.
    app.draw_motion_apart(3);
    panel::set_brightness(app.settings().brightness);

    let (wake_read, wake_write) = wake_pipe();
    let wake = move || unsafe {
        libc::write(wake_write, [1u8].as_ptr().cast(), 1);
    };

    // The backend: one named on the command line, one already running, or
    // the one installed beside the app, which is then ours to look after.
    let mut backend = None;
    let client = if flag("--demo") {
        app.event(Event::Online(true));
        app.event(Event::Snapshot(Box::new(sample::state())));
        None
    } else {
        let url = match value("--backend") {
            Some(url) => url.clone(),
            None => {
                let port: u16 = value("--port").map(|v| v.parse()).transpose()?.unwrap_or(backend::DEFAULT_PORT);
                if !backend::already_running(port) {
                    backend = backend::Backend::find(&root, port);
                    if backend.is_none() {
                        eprintln!("no backend is running and none is installed under {}", root.display());
                    }
                }
                format!("http://{}:{port}", backend::HOST)
            }
        };
        Some(Client::start(&url, wake))
    };
    if let Some(backend) = &mut backend {
        backend.look();
    }

    // Wi-Fi, where there is a supplicant to ask.
    let wifi = (!flag("--demo") && std::path::Path::new("/run/wpa_supplicant").exists()).then(|| wifi::start(wake));
    if flag("--wifi") {
        app.open_wifi();
    }
    let mut wifi_watching = false;
    let mut wifi_resting = false;

    let (news_in, news) = std::sync::mpsc::channel();
    let updater = update::Updater::new(&root, news_in, wake);
    let mut installed = false;
    let mut switching = false;
    // Offer Reborn only when this run is the one the player started.
    if with_platform && slot.sonora_in_front() {
        app.set_other_app(Some("Reborn".to_owned()));
    }
    let update_now = flag("--update-now");
    // Look for an update soon after starting and once a day after that. A
    // player being worked on can be told to follow a computer on its
    // network: `update-every` beside `update-url` names how many seconds
    // apart to look, and what it finds is installed without asking (it is
    // still checked against the release key).
    let follow = std::fs::read_to_string(root.join("update-every")).ok().and_then(|s| s.trim().parse::<u64>().ok()).map(|s| Duration::from_secs(s.max(15)));
    let update_every = follow.unwrap_or(Duration::from_secs(24 * 3600));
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
    let mut update_look = Instant::now() + follow.unwrap_or(Duration::from_secs(120));
    if update_now {
        updater.check();
    }
    let audio = audio::Audio::start();
    let mut healthy = false;

    let questions = if with_platform {
        match platform::listen(wake) {
            Ok(questions) => Some(questions),
            Err(error) => {
                eprintln!("control socket: {error}");
                None
            }
        }
    } else {
        None
    };

    let mut display = gfx::Display::open()?;
    let mut keys = keys::Keys::open();
    let mut fonts = Fonts::new();
    let fallbacks = host::add_fallback_fonts(&mut fonts);
    eprintln!("display {}x{} on {}; {} input devices; {fallbacks} fallback fonts", display.width, display.height, display.renderer, keys.count());

    let mut list = DrawList::default();
    let mut frame = Tessellator::new();
    let mut inputs = Vec::new();

    let started = Instant::now();
    let mut last_tick = started;
    let mut last_look = started - LOOK_EVERY;
    let mut next_key = started + Duration::from_secs_f32(settle * 2.0);
    let mut precise = false;
    let mut screen = Screen { lit: true, prepared: None, last_input: started, sleep_at: None, sleep_retry: SLEEP_RETRY_FIRST };
    let mut ready_written = false;
    let mut shutdown: Option<String> = None;
    let (mut frames, mut build_time, mut draw_time, mut present_time) = (0u32, Duration::ZERO, Duration::ZERO, Duration::ZERO);
    let (mut fps_count, mut fps_since) = (0u32, started);

    while !STOP.load(Ordering::Relaxed) {
        let now = Instant::now();
        if seconds.is_some_and(|s| (now - started).as_secs_f32() >= s) {
            break;
        }

        // The clock, the battery, and the backend's health.
        if now - last_look >= LOOK_EVERY {
            last_look = now;
            let (hour, minute) = host::local_time(app.utc_offset());
            app.set_time(hour, minute);
            app.set_battery(panel::battery());
            if let Some(backend) = &mut backend {
                backend.look();
            }
        }

        // An announced shutdown: go dark, say so, and stop.
        if with_platform {
            if let Some(id) = platform::pending_shutdown() {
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
        let room_ready = room_wanted.is_none() || room_held.is_some();
        if scripted && room_ready && now >= next_key {
            match script.pop() {
                Some(Ok(input)) => inputs.push(input),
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
        keys.read(&mut inputs);
        let key_timer = keys.timers(&mut inputs);
        for input in inputs.drain(..) {
            if screen.prepared.is_some() {
                // Asleep as far as the platform knows: the wake itself
                // brings the screen back.
                continue;
            }
            match input {
                Input::Power if screen.lit => screen.off(&mut display, SLEEP_AFTER_POWER),
                // In the dark only the power key lights the screen; every
                // other key is ignored.
                Input::Power => screen.on(&mut app),
                _ if !screen.lit => {}
                input => {
                    screen.last_input = now;
                    app.input(input);
                }
            }
        }

        // The platform's questions.
        let mut drain = [0u8; 64];
        while unsafe { libc::read(wake_read, drain.as_mut_ptr().cast(), drain.len()) } > 0 {}
        if let Some(questions) = &questions {
            for question in questions.try_iter() {
                let answer = match question.ask {
                    platform::Ask::Status => Ok(json!({
                        "healthy": true,
                        "overall": "ok",
                        "app": "sonora-y2",
                        "version": env!("CARGO_PKG_VERSION"),
                        "uptime_seconds": started.elapsed().as_secs(),
                        "graphics": {"available": true},
                    })),
                    platform::Ask::SleepPrepare => {
                        if screen.lit && now - screen.last_input < WAKE_GUARD {
                            Err("wake_event_in_progress".to_owned())
                        } else {
                            screen.off(&mut display, SLEEP_RETRY_FIRST);
                            screen.prepared = Some(now);
                            Ok(json!({"sleep_ready": true, "screen_off": true}))
                        }
                    }
                    platform::Ask::SleepRestore { dark } => {
                        // This can be asked twice for one sleep.
                        if screen.prepared.take().is_some() {
                            // The network is back shortly; the old event
                            // stream died with it.
                            if let Some(client) = &client {
                                client.reconnect();
                            }
                            if let Some((commands, _)) = &wifi {
                                let _ = commands.send(wifi::Command::Woke);
                            }
                            last_look = now - LOOK_EVERY;
                            if dark {
                                // Refused: try again later, less often.
                                screen.sleep_at = Some(now + screen.sleep_retry);
                                screen.sleep_retry = (screen.sleep_retry * 2).min(SLEEP_RETRY_MAX);
                            }
                        }
                        if !dark {
                            screen.on(&mut app);
                        }
                        Ok(json!({"sleep_ready": true, "screen_off": !screen.lit}))
                    }
                };
                let _ = question.answer.send(answer);
            }
        }
        // A sleep whose helper died without restoring us.
        if screen.prepared.is_some_and(|at| now - at > PREPARED_LIMIT) && !platform::sleep_in_progress() {
            screen.prepared = None;
            if let Some(client) = &client {
                client.reconnect();
            }
        }

        // Wi-Fi.
        if let Some((commands, states)) = &wifi {
            for state in states.try_iter() {
                app.set_wifi(state);
            }
            for request in app.take_wifi_requests() {
                let _ = commands.send(match request {
                    sonora_ui::wifi::Request::Scan => wifi::Command::Scan,
                    sonora_ui::wifi::Request::Join { name, password } => wifi::Command::Join { name, password },
                });
            }
            let resting = !screen.lit;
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
            update_look = now;
        }
        if with_platform && screen.prepared.is_none() && now >= update_look {
            update_look = now + update_every;
            updater.check();
        }
        for item in news.try_iter() {
            match item {
                update::News::State(state) => {
                    if follow.is_some() && !update_now {
                        if let sonora_ui::app::Update::Available(version) = &state {
                            eprintln!("update: following, installing {version}");
                            updater.install();
                        }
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
                update::News::Installed => installed = true,
            }
        }
        if installed || switching {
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
                app.event(event);
            }
        }
        send(&mut app, &client, read_only, room_wanted.as_ref().map(|_| room_held.as_deref().unwrap_or("\u{0}")));
        let gain = app.sound_gain();
        for sound in app.take_sounds() {
            audio.play(sound, gain);
        }
        for action in app.take_host_actions() {
            match action {
                HostAction::Brightness(level) => panel::set_brightness(level),
                HostAction::DisplaySleep(_) => {}
                HostAction::PowerOff => platform::request_shutdown(false),
                HostAction::Restart => platform::request_shutdown(true),
                HostAction::SwitchApp => match slot.to_reborn() {
                    Ok(()) => switching = true,
                    Err(error) => eprintln!("switch to Reborn: {error}"),
                },
                HostAction::CheckUpdate => updater.check(),
                HostAction::InstallUpdate => updater.install(),
            }
        }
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

        // Left alone, the screen goes dark; dark for a while, the player
        // is asked to sleep.
        let display_sleep = Duration::from_secs(app.settings().display_sleep as u64);
        if screen.lit && !scripted && seconds.is_none() && !display_sleep.is_zero() && now - screen.last_input >= display_sleep {
            screen.off(&mut display, SLEEP_AFTER_DARK);
        }
        if with_platform && !screen.lit && screen.prepared.is_none() && screen.sleep_at.is_some_and(|at| now >= at) {
            screen.sleep_at = Some(now + screen.sleep_retry);
            if !platform::on_cable() && !platform::sleep_in_progress() {
                screen.sleep_retry = (screen.sleep_retry * 2).min(SLEEP_RETRY_MAX);
                platform::write_awake("requested");
                platform::request_sleep();
            }
        }

        // Frames drawn in each second, for the Debug setting's counter.
        if now - fps_since >= Duration::from_secs(1) {
            app.set_fps(fps_count as f32 / (now - fps_since).as_secs_f32());
            fps_count = 0;
            fps_since = now;
        }
        let dt = (now - last_tick).as_secs_f32();
        last_tick = now;
        app.set_clock(sonora_client::host::now_utc());
        let draw = app.tick(dt);
        // The tick may have asked for pictures or list pages.
        send(&mut app, &client, read_only, room_wanted.as_ref().map(|_| room_held.as_deref().unwrap_or("\u{0}")));
        if draw && screen.lit {
            let t0 = Instant::now();
            fonts.trim();
            app.draw(&mut list, &mut fonts);
            frame.build(&list, &fonts);
            let t1 = Instant::now();
            display.draw(&mut frame, app.images());
            let t2 = Instant::now();
            display.present()?;
            let t3 = Instant::now();
            // The backlight follows the picture, so the panel never shows
            // a stale frame.
            panel::set_backlight(true);
            if with_platform && !ready_written {
                ready_written = true;
                platform::write_awake("screen_on");
                if let Err(error) = platform::write_ready() {
                    eprintln!("ready record: {error}");
                }
            }
            frames += 1;
            fps_count += 1;
            build_time += t1 - t0;
            draw_time += t2 - t1;
            present_time += t3 - t2;
        }

        // Sleep until input or an event arrives, a held key comes due, or
        // the app has something to do.
        let wake = app.wake_in().filter(|_| screen.lit);
        let moving = wake.is_some_and(|w| w < 0.1);
        let mut wait = match wake {
            Some(seconds) => Duration::from_secs_f32(seconds).max((if app.gliding() { GLIDE_FRAME } else { FRAME }).saturating_sub(now.elapsed())),
            None => IDLE_WAKE,
        };
        if let Some(timer) = key_timer {
            wait = wait.min(timer);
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
            libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, wait.as_millis().max(1) as libc::c_int);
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

    // Leave the panel dark and the socket gone, and take the backend along.
    if !scripted {
        let _ = host::save_settings(&settings_file, app.settings());
    }
    if with_platform {
        panel::set_backlight(false);
        display.sleep();
        platform::remove_socket();
    }
    drop(backend);
    if let Some(id) = shutdown {
        platform::acknowledge_shutdown(&id);
    }
    if installed || switching {
        // Anything but success, so the supervisor starts the app again:
        // the new version, or Reborn now that it is back in front.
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
