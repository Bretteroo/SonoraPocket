// SPDX-License-Identifier: AGPL-3.0-only

//! What the host tells the app about Wi-Fi, and what the app asks of it.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Security {
    Open,
    Password,
    /// A kind of network the player's radio cannot join.
    Unsupported,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Network {
    pub name: String,
    /// Signal strength, 1 (weak) to 4.
    pub bars: u8,
    pub security: Security,
    /// The player has joined this one before and kept its password.
    pub saved: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wifi {
    /// The network the player is on.
    pub connected: Option<String>,
    /// How strong that network is, 1 to 4, or 0 if unknown.
    pub signal: u8,
    /// The connection in detail, while there is one.
    pub link: Option<Link>,
    pub networks: Vec<Network>,
    pub scanning: bool,
    /// The network being joined.
    pub joining: Option<String>,
    /// The network whose join just failed.
    pub failed: Option<String>,
    /// There has been no connection for long enough that the owner
    /// should be shown the networks.
    pub needed: bool,
    /// The player has never joined a network, or has forgotten them all.
    pub fresh: bool,
    /// The radio has no firmware yet, and the owner has to copy it.
    pub firmware: Option<Firmware>,
    /// The last look the app asked for (`Request::Look`) that had been taken
    /// when this was seen.
    pub look: u32,
}

/// Where the owner's copying of the radio's firmware stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Missing,
    /// The file is being copied to the player.
    Arriving,
    Installing,
    /// The file was not the right one, or could not be read.
    Rejected,
    /// The file did not fit.
    NoRoom,
}

/// Firmware a player may not be given with the app: its owner copies a
/// file to it from a computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Firmware {
    pub step: Step,
    /// The file's name, and the folder on the player it goes in.
    pub file: String,
    pub folder: String,
}

/// What the radio reports about the connection it has. A field the
/// radio did not report is empty or zero.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Link {
    /// The player's address on the network.
    pub ip: String,
    /// The radio's hardware address.
    pub mac: String,
    /// The access point's hardware address.
    pub bssid: String,
    /// In MHz.
    pub frequency: u32,
    /// In dBm.
    pub rssi: i32,
    /// In megabits a second.
    pub speed: u32,
    /// How the connection is secured, as wpa_supplicant names it.
    pub security: String,
}

impl Link {
    /// The channel number of a 2.4 or 5 GHz frequency.
    pub fn channel(&self) -> Option<u32> {
        match self.frequency {
            2484 => Some(14),
            2412..=2472 => Some((self.frequency - 2407) / 5),
            5180..=5885 => Some((self.frequency - 5000) / 5),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    /// Look for networks now, and keep looking while this is wanted.
    Scan,
    /// Join a network: with this password, or with the saved one. A
    /// `hidden` network does not announce its name and is asked for by it.
    Join { name: String, password: Option<String>, hidden: bool },
    /// Forget a saved network and its password.
    Forget { name: String },
    /// See now whether the player is on its network, and look often until it
    /// is. The state seen then carries this number.
    Look(u32),
}

/// A network name as wpa_supplicant prints it, with its escapes undone.
/// None for a hidden network, whose name is empty or all zero bytes.
pub fn decode_name(printed: &str) -> Option<String> {
    let raw = printed.as_bytes();
    let mut bytes = Vec::with_capacity(raw.len());
    let mut i = 0;
    while i < raw.len() {
        if raw[i] != b'\\' || i + 1 >= raw.len() {
            bytes.push(raw[i]);
            i += 1;
            continue;
        }
        let hex = raw.get(i + 2..i + 4).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok());
        match (raw[i + 1], hex) {
            (b'x', Some(byte)) => {
                bytes.push(byte);
                i += 4;
            }
            (b'n', _) => {
                bytes.push(b'\n');
                i += 2;
            }
            (b'r', _) => {
                bytes.push(b'\r');
                i += 2;
            }
            (b't', _) => {
                bytes.push(b'\t');
                i += 2;
            }
            (b'e', _) => {
                bytes.push(0x1b);
                i += 2;
            }
            (c @ (b'\\' | b'"'), _) => {
                bytes.push(c);
                i += 2;
            }
            _ => {
                bytes.push(b'\\');
                i += 1;
            }
        }
    }
    if bytes.iter().all(|b| *b == 0) {
        return None;
    }
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// A signal level in dBm as 1 to 4 bars.
pub fn bars(dbm: i32) -> u8 {
    match dbm {
        -55.. => 4,
        -67.. => 3,
        -78.. => 2,
        _ => 1,
    }
}

fn security(flags: &str) -> Security {
    if flags.contains("PSK") {
        Security::Password
    } else if flags.contains("WPA") || flags.contains("RSN") || flags.contains("WEP") || flags.contains("EAP") || flags.contains("SAE") || flags.contains("OWE") {
        // Protected, but not by a shared WPA or WPA2 password.
        Security::Unsupported
    } else {
        Security::Open
    }
}

/// The networks in wpa_supplicant's `SCAN_RESULTS`: one row a name, the
/// strongest access point of each, strongest first. `saved` holds the
/// names the player has kept.
pub fn parse_scan(text: &str, saved: &[String]) -> Vec<Network> {
    let mut found: Vec<(i32, Network)> = Vec::new();
    for line in text.lines().skip(1) {
        let mut fields = line.splitn(5, '\t');
        let (Some(_bssid), Some(_frequency), Some(level), Some(flags), Some(name)) = (fields.next(), fields.next(), fields.next(), fields.next(), fields.next()) else { continue };
        let Some(name) = decode_name(name) else { continue };
        let level: i32 = level.parse().unwrap_or(-100);
        let network = Network { saved: saved.contains(&name), name, bars: bars(level), security: security(flags) };
        match found.iter_mut().find(|(_, n)| n.name == network.name) {
            Some(slot) if slot.0 < level => *slot = (level, network),
            Some(_) => {}
            None => found.push((level, network)),
        }
    }
    found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)));
    found.into_iter().map(|(_, n)| n).collect()
}

/// The networks heard, with the one the player is on first if the radio's
/// list has lost it (it keeps what it heard only a few minutes):
/// `signal` in bars, `status` wpa_supplicant's `STATUS`.
pub fn with_connected(mut networks: Vec<Network>, connected: Option<&str>, signal: u8, status: &str) -> Vec<Network> {
    let Some(name) = connected else { return networks };
    if networks.iter().any(|n| n.name == name) {
        return networks;
    }
    let key = status.lines().find_map(|l| l.strip_prefix("key_mgmt=")).unwrap_or("");
    let security = if key.contains("PSK") { Security::Password } else if key == "NONE" || key.is_empty() { Security::Open } else { Security::Unsupported };
    networks.insert(0, Network { name: name.to_owned(), bars: signal.clamp(1, 4), security, saved: true });
    networks
}

/// The saved networks in `LIST_NETWORKS`, as (id, name).
pub fn parse_saved(text: &str) -> Vec<(u32, String)> {
    text.lines()
        .skip(1)
        .filter_map(|line| {
            let mut fields = line.split('\t');
            let id = fields.next()?.parse().ok()?;
            Some((id, decode_name(fields.next()?)?))
        })
        .collect()
}

/// The strength of the current connection from `SIGNAL_POLL`, in bars.
pub fn parse_signal(text: &str) -> Option<u8> {
    text.lines().find_map(|l| l.strip_prefix("RSSI=")).and_then(|v| v.trim().parse().ok()).map(bars)
}

/// The connection in detail, from `STATUS` and `SIGNAL_POLL`.
pub fn parse_link(status: &str, signal: &str) -> Link {
    let value = |text: &str, key: &str| text.lines().find_map(|l| l.strip_prefix(key)).unwrap_or("").trim().to_owned();
    Link {
        ip: value(status, "ip_address="),
        mac: value(status, "address="),
        bssid: value(status, "bssid="),
        frequency: value(status, "freq=").parse().unwrap_or(0),
        rssi: value(signal, "RSSI=").parse().unwrap_or(0),
        speed: value(signal, "LINKSPEED=").parse().unwrap_or(0),
        security: value(status, "key_mgmt="),
    }
}

/// The network `STATUS` says the player is associated with, if it is.
pub fn parse_status(text: &str) -> Option<String> {
    let value = |key: &str| text.lines().find_map(|l| l.strip_prefix(key));
    (value("wpa_state=") == Some("COMPLETED")).then(|| value("ssid=").and_then(decode_name)).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCAN: &str = "bssid / frequency / signal level / flags / ssid\n\
        02:00:00:00:00:01\t2412\t-48\t[WPA2-PSK-CCMP][ESS]\tHarbor House\n\
        02:00:00:00:00:02\t2437\t-70\t[WPA2-PSK-CCMP][ESS]\tHarbor House\n\
        02:00:00:00:00:03\t2462\t-81\t[ESS]\tCaf\\xc3\\xa9 \\\"Open\\\"\n\
        02:00:00:00:00:04\t2412\t-60\t[WPA2-EAP-CCMP][ESS]\tOffice\n\
        02:00:00:00:00:05\t2412\t-66\t[WPA2--CCMP][SAE-H2E][ESS]\tNewer\n\
        02:00:00:00:00:06\t2412\t-50\t[WPA2-PSK-CCMP][ESS]\t\\x00\\x00\\x00\n\
        02:00:00:00:00:07\t2412\t-72\t[WPA-PSK-TKIP][WPA2-PSK-CCMP][WPS][ESS]\tOld Mill\n";

    #[test]
    fn the_network_the_player_is_on_is_listed_when_the_radio_forgot_it() {
        let status = "ssid=Harbor House\nkey_mgmt=WPA2-PSK\nwpa_state=COMPLETED\n";
        let listed = with_connected(Vec::new(), Some("Harbor House"), 3, status);
        assert_eq!(listed, [Network { name: "Harbor House".into(), bars: 3, security: Security::Password, saved: true }]);
        let heard = parse_scan(SCAN, &[]);
        assert_eq!(with_connected(heard.clone(), Some("Harbor House"), 3, status), heard);
        assert!(with_connected(Vec::new(), None, 0, "").is_empty());
    }

    #[test]
    fn a_scan_becomes_one_row_a_name_strongest_first() {
        let networks = parse_scan(SCAN, &["Old Mill".to_owned()]);
        let names: Vec<&str> = networks.iter().map(|n| n.name.as_str()).collect();
        assert_eq!(names, ["Harbor House", "Office", "Newer", "Old Mill", "Caf\u{e9} \"Open\""]);
        assert_eq!((networks[0].bars, networks[0].security), (4, Security::Password));
        assert_eq!(networks[1].security, Security::Unsupported);
        assert_eq!(networks[2].security, Security::Unsupported);
        assert!(networks[3].saved && networks[3].bars == 2);
        assert_eq!((networks[4].bars, networks[4].security), (1, Security::Open));
    }

    #[test]
    fn status_and_saved_networks_are_read() {
        let status = "bssid=02:00:00:00:00:01\nfreq=2412\nssid=Harbor House\nid=0\nwpa_state=COMPLETED\nip_address=192.0.2.9\n";
        assert_eq!(parse_status(status).as_deref(), Some("Harbor House"));
        assert_eq!(parse_status("wpa_state=SCANNING\n"), None);
        assert_eq!(parse_signal("RSSI=-61\nLINKSPEED=72\nNOISE=9999\nFREQUENCY=2412\n"), Some(3));
        assert_eq!(parse_signal("FAIL\n"), None);
        let full = "bssid=02:00:00:00:00:01\nfreq=2437\nssid=Harbor House\nkey_mgmt=WPA2-PSK\nwpa_state=COMPLETED\nip_address=192.0.2.9\naddress=02:00:00:00:00:aa\n";
        let link = parse_link(full, "RSSI=-61\nLINKSPEED=72\n");
        assert_eq!((link.ip.as_str(), link.mac.as_str(), link.bssid.as_str()), ("192.0.2.9", "02:00:00:00:00:aa", "02:00:00:00:00:01"));
        assert_eq!((link.channel(), link.rssi, link.speed, link.security.as_str()), (Some(6), -61, 72, "WPA2-PSK"));
        let saved = "network id / ssid / bssid / flags\n0\tHarbor House\tany\t[CURRENT]\n3\tOld Mill\tany\t[DISABLED]\n";
        assert_eq!(parse_saved(saved), [(0, "Harbor House".to_owned()), (3, "Old Mill".to_owned())]);
    }
}
