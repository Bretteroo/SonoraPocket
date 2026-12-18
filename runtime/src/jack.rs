// SPDX-License-Identifier: AGPL-3.0-only

//! Wired headphones going in and out, on a thread of its own: the switch
//! of the input device the player names (`device::Headphones`) is read at
//! the start and at each of its events, and what it says is sent on
//! whenever it changes.

use std::fs::File;
use std::io::Read;
use std::os::fd::AsRawFd;
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use crate::device::Headphones;
use crate::keys;

const SW_HEADPHONE_INSERT: usize = 2;
/// EVIOCGSW for eight bytes of switches: read, type 'E', number 0x1b.
const EVIOCGSW: libc::c_ulong = (2 << 30) | (8 << 16) | ((b'E' as libc::c_ulong) << 8) | 0x1b;

/// The switch's state now.
fn switch(file: &File) -> Option<bool> {
    let mut bits = [0u8; 8];
    let got = unsafe { libc::ioctl(file.as_raw_fd(), EVIOCGSW as _, bits.as_mut_ptr()) };
    (got >= 0).then(|| bits[SW_HEADPHONE_INSERT / 8] & (1 << (SW_HEADPHONE_INSERT % 8)) != 0)
}

/// Watch the jack. The first state is sent at once (none if the player
/// cannot tell yet), then each change, each followed by `wake`.
pub fn watch(jack: Arc<dyn Headphones>, wake: impl Fn() + Send + 'static) -> Receiver<Option<bool>> {
    let (out, states) = channel();
    thread::spawn(move || {
        // What was last sent, once anything was.
        let mut last: Option<Option<bool>> = None;
        let mut tell = |state: Option<bool>| {
            if last != Some(state) {
                last = Some(state);
                if out.send(state).is_err() {
                    return false;
                }
                wake();
            }
            true
        };
        loop {
            // The device is there once the sound card is; until then, and
            // if it ever goes, the state is not known.
            let Some(mut file) = keys::named(&[jack.switch()]).into_iter().next().and_then(|(node, _)| File::open(node).ok()) else {
                if !tell(None) {
                    return;
                }
                thread::sleep(Duration::from_secs(2));
                continue;
            };
            let mut events = [0u8; std::mem::size_of::<libc::input_event>() * 16];
            loop {
                let Some(says) = switch(&file) else { break };
                let state = jack.plugged(says);
                if !tell(state) {
                    return;
                }
                // Sleep until the switch moves; not knowing, look again soon.
                let mut poll = libc::pollfd { fd: file.as_raw_fd(), events: libc::POLLIN, revents: 0 };
                let ready = unsafe { libc::poll(&mut poll, 1, if state.is_none() { 1000 } else { -1 }) };
                if ready > 0 && !matches!(file.read(&mut events), Ok(n) if n > 0) {
                    break;
                }
            }
            thread::sleep(Duration::from_secs(2));
        }
    });
    states
}
