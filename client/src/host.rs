// SPDX-License-Identifier: AGPL-3.0-only

//! What every host of the app does the same way: the clock, the settings
//! file, and passing requests and events between the app and the client.

use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use sonora_ui::app::{App, Settings};

use crate::Client;

/// Seconds since 1970, UTC.
pub fn now_utc() -> i64 {
    unsafe { libc::time(std::ptr::null_mut()) as i64 }
}

/// How long until a clock on the screen has another minute to show.
pub fn next_minute() -> Duration {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    Duration::from_secs(60) - Duration::from_nanos((now.as_nanos() % 60_000_000_000) as u64)
}

/// The time of day as hour and minute: at `offset` minutes east of UTC,
/// or in the system's own zone when there is none.
pub fn local_time(offset: Option<i32>) -> (u32, u32) {
    unsafe {
        let now = libc::time(std::ptr::null_mut());
        match offset {
            Some(minutes) => {
                let of_day = (now as i64 + minutes as i64 * 60).rem_euclid(86_400);
                ((of_day / 3600) as u32, (of_day % 3600 / 60) as u32)
            }
            None => {
                let mut parts: libc::tm = std::mem::zeroed();
                libc::localtime_r(&now, &mut parts);
                (parts.tm_hour as u32, parts.tm_min as u32)
            }
        }
    }
}

pub fn load_settings(path: &Path) -> Settings {
    std::fs::read_to_string(path).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
}

/// Write the settings beside their old copy and swap, so a power cut
/// leaves one whole file.
pub fn save_settings(path: &Path, settings: &Settings) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let scratch = path.with_extension("new");
    std::fs::write(&scratch, serde_json::to_vec_pretty(settings)?)?;
    std::fs::rename(scratch, path)
}

/// Hand the app everything the client has received and the client
/// everything the app wants sent. Returns true if anything arrived.
pub fn exchange(app: &mut App, client: &Client) -> bool {
    let mut any = false;
    for event in client.events.try_iter() {
        app.event(event);
        any = true;
    }
    for request in app.take_requests() {
        client.send(request);
    }
    any
}

/// Fonts to fall back on for scripts the bundled font lacks, where the
/// system has them. The first that exists in each group is used.
const FALLBACK_FONTS: [&[&str]; 2] = [
    &[
        "/usr/share/fonts/noto-cjk/NotoSansCJKjp-Regular.otf",
        "/usr/share/fonts/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/truetype/noto/NotoSansCJK-Regular.ttc",
    ],
    &["/usr/share/fonts/noto-symbols2/NotoSansSymbols2-Regular.ttf", "/usr/share/fonts/noto/NotoSansSymbols2-Regular.ttf", "/usr/share/fonts/truetype/noto/NotoSansSymbols2-Regular.ttf"],
];

/// Load the fallback fonts this machine has. Returns how many were added.
pub fn add_fallback_fonts(fonts: &mut sonora_ui::text::Fonts) -> usize {
    let mut added = 0;
    for group in FALLBACK_FONTS {
        for path in group {
            if let Ok(data) = std::fs::read(path) {
                if fonts.add_fallback(data, 0) {
                    added += 1;
                    break;
                }
            }
        }
    }
    added
}
