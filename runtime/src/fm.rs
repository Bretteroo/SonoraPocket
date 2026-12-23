// SPDX-License-Identifier: AGPL-3.0-only

//! A player's FM tuner (`device::Tuner`): switched on while something
//! uses it, its sound read from the capture device the player names and
//! fed to the mixer as a stream, and the band searched, each on a thread
//! of its own.
//!
//! The tuner's sound arrives at its own rate, counted by its own clock,
//! and leaves at the card's, counted by the card's. It is brought from
//! one rate to the other by straight lines between samples, and the step
//! is leaned a little either way to keep about a tenth of a second held:
//! two clocks never agree for long, and without that the stream would run
//! dry or fall behind.

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use sonora_ui::fm::Fault;
use sonora_ui::sound::RATE;

use crate::audio::{Capture, Stream};
use crate::device::Tuner;
use crate::local::Resampler;

/// How long the tuner stays on after its last use, so that a pause and a
/// play, or a search and the first station, do not start it twice.
const GRACE: Duration = Duration::from_secs(3);
/// Frames read at a time: 10 ms at 48 kHz.
const CHUNK: usize = 480;
/// What is kept ahead of the card, and the most before the oldest go.
const HELD: usize = RATE as usize / 10;
const HELD_MOST: usize = RATE as usize * 3 / 10;
/// The most the step leans to keep `HELD`: half a percent, a twelfth of
/// a semitone.
const LEAN_MOST: f64 = 0.005;

/// What the tuner's threads tell the main loop.
#[derive(Clone, Debug, PartialEq)]
pub enum News {
    /// How far a search has got, 0 to 100.
    Progress(u8),
    /// A search is over: what it found, each with its level in dBm.
    Scanned(Result<Vec<(u32, i32)>, Fault>),
    /// The tuner looked for the next station and stopped here, in kHz.
    Tuned(u32),
    /// It would not play, or stopped.
    Failed(Fault),
}

/// The tuner and who is using it.
#[derive(Clone)]
pub struct Radio {
    tuner: Arc<dyn Tuner>,
    users: Arc<AtomicUsize>,
    /// Bumped at each use, so a switch-off that waited knows of a use
    /// that came and went meanwhile.
    uses: Arc<AtomicU64>,
    /// The number of the search whose result is wanted.
    search: Arc<AtomicU64>,
}

/// A use of the tuner. The tuner is switched off a while after the last
/// one is dropped.
struct Use(Radio);

impl Drop for Use {
    fn drop(&mut self) {
        let radio = self.0.clone();
        if radio.users.fetch_sub(1, Ordering::SeqCst) != 1 {
            return;
        }
        let seen = radio.uses.load(Ordering::SeqCst);
        thread::spawn(move || {
            thread::sleep(GRACE);
            if radio.users.load(Ordering::SeqCst) == 0 && radio.uses.load(Ordering::SeqCst) == seen {
                let _ = radio.tuner.power(false);
            }
        });
    }
}

impl Radio {
    pub fn new(tuner: Arc<dyn Tuner>) -> Radio {
        Radio { tuner, users: Arc::default(), uses: Arc::default(), search: Arc::default() }
    }

    /// Take the tuner into use, switched on.
    fn take(&self) -> Result<Use, Fault> {
        self.users.fetch_add(1, Ordering::SeqCst);
        self.uses.fetch_add(1, Ordering::SeqCst);
        let held = Use(self.clone());
        if let Some(fault) = self.tuner.fault() {
            return Err(fault);
        }
        if !self.tuner.powered() {
            self.tuner.power(true)?;
        }
        Ok(held)
    }

    /// Play `khz` into `sound` until `alive` says no more. A failure is
    /// left in `news`.
    pub fn play(&self, khz: u32, sound: Arc<Stream>, alive: impl Fn() -> bool + Send + 'static, news: Arc<Mutex<Vec<News>>>) {
        let radio = self.clone();
        thread::spawn(move || {
            if let Err(fault) = radio.capture(khz, &sound, &alive) {
                if alive() {
                    eprintln!("fm: {fault:?}");
                    news.lock().unwrap().push(News::Failed(fault));
                }
            }
        });
    }

    fn capture(&self, khz: u32, sound: &Stream, alive: &dyn Fn() -> bool) -> Result<(), Fault> {
        let _held = self.take()?;
        self.tuner.tune(khz)?;
        let (device, rate) = self.tuner.capture().ok_or(Fault::Refused)?;
        // A station changed leaves the stream before to close on its own
        // thread: the device is tried for a moment before it is given up.
        let mut capture = None;
        for _ in 0..10 {
            capture = Capture::open(&device, rate);
            if capture.is_some() || !alive() {
                break;
            }
            thread::sleep(Duration::from_millis(100));
        }
        let Some(mut capture) = capture else { return if alive() { Err(Fault::Refused) } else { Ok(()) } };
        eprintln!("fm: {khz} kHz from {device:?} at {rate} Hz");
        let mut pace = Pace::new(rate);
        let mut resampler = Resampler::default();
        let mut frames = [[0i16; 2]; CHUNK];
        let mut floats = Vec::with_capacity(CHUNK);
        // Begun with what is to be kept ahead, as silence: the lean is too
        // slight to build it up before the card has run dry a few times.
        sound.push_live(&[[0, 0]; HELD], HELD_MOST);
        // Reads in a row that gave nothing: a stream that keeps stopping
        // is given up, not spun on.
        let mut empty = 0;
        while alive() {
            let n = capture.read(&mut frames).ok_or(Fault::Refused)?;
            if n == 0 {
                empty += 1;
                if empty > 20 {
                    return Err(Fault::Refused);
                }
                thread::sleep(Duration::from_millis(10));
                continue;
            }
            empty = 0;
            floats.clear();
            floats.extend(frames[..n].iter().map(|[l, r]| [*l as f32 / 32768.0, *r as f32 / 32768.0]));
            let out = resampler.feed_step(&floats, pace.step(sound.len()));
            if alive() {
                sound.push_live(&out, HELD_MOST);
            }
        }
        Ok(())
    }

    /// Look for the next station up or down from where the tuner is, and
    /// leave where it stopped in `news`, unless `alive` says another
    /// station has been chosen meanwhile.
    pub fn seek(&self, up: bool, alive: impl Fn() -> bool + Send + 'static, news: Arc<Mutex<Vec<News>>>) {
        let radio = self.clone();
        thread::spawn(move || {
            let Ok(_held) = radio.take() else { return };
            if let Some(khz) = radio.tuner.seek(up).filter(|_| alive()) {
                news.lock().unwrap().push(News::Tuned(khz));
            }
        });
    }

    /// Search the band. Progress and the result go to `tell`, each
    /// followed by `wake`; a search started after this one silences it.
    pub fn scan(&self, tell: Sender<News>, wake: impl Fn() + Send + Clone + 'static) {
        let radio = self.clone();
        let number = self.search.fetch_add(1, Ordering::SeqCst) + 1;
        thread::spawn(move || {
            let wanted = {
                let radio = radio.clone();
                move || radio.search.load(Ordering::SeqCst) == number
            };
            let say = |news: News| {
                if wanted() {
                    let _ = tell.send(news);
                    wake();
                }
            };
            let held = match radio.take() {
                Ok(held) => held,
                Err(fault) => return say(News::Scanned(Err(fault))),
            };
            // The search blocks; how far it is can be read beside it.
            let done = Arc::new(AtomicBool::new(false));
            let watcher = {
                let (radio, done, tell, wake, wanted) = (radio.clone(), done.clone(), tell.clone(), wake.clone(), wanted.clone());
                thread::spawn(move || {
                    let mut last = 0;
                    while !done.load(Ordering::SeqCst) && wanted() {
                        thread::sleep(Duration::from_millis(200));
                        let progress = radio.tuner.scan_progress().min(99);
                        if progress > last && !done.load(Ordering::SeqCst) {
                            last = progress;
                            let _ = tell.send(News::Progress(progress));
                            wake();
                        }
                    }
                })
            };
            let result = radio.tuner.scan();
            done.store(true, Ordering::SeqCst);
            let _ = watcher.join();
            match &result {
                Ok(found) => eprintln!("fm: the search found {} frequencies", found.len()),
                Err(fault) => eprintln!("fm: the search failed: {fault:?}"),
            }
            say(News::Scanned(result));
            drop(held);
        });
    }

    /// Give up the search under way: its result is not wanted.
    pub fn stop_scan(&self) {
        self.search.fetch_add(1, Ordering::SeqCst);
        let tuner = self.tuner.clone();
        thread::spawn(move || tuner.stop_scan());
    }
}

/// `--tuner [KHZ]`: try a player's tuner without the interface, and say
/// how it went. With no frequency the band is searched and what is found
/// listed; with one it is played for `seconds`, quietly, the way the
/// player's room plays it. Not for use while the app plays the tuner.
pub fn check(device: &impl crate::device::Device, khz: Option<u32>, seconds: f32) -> Result<(), Box<dyn std::error::Error>> {
    let tuner = device.tuner().ok_or("this player has no FM tuner")?;
    if let Some(jack) = device.headphones() {
        let said = crate::jack::watch(jack, || {}).recv_timeout(Duration::from_secs(3)).ok().flatten();
        println!("headphones: {}", match said {
            Some(true) => "in",
            Some(false) => "out (they are the antenna)",
            None => "not known",
        });
    }
    let radio = Radio::new(tuner.clone());
    let result = (|| -> Result<(), Box<dyn std::error::Error>> {
        let Some(khz) = khz else {
            let _held = radio.take().map_err(|fault| format!("the tuner cannot be used: {fault:?}"))?;
            let found = tuner.scan().map_err(|fault| format!("the search failed: {fault:?}"))?;
            for (khz, dbm) in &found {
                println!("{khz} kHz at {dbm} dBm");
            }
            let kept = sonora_ui::fm::stations(&found, 100);
            println!("{} found, {} kept as stations", found.len(), kept.len());
            return Ok(());
        };
        let card = device.sound();
        card.choose(&sonora_ui::bluetooth::Output { bluetooth: None, speaker: true });
        let audio = crate::audio::Audio::start(card);
        let sound = Stream::buffered(0.05, RATE as usize * 2);
        let playing = Arc::new(AtomicBool::new(true));
        let news = Arc::new(Mutex::new(Vec::new()));
        let alive = playing.clone();
        radio.play(khz, sound.clone(), move || alive.load(Ordering::SeqCst), news.clone());
        audio.stream(Some(sound.clone()));
        for second in 1..=seconds.max(1.0) as u32 {
            thread::sleep(Duration::from_secs(1));
            if let Some(News::Failed(fault)) = news.lock().unwrap().first() {
                return Err(format!("the tuner would not play: {fault:?}").into());
            }
            println!("{second} s: {} frames played, {} held", sound.taken(), sound.len());
        }
        // Time for the output to close and switch itself off again.
        playing.store(false, Ordering::SeqCst);
        drop(audio);
        thread::sleep(Duration::from_millis(700));
        Ok(())
    })();
    // Nothing outlives this run to switch the tuner off after its grace.
    let _ = tuner.power(false);
    result
}

/// The step from the tuner's rate to the card's, leaned to keep `HELD`
/// frames ahead of the card.
struct Pace {
    step: f64,
    /// What is held, smoothed over about a second of chunks.
    held: f64,
}

impl Pace {
    fn new(rate: u32) -> Pace {
        Pace { step: rate as f64 / RATE as f64, held: HELD as f64 }
    }

    /// The step for the next chunk, with `held` frames waiting now. More
    /// than wanted and the step lengthens, so fewer frames are made.
    fn step(&mut self, held: usize) -> f64 {
        self.held += (held as f64 - self.held) / 100.0;
        let lean = ((self.held - HELD as f64) / HELD as f64 * LEAN_MOST).clamp(-LEAN_MOST, LEAN_MOST);
        self.step * (1.0 + lean)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stream fed from a source whose clock runs `drift` fast, taken by
    /// the card at its own rate, for `seconds`: what is held at the end.
    fn held_after(drift: f64, seconds: usize) -> usize {
        let sound = Stream::buffered(1.0, RATE as usize * 2);
        let mut pace = Pace::new(48_000);
        let mut resampler = Resampler::default();
        let (mut owed_in, mut owed_out) = (0.0f64, 0.0f64);
        for _ in 0..seconds * 100 {
            // 10 ms: the source gives a little more or less than 480 frames.
            owed_in += 480.0 * (1.0 + drift);
            let n = owed_in as usize;
            owed_in -= n as f64;
            let out = resampler.feed_step(&vec![[0.25f32, -0.25]; n], pace.step(sound.len()));
            sound.push_live(&out, HELD_MOST);
            owed_out += RATE as f64 / 100.0;
            let take = owed_out as usize;
            owed_out -= take as f64;
            sound.take_for_test(take);
        }
        sound.len()
    }

    #[test]
    fn the_stream_neither_runs_dry_nor_falls_behind_when_the_clocks_disagree() {
        for drift in [0.0, 0.001, -0.001, 0.003, -0.003] {
            let held = held_after(drift, 120);
            assert!(held > HELD / 4 && held < HELD * 2, "drift {drift}: {held} frames held");
        }
    }

    #[test]
    fn a_stalled_card_costs_only_the_oldest_sound() {
        let sound = Stream::buffered(1.0, RATE as usize * 2);
        for _ in 0..200 {
            sound.push_live(&[[1, 1]; 441], HELD_MOST);
        }
        assert_eq!(sound.len(), HELD_MOST);
    }
}
