// SPDX-License-Identifier: AGPL-3.0-only

//! Wi-Fi on the player: what it is joined to, what is in range, and
//! joining a network, through wpa_supplicant's control socket. What the
//! system says about the network comes from the player (`device::Network`).

use std::fs;
use std::os::unix::net::UnixDatagram;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use crate::device::Network;
use sonora_ui::wifi::{parse_link, parse_saved, parse_scan, parse_signal, parse_status, with_connected, Wifi};

/// The player's view of its network, and the folder for the app's own
/// sockets, set when watching starts.
static SETUP: OnceLock<(Arc<dyn Network>, String)> = OnceLock::new();

fn network() -> &'static dyn Network {
    SETUP.get().expect("wifi::start ran").0.as_ref()
}

fn own_sockets() -> &'static str {
    &SETUP.get().expect("wifi::start ran").1
}

const LOOK_EVERY: Duration = Duration::from_secs(3);
/// For a while after the app asked for a look, a player not yet on a network
/// is looked at this often, dark or not: its screen waits for it.
const LOOK_SOON: Duration = Duration::from_millis(300);
const SOON: Duration = Duration::from_secs(15);
/// For this long after starting or waking, a player not yet on a network
/// is looked at every second.
const JOINING: Duration = Duration::from_secs(60);
const SCAN_EVERY: Duration = Duration::from_secs(10);
/// Without a connection for this long, the owner is shown the networks.
/// A wake from sleep needs a few seconds to rejoin.
const NEEDED_AFTER: Duration = Duration::from_secs(20);
/// Dark, Wi-Fi is looked at only to see that the player is still on it.
const LOOK_RESTING: Duration = Duration::from_secs(60);
/// wpa_supplicant can give up on a network after one failed attempt (an
/// access point restarting, say) and then waits to be told. A player's
/// system may see to that itself, but one that takes the failure for a
/// wrong password does not. It is told after this long, and each time
/// after that it is given twice as long.
const RETRY_FIRST: Duration = Duration::from_secs(60);
const RETRY_MOST: Duration = Duration::from_secs(600);
const JOIN_LIMIT: Duration = Duration::from_secs(30);
/// How long a page just opened waits for a first network to be heard, once
/// there is a radio to hear it.
const FIRST_LOOK: Duration = Duration::from_secs(12);
/// How long a radio may take to start. It takes longest when its owner has
/// only just copied its firmware: some twelve seconds on an Innioasis Y2.
const RADIO_STARTS: Duration = Duration::from_secs(45);

pub enum Command {
    /// Look for networks, and keep looking while `watch` stays true.
    Scan,
    Watch(bool),
    /// `hidden`: the network does not announce its name.
    Join { name: String, password: Option<String>, hidden: bool },
    /// Forget a saved network and its password.
    Forget(String),
    /// The screen is dark: stop looking until told otherwise.
    Rest(bool),
    /// The player woke from sleep: give Wi-Fi time to come back.
    Woke,
    /// The app has to know how Wi-Fi stands now. What is seen from here on
    /// carries this number.
    Look(u32),
}

static NEXT_SOCKET: AtomicU32 = AtomicU32::new(0);

/// One conversation with wpa_supplicant.
struct Control {
    socket: UnixDatagram,
    path: PathBuf,
}

impl Control {
    fn open() -> Option<Control> {
        let path = PathBuf::from(format!("{}/sonora-wpa-{}-{}", own_sockets(), std::process::id(), NEXT_SOCKET.fetch_add(1, Ordering::Relaxed)));
        let _ = fs::remove_file(&path);
        let socket = UnixDatagram::bind(&path).ok()?;
        let control = Control { socket, path };
        control.socket.set_read_timeout(Some(Duration::from_secs(3))).ok()?;
        control.socket.set_write_timeout(Some(Duration::from_secs(2))).ok()?;
        control.socket.connect(network().supplicant()).ok()?;
        Some(control)
    }

    fn ask(&self, command: &str) -> Option<String> {
        self.socket.send(command.as_bytes()).ok()?;
        let mut buffer = vec![0u8; 32 * 1024];
        loop {
            let n = self.socket.recv(&mut buffer).ok()?;
            let text = String::from_utf8_lossy(&buffer[..n]).into_owned();
            // Events arrive on an attached socket between answers.
            if text.starts_with('<') {
                continue;
            }
            return (!text.starts_with("FAIL")).then_some(text);
        }
    }

    /// The next event on an attached socket, if one comes in time.
    fn event(&self, wait: Duration) -> Option<String> {
        self.socket.set_read_timeout(Some(wait)).ok()?;
        let mut buffer = vec![0u8; 4096];
        let n = self.socket.recv(&mut buffer).ok()?;
        Some(String::from_utf8_lossy(&buffer[..n]).into_owned())
    }
}

impl Drop for Control {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

fn hex(text: &str) -> String {
    text.bytes().map(|b| format!("{b:02x}")).collect()
}

fn online() -> bool {
    network().online()
}

fn switched_on() -> bool {
    network().switched_on()
}

fn switch_on() {
    network().switch_on()
}

struct Worker {
    state: Wifi,
    out: Sender<Wifi>,
    wake: Box<dyn Fn() + Send>,
    watching: bool,
    resting: bool,
    offline_since: Instant,
    last_scan: Option<Instant>,
    /// When the networks were last asked for, until they came.
    asked: Option<Instant>,
    /// When their page was last opened, and when the radio was first there to
    /// hear them since.
    opened: Option<Instant>,
    ready: Option<Instant>,
    /// When a network given up on was last tried again, and how long to
    /// leave it before the next try.
    retried: Option<Instant>,
    retry_after: Duration,
    /// The app's last question, and when it came.
    question: Option<(u32, Instant)>,
}

/// Whether wpa_supplicant has stopped trying (`STATUS`): on no network and
/// not looking for one.
fn given_up(status: &str) -> bool {
    status.lines().any(|l| matches!(l.trim(), "wpa_state=DISCONNECTED" | "wpa_state=INACTIVE"))
}

/// Whether the networks' page, opened so long ago, still waits for the first of
/// them to be heard. `radio`: how long there has been one to hear them.
fn waits_for_first(opened: Duration, radio: Option<Duration>) -> bool {
    radio.map_or(opened < RADIO_STARTS, |there| there < FIRST_LOOK)
}

/// wpa_supplicant, as soon as it answers: a radio that is still starting is
/// waited for, and Wi-Fi switched on once there is one to take it.
fn radio() -> Option<Control> {
    let until = Instant::now() + RADIO_STARTS;
    loop {
        if !switched_on() {
            switch_on();
        }
        if let Some(control) = Control::open().filter(|c| c.ask("PING").is_some()) {
            return Some(control);
        }
        if Instant::now() >= until {
            return None;
        }
        thread::sleep(Duration::from_millis(500));
    }
}

impl Worker {
    fn publish(&mut self, state: Wifi) {
        if state != self.state {
            self.state = state.clone();
            if self.out.send(state).is_ok() {
                (self.wake)();
            }
        }
    }

    fn look(&mut self) {
        // Asked for until it is so: nobody answers while a radio whose
        // firmware has only just been copied is starting.
        if self.watching && !switched_on() {
            switch_on();
        }
        let control = Control::open();
        let ask = |command: &str| control.as_ref().and_then(|c| c.ask(command));
        let mut state = self.state.clone();
        state.look = self.question.map_or(0, |(number, _)| number);
        state.firmware = network().firmware();
        // A radio that has just been given its firmware is still starting.
        if self.state.firmware.is_some() && state.firmware.is_none() {
            self.offline_since = Instant::now();
        }
        let listed = ask("LIST_NETWORKS").map(|t| parse_saved(&t));
        let opened = self.opened.map_or(Duration::ZERO, |at| at.elapsed());
        if listed.is_some() && self.ready.is_none() && waits_for_first(opened, None) {
            self.ready = Some(Instant::now());
        }
        // With nothing saved there is nothing to wait for; no answer, as from
        // a wpa_supplicant that is just starting, does not say so.
        let nothing_saved = listed.as_ref().is_some_and(Vec::is_empty);
        state.fresh = nothing_saved;
        let saved = listed.unwrap_or_default();
        let status = ask("STATUS").unwrap_or_default();
        state.connected = parse_status(&status).filter(|_| online());
        state.link = None;
        if state.connected.is_some() {
            self.offline_since = Instant::now();
            self.retried = None;
            self.retry_after = RETRY_FIRST;
            state.failed = None;
            // Said before anything else is asked: a radio that has only just
            // joined can take seconds over how well it hears its network,
            // and the speakers wait for this.
            if self.state.connected.is_none() {
                state.needed = false;
                state.link = Some(parse_link(&status, ""));
                if let Some(network) = state.networks.iter().find(|n| Some(&n.name) == state.connected.as_ref()) {
                    state.signal = network.bars;
                }
                self.publish(state.clone());
            }
            // As strong as it was last heard, until the radio does say.
            let signal = ask("SIGNAL_POLL").unwrap_or_default();
            state.signal = parse_signal(&signal).unwrap_or(state.signal);
            state.link = Some(parse_link(&status, &signal));
        }
        if !saved.is_empty() && given_up(&status) && switched_on() {
            let since = self.retried.unwrap_or(self.offline_since);
            if since.elapsed() >= self.retry_after {
                eprintln!("wifi: given up on; trying again");
                let _ = ask("REASSOCIATE");
                self.retried = Some(Instant::now());
                self.retry_after = (self.retry_after * 2).min(RETRY_MOST);
            }
        }
        state.needed = state.connected.is_none() && (nothing_saved || !switched_on() || self.offline_since.elapsed() >= NEEDED_AFTER);
        if self.watching && self.last_scan.is_none_or(|at| at.elapsed() >= SCAN_EVERY) {
            // A radio busy with a scan of its own answers FAIL-BUSY: ask
            // again on the next look.
            if ask("SCAN").is_some() {
                self.last_scan = Some(Instant::now());
            }
        }
        // What the radio last heard is read even when nobody is looking, so
        // the networks are there the moment their page opens.
        let names: Vec<String> = saved.iter().map(|(_, name)| name.clone()).collect();
        if let Some(results) = ask("SCAN_RESULTS") {
            state.networks = with_connected(parse_scan(&results, &names), state.connected.as_deref(), state.signal, &status);
        }
        // With none heard a while after the page opened, there may be none
        // that announce themselves: the page stops saying it is loading.
        state.scanning = self.watching && state.networks.is_empty() && waits_for_first(opened, self.ready.map(|at| at.elapsed()));
        if let Some(asked) = self.asked.take() {
            if state.networks.len() > 1 {
                eprintln!("wifi: {} networks {} ms after the page opened", state.networks.len(), asked.elapsed().as_millis());
            } else {
                self.asked = Some(asked);
            }
        }
        self.publish(state);
    }

    fn join(&mut self, name: String, password: Option<String>, hidden: bool) {
        let mut state = self.state.clone();
        state.joining = Some(name.clone());
        state.failed = None;
        self.publish(state);

        let joined = self.try_join(&name, password.as_deref(), hidden);
        let mut state = self.state.clone();
        state.joining = None;
        if joined {
            // The address and the route follow in a moment.
            self.offline_since = Instant::now();
        } else {
            state.failed = Some(name);
        }
        self.publish(state);
        self.look();
    }

    /// Remove every saved network of this name, and keep the list so.
    fn forget(&mut self, name: &str) {
        let Some(control) = Control::open() else { return };
        let saved = control.ask("LIST_NETWORKS").map(|t| parse_saved(&t)).unwrap_or_default();
        for (id, _) in saved.iter().filter(|(_, n)| n == name) {
            let _ = control.ask(&format!("REMOVE_NETWORK {id}"));
        }
        let _ = control.ask("SAVE_CONFIG");
        // Off the network it was on, the player looks for another it knows.
        if self.state.connected.as_deref() == Some(name) {
            let _ = control.ask("REASSOCIATE");
        }
        let mut state = self.state.clone();
        state.failed = None;
        self.publish(state);
    }

    fn try_join(&mut self, name: &str, password: Option<&str>, hidden: bool) -> bool {
        if name.is_empty() || name.len() > 32 {
            return false;
        }
        let Some(control) = radio() else { return false };
        let old = control.ask("LIST_NETWORKS").map(|t| parse_saved(&t)).unwrap_or_default().into_iter().find(|(_, n)| n == name).map(|(id, _)| id);
        let (id, added) = match (password, old) {
            (None, Some(id)) => (id, false),
            (None, None) => return false,
            (Some(password), _) => {
                // wpa_supplicant takes a quoted password as it stands, up
                // to the last quote, so nothing in it needs escaping.
                if !password.is_empty() && (!(8..=63).contains(&password.len()) || password.chars().any(char::is_control)) {
                    return false;
                }
                let Some(id) = control.ask("ADD_NETWORK").and_then(|t| t.trim().parse::<u32>().ok()) else { return false };
                let mut ok = control.ask(&format!("SET_NETWORK {id} ssid {}", hex(name))).is_some();
                ok &= if password.is_empty() {
                    control.ask(&format!("SET_NETWORK {id} key_mgmt NONE")).is_some()
                } else {
                    control.ask(&format!("SET_NETWORK {id} psk \"{password}\"")).is_some() && control.ask(&format!("SET_NETWORK {id} key_mgmt WPA-PSK")).is_some()
                };
                // A network that does not announce its name answers only
                // when asked for by it, now and each time it is looked for.
                if hidden {
                    ok &= control.ask(&format!("SET_NETWORK {id} scan_ssid 1")).is_some();
                }
                if !ok {
                    let _ = control.ask(&format!("REMOVE_NETWORK {id}"));
                    return false;
                }
                (id, true)
            }
        };

        // A second socket hears what happens to the attempt.
        let events = Control::open().filter(|c| c.ask("ATTACH").is_some());
        let _ = control.ask(&format!("SELECT_NETWORK {id}"));
        let until = Instant::now() + JOIN_LIMIT;
        let mut joined = false;
        while Instant::now() < until {
            match events.as_ref().and_then(|e| e.event(Duration::from_millis(700))) {
                Some(event) if event.contains("WRONG_KEY") || event.contains("auth_failures=2") => break,
                Some(_) => {}
                None if events.is_none() => thread::sleep(Duration::from_millis(700)),
                None => {}
            }
            if control.ask("STATUS").and_then(|t| parse_status(&t)).as_deref() == Some(name) {
                joined = true;
                break;
            }
        }
        if let Some(events) = &events {
            let _ = events.ask("DETACH");
        }
        if joined {
            // A new password replaces the one kept for this name.
            if let (true, Some(old)) = (added, old) {
                let _ = control.ask(&format!("REMOVE_NETWORK {old}"));
            }
        } else if added {
            let _ = control.ask(&format!("REMOVE_NETWORK {id}"));
        }
        // Selecting one network set the others aside; bring them back.
        let _ = control.ask("ENABLE_NETWORK all");
        if joined {
            let _ = control.ask("SAVE_CONFIG");
        } else {
            let _ = control.ask("REASSOCIATE");
        }
        joined
    }
}

/// Start watching Wi-Fi. Its state arrives on the returned channel, after
/// `wake` has been called.
pub fn start(network: Arc<dyn Network>, scratch: &str, wake: impl Fn() + Send + 'static) -> (Sender<Command>, Receiver<Wifi>) {
    let _ = SETUP.set((network, scratch.to_owned()));
    let _ = fs::create_dir_all(scratch);
    // Sockets a run before this one left behind.
    if let Ok(entries) = fs::read_dir(own_sockets()) {
        for entry in entries.flatten() {
            if entry.file_name().to_string_lossy().starts_with("sonora-wpa-") {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
    let (commands, inbox) = channel();
    let (out, states) = channel();
    thread::spawn(move || {
        let mut worker = Worker { state: Wifi::default(), out, wake: Box::new(wake), watching: false, resting: false, offline_since: Instant::now(), last_scan: None, asked: None, opened: None, ready: None, retried: None, retry_after: RETRY_FIRST, question: None };
        loop {
            worker.look();
            let soon = worker.state.connected.is_none() && worker.question.is_some_and(|(_, at)| at.elapsed() < SOON);
            let command = if soon {
                inbox.recv_timeout(LOOK_SOON)
            } else if worker.resting {
                inbox.recv_timeout(LOOK_RESTING)
            } else {
                // Every second while the page is open, or while the player
                // is coming onto a network after starting or waking, when
                // the speakers wait on it.
                let joining = worker.state.connected.is_none() && worker.offline_since.elapsed() < JOINING;
                inbox.recv_timeout(if worker.watching || joining { Duration::from_secs(1) } else { LOOK_EVERY })
            };
            match command {
                Ok(Command::Scan) => {
                    worker.watching = true;
                    worker.last_scan = None;
                    worker.asked = Some(Instant::now());
                    worker.opened = Some(Instant::now());
                    worker.ready = None;
                }
                Ok(Command::Watch(watch)) => worker.watching = watch,
                Ok(Command::Join { name, password, hidden }) => worker.join(name, password, hidden),
                Ok(Command::Forget(name)) => worker.forget(&name),
                Ok(Command::Rest(rest)) => worker.resting = rest,
                Ok(Command::Woke) => {
                    worker.offline_since = Instant::now();
                    worker.retried = None;
                    worker.retry_after = RETRY_FIRST;
                }
                Ok(Command::Look(number)) => worker.question = Some((number, Instant::now())),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    });
    (commands, states)
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicBool;

    use super::*;

    #[test]
    fn nothing_heard_counts_only_once_there_is_a_radio() {
        let s = Duration::from_secs;
        assert!(waits_for_first(s(30), None), "nobody was listening");
        assert!(waits_for_first(s(30), Some(s(3))));
        assert!(!waits_for_first(s(30), Some(FIRST_LOOK)), "there may be none that announce themselves");
        assert!(!waits_for_first(RADIO_STARTS, None), "a radio that never comes is not waited for without end");
    }

    /// A new player: its Wi-Fi is off, and what would switch it on is not
    /// there to be asked until `up`.
    struct NewPlayer {
        socket: &'static str,
        up: AtomicBool,
        on: AtomicBool,
    }

    impl NewPlayer {
        /// The radio as it is right after the player was started.
        fn start_again(&self) {
            self.up.store(false, Ordering::SeqCst);
            self.on.store(false, Ordering::SeqCst);
            let _ = fs::remove_file(self.socket);
        }

        /// Stands in for wpa_supplicant, which knows no network and hears one.
        fn supplicant_starts(&self) {
            let socket = UnixDatagram::bind(self.socket).unwrap();
            thread::spawn(move || {
                let mut buffer = [0u8; 4096];
                let (mut scanned, mut joined) = (false, false);
                while let Ok((n, from)) = socket.recv_from(&mut buffer) {
                    let asked = String::from_utf8_lossy(&buffer[..n]).into_owned();
                    let answer = match asked.split(' ').next().unwrap() {
                        "PING" => "PONG\n",
                        "LIST_NETWORKS" => "network id / ssid / bssid / flags\n",
                        "STATUS" if joined => "wpa_state=COMPLETED\nssid=Cafe Open\nkey_mgmt=NONE\n",
                        "STATUS" => "wpa_state=INACTIVE\n",
                        "SCAN_RESULTS" if scanned => "bssid / frequency / signal level / flags / ssid\n02:00:00:00:00:01\t2412\t-48\t[ESS]\tCafe Open\n",
                        "SCAN_RESULTS" => "bssid / frequency / signal level / flags / ssid\n",
                        "SIGNAL_POLL" => "RSSI=-48\nLINKSPEED=72\n",
                        "ADD_NETWORK" => "0\n",
                        _ => "OK\n",
                    };
                    scanned |= asked == "SCAN";
                    joined |= asked.starts_with("SELECT_NETWORK");
                    let _ = from.as_pathname().map(|to| socket.send_to(answer.as_bytes(), to));
                }
            });
        }
    }

    impl Network for NewPlayer {
        fn supplicant(&self) -> &'static str {
            self.socket
        }
        fn switched_on(&self) -> bool {
            self.on.load(Ordering::SeqCst)
        }
        fn switch_on(&self) {
            if self.up.load(Ordering::SeqCst) && !self.on.swap(true, Ordering::SeqCst) {
                self.supplicant_starts();
            }
        }
    }

    /// (Everything there is to see of this in one test: watching starts once
    /// in a program.)
    #[test]
    fn a_radio_that_is_still_starting_is_waited_for() {
        let folder = std::env::temp_dir().join(format!("sonora-wifi-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        let socket = folder.join("wlan0").to_str().unwrap().to_owned().leak();
        let player = Arc::new(NewPlayer { socket, up: AtomicBool::new(false), on: AtomicBool::new(false) });
        let (commands, states) = start(player.clone(), folder.to_str().unwrap(), || {});
        let until = |what: &str, seen: &dyn Fn(&Wifi) -> bool| {
            let end = Instant::now() + Duration::from_secs(20);
            loop {
                let state = states.recv_timeout(end.saturating_duration_since(Instant::now())).unwrap_or_else(|_| panic!("never seen: {what}"));
                if seen(&state) {
                    return state;
                }
            }
        };

        // The networks' page is opened before the radio is there.
        commands.send(Command::Scan).unwrap();
        until("loading", &|s| s.scanning);
        assert!(states.recv_timeout(Duration::from_millis(1500)).is_err(), "it goes on loading");
        // Once it is, the networks come without another word from the page.
        player.up.store(true, Ordering::SeqCst);
        let state = until("the networks", &|s| !s.networks.is_empty());
        assert_eq!((state.networks[0].name.as_str(), state.scanning), ("Cafe Open", false));

        // So does a network whose name was typed in too early.
        commands.send(Command::Watch(false)).unwrap();
        player.start_again();
        commands.send(Command::Join { name: "Cafe Open".into(), password: Some(String::new()), hidden: true }).unwrap();
        until("joining", &|s| s.joining.is_some());
        assert!(states.recv_timeout(Duration::from_millis(1200)).is_err(), "it goes on connecting");
        player.up.store(true, Ordering::SeqCst);
        let state = until("joined", &|s| s.joining.is_none() && s.connected.is_some());
        assert_eq!((state.connected.as_deref(), state.failed), (Some("Cafe Open"), None));
        drop(commands);
        let _ = fs::remove_dir_all(&folder);
    }
}
