// SPDX-License-Identifier: AGPL-3.0-only

//! Y2Linux's radio daemon, which owns Wi-Fi's power and Bluetooth.

use std::time::Duration;

use serde_json::Value;
use sonora_runtime::linux;

const RADIO_DAEMON: &str = "/run/y2/radiod.sock";

/// One request, and the daemon's answer.
pub fn ask(request: Value) -> Option<Value> {
    ask_within(request, Duration::from_secs(1))
}

pub fn ask_within(request: Value, wait: Duration) -> Option<Value> {
    linux::ask(RADIO_DAEMON, &request, wait)
}
