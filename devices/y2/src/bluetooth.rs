// SPDX-License-Identifier: AGPL-3.0-only

//! Bluetooth through Y2Linux's radio daemon: its published state read
//! into the app's terms, and the app's requests put into its own.

use std::sync::Mutex;

use serde_json::{json, Value};
use sonora_runtime::device::BluetoothRadio;
use sonora_ui::bluetooth::{Bluetooth, Device, Pairing, Request};

use crate::radio;

/// The daemon, and the last failure shown, so each is shown once.
#[derive(Default)]
pub struct Y2Bluetooth {
    failure_seen: Mutex<Option<u64>>,
}

impl BluetoothRadio for Y2Bluetooth {
    fn state(&self) -> Option<Bluetooth> {
        let answer = radio::ask(json!({"op": "state"}))?;
        let mut seen = self.failure_seen.lock().unwrap();
        Some(read(answer.pointer("/state/bluetooth")?, &mut seen))
    }

    fn ask(&self, request: &Request) {
        let asked = match request {
            Request::Power(on) => json!({"op": "bluetooth_power", "on": on, "persist": true}),
            Request::Scan(on) => json!({"op": "scan", "on": on}),
            Request::Pair(address) => json!({"op": "pair", "address": address}),
            Request::Connect(address) => json!({"op": "connect", "address": address}),
            Request::Disconnect(address) => json!({"op": "disconnect", "address": address}),
            Request::Forget(address) => json!({"op": "forget", "address": address}),
            Request::Confirm(accept) => json!({"op": "confirm", "accept": accept}),
        };
        match radio::ask(asked) {
            Some(answer) if answer.pointer("/reply/ok").and_then(Value::as_bool) == Some(false) => {
                eprintln!("bluetooth: refused: {}", answer.pointer("/reply/reason").and_then(Value::as_str).unwrap_or("?"));
            }
            None => eprintln!("bluetooth: the radio daemon did not answer"),
            _ => {}
        }
    }
}

/// The daemon's `bluetooth` object in the app's terms. A failure whose
/// sequence was seen before is left out.
fn read(bt: &Value, seen: &mut Option<u64>) -> Bluetooth {
    let yes = |v: &Value, k: &str| v.get(k).and_then(Value::as_bool).unwrap_or(false);
    let text = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_owned();
    let devices: Vec<(String, Device)> = bt
        .get("devices")
        .and_then(Value::as_array)
        .map(|all| {
            all.iter()
                .map(|d| {
                    let link = text(d, "link");
                    let device = Device {
                        address: text(d, "address"),
                        name: text(d, "name"),
                        paired: yes(d, "paired"),
                        connected: yes(d, "connected") && link != "pairing",
                        audio: yes(d, "audio"),
                        busy: matches!(link.as_str(), "connecting" | "settling" | "pairing"),
                    };
                    (text(d, "path"), device)
                })
                .collect()
        })
        .unwrap_or_default();
    let scan = bt.get("scan").cloned().unwrap_or(Value::Null);
    let scan_state = text(&scan, "state");
    // The daemon's question names the device by its path; the code is the
    // number in what it would show.
    let pairing = bt.get("pairing").filter(|p| !p.is_null()).map(|p| {
        let device = text(p, "device");
        let address = devices.iter().find(|(path, d)| *path == device || d.address == device).map(|(_, d)| d.address.clone()).unwrap_or(device);
        let code = text(p, "display").split_whitespace().last().filter(|w| w.chars().all(|c| c.is_ascii_digit())).unwrap_or("").to_owned();
        Pairing { address, code }
    });
    let failed = bt.get("failure").filter(|f| !f.is_null()).and_then(|f| {
        let sequence = f.get("sequence").and_then(Value::as_u64)?;
        if *seen == Some(sequence) {
            return None;
        }
        let first = seen.is_none();
        *seen = Some(sequence);
        // One from before this app started is not news.
        if first {
            return None;
        }
        f.get("address").and_then(Value::as_str).map(str::to_owned)
    });
    if failed.is_none() && seen.is_none() {
        *seen = Some(0);
    }
    Bluetooth {
        ready: text(bt, "service") == "ready" && yes(bt, "available"),
        powered: yes(bt, "powered"),
        scanning: scan_state == "scanning" || scan_state == "starting",
        found: (scan_state == "complete").then(|| scan.get("found").and_then(Value::as_u64).unwrap_or(0) as usize),
        devices: devices.into_iter().map(|(_, d)| d).collect(),
        pairing,
        failed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(failure: Value) -> Value {
        json!({
            "service": "ready", "wanted": true, "available": true, "powered": true, "discovering": false, "bluealsa": true,
            "devices": [
                {"path": "/org/bluez/hci0/dev_00_11_22_33_44_55", "address": "00:11:22:33:44:55", "name": "Field Cans", "paired": true, "bonded": true, "trusted": true, "connected": true, "audio": true, "link": "ready", "auto_connect": true},
                {"path": "/org/bluez/hci0/dev_66_77_88_99_AA_BB", "address": "66:77:88:99:AA:BB", "name": "Desk Speaker", "paired": false, "bonded": false, "trusted": false, "connected": false, "audio": true, "link": "pairing", "auto_connect": false}
            ],
            "pcms": [], "preference": "Auto",
            "pairing": {"device": "/org/bluez/hci0/dev_66_77_88_99_AA_BB", "display": "Confirm 042117"},
            "scan": {"state": "complete", "found": 1},
            "failure": failure
        })
    }

    #[test]
    fn the_daemons_state_reads_as_the_apps() {
        let mut seen = None;
        let bt = read(&sample(Value::Null), &mut seen);
        assert!(bt.ready && bt.powered && !bt.scanning);
        assert_eq!(bt.found, Some(1));
        assert!(bt.devices[0].playable());
        assert!(bt.devices[1].busy && !bt.devices[1].connected);
        assert_eq!(bt.pairing, Some(Pairing { address: "66:77:88:99:AA:BB".into(), code: "042117".into() }));
    }

    #[test]
    fn a_failure_is_told_once_and_one_from_before_not_at_all() {
        let failure = |n: u64| json!({"reason": "connect_failed", "message": "x", "address": "00:11:22:33:44:55", "sequence": n});
        let mut seen = None;
        assert_eq!(read(&sample(failure(4)), &mut seen).failed, None, "from before");
        assert_eq!(read(&sample(failure(4)), &mut seen).failed, None);
        assert_eq!(read(&sample(failure(9)), &mut seen).failed.as_deref(), Some("00:11:22:33:44:55"));
        assert_eq!(read(&sample(failure(9)), &mut seen).failed, None, "once");
        let mut seen = None;
        read(&sample(Value::Null), &mut seen);
        assert!(read(&sample(failure(2)), &mut seen).failed.is_some(), "the first after a clean start");
    }
}
