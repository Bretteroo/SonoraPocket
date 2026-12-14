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
//!
//! The order is the platform's own player's: the stream is opened and
//! prepared first, which powers the codec and its plug detector; then the
//! level is set and the output's switch turned on, which completes the path
//! and powers the amplifier; the switch is put back when the stream closes.
//! The platform's activity lock is held, shared, while a stream is open.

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
    tx: Sender<(Sound, f32)>,
}

impl Audio {
    pub fn start() -> Audio {
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || run(rx));
        Audio { tx }
    }

    /// Play a sound scaled by `gain` (1.0 as made).
    pub fn play(&self, sound: Sound, gain: f32) {
        let _ = self.tx.send((sound, gain));
    }
}

/// Master on the speaker, and on headphones, in dB: the platform player's.
const SPEAKER_DB: &str = "-3dB";
const HEADPHONE_DB: &str = "-24dB";

fn amixer(args: &[&str]) -> bool {
    Command::new("amixer").args(["-q", "-c", CARD, "--"]).args(args).status().map(|s| s.success()).unwrap_or(false)
}

/// The speaker when no plug is in, else the headphones, at its level; the
/// driver refuses the speaker while a plug is in. Returns the switch
/// turned on, to be turned off again when the stream closes.
fn route() -> Option<&'static str> {
    amixer(&["sset", "Master", SPEAKER_DB]);
    if amixer(&["sset", "Speaker", "on"]) {
        return Some("Speaker");
    }
    amixer(&["sset", "Master", HEADPHONE_DB]);
    if amixer(&["sset", "Headphone", "on"]) {
        return Some("Headphone");
    }
    eprintln!("audio: neither output could be switched on");
    None
}

/// The platform's activity lock, shared: the player does not sleep under
/// a sound. None when the platform is asleep or going to sleep.
fn lease() -> Option<std::fs::File> {
    use std::os::fd::AsRawFd;
    if !std::path::Path::new("/run/y2").exists() {
        return Some(std::fs::File::open("/dev/null").ok()?);
    }
    let file = std::fs::OpenOptions::new().read(true).write(true).create(true).open("/run/y2/activity.lock").ok()?;
    (unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_SH | libc::LOCK_NB) } == 0).then_some(file)
}

fn run(rx: Receiver<(Sound, f32)>) {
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
    while let Ok((first, first_gain)) = rx.recv() {
        if alsa.is_none() {
            alsa = Alsa::load();
            if alsa.is_none() {
                eprintln!("audio: no libasound; the controller's sounds are silent");
            }
        }
        let Some(lib) = &alsa else { continue };
        let Some(_lease) = lease() else { continue };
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
        // Prepared and not yet started: the outputs may be switched now,
        // and not once the stream runs.
        let pin = route();

        // What is still to be heard, mixed, one channel.
        let mut pending: Vec<i32> = samples(first, &mut cache).iter().map(|&s| (s as f32 * first_gain) as i32).collect();
        let mut last = Instant::now();
        let mut frame = vec![0i16; CHUNK * 2];
        loop {
            // Take what has come in since, mixed over what is playing.
            loop {
                match rx.recv_timeout(Duration::ZERO) {
                    Ok((sound, gain)) => {
                        let add = samples(sound, &mut cache);
                        if pending.len() < add.len() {
                            pending.resize(add.len(), 0);
                        }
                        for (p, a) in pending.iter_mut().zip(add) {
                            *p += (a as f32 * gain) as i32;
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
        if let Some(pin) = pin {
            amixer(&["sset", pin, "off"]);
        }
    }
}
