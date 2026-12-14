// SPDX-License-Identifier: AGPL-3.0-only

//! The player as a room: a URL the backend resolved is fetched over HTTP,
//! decoded (Symphonia), brought to the card's rate and channels, and fed to
//! the mixer as a stream (`audio::Stream`). One track at a time, on a thread
//! of its own; a new track or a stop ends the one before.

use std::io::{Cursor, Read};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use sonora_ui::app::LocalOut;
use sonora_ui::sound::RATE;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::errors::Error;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::{MediaSource, MediaSourceStream, ReadOnlySource};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

use crate::audio::Stream;

/// What is held decoded ahead of the card: two seconds, for a network
/// that pauses now and then.
const AHEAD: usize = RATE as usize * 2;
/// A file whose index may come at its end (MP4) is fetched whole first,
/// up to this size; a larger one is tried as it comes.
const WHOLE_MOST: u64 = 96 * 1024 * 1024;

#[derive(Default)]
struct Shared {
    /// Seconds, when the audio says.
    length: f32,
    /// The track is over: true if it never played.
    end: Option<bool>,
}

pub struct Player {
    base: String,
    pub sound: Arc<Stream>,
    /// Bumped for each track; a thread whose number is old stops.
    generation: Arc<AtomicU64>,
    shared: Arc<Mutex<Shared>>,
    loaded: bool,
    paused: bool,
}

impl Player {
    /// `base` is the backend's address, for the paths it answers with.
    pub fn new(base: &str) -> Player {
        Player {
            base: base.trim_end_matches('/').to_owned(),
            sound: Stream::buffered(0.16, AHEAD),
            generation: Arc::new(AtomicU64::new(0)),
            shared: Arc::default(),
            loaded: false,
            paused: false,
        }
    }

    pub fn apply(&mut self, out: LocalOut) {
        match out {
            LocalOut::Play(url) => self.play(&url),
            LocalOut::Pause => self.paused = true,
            LocalOut::Resume => self.paused = false,
            LocalOut::Stop => {
                self.generation.fetch_add(1, Ordering::SeqCst);
                self.sound.clear();
                self.loaded = false;
            }
            LocalOut::Gain(gain) => self.sound.set_gain(gain),
        }
    }

    /// Something is to be heard now.
    pub fn playing(&self) -> bool {
        self.loaded && !self.paused
    }

    pub fn position(&self) -> f32 {
        self.sound.taken() as f32 / RATE as f32
    }

    pub fn length(&self) -> f32 {
        self.shared.lock().unwrap().length
    }

    /// Once, when the track has ended: whether it failed before any of it
    /// was heard.
    pub fn take_end(&mut self) -> Option<bool> {
        let end = self.shared.lock().unwrap().end.take()?;
        self.loaded = false;
        Some(end)
    }

    fn play(&mut self, url: &str) {
        let generation = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        self.sound.clear();
        self.loaded = true;
        self.paused = false;
        *self.shared.lock().unwrap() = Shared::default();
        let url = if url.starts_with('/') { format!("{}{url}", self.base) } else { url.to_owned() };
        let (sound, current, shared) = (self.sound.clone(), self.generation.clone(), self.shared.clone());
        thread::spawn(move || {
            let alive = || current.load(Ordering::SeqCst) == generation;
            let heard = AtomicBool::new(false);
            let result = decode(&url, &sound, &alive, &heard, &shared);
            if let Err(error) = &result {
                eprintln!("player: {error}");
            }
            // What was decoded plays out before the end is told.
            while alive() && sound.len() > 0 {
                thread::sleep(Duration::from_millis(50));
            }
            if alive() {
                shared.lock().unwrap().end = Some(result.is_err() && !heard.load(Ordering::SeqCst));
            }
        });
    }
}

/// Fetch, decode and feed until the end, a failure, or a newer track.
fn decode(url: &str, sound: &Stream, alive: &dyn Fn() -> bool, heard: &AtomicBool, shared: &Mutex<Shared>) -> Result<(), String> {
    let agent = ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(10)).timeout_read(Duration::from_secs(20)).build();
    let response = agent.get(url).call().map_err(|e| format!("{e}"))?;
    let mime = response.content_type().to_ascii_lowercase();
    let size: Option<u64> = response.header("Content-Length").and_then(|v| v.parse().ok());
    let mut hint = Hint::new();
    hint.mime_type(&mime);
    let path = url.split(['?', '#']).next().unwrap_or("");
    if let Some((_, ext)) = path.rsplit_once('.').filter(|(_, e)| e.len() <= 4) {
        hint.with_extension(ext);
    }
    let boxed = mime.contains("mp4") || mime.contains("m4a") || path.ends_with(".m4a") || path.ends_with(".mp4");
    let source: Box<dyn MediaSource> = match size {
        Some(n) if boxed && n <= WHOLE_MOST => {
            let mut bytes = Vec::with_capacity(n as usize);
            response.into_reader().take(n).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
            Box::new(Cursor::new(bytes))
        }
        _ => Box::new(ReadOnlySource::new(response.into_reader())),
    };
    let stream = MediaSourceStream::new(source, Default::default());
    let probed = symphonia::default::get_probe()
        .format(&hint, stream, &FormatOptions { enable_gapless: true, ..Default::default() }, &MetadataOptions::default())
        .map_err(|e| format!("{mime}: {e}"))?;
    let mut format = probed.format;
    let track = format.tracks().iter().find(|t| t.codec_params.codec != CODEC_TYPE_NULL).ok_or("no audio in it")?;
    let id = track.id;
    if let (Some(frames), Some(rate)) = (track.codec_params.n_frames, track.codec_params.sample_rate) {
        shared.lock().unwrap().length = frames as f32 / rate as f32;
    }
    eprintln!("player: {} at {} Hz", if mime.is_empty() { "audio" } else { &mime }, track.codec_params.sample_rate.unwrap_or(0));
    let mut decoder = symphonia::default::get_codecs().make(&track.codec_params, &DecoderOptions::default()).map_err(|e| e.to_string())?;
    let mut resampler = Resampler::default();
    let mut samples: Option<(SampleBuffer<f32>, usize)> = None;
    while alive() {
        let packet = match format.next_packet() {
            Ok(packet) => packet,
            Err(Error::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(()),
            Err(Error::ResetRequired) => {
                decoder.reset();
                continue;
            }
            Err(e) if heard.load(Ordering::SeqCst) => {
                eprintln!("player: stopped: {e}");
                return Ok(());
            }
            Err(e) => return Err(e.to_string()),
        };
        if packet.track_id() != id {
            continue;
        }
        let decoded = match decoder.decode(&packet) {
            Ok(decoded) => decoded,
            Err(Error::DecodeError(_)) => continue,
            Err(e) => return Err(e.to_string()),
        };
        let spec = *decoded.spec();
        let channels = spec.channels.count().max(1);
        let (buffer, _) = match &mut samples {
            Some((b, frames)) if *frames >= decoded.capacity() => (b, *frames),
            _ => {
                let frames = decoded.capacity();
                let made = samples.insert((SampleBuffer::new(frames as u64, spec), frames));
                (&mut made.0, frames)
            }
        };
        buffer.copy_interleaved_ref(decoded);
        let frames: Vec<[f32; 2]> = buffer
            .samples()
            .chunks_exact(channels)
            .map(|c| if channels == 1 { [c[0], c[0]] } else { [c[0], c[1]] })
            .collect();
        let out = resampler.feed(&frames, spec.rate);
        // Wait for room, so the decoder runs only as far ahead as it should.
        while alive() && !sound.room_for(out.len()) {
            thread::sleep(Duration::from_millis(20));
        }
        if !alive() {
            break;
        }
        sound.push_frames(&out);
        heard.store(true, Ordering::SeqCst);
    }
    Ok(())
}

/// From any rate to the card's, by straight lines between samples: plain,
/// and good enough for 44.1 and 48 kHz music on this output.
#[derive(Default)]
struct Resampler {
    /// Where the next output sample falls, in input samples after `last`.
    at: f64,
    last: [f32; 2],
}

impl Resampler {
    fn feed(&mut self, input: &[[f32; 2]], rate: u32) -> Vec<[i16; 2]> {
        let to_i16 = |v: f32| (v.clamp(-1.0, 1.0) * 32767.0) as i16;
        if rate == RATE || rate == 0 {
            return input.iter().map(|[l, r]| [to_i16(*l), to_i16(*r)]).collect();
        }
        let step = rate as f64 / RATE as f64;
        let mut out = Vec::with_capacity((input.len() as f64 / step) as usize + 2);
        let n = input.len() as f64;
        let last = self.last;
        // Sample i of the joined run: `last` is 0, the input from 1.
        let get = |i: usize| if i == 0 { last } else { input[i - 1] };
        while self.at < n {
            let i = self.at.floor() as usize;
            let f = (self.at - i as f64) as f32;
            let (a, b) = (get(i), get(i + 1));
            out.push([to_i16(a[0] + (b[0] - a[0]) * f), to_i16(a[1] + (b[1] - a[1]) * f)]);
            self.at += step;
        }
        self.at -= n;
        if let Some(last) = input.last() {
            self.last = *last;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_at_48_khz_becomes_a_second_at_the_cards_rate() {
        let mut r = Resampler::default();
        let input = vec![[0.5f32, -0.5]; 4800];
        let mut total = 0;
        for _ in 0..10 {
            total += r.feed(&input, 48_000).len();
        }
        assert!((total as i64 - RATE as i64).abs() <= 1, "{total}");
    }
}
