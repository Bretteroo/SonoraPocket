// SPDX-License-Identifier: AGPL-3.0-only

//! The controller's sounds, out of the player's own speaker (or its
//! headphones, while some are plugged in).
//!
//! The card is the CS43131's, "Y2Audio": 16 bits, 44.1 kHz, two channels.
//! Its outputs are two switches that exclude each other, "Speaker" and
//! "Headphone"; the speaker is refused while a plug is in. ALSA's library
//! is opened when the first sound is made, not linked, so a player without
//! it still runs, silently.
//!
//! The device stays open, playing silence, for a few seconds after the
//! last sound, so that a turn of the wheel ticks without waiting each time
//! for the codec to start.

use std::ffi::{c_char, c_int, c_long, c_uint, c_void, CStr};
use std::process::Command;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use sonora_ui::sound::{render, Sound, RATE};

const DEVICE: &CStr = c"plughw:CARD=Y2Audio,DEV=0";
const CARD: &str = "Y2Audio";
/// How long the device is held open after the last sound.
const HOLD: Duration = Duration::from_secs(4);
/// Frames written at a time: 10 ms.
const CHUNK: usize = RATE as usize / 100;

type Pcm = *mut c_void;

struct Alsa {
    open: unsafe extern "C" fn(*mut Pcm, *const c_char, c_int, c_int) -> c_int,
    set_params: unsafe extern "C" fn(Pcm, c_int, c_int, c_uint, c_uint, c_int, c_uint) -> c_int,
    writei: unsafe extern "C" fn(Pcm, *const c_void, c_ulong) -> c_long,
    recover: unsafe extern "C" fn(Pcm, c_int, c_int) -> c_int,
    drain: unsafe extern "C" fn(Pcm) -> c_int,
    close: unsafe extern "C" fn(Pcm) -> c_int,
}

#[allow(non_camel_case_types)]
type c_ulong = std::ffi::c_ulong;

impl Alsa {
    fn load() -> Option<Alsa> {
        unsafe {
            let lib = libc::dlopen(c"libasound.so.2".as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL);
            if lib.is_null() {
                return None;
            }
            let get = |name: &CStr| {
                let f = libc::dlsym(lib, name.as_ptr());
                (!f.is_null()).then_some(f)
            };
            Some(Alsa {
                open: std::mem::transmute(get(c"snd_pcm_open")?),
                set_params: std::mem::transmute(get(c"snd_pcm_set_params")?),
                writei: std::mem::transmute(get(c"snd_pcm_writei")?),
                recover: std::mem::transmute(get(c"snd_pcm_recover")?),
                drain: std::mem::transmute(get(c"snd_pcm_drain")?),
                close: std::mem::transmute(get(c"snd_pcm_close")?),
            })
        }
    }
}

/// Plays sounds on a thread of its own.
pub struct Audio {
    tx: Sender<Sound>,
}

impl Audio {
    pub fn start() -> Audio {
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || run(rx));
        Audio { tx }
    }

    pub fn play(&self, sound: Sound) {
        let _ = self.tx.send(sound);
    }
}

/// The speaker when no plug is in, else the headphones. The driver keeps
/// the two apart and refuses the speaker while a plug is in.
fn route() {
    let set = |control: &str, on: bool| {
        Command::new("amixer").args(["-q", "-c", CARD, "sset", control, if on { "on" } else { "off" }]).status().map(|s| s.success()).unwrap_or(false)
    };
    if !set("Speaker", true) {
        set("Headphone", true);
    }
}

fn run(rx: Receiver<Sound>) {
    let mut alsa = None;
    let mut cache: Vec<(Sound, Vec<i16>)> = Vec::new();
    let samples = |sound: Sound, cache: &mut Vec<(Sound, Vec<i16>)>| -> Vec<i16> {
        if let Some((_, s)) = cache.iter().find(|(k, _)| *k == sound) {
            return s.clone();
        }
        let s = render(sound);
        cache.push((sound, s.clone()));
        s
    };
    // Wait for a first sound before touching anything.
    while let Ok(first) = rx.recv() {
        if alsa.is_none() {
            alsa = Alsa::load();
            if alsa.is_none() {
                eprintln!("audio: no libasound; the controller's sounds are silent");
            }
        }
        let Some(lib) = &alsa else { continue };
        // The outputs are not switched under a running stream.
        route();
        let mut pcm: Pcm = std::ptr::null_mut();
        // SND_PCM_STREAM_PLAYBACK 0, blocking.
        if unsafe { (lib.open)(&mut pcm, DEVICE.as_ptr(), 0, 0) } < 0 {
            eprintln!("audio: cannot open {DEVICE:?}");
            continue;
        }
        // S16_LE 2, RW_INTERLEAVED 3, two channels, resampling allowed, 40 ms.
        if unsafe { (lib.set_params)(pcm, 2, 3, 2, RATE, 1, 40_000) } < 0 {
            eprintln!("audio: the device refused 16-bit stereo at {RATE}");
            unsafe { (lib.close)(pcm) };
            continue;
        }

        // What is still to be heard, mixed, one channel.
        let mut pending: Vec<i32> = samples(first, &mut cache).iter().map(|&s| s as i32).collect();
        let mut last = Instant::now();
        let mut frame = vec![0i16; CHUNK * 2];
        loop {
            // Take what has come in since, mixed over what is playing.
            loop {
                match rx.recv_timeout(Duration::ZERO) {
                    Ok(sound) => {
                        let add = samples(sound, &mut cache);
                        if pending.len() < add.len() {
                            pending.resize(add.len(), 0);
                        }
                        for (p, a) in pending.iter_mut().zip(add) {
                            *p += a as i32;
                        }
                        last = Instant::now();
                    }
                    Err(RecvTimeoutError::Timeout) => break,
                    Err(RecvTimeoutError::Disconnected) => {
                        unsafe {
                            (lib.drain)(pcm);
                            (lib.close)(pcm);
                        }
                        return;
                    }
                }
            }
            if pending.is_empty() && last.elapsed() > HOLD {
                break;
            }
            let n = pending.len().min(CHUNK);
            for (i, out) in frame.chunks_mut(2).enumerate() {
                let v = if i < n { pending[i].clamp(-32768, 32767) as i16 } else { 0 };
                out[0] = v;
                out[1] = v;
            }
            pending.drain(..n);
            // Blocks until there is room: this paces the loop.
            let wrote = unsafe { (lib.writei)(pcm, frame.as_ptr().cast(), CHUNK as c_ulong) };
            if wrote < 0 && unsafe { (lib.recover)(pcm, wrote as c_int, 1) } < 0 {
                eprintln!("audio: the device stopped");
                break;
            }
        }
        unsafe {
            (lib.drain)(pcm);
            (lib.close)(pcm);
        }
    }
}
