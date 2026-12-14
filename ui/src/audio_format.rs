// SPDX-License-Identifier: AGPL-3.0-only

//! What a room plays, as short labels: the encoding ("FLAC"), its bitrate,
//! and a lossless track's sample format, as Sonora's audioFormat.js has
//! them. The backend gathers the facts; nothing here guesses one.

use crate::model::Transport;

/// The facts to show for what a room plays.
#[derive(Clone, Debug, PartialEq)]
pub struct Format {
    /// The encoding's short name, or empty.
    pub codec: &'static str,
    pub kbps: u32,
    /// The bitrate is the average of one that varies.
    pub variable: bool,
    /// For a lossless track, or one with no bitrate stated.
    pub bits: f32,
    pub khz: f32,
}

fn named(mime: &str) -> &'static str {
    match mime {
        "audio/flac" | "audio/x-flac" => "FLAC",
        "audio/mpeg" | "audio/mp3" | "audio/mpeg3" | "audio/x-mpeg" => "MP3",
        "audio/aac" | "audio/aacp" | "audio/x-aac" => "AAC",
        "audio/ogg" | "application/ogg" | "audio/vorbis" | "audio/x-spotify" => "OGG",
        "audio/opus" => "OPUS",
        "audio/wav" | "audio/x-wav" | "audio/wave" => "WAV",
        "audio/aiff" | "audio/x-aiff" => "AIFF",
        "audio/x-ms-wma" => "WMA",
        "audio/ac3" => "AC-3",
        "audio/eac3" | "audio/ec3" => "E-AC-3",
        "application/vnd.apple.mpegurl" | "application/x-mpegurl" | "audio/mpegurl" | "audio/x-mpegurl" => "HLS",
        _ => "",
    }
}

fn read(codec: &str) -> &'static str {
    match codec {
        "flac" => "FLAC",
        "mp3" => "MP3",
        "aac" => "AAC",
        "alac" => "ALAC",
        "vorbis" => "OGG",
        "opus" => "OPUS",
        "wav" => "WAV",
        "aiff" => "AIFF",
        "ac3" => "AC-3",
        "eac3" => "E-AC-3",
        _ => "",
    }
}

/// The encoding's short name: what Sonora read from the audio's header,
/// else the type a speaker named. An MP4 file is a box holding AAC or
/// Apple Lossless: a player that calls the track lossless settles it, a
/// service's own track is AAC, a library's file keeps the box's name.
pub fn codec_name(t: &Transport) -> &'static str {
    let from_header = read(&t.audio_codec);
    if !from_header.is_empty() {
        return from_header;
    }
    let mime = t.audio_mime.to_lowercase();
    if matches!(mime.as_str(), "audio/mp4" | "audio/m4a" | "audio/x-m4a") {
        return match t.audio_lossless {
            Some(true) => "ALAC",
            Some(false) => "AAC",
            None if t.source == "library_track" => "M4A",
            None => "AAC",
        };
    }
    named(&mime)
}

/// The facts to show, or none: the television, a line-in, an idle room and
/// one still being read have none, and nothing shows until all of it can.
pub fn of(t: &Transport) -> Option<Format> {
    if t.track_uri.is_empty() || matches!(t.source.as_str(), "tv" | "line_in" | "idle") || t.audio_pending {
        return None;
    }
    let codec = codec_name(t);
    let kbps = if t.audio_bitrate > 0.0 { t.audio_bitrate.round() as u32 } else { 0 };
    let bits = t.audio_bit_depth.max(0.0);
    let khz = t.audio_sample_rate.max(0.0) / 1000.0;
    if codec.is_empty() && kbps == 0 && khz == 0.0 {
        return None;
    }
    // A lossless track's sample format is worth a tag of its own beside its
    // bitrate; a lossy track's sample rate only stands in for a bitrate
    // nobody states.
    let sample = bits > 0.0 && khz > 0.0 && t.audio_lossless == Some(true);
    let keep = sample || kbps == 0;
    Some(Format { codec, kbps, variable: kbps > 0 && t.audio_variable, bits: if keep { bits } else { 0.0 }, khz: if keep { khz } else { 0.0 } })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(f: impl FnOnce(&mut Transport)) -> Transport {
        let mut t = Transport { track_uri: "x-file-cifs://nas/a.flac".into(), source: "library_track".into(), ..Default::default() };
        f(&mut t);
        t
    }

    #[test]
    fn a_lossless_track_shows_its_bitrate_and_sample_format() {
        let t = track(|t| {
            t.audio_codec = "flac".into();
            t.audio_lossless = Some(true);
            t.audio_bitrate = 921.4;
            t.audio_bit_depth = 16.0;
            t.audio_sample_rate = 44100.0;
        });
        assert_eq!(of(&t), Some(Format { codec: "FLAC", kbps: 921, variable: false, bits: 16.0, khz: 44.1 }));
    }

    #[test]
    fn a_lossy_track_shows_its_sample_rate_only_without_a_bitrate() {
        let t = track(|t| {
            t.audio_mime = "audio/mpeg".into();
            t.audio_bitrate = 320.0;
            t.audio_sample_rate = 44100.0;
        });
        assert_eq!(of(&t).map(|f| (f.codec, f.kbps, f.khz)), Some(("MP3", 320, 0.0)));
        let t = track(|t| {
            t.audio_mime = "audio/mp4".into();
            t.audio_sample_rate = 48000.0;
        });
        assert_eq!(of(&t).map(|f| (f.codec, f.khz)), Some(("M4A", 48.0)));
    }

    #[test]
    fn nothing_shows_for_the_tv_or_while_being_read() {
        assert_eq!(of(&track(|t| t.source = "tv".into())), None);
        assert_eq!(of(&track(|t| { t.audio_codec = "flac".into(); t.audio_pending = true; })), None);
        assert_eq!(of(&track(|_| {})), None);
    }
}
