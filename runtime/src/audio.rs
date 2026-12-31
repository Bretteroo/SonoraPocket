// SPDX-License-Identifier: AGPL-3.0-only

//! The controller's sounds and every other sound the app makes, out of the
//! player's own output, or another (Bluetooth) where the player has one
//! connected (`SoundCard`). Sixteen bits, 44.1 kHz, two channels. ALSA's
//! library is opened when the first sound is made, not linked, so a player
//! without it still runs, silently.
//!
//! The device is kept open, playing silence, while the screen is on
//! (`Audio::keep`), and for some seconds after the last sound, so that a
//! turn of the wheel ticks without waiting for the codec to start.
//!
//! The stream is opened and prepared first, which powers the codec on the
//! players met so far; only then is the player asked to switch its output
//! on (`SoundCard::route`), and that is undone when the stream closes.
//! Where the sound goes is chosen then and not again while the stream is
//! open, so when it should go somewhere else (headphones plugged in or
//! pulled out, a Bluetooth device come or gone) the output is closed and
//! opened again (`Audio::reopen`).
//!
//! `Capture` is the other direction: sound read from a device, for a
//! player whose tuner's sound arrives that way.

use std::ffi::{c_char, c_int, c_long, c_uint, c_void, CStr};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use sonora_ui::sound::{render, Sound, RATE};

use crate::device::{Outlet, SoundCard};
/// How long the device is held open after the last sound, when nothing
/// else keeps it open.
const HOLD: Duration = Duration::from_secs(10);
/// How much silence goes ahead of the first sound out of the player's own
/// output, in chunks. An amplifier just switched on is not heard at once,
/// and a click is over in a few milliseconds.
const LEAD: usize = 15;
/// Frames written at a time: 10 ms.
const CHUNK: usize = RATE as usize / 100;

type Pcm = *mut c_void;

struct Alsa {
    open: unsafe extern "C" fn(*mut Pcm, *const c_char, c_int, c_int) -> c_int,
    set_params: unsafe extern "C" fn(Pcm, c_int, c_int, c_uint, c_uint, c_int, c_uint) -> c_int,
    writei: unsafe extern "C" fn(Pcm, *const c_void, c_ulong) -> c_long,
    readi: unsafe extern "C" fn(Pcm, *mut c_void, c_ulong) -> c_long,
    recover: unsafe extern "C" fn(Pcm, c_int, c_int) -> c_int,
    start: unsafe extern "C" fn(Pcm) -> c_int,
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
                readi: std::mem::transmute(get(c"snd_pcm_readi")?),
                recover: std::mem::transmute(get(c"snd_pcm_recover")?),
                start: std::mem::transmute(get(c"snd_pcm_start")?),
                drain: std::mem::transmute(get(c"snd_pcm_drain")?),
                close: std::mem::transmute(get(c"snd_pcm_close")?),
            })
        }
    }
}

/// Sound read from an ALSA device: sixteen-bit stereo at the rate asked
/// for, which the device must have. Closed when dropped.
pub struct Capture {
    lib: Alsa,
    pcm: Pcm,
}

impl Capture {
    pub fn open(device: &CStr, rate: u32) -> Option<Capture> {
        let lib = Alsa::load()?;
        let mut pcm: Pcm = std::ptr::null_mut();
        // SND_PCM_STREAM_CAPTURE 1, blocking.
        if unsafe { (lib.open)(&mut pcm, device.as_ptr(), 1, 0) } < 0 {
            eprintln!("audio: cannot open {device:?} to read from");
            return None;
        }
        // S16_LE 2, RW_INTERLEAVED 3, two channels, the rate as it is, a
        // tenth of a second of room.
        if unsafe { (lib.set_params)(pcm, 2, 3, 2, rate, 0, 100_000) } < 0 {
            eprintln!("audio: {device:?} refused 16-bit stereo at {rate}");
            unsafe { (lib.close)(pcm) };
            return None;
        }
        // Started by hand: as set up above, a read smaller than the whole
        // buffer would wait for a stream that never starts.
        let started = unsafe { (lib.start)(pcm) };
        if started < 0 {
            eprintln!("audio: {device:?} would not start ({started})");
            unsafe { (lib.close)(pcm) };
            return None;
        }
        Some(Capture { lib, pcm })
    }

    /// Fill `frames`, waiting for them. The number read, or none when the
    /// device has stopped for good.
    pub fn read(&mut self, frames: &mut [[i16; 2]]) -> Option<usize> {
        let got = unsafe { (self.lib.readi)(self.pcm, frames.as_mut_ptr().cast(), frames.len() as c_ulong) };
        if got >= 0 {
            return Some(got as usize);
        }
        // An overrun is recovered from, and the stream started again; the
        // frames lost are gone.
        if unsafe { (self.lib.recover)(self.pcm, got as c_int, 1) } < 0 {
            eprintln!("audio: reading stopped ({got})");
            return None;
        }
        unsafe { (self.lib.start)(self.pcm) };
        Some(0)
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        unsafe { (self.lib.close)(self.pcm) };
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

    /// Frames it has been given since the last clear.
    pub fn given(&self) -> u64 {
        let frames = self.frames.lock().unwrap();
        self.taken() + frames.len() as u64
    }

    /// Of what is held, only what comes before frame `at` is to be heard,
    /// counted from the last clear.
    pub fn end_at(&self, at: u64) {
        let mut frames = self.frames.lock().unwrap();
        frames.truncate(at.saturating_sub(self.taken()) as usize);
    }

    /// Frames of something live (a tuner): when more than `most` are held
    /// the oldest go, so what is heard never falls far behind.
    pub fn push_live(&self, add: &[[i16; 2]], most: usize) {
        let mut frames = self.frames.lock().unwrap();
        frames.extend(add.iter().copied());
        let over = frames.len().saturating_sub(most);
        frames.drain(..over);
    }

    /// The next `n` frames, or as many as there are, go by unheard.
    pub fn skip(&self, n: usize) {
        self.take(n);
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

    #[cfg(test)]
    pub(crate) fn take_for_test(&self, n: usize) -> usize {
        self.take(n).len()
    }

    #[cfg(test)]
    pub(crate) fn take_frames_for_test(&self, n: usize) -> Vec<[i16; 2]> {
        self.take(n)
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
    /// Keep the player's own output open, or no longer.
    Keep(bool),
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

    /// Keep the player's own output open, so that every sound is heard at
    /// once: opening it takes over half a second on the Y2, and the clicks
    /// of a wheel turned meanwhile are lost. Another output (Bluetooth) is
    /// opened with it but not kept.
    pub fn keep(&self, keep: bool) {
        let _ = self.tx.send(Job::Keep(keep));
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

/// Mix a sound over what is still to be heard, unless it is among those
/// `begun` at this very moment. The wheel's clicks made while the output
/// was opening all wait for it, and would be heard as one, as many times
/// as loud.
fn begin(pending: &mut Vec<i32>, begun: &mut Vec<Sound>, sound: Sound, samples: &[i16], gain: f32) {
    // A soft click and a full one are the same sound.
    if begun.iter().any(|b| std::mem::discriminant(b) == std::mem::discriminant(&sound)) {
        return;
    }
    begun.push(sound);
    if pending.len() < samples.len() {
        pending.resize(samples.len(), 0);
    }
    for (p, s) in pending.iter_mut().zip(samples) {
        *p += (*s as f32 * gain) as i32;
    }
}

fn run(rx: Receiver<Job>, card: Arc<dyn SoundCard>) {
    let mut alsa = None;
    let mut missing = false;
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
    // Kept open; and closed all the same, until there is something to play
    // or it is asked for again.
    let (mut keep, mut rested) = (false, false);
    // Wait for a first sound before touching anything.
    loop {
        let mut first = None;
        if std::mem::take(&mut again) {
            // What came while the output was closed still counts: a
            // stream taken away is not opened for.
            loop {
                match rx.try_recv() {
                    Ok(Job::Sound(sound, gain)) => first = Some((sound, gain)),
                    Ok(Job::Stream(s)) => stream = s,
                    Ok(Job::Keep(k)) => (keep, rested) = (k, false),
                    Ok(Job::Reopen) => {}
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => return,
                }
            }
        }
        if first.is_none() && stream.is_none() && (!keep || rested) {
            let Ok(job) = rx.recv() else { return };
            match job {
                Job::Sound(sound, gain) => first = Some((sound, gain)),
                Job::Stream(s) => {
                    stream = s;
                    if stream.is_none() {
                        continue;
                    }
                }
                Job::Keep(k) => {
                    (keep, rested) = (k, false);
                    if !keep {
                        continue;
                    }
                }
                Job::Reopen => continue,
            }
        }
        if alsa.is_none() && !missing {
            alsa = Alsa::load();
            if alsa.is_none() {
                missing = true;
                eprintln!("audio: no libasound; the controller's sounds are silent");
            }
        }
        let Some(lib) = &alsa else {
            // Nothing will play it: back to waiting for the next job.
            stream = None;
            rested = true;
            continue;
        };
        // A stream that plays on is not left silent because the output
        // could not be had this once: it is tried again shortly.
        rested = true;
        let retry = |again: &mut bool| {
            if stream.is_some() {
                *again = true;
                thread::sleep(Duration::from_millis(500));
            }
        };
        let Some(_lease) = card.lease() else {
            retry(&mut again);
            continue;
        };
        let Some((pcm, outlet)) = open_output(lib, card.as_ref()) else {
            retry(&mut again);
            continue;
        };
        // S16_LE 2, RW_INTERLEAVED 3, two channels, resampling allowed.
        let latency = outlet.as_ref().map_or(40_000, |o| o.latency_us);
        if unsafe { (lib.set_params)(pcm, 2, 3, 2, RATE, 1, latency) } < 0 {
            eprintln!("audio: the device refused 16-bit stereo at {RATE}");
            unsafe { (lib.close)(pcm) };
            drop(outlet);
            retry(&mut again);
            continue;
        }
        // Prepared and not yet started: the outputs may be switched now,
        // and not once the stream runs. Dropped after the stream closes.
        let _route = if outlet.is_none() { card.route() } else { None };

        // What is still to be heard, mixed, one channel.
        let mut pending: Vec<i32> = Vec::new();
        let mut begun = Vec::new();
        if let Some((sound, gain)) = first {
            begin(&mut pending, &mut begun, sound, &samples(sound, &mut cache), gain);
        }
        let mut last = Instant::now();
        let mut lead = if outlet.is_none() { LEAD } else { 0 };
        let mut frame = vec![0i16; CHUNK * 2];
        loop {
            // Take what has come in since, mixed over what is playing.
            loop {
                match rx.recv_timeout(Duration::ZERO) {
                    Ok(Job::Stream(s)) => {
                        stream = s;
                        last = Instant::now();
                    }
                    Ok(Job::Keep(k)) => keep = k,
                    Ok(Job::Reopen) => {
                        again = true;
                        break;
                    }
                    Ok(Job::Sound(sound, gain)) => {
                        begin(&mut pending, &mut begun, sound, &samples(sound, &mut cache), gain);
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
            // What comes during the silence ahead starts together after it.
            if lead == 0 {
                begun.clear();
            }
            if again || (pending.is_empty() && stream.is_none() && last.elapsed() > HOLD && !(keep && outlet.is_none())) {
                break;
            }
            let n = if lead > 0 { 0 } else { pending.len().min(CHUNK) };
            lead = lead.saturating_sub(1);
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
        // Opened again at a change of where the sound goes, it is still
        // kept.
        rested = !again;
        // The route and the other output, if any, close after the stream.
        drop(outlet);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clicks_that_waited_for_the_output_are_heard_as_one() {
        let (mut pending, mut begun) = (Vec::new(), Vec::new());
        for n in 0..5 {
            begin(&mut pending, &mut begun, Sound::Detent { soft: n > 2 }, &[100, -40], 1.0);
        }
        assert_eq!(pending, [100, -40]);
        // Another sound is mixed over it, and so is the next click.
        begin(&mut pending, &mut begun, Sound::Key, &[1, 1, 1], 1.0);
        assert_eq!(pending, [101, -39, 1]);
        begun.clear();
        begin(&mut pending, &mut begun, Sound::Detent { soft: false }, &[100, -40], 0.5);
        assert_eq!(pending, [151, -59, 1]);
    }
}
