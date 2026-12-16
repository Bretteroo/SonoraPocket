// SPDX-License-Identifier: AGPL-3.0-only

//! The controller's sounds and every other sound the app makes, out of the
//! player's own output, or another (Bluetooth) where the player has one
//! connected (`SoundCard`). Sixteen bits, 44.1 kHz, two channels. ALSA's
//! library is opened when the first sound is made, not linked, so a player
//! without it still runs, silently.
//!
//! The device stays open, playing silence, for a few seconds after the
//! last sound, so that a turn of the wheel ticks without waiting each time
//! for the codec to start.
//!
//! The stream is opened and prepared first, which powers the codec on the
//! players met so far; only then is the player asked to switch its output
//! on (`SoundCard::route`), and that is undone when the stream closes.

use std::ffi::{c_char, c_int, c_long, c_uint, c_void, CStr};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use sonora_ui::sound::{render, Sound, RATE};

use crate::device::{Outlet, SoundCard};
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

/// Sound that arrives as it plays (a game's): sixteen-bit stereo at the
/// device's rate, taken as it is written, with a level of its own.
#[derive(Default)]
pub struct Stream {
    frames: Mutex<VecDeque<[i16; 2]>>,
    gain: AtomicU32,
    /// The most it holds.
    most: usize,
    /// Frames the card has taken since the last clear.
    taken: AtomicU64,
}

/// The most a stream holds before its oldest frames go: a tenth of a second.
const STREAM_MOST: usize = RATE as usize / 10;

impl Stream {
    pub fn new(gain: f32) -> Arc<Stream> {
        Stream::buffered(gain, STREAM_MOST)
    }

    /// One that holds up to `most` frames, for a writer that waits for
    /// room (`room_for`) and loses nothing.
    pub fn buffered(gain: f32, most: usize) -> Arc<Stream> {
        let stream = Arc::new(Stream { most, ..Stream::default() });
        stream.set_gain(gain);
        stream
    }

    pub fn room_for(&self, n: usize) -> bool {
        let held = self.frames.lock().unwrap().len();
        held == 0 || held + n <= self.most
    }

    pub fn push_frames(&self, add: &[[i16; 2]]) {
        self.frames.lock().unwrap().extend(add.iter().copied());
    }

    pub fn len(&self) -> usize {
        self.frames.lock().unwrap().len()
    }

    /// Drop what is held and count from nothing again.
    pub fn clear(&self) {
        self.frames.lock().unwrap().clear();
        self.taken.store(0, Ordering::SeqCst);
    }

    pub fn taken(&self) -> u64 {
        self.taken.load(Ordering::SeqCst)
    }

    /// Frames as written, little-endian, left then right.
    pub fn push(&self, bytes: &[u8]) {
        let mut frames = self.frames.lock().unwrap();
        for b in bytes.chunks_exact(4) {
            frames.push_back([i16::from_le_bytes([b[0], b[1]]), i16::from_le_bytes([b[2], b[3]])]);
        }
        let over = frames.len().saturating_sub(self.most);
        frames.drain(..over);
    }

    pub fn set_gain(&self, gain: f32) {
        self.gain.store(gain.to_bits(), Ordering::Relaxed);
    }

    fn gain(&self) -> f32 {
        f32::from_bits(self.gain.load(Ordering::Relaxed))
    }

    /// Up to `n` frames, fewer if fewer have come.
    fn take(&self, n: usize) -> Vec<[i16; 2]> {
        let mut frames = self.frames.lock().unwrap();
        let n = n.min(frames.len());
        self.taken.fetch_add(n as u64, Ordering::SeqCst);
        frames.drain(..n).collect()
    }
}

enum Job {
    Sound(Sound, f32),
    /// A stream to mix in, or none.
    Stream(Option<Arc<Stream>>),
    /// Close the output and open it again: where the sound goes changed.
    Reopen,
}

/// Plays sounds on a thread of its own.
pub struct Audio {
    tx: Sender<Job>,
}

impl Audio {
    pub fn start(card: Arc<dyn SoundCard>) -> Audio {
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || run(rx, card));
        Audio { tx }
    }

    /// Play a sound scaled by `gain` (1.0 as made).
    pub fn play(&self, sound: Sound, gain: f32) {
        let _ = self.tx.send(Job::Sound(sound, gain));
    }

    /// Mix this stream in until told otherwise; the device stays open
    /// while there is one.
    pub fn stream(&self, stream: Option<Arc<Stream>>) {
        let _ = self.tx.send(Job::Stream(stream));
    }

    /// Open the output again, for a stream playing on.
    pub fn reopen(&self) {
        let _ = self.tx.send(Job::Reopen);
    }
}

/// Open the output: another where the player has one connected and it
/// agrees, else its own. Returns the handle and the other output, if used.
fn open_output(lib: &Alsa, card: &dyn SoundCard) -> Option<(Pcm, Option<Outlet>)> {
    if let Some(outlet) = card.outlet() {
        let mut pcm: Pcm = std::ptr::null_mut();
        if unsafe { (lib.open)(&mut pcm, outlet.pcm.as_ptr(), 0, 0) } >= 0 {
            return Some((pcm, Some(outlet)));
        }
        eprintln!("audio: cannot open {:?}; using the player's own output", outlet.pcm);
    }
    let device = card.pcm();
    let mut pcm: Pcm = std::ptr::null_mut();
    // SND_PCM_STREAM_PLAYBACK 0, blocking.
    if unsafe { (lib.open)(&mut pcm, device.as_ptr(), 0, 0) } < 0 {
        eprintln!("audio: cannot open {device:?}");
        return None;
    }
    Some((pcm, None))
}

fn run(rx: Receiver<Job>, card: Arc<dyn SoundCard>) {
    let mut alsa = None;
    let mut stream: Option<Arc<Stream>> = None;
    let mut cache: Vec<(Sound, Vec<i16>)> = Vec::new();
    let samples = |sound: Sound, cache: &mut Vec<(Sound, Vec<i16>)>| -> Vec<i16> {
        if let Some((_, s)) = cache.iter().find(|(k, _)| *k == sound) {
            return s.clone();
        }
        let s = render(sound);
        cache.push((sound, s.clone()));
        s
    };
    // Opened again at once, for a stream that plays on.
    let mut again = false;
    // Wait for a first sound before touching anything.
    loop {
        let first = if std::mem::take(&mut again) && stream.is_some() {
            None
        } else {
            let Ok(job) = rx.recv() else { return };
            match job {
                Job::Sound(sound, gain) => Some((sound, gain)),
                Job::Stream(s) => {
                    stream = s;
                    if stream.is_none() {
                        continue;
                    }
                    None
                }
                Job::Reopen => continue,
            }
        };
        if alsa.is_none() {
            alsa = Alsa::load();
            if alsa.is_none() {
                eprintln!("audio: no libasound; the controller's sounds are silent");
            }
        }
        let Some(lib) = &alsa else { continue };
        let Some(_lease) = card.lease() else { continue };
        let Some((pcm, outlet)) = open_output(lib, card.as_ref()) else { continue };
        // S16_LE 2, RW_INTERLEAVED 3, two channels, resampling allowed.
        let latency = outlet.as_ref().map_or(40_000, |o| o.latency_us);
        if unsafe { (lib.set_params)(pcm, 2, 3, 2, RATE, 1, latency) } < 0 {
            eprintln!("audio: the device refused 16-bit stereo at {RATE}");
            unsafe { (lib.close)(pcm) };
            continue;
        }
        // Prepared and not yet started: the outputs may be switched now,
        // and not once the stream runs. Dropped after the stream closes.
        let _route = if outlet.is_none() { card.route() } else { None };

        // What is still to be heard, mixed, one channel.
        let mut pending: Vec<i32> = match first {
            Some((sound, gain)) => samples(sound, &mut cache).iter().map(|&s| (s as f32 * gain) as i32).collect(),
            None => Vec::new(),
        };
        let mut last = Instant::now();
        let mut frame = vec![0i16; CHUNK * 2];
        loop {
            // Take what has come in since, mixed over what is playing.
            loop {
                match rx.recv_timeout(Duration::ZERO) {
                    Ok(Job::Stream(s)) => {
                        stream = s;
                        last = Instant::now();
                    }
                    Ok(Job::Reopen) => {
                        again = true;
                        break;
                    }
                    Ok(Job::Sound(sound, gain)) => {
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
            if again || (pending.is_empty() && stream.is_none() && last.elapsed() > HOLD) {
                break;
            }
            let n = pending.len().min(CHUNK);
            let (streamed, stream_gain) = match &stream {
                Some(s) => (s.take(CHUNK), s.gain()),
                None => (Vec::new(), 0.0),
            };
            for (i, out) in frame.chunks_mut(2).enumerate() {
                let v = if i < n { pending[i] } else { 0 };
                let [l, r] = streamed.get(i).copied().unwrap_or([0, 0]);
                out[0] = (v + (l as f32 * stream_gain) as i32).clamp(-32768, 32767) as i16;
                out[1] = (v + (r as f32 * stream_gain) as i32).clamp(-32768, 32767) as i16;
            }
            pending.drain(..n);
            // Blocks until there is room: this paces the loop.
            let wrote = unsafe { (lib.writei)(pcm, frame.as_ptr().cast(), CHUNK as c_ulong) };
            if wrote < 0 && unsafe { (lib.recover)(pcm, wrote as c_int, 1) } < 0 {
                // Headphones gone, say: the stream goes on where it can.
                eprintln!("audio: the device stopped");
                again = true;
                thread::sleep(Duration::from_millis(200));
                break;
            }
        }
        unsafe {
            (lib.drain)(pcm);
            (lib.close)(pcm);
        }
        // The route and the other output, if any, close after the stream.
        drop(outlet);
    }
}
