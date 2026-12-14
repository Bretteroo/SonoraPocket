// SPDX-License-Identifier: AGPL-3.0-only

//! The duties Y2Linux gives the player's foreground app: answering the
//! platform on the control socket (sleep and health), the record that says
//! the first frame is up, asking for sleep, and the ordered shutdown.

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::thread;
use std::time::Duration;

use serde_json::{json, Value};
use sonora_runtime::device::{Ask, Platform, Question};

const CONTROL_DIR: &str = "/run/reborn";
const CONTROL_SOCKET: &str = "/run/reborn/control.sock";
const READY_RECORD: &str = "/run/y2/application-ready.json";
const AWAKE_RECORD: &str = "/run/y2/awake.json";
const SHUTDOWN_RECORD: &str = "/run/y2/shutdown.json";
const POWER_SOCKET: &str = "/run/y2/power.sock";
const SUSPEND_LOCK: &str = "/run/y2/suspend.lock";
const PLATFORM: &str = "/usr/sbin/y2-platform";
const CONTRACT_MARKER: &str = "/etc/y2linux/platform-contract";
const REQUEST_LIMIT: u64 = 8192;
/// The platform waits five seconds for an answer; give up a little sooner.
const ANSWER_WAIT: Duration = Duration::from_millis(4500);

/// True on a system that speaks this contract.
pub fn present() -> bool {
    Path::new(CONTRACT_MARKER).exists()
}

/// Listen on the control socket. Each question arrives on the returned
/// channel after `wake` has been called; the main loop answers it.
fn listen(wake: Box<dyn Fn() + Send>) -> std::io::Result<Receiver<Question>> {
    fs::create_dir_all(CONTROL_DIR)?;
    fs::set_permissions(CONTROL_DIR, fs::Permissions::from_mode(0o700))?;
    if UnixStream::connect(CONTROL_SOCKET).is_ok() {
        return Err(std::io::Error::other("another app is answering the control socket"));
    }
    let _ = fs::remove_file(CONTROL_SOCKET);
    let listener = UnixListener::bind(CONTROL_SOCKET)?;
    fs::set_permissions(CONTROL_SOCKET, fs::Permissions::from_mode(0o600))?;
    let (questions, inbox) = channel();
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            serve(stream, &questions, &wake);
        }
    });
    Ok(inbox)
}

fn serve(stream: UnixStream, questions: &Sender<Question>, wake: &dyn Fn()) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    let mut line = String::new();
    if BufReader::new((&stream).take(REQUEST_LIMIT)).read_line(&mut line).is_err() {
        return;
    }
    let request: Value = serde_json::from_str(&line).unwrap_or(Value::Null);
    let id = request.get("id").and_then(Value::as_u64).unwrap_or(0);
    let command = request.get("command");
    let op = command.and_then(|c| c.get("op")).and_then(Value::as_str).unwrap_or("");
    let ask = match op {
        "sleep_prepare" => Some(Ask::SleepPrepare),
        "sleep_restore" => Some(Ask::SleepRestore { dark: command.and_then(|c| c.get("dark")).and_then(Value::as_bool).unwrap_or(false) }),
        "status" | "health" => Some(Ask::Status),
        _ => None,
    };
    let result = match ask {
        Some(ask) => {
            let (answer, reply) = channel();
            if questions.send(Question { ask, answer }).is_err() {
                return;
            }
            wake();
            reply.recv_timeout(ANSWER_WAIT).unwrap_or_else(|_| Err("busy".into()))
        }
        None if op == "metrics" => Ok(json!({})),
        None => Err(format!("unsupported: {op}")),
    };
    let reply = match result {
        Ok(result) => json!({"version": 1, "id": id, "ok": true, "result": result, "error": null}),
        Err(error) => json!({"version": 1, "id": id, "ok": false, "result": null, "error": error}),
    };
    let mut stream = stream;
    let _ = stream.write_all(format!("{reply}\n").as_bytes());
    // Dropping the stream closes it, which is how the asker knows the
    // answer is whole.
}

fn remove_socket() {
    let _ = fs::remove_file(CONTROL_SOCKET);
}

fn write_whole(path: &str, text: &str) -> std::io::Result<()> {
    let scratch = format!("{path}.next");
    fs::write(&scratch, text)?;
    fs::rename(scratch, path)
}

fn boot_id() -> String {
    fs::read_to_string("/proc/sys/kernel/random/boot_id").unwrap_or_default().trim().to_owned()
}

/// Record that this app has put its first frame on the panel.
fn write_ready() -> std::io::Result<()> {
    let stat = fs::read_to_string("/proc/self/stat")?;
    // The fields after the command name, which may itself hold spaces.
    let start_ticks: u64 = stat.rsplit(") ").next().and_then(|rest| rest.split(' ').nth(19)).and_then(|t| t.parse().ok()).unwrap_or(0);
    let mut uptime = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    unsafe {
        libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut uptime);
    }
    let record = json!({
        "schema": 1,
        "boot_id": boot_id(),
        "pid": std::process::id(),
        "start_ticks": start_ticks,
        "first_frame": true,
        "monotonic_s": uptime.tv_sec,
    });
    write_whole(READY_RECORD, &record.to_string())
}

/// Tell the platform's energy accounting why the player is awake.
fn write_awake(reason: &str) {
    let _ = write_whole(AWAKE_RECORD, &json!({"reason": reason, "output": "speaker"}).to_string());
}

/// True while a cable is in: the platform refuses to sleep then.
fn on_cable() -> bool {
    matches!(fs::read_to_string("/sys/class/power_supply/BAT0/status").unwrap_or_default().trim(), "Charging" | "Full" | "Not charging")
}

/// Ask the platform to suspend. It answers at once; whether the player
/// slept is learned from the restore that follows.
fn request_sleep() {
    thread::spawn(|| {
        let output = Command::new(PLATFORM).args(["sleep", "request"]).stdin(Stdio::null()).output();
        if let Ok(output) = output {
            let answer: Value = serde_json::from_slice(&output.stdout).unwrap_or(Value::Null);
            if answer.get("state").and_then(Value::as_str) == Some("refused") {
                eprintln!("sleep refused: {}", answer.get("reason").and_then(Value::as_str).unwrap_or("?"));
            }
        }
    });
}

/// True if a sleep attempt is still under way: its helper holds this lock
/// for as long as it runs.
fn sleep_in_progress() -> bool {
    let Ok(file) = fs::File::open(SUSPEND_LOCK) else { return false };
    let free = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_SH | libc::LOCK_NB) } == 0;
    !free
}

fn request_shutdown(restart: bool) {
    let action = if restart { "reboot" } else { "poweroff" };
    let _ = Command::new(PLATFORM).args(["shutdown", action, "--reason", "user"]).stdin(Stdio::null()).stdout(Stdio::null()).spawn();
}

/// The id of a shutdown the platform has announced for this boot.
fn pending_shutdown() -> Option<String> {
    let text = fs::read_to_string(SHUTDOWN_RECORD).ok()?;
    let intent: Value = serde_json::from_str(&text).ok()?;
    let id = intent.get("id")?.as_str()?;
    let ours = intent.get("state")?.as_str()? == "ShutdownPending" && intent.get("boot_id")?.as_str()? == boot_id() && id.len() == 36;
    ours.then(|| id.to_owned())
}

/// Tell the power daemon the app has gone dark and may be stopped.
fn acknowledge_shutdown(id: &str) {
    let Ok(mut stream) = UnixStream::connect(POWER_SOCKET) else { return };
    let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));
    let _ = stream.write_all(format!("{}\n", json!({"operation": "ack", "id": id, "outcome": "Ready"})).as_bytes());
    let mut answer = [0u8; 256];
    let _ = stream.read(&mut answer);
}

/// Y2Linux's duties for its foreground app, as the runtime asks for them.
pub struct Y2Linux;

impl Platform for Y2Linux {
    fn listen(&self, wake: Box<dyn Fn() + Send>) -> std::io::Result<Receiver<Question>> {
        listen(wake)
    }
    fn pending_shutdown(&self) -> Option<String> {
        pending_shutdown()
    }
    fn acknowledge_shutdown(&self, id: &str) {
        acknowledge_shutdown(id)
    }
    fn awake(&self, why: &str) {
        write_awake(why)
    }
    fn ready(&self) -> std::io::Result<()> {
        write_ready()
    }
    fn sleep_in_progress(&self) -> bool {
        sleep_in_progress()
    }
    fn on_cable(&self) -> bool {
        on_cable()
    }
    fn request_sleep(&self) {
        request_sleep()
    }
    fn request_shutdown(&self, restart: bool) {
        request_shutdown(restart)
    }
    fn stop(&self) {
        remove_socket()
    }
}
