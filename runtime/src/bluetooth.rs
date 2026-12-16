// SPDX-License-Identifier: AGPL-3.0-only

//! Bluetooth, on a thread of its own: what the app asks is passed on, and
//! what the system has is read again every few seconds, often while a
//! Bluetooth page shows, and sent back whenever it changes.

use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use sonora_ui::bluetooth::{Bluetooth, Request};

use crate::device::BluetoothRadio;

pub enum Command {
    Ask(Request),
    /// Look every second (a Bluetooth page shows), or every few.
    Often(bool),
}

const OFTEN: Duration = Duration::from_secs(1);
const SELDOM: Duration = Duration::from_secs(5);

pub fn start(radio: Arc<dyn BluetoothRadio>, wake: impl Fn() + Send + 'static) -> (Sender<Command>, Receiver<Bluetooth>) {
    let (commands, inbox) = channel();
    let (out, states) = channel();
    thread::spawn(move || {
        let mut every = SELDOM;
        let mut last: Option<Bluetooth> = None;
        let mut looked = Instant::now() - SELDOM;
        loop {
            let wait = every.saturating_sub(looked.elapsed());
            match inbox.recv_timeout(wait) {
                Ok(Command::Ask(request)) => {
                    radio.ask(&request);
                    // How it went shows shortly.
                    looked = Instant::now() - every + Duration::from_millis(300);
                    continue;
                }
                Ok(Command::Often(often)) => {
                    every = if often { OFTEN } else { SELDOM };
                    continue;
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            looked = Instant::now();
            let Some(state) = radio.state() else { continue };
            if last.as_ref() != Some(&state) {
                last = Some(state.clone());
                if out.send(state).is_err() {
                    return;
                }
                wake();
            }
        }
    });
    (commands, states)
}
