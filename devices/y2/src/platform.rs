// SPDX-License-Identifier: AGPL-3.0-only

//! The duties Y2Linux gives the player's foreground app: answering the
//! platform on the control socket (sleep and health), the record that says
//! the first frame is up, asking for sleep, and the ordered shutdown.

use std::fs;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::thread;
use std::time::Duration;

use serde_json::{json, Value};
use sonora_runtime::device::{Ask, Platform, Question};
use sonora_runtime::{linux, panel};

use crate::stall;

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
    let (questions, inbox) = channel();
    linux::answer_on(CONTROL_DIR, CONTROL_SOCKET, REQUEST_LIMIT, move |request| answer(&request, &questions, &wake))?;
    Ok(inbox)
}

/// The platform's question in the runtime's terms, and the runtime's
/// answer in the platform's.
fn answer(request: &Value, questions: &Sender<Question>, wake: &dyn Fn()) -> Value {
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
                Err("stopping".into())
            } else {
                wake();
                reply.recv_timeout(ANSWER_WAIT).unwrap_or_else(|_| Err("busy".into()))
            }
        }
        None if op == "metrics" => Ok(json!({})),
        None => Err(format!("unsupported: {op}")),
    };
    match result {
        Ok(result) => json!({"version": 1, "id": id, "ok": true, "result": result, "error": null}),
        Err(error) => json!({"version": 1, "id": id, "ok": false, "result": null, "error": error}),
    }
}

fn remove_socket() {
    let _ = fs::remove_file(CONTROL_SOCKET);
}

/// Record that this app has put its first frame on the panel.
fn write_ready() -> std::io::Result<()> {
    let record = json!({
        "schema": 1,
        "boot_id": linux::boot_id(),
        "pid": std::process::id(),
        "start_ticks": linux::start_ticks(),
        "first_frame": true,
        "monotonic_s": linux::uptime_s(),
    });
    linux::write_whole(READY_RECORD, &record.to_string())
}

/// Tell the platform's energy accounting why the player is awake.
fn write_awake(reason: &str) {
    let _ = linux::write_whole(AWAKE_RECORD, &json!({"reason": reason, "output": "speaker"}).to_string());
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
pub fn sleep_in_progress() -> bool {
    Path::new(SUSPEND_LOCK).exists() && linux::shared_lock(SUSPEND_LOCK, false).is_none()
}

/// A computer is talking to the player over USB (files or SSH), which the
/// platform does not sleep through.
fn usb_in_use() -> bool {
    fs::read_dir("/sys/class/udc").is_ok_and(|all| all.flatten().any(|c| fs::read_to_string(c.path().join("state")).is_ok_and(|s| s.trim() == "configured")))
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
    let ours = intent.get("state")?.as_str()? == "ShutdownPending" && intent.get("boot_id")?.as_str()? == linux::boot_id() && id.len() == 36;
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
    /// The first of the duties to be taken up, and with it, for as long as
    /// Y2Linux needs it, the watch on its charger.
    fn listen(&self, wake: Box<dyn Fn() + Send>) -> std::io::Result<Receiver<Question>> {
        stall::watch();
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
    /// The platform refuses to sleep while a cable is in. The exception is
    /// a charger that has given up (see `stall.rs`), unless a computer at
    /// the other end is using the player.
    fn on_cable(&self) -> bool {
        panel::on_cable(crate::panel::BATTERY) && !(crate::panel::stalled() && !usb_in_use())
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
