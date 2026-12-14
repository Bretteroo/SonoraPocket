// SPDX-License-Identifier: AGPL-3.0-only

//! Y2Linux's radio daemon, which owns Wi-Fi's power and Bluetooth: one
//! JSON line asked, one answered.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::time::Duration;

use serde_json::Value;

const RADIO_DAEMON: &str = "/run/y2/radiod.sock";

/// One request, and the daemon's answer.
pub fn ask(request: Value) -> Option<Value> {
    ask_within(request, Duration::from_secs(1))
}

pub fn ask_within(request: Value, wait: Duration) -> Option<Value> {
    let mut socket = UnixStream::connect(RADIO_DAEMON).ok()?;
    socket.set_read_timeout(Some(wait)).ok()?;
    socket.write_all(format!("{request}\n").as_bytes()).ok()?;
    let mut line = String::new();
    BufReader::new(socket).read_line(&mut line).ok()?;
    serde_json::from_str(&line).ok()
}
