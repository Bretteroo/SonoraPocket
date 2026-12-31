// SPDX-License-Identifier: AGPL-3.0-only

//! HLS, as some services publish their stations and tracks: a playlist of
//! short pieces of audio. The pieces are fetched in turn and joined into one
//! stream that the decoder reads as it would a file: the audio taken out of
//! MPEG-TS pieces (AAC in ADTS frames, or MPEG audio), packed audio as it
//! is, and fragmented MP4 after its opening piece. A live playlist is read
//! again as it grows, and played from a few pieces short of its end, as
//! hls.js plays one. Begun again after its connection gave out, it goes on
//! with the first piece not had yet. Pieces locked with a key that the playlist
//! names (AES-128) are opened with it; those of a DRM system are not played.

use std::collections::VecDeque;
use std::io::Read;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use aes::cipher::block_padding::Pkcs7;
use aes::cipher::{BlockModeDecrypt, KeyIvInit};

use crate::local::{Alive, Fault};

/// How many pieces short of a live playlist's end playback begins
/// (hls.js's liveSyncDurationCount).
const LIVE_BEHIND: usize = 3;
/// The most a playlist, or a piece, is read for, in bytes.
const PLAYLIST_MOST: u64 = 1 << 20;
const PIECE_MOST: u64 = 32 << 20;
/// Times a piece is asked for before it is passed over.
const PIECE_TRIES: usize = 2;
/// A server that says nothing for this long is asked again: the connection
/// may be one of a network that has gone since.
const ANSWERS_WITHIN: Duration = if cfg!(test) { Duration::from_millis(400) } else { Duration::from_secs(8) };
/// How long a live playlist may give nothing to play before the station has
/// failed, as one sent in one piece has that sends nothing. Pieces come once
/// in their own length, so a playlist of long ones has twice that.
const STILL_FOR: f32 = if cfg!(test) { 1.0 } else { 20.0 };

/// Whether an answer is an HLS playlist, by its type or its name.
pub(crate) fn is_playlist(mime: &str, path: &str) -> bool {
    mime.contains("mpegurl") || path.to_ascii_lowercase().ends_with(".m3u8")
}

/// What the joined stream is, for the decoder.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Adts,
    Mpeg,
    Mp4,
}

impl Kind {
    fn extension(self) -> &'static str {
        match self {
            Kind::Adts => "aac",
            Kind::Mpeg => "mp3",
            Kind::Mp4 => "mp4",
        }
    }
}

/// The part of a file a piece is, where it is not all of it: its first
/// byte, and its length.
type Range = (u64, u64);

/// How a piece is locked: with the key at an address, and the block that its
/// first one is chained to.
#[derive(Clone, Debug, PartialEq)]
struct Lock {
    key: String,
    iv: [u8; 16],
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Piece {
    url: String,
    range: Option<Range>,
    lock: Option<Lock>,
    seq: u64,
    seconds: f32,
}

/// A media playlist, as far as playing it goes.
#[derive(Debug, Default, PartialEq)]
struct Media {
    pieces: Vec<Piece>,
    target: f32,
    ended: bool,
    /// The opening piece of fragmented MP4 (EXT-X-MAP).
    init: Option<Piece>,
    /// Some of it is locked in a way that can't be opened here.
    encrypted: bool,
}

/// The key a playlist has named last, which is for all that comes after it.
#[derive(Default)]
struct Key {
    /// One that any player may use: its address, and the first block where the
    /// playlist gives one.
    plain: Option<(String, Option<[u8; 16]>)>,
    /// One for a DRM system's own players. It may stand beside the other.
    other: bool,
}

impl Key {
    fn read(&mut self, tag: &str, base: &str) {
        let plain = attribute(tag, "KEYFORMAT").is_none_or(|format| format == "identity");
        if plain {
            self.plain = None;
        }
        match (attribute(tag, "METHOD").as_deref(), attribute(tag, "URI")) {
            (None | Some("NONE"), _) => *self = Key::default(),
            (Some("AES-128"), Some(uri)) if plain => {
                let iv = attribute(tag, "IV").and_then(|iv| u128::from_str_radix(iv.get(2..)?, 16).ok()).map(u128::to_be_bytes);
                self.plain = Some((if uri.starts_with("data:") { uri } else { join(base, &uri) }, iv));
            }
            _ => self.other = true,
        }
    }

    /// The lock of piece `seq`, whose number is its first block if the
    /// playlist gives none.
    fn lock(&self, seq: u64) -> Option<Lock> {
        self.plain.as_ref().map(|(key, iv)| Lock { key: key.clone(), iv: iv.unwrap_or(u128::from(seq).to_be_bytes()) })
    }
}

/// `link` as an address, read against the playlist at `base`.
fn join(base: &str, link: &str) -> String {
    if link.starts_with("http://") || link.starts_with("https://") {
        return link.to_owned();
    }
    let scheme = base.split_once("://").map_or("https", |(s, _)| s);
    if let Some(rest) = link.strip_prefix("//") {
        return format!("{scheme}://{rest}");
    }
    let after = base.split_once("://").map_or(base, |(_, r)| r);
    let host = after.split(['/', '?', '#']).next().unwrap_or("");
    if link.starts_with('/') {
        return format!("{scheme}://{host}{link}");
    }
    let path = base.split(['?', '#']).next().unwrap_or(base);
    let dir = path.rsplit_once('/').map_or(path, |(d, _)| d);
    // A base with no path of its own ("https://host") is its host's root.
    if dir.ends_with(':') || dir.ends_with("://") || !dir.contains("://") || dir.len() < format!("{scheme}://{host}").len() {
        return format!("{scheme}://{host}/{link}");
    }
    format!("{dir}/{link}")
}

/// The value of `name` in an attribute list (`A=1,B="x,y"`).
fn attribute(list: &str, name: &str) -> Option<String> {
    let mut rest = list;
    while !rest.is_empty() {
        let (key, after) = rest.split_once('=')?;
        let (value, next) = if let Some(quoted) = after.strip_prefix('"') {
            let (v, n) = quoted.split_once('"').unwrap_or((quoted, ""));
            (v, n.strip_prefix(',').unwrap_or(n))
        } else {
            after.split_once(',').unwrap_or((after, ""))
        };
        if key.trim() == name {
            return Some(value.to_owned());
        }
        rest = next;
    }
    None
}

/// A byte range as playlists write one, `LENGTH@START`; with no start, it
/// follows on from `after`.
fn byte_range(text: &str, after: u64) -> Option<Range> {
    let (length, start) = match text.trim().split_once('@') {
        Some((length, start)) => (length, start.trim().parse().ok()?),
        None => (text.trim(), after),
    };
    Some((start, length.trim().parse().ok()?))
}

fn parse_media(text: &str, base: &str) -> Media {
    let mut media = Media::default();
    let mut seq = 0u64;
    let mut seconds = None;
    let mut range: Option<String> = None;
    let mut key = Key::default();
    // Where the last range ended, and in which file.
    let mut ranged: (String, u64) = Default::default();
    for line in text.lines().map(str::trim) {
        if let Some(v) = line.strip_prefix("#EXT-X-TARGETDURATION:") {
            media.target = v.trim().parse().unwrap_or(0.0);
        } else if let Some(v) = line.strip_prefix("#EXT-X-MEDIA-SEQUENCE:") {
            seq = v.trim().parse().unwrap_or(0);
        } else if line.starts_with("#EXT-X-ENDLIST") {
            media.ended = true;
        } else if let Some(v) = line.strip_prefix("#EXTINF:") {
            seconds = Some(v.split(',').next().unwrap_or("").trim().parse().unwrap_or(0.0));
        } else if let Some(v) = line.strip_prefix("#EXT-X-MAP:") {
            media.init = attribute(v, "URI").map(|u| Piece { url: join(base, &u), range: attribute(v, "BYTERANGE").and_then(|r| byte_range(&r, 0)), lock: key.lock(0), ..Piece::default() });
        } else if let Some(v) = line.strip_prefix("#EXT-X-BYTERANGE:") {
            range = Some(v.to_owned());
        } else if let Some(v) = line.strip_prefix("#EXT-X-KEY:") {
            key.read(v, base);
        } else if !line.is_empty() && !line.starts_with('#') {
            let url = join(base, line);
            let range = range.take().and_then(|r| byte_range(&r, if ranged.0 == url { ranged.1 } else { 0 }));
            if let Some((start, length)) = range {
                ranged = (url.clone(), start.saturating_add(length));
            }
            let lock = key.lock(seq);
            media.encrypted |= key.other && lock.is_none();
            media.pieces.push(Piece { url, range, lock, seq, seconds: seconds.take().unwrap_or(media.target) });
            seq += 1;
        }
    }
    media
}

/// The stream a master playlist offers that can be played here: the first
/// whose codecs are AAC or MPEG audio (or unsaid), by its own address or
/// its audio rendition's.
fn variant(text: &str, base: &str) -> Option<String> {
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    let renditions: Vec<(String, String)> = lines
        .iter()
        .filter_map(|l| l.strip_prefix("#EXT-X-MEDIA:"))
        .filter(|a| attribute(a, "TYPE").as_deref() == Some("AUDIO"))
        .filter_map(|a| Some((attribute(a, "GROUP-ID")?, attribute(a, "URI")?)))
        .collect();
    let mut offered = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let Some(attrs) = line.strip_prefix("#EXT-X-STREAM-INF:") else { continue };
        let Some(uri) = lines[i + 1..].iter().find(|l| !l.is_empty() && !l.starts_with('#')) else { continue };
        offered.push((attrs, *uri));
    }
    let playable = |attrs: &str| attribute(attrs, "CODECS").is_none_or(|c| c.contains("mp4a") || c.contains("mp3"));
    let (attrs, uri) = offered.iter().find(|(a, _)| playable(a)).or(offered.first())?;
    let audio = attribute(attrs, "AUDIO").and_then(|group| renditions.iter().find(|(g, _)| *g == group).map(|(_, u)| u.clone()));
    Some(join(base, audio.as_deref().unwrap_or(uri)))
}

/// A piece with its ID3 tags taken off the front, as packed audio carries
/// its timestamps.
fn without_id3(mut bytes: &[u8]) -> &[u8] {
    while bytes.len() >= 10 && &bytes[..3] == b"ID3" {
        let size = bytes[6..10].iter().fold(0usize, |n, b| n << 7 | usize::from(b & 0x7f));
        let whole = 10 + size + if bytes[5] & 0x10 != 0 { 10 } else { 0 };
        bytes = bytes.get(whole..).unwrap_or(&[]);
    }
    bytes
}

/// How the pieces carry their audio.
enum Pieces {
    Ts(Ts),
    Packed,
    Mp4,
}

/// What the first piece is, by its first bytes.
fn sniff(bytes: &[u8], mapped: bool) -> Option<(Pieces, Option<Kind>)> {
    if bytes.first() == Some(&0x47) && bytes.get(188).is_none_or(|b| *b == 0x47) {
        return Some((Pieces::Ts(Ts::default()), None));
    }
    let box_type = bytes.get(4..8).unwrap_or(&[]);
    if mapped || matches!(box_type, b"ftyp" | b"styp" | b"moof" | b"sidx" | b"moov") {
        return Some((Pieces::Mp4, Some(Kind::Mp4)));
    }
    let audio = without_id3(bytes);
    match audio {
        [0xff, b, ..] if b & 0xf6 == 0xf0 => Some((Pieces::Packed, Some(Kind::Adts))),
        [0xff, b, ..] if b & 0xe0 == 0xe0 => Some((Pieces::Packed, Some(Kind::Mpeg))),
        _ => None,
    }
}

/// The audio out of an MPEG transport stream: the first program's first
/// AAC (ADTS) or MPEG audio stream, its PES headers taken off.
#[derive(Default)]
struct Ts {
    pmt: Option<u16>,
    audio: Option<u16>,
    kind: Option<Kind>,
    /// A packet cut by the end of a piece.
    carry: Vec<u8>,
}

impl Ts {
    fn feed(&mut self, data: &[u8], out: &mut Vec<u8>) {
        self.carry.extend_from_slice(data);
        let carry = std::mem::take(&mut self.carry);
        let mut i = 0;
        while carry.len() - i >= 188 {
            if carry[i] != 0x47 {
                i += 1;
                continue;
            }
            self.packet(&carry[i..i + 188], out);
            i += 188;
        }
        self.carry = carry[i..].to_vec();
    }

    fn packet(&mut self, p: &[u8], out: &mut Vec<u8>) {
        let start = p[1] & 0x40 != 0;
        let pid = u16::from(p[1] & 0x1f) << 8 | u16::from(p[2]);
        let control = (p[3] >> 4) & 3;
        let mut at = 4;
        if control & 2 != 0 {
            at += 1 + usize::from(p[4]);
        }
        if control & 1 == 0 || at >= p.len() {
            return;
        }
        let payload = &p[at..];
        if pid == 0 {
            if start {
                self.pat(payload);
            }
        } else if Some(pid) == self.pmt {
            if start {
                self.pmt(payload);
            }
        } else if Some(pid) == self.audio {
            if start {
                if payload.len() < 9 || payload[..3] != [0, 0, 1] {
                    return;
                }
                if let Some(audio) = payload.get(9 + usize::from(payload[8])..) {
                    out.extend_from_slice(audio);
                }
            } else {
                out.extend_from_slice(payload);
            }
        }
    }

    /// A table's body after its pointer and its first three bytes, less
    /// its CRC.
    fn section(payload: &[u8]) -> Option<&[u8]> {
        let pointer = usize::from(*payload.first()?);
        let table = payload.get(1 + pointer..)?;
        let length = usize::from(table.get(1)? & 0x0f) << 8 | usize::from(*table.get(2)?);
        table.get(3..(3 + length).min(table.len()).saturating_sub(4).max(3))
    }

    fn pat(&mut self, payload: &[u8]) {
        let Some(body) = Ts::section(payload) else { return };
        for entry in body.get(5..).unwrap_or(&[]).chunks_exact(4) {
            let program = u16::from(entry[0]) << 8 | u16::from(entry[1]);
            if program != 0 {
                self.pmt = Some(u16::from(entry[2] & 0x1f) << 8 | u16::from(entry[3]));
                return;
            }
        }
    }

    fn pmt(&mut self, payload: &[u8]) {
        if self.audio.is_some() {
            return;
        }
        let Some(body) = Ts::section(payload) else { return };
        let Some(info) = body.get(7..9) else { return };
        let mut i = 9 + (usize::from(info[0] & 0x0f) << 8 | usize::from(info[1]));
        while let Some(s) = body.get(i..i + 5) {
            let pid = u16::from(s[1] & 0x1f) << 8 | u16::from(s[2]);
            let kind = match s[0] {
                0x0f => Some(Kind::Adts),
                0x03 | 0x04 => Some(Kind::Mpeg),
                _ => None,
            };
            if let Some(kind) = kind {
                self.audio = Some(pid);
                self.kind = Some(kind);
                return;
            }
            i += 5 + (usize::from(s[3] & 0x0f) << 8 | usize::from(s[4]));
        }
    }
}

/// A fragment of MP4 with the boxes the reader has no use for between
/// fragments taken out.
fn fragment(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i + 8 <= bytes.len() {
        let size32 = u32::from_be_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]) as usize;
        let size = match size32 {
            0 => bytes.len() - i,
            1 => bytes.get(i + 8..i + 16).map_or(0, |b| u64::from_be_bytes(b.try_into().unwrap_or_default()) as usize),
            n => n,
        };
        if size < 8 || i + size > bytes.len() {
            out.extend_from_slice(&bytes[i..]);
            break;
        }
        if !matches!(&bytes[i + 4..i + 8], b"styp" | b"sidx" | b"prft" | b"emsg" | b"ftyp") {
            out.extend_from_slice(&bytes[i..i + size]);
        }
        i += size;
    }
    out
}

/// The opening piece of fragmented MP4, with a file type box where it has
/// none: the reader wants one first.
fn with_file_type(init: Vec<u8>) -> Vec<u8> {
    if init.get(4..8) == Some(b"ftyp") {
        return init;
    }
    let mut out = vec![0, 0, 0, 16, b'f', b't', b'y', b'p', b'i', b's', b'o', b'6', 0, 0, 0, 0];
    out.extend(init);
    out
}

/// The pieces of a playlist joined, read as one stream.
pub(crate) struct Hls {
    agent: ureq::Agent,
    playlist: String,
    queue: VecDeque<Piece>,
    /// The number of the next piece wanted from a live playlist.
    next: u64,
    /// The number of the first one not had yet, for when it is begun again.
    had: Arc<AtomicU64>,
    live: bool,
    target: f32,
    read_at: Instant,
    /// Since when there has been nothing to give.
    waits: Option<Instant>,
    pieces: Pieces,
    /// The key used last, and its address.
    key: Option<(String, [u8; 16])>,
    buf: Vec<u8>,
    at: usize,
    alive: Alive,
}

impl Hls {
    /// The playlist `response` answered for `url`, joined from the piece
    /// `from` seconds falls in. With the stream: its kind as a file name's
    /// extension, its length (0 for a live one), and where in it the
    /// joined stream begins. A live one begins a few pieces short of its end,
    /// but with none before the first that has not been `had`.
    pub(crate) fn open(url: &str, response: ureq::Response, from: f32, alive: Alive, had: Arc<AtomicU64>) -> Result<(Hls, &'static str, f32, f32), Fault> {
        let none = |why: &str| Fault::Unplayable(why.to_owned());
        let agent = ureq::AgentBuilder::new().timeout_connect(ANSWERS_WITHIN).timeout_read(ANSWERS_WITHIN).build();
        let mut text = read_text(response)?;
        let mut base = url.to_owned();
        if text.contains("#EXT-X-STREAM-INF") {
            let chosen = variant(&text, &base).ok_or_else(|| none("no stream in the playlist that plays here"))?;
            let response = agent.get(&chosen).call()?;
            base = response.get_url().to_owned();
            text = read_text(response)?;
        }
        let media = parse_media(&text, &base);
        if media.encrypted {
            return Err(none("its pieces are for a DRM system's own players"));
        }
        if media.pieces.is_empty() {
            return Err(none("an empty playlist"));
        }
        let live = !media.ended;
        let length = if live { 0.0 } else { media.pieces.iter().map(|p| p.seconds).sum() };
        let (mut first, mut at) = (0, 0.0);
        if live {
            let (count, had) = (media.pieces.len(), had.load(Ordering::SeqCst));
            first = count.saturating_sub(LIVE_BEHIND);
            // (Unless its count has begun again as well.)
            if media.pieces[count - 1].seq + 1 >= had {
                first = first.max(media.pieces.iter().take_while(|p| p.seq < had).count().min(count - 1));
            }
        } else {
            while first + 1 < media.pieces.len() && at + media.pieces[first].seconds <= from {
                at += media.pieces[first].seconds;
                first += 1;
            }
        }
        let mut queue: VecDeque<Piece> = media.pieces[first..].iter().cloned().collect();
        let next = queue.back().map_or(0, |p| p.seq + 1);
        let opening = queue.pop_front().ok_or_else(|| none("an empty playlist"))?;
        let mut hls = Hls { agent, playlist: base, queue, next, had, live, target: media.target.max(1.0), read_at: Instant::now(), waits: None, pieces: Pieces::Packed, key: None, buf: Vec::new(), at: 0, alive };
        // The first piece says what the audio is.
        let bytes = hls.opened(&opening)?;
        let (pieces, kind) = sniff(&bytes, media.init.is_some()).ok_or_else(|| none("pieces of no audio it can read"))?;
        hls.pieces = pieces;
        if let (Some(init), Kind::Mp4) = (&media.init, kind.unwrap_or(Kind::Adts)) {
            let init = hls.opened(init)?;
            hls.buf.extend(with_file_type(init));
        }
        hls.put(&bytes);
        hls.has(opening.seq);
        let kind = match &hls.pieces {
            Pieces::Ts(ts) => ts.kind.ok_or_else(|| none("no audio in its pieces"))?,
            _ => kind.unwrap_or(Kind::Adts),
        };
        eprintln!("player: HLS, {} pieces of {}{}", hls.queue.len() + 1, kind.extension(), if live { ", live" } else { "" });
        Ok((hls, kind.extension(), length, at))
    }

    /// What is in a piece, opened with its key if it is locked.
    fn opened(&mut self, piece: &Piece) -> Result<Vec<u8>, Fault> {
        let none = |why: &str| Fault::Unplayable(why.to_owned());
        let Some(lock) = &piece.lock else { return self.fetch(&piece.url, piece.range) };
        let key = match &self.key {
            Some((address, key)) if *address == lock.key => *key,
            _ => {
                let bytes = match lock.key.strip_prefix("data:") {
                    Some(data) => data.split_once(',').map_or(Vec::new(), |(_, key)| key.into()),
                    None => self.fetch(&lock.key, None)?,
                };
                bytes.try_into().map_err(|_| none("a key of another length"))?
            }
        };
        self.key = Some((lock.key.clone(), key));
        let mut bytes = self.fetch(&piece.url, piece.range)?;
        let open = cbc::Decryptor::<aes::Aes128>::new(&key.into(), &lock.iv.into()).decrypt_padded::<Pkcs7>(&mut bytes);
        let length = open.map_err(|_| none("a piece that its key does not open"))?.len();
        bytes.truncate(length);
        Ok(bytes)
    }

    /// The file at `url`, or the `range` of it.
    fn fetch(&self, url: &str, range: Option<Range>) -> Result<Vec<u8>, Fault> {
        let mut last = Fault::Lost(String::new());
        for _ in 0..PIECE_TRIES {
            let mut request = self.agent.get(url);
            if let Some((start, length)) = range {
                request = request.set("Range", &format!("bytes={start}-{}", start.saturating_add(length.max(1)) - 1));
            }
            match request.call() {
                Ok(response) => {
                    let mut bytes = Vec::new();
                    // A host that sends all of the file is read as far as
                    // the range, what comes before it let go.
                    let whole = response.status() != 206;
                    let mut reader = response.into_reader();
                    let (before, most) = range.map_or((0, PIECE_MOST), |(start, length)| (if whole { start } else { 0 }, length.min(PIECE_MOST)));
                    let passed = std::io::copy(&mut reader.by_ref().take(before), &mut std::io::sink());
                    match passed.and_then(|_| reader.take(most).read_to_end(&mut bytes)) {
                        Ok(_) => return Ok(bytes),
                        Err(e) => last = e.into(),
                    }
                }
                Err(e) => last = e.into(),
            }
        }
        Err(last)
    }

    /// Piece `seq` is there to be read.
    fn has(&self, seq: u64) {
        if self.live && self.alive.get() {
            self.had.store(seq + 1, Ordering::SeqCst);
        }
    }

    /// A piece's audio, onto what is to be read.
    fn put(&mut self, bytes: &[u8]) {
        match &mut self.pieces {
            Pieces::Ts(ts) => ts.feed(bytes, &mut self.buf),
            Pieces::Packed => self.buf.extend_from_slice(without_id3(bytes)),
            Pieces::Mp4 => self.buf.extend(fragment(bytes)),
        }
    }

    /// A live playlist read again, once it may have grown: the pieces new
    /// since it was last read are queued.
    fn refresh(&mut self) {
        let wait = Duration::from_secs_f32((self.target / 2.0).max(1.0));
        while self.read_at.elapsed() < wait {
            if !self.alive.get() {
                return;
            }
            thread::sleep(Duration::from_millis(100));
        }
        self.read_at = Instant::now();
        let text = match self.agent.get(&self.playlist).call().map_err(Fault::from).and_then(read_text) {
            Ok(text) => text,
            Err(e) => return eprintln!("player: HLS playlist: {e}"),
        };
        let media = parse_media(&text, &self.playlist);
        // A playlist that started its count again is joined at its end.
        if media.pieces.last().is_some_and(|p| p.seq + 1 < self.next.saturating_sub(64)) {
            self.next = media.pieces.len().saturating_sub(LIVE_BEHIND) as u64 + media.pieces[0].seq;
        }
        let after = self.next;
        for piece in media.pieces.into_iter().filter(|p| p.seq >= after) {
            self.next = piece.seq + 1;
            self.queue.push_back(piece);
        }
        self.live = !media.ended;
    }
}

fn read_text(response: ureq::Response) -> Result<String, Fault> {
    let mut text = String::new();
    response.into_reader().take(PLAYLIST_MOST).read_to_string(&mut text)?;
    Ok(text)
}

impl Read for Hls {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        loop {
            if self.at < self.buf.len() {
                let n = out.len().min(self.buf.len() - self.at);
                out[..n].copy_from_slice(&self.buf[self.at..self.at + n]);
                self.waits = None;
                self.at += n;
                if self.at == self.buf.len() {
                    self.buf.clear();
                    self.at = 0;
                }
                return Ok(n);
            }
            if !self.alive.get() {
                return Ok(0);
            }
            let waits = self.waits.get_or_insert_with(Instant::now).elapsed();
            if self.live && waits.as_secs_f32() > STILL_FOR.max(self.target * 2.0) {
                return Err(std::io::Error::other("nothing new in a live playlist"));
            }
            if let Some(piece) = self.queue.pop_front() {
                match self.opened(&piece) {
                    Ok(bytes) => {
                        self.put(&bytes);
                        self.has(piece.seq);
                    }
                    // A live stream goes on past a piece it could not have.
                    Err(e) if self.live => eprintln!("player: HLS piece passed over: {e}"),
                    Err(e) => return Err(std::io::Error::other(e)),
                }
                continue;
            }
            if !self.live {
                return Ok(0);
            }
            self.refresh();
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use aes::cipher::BlockModeEncrypt;
    use std::sync::Mutex;

    #[test]
    fn addresses_in_a_playlist_are_read_against_it() {
        let base = "https://example.invalid/live/station/index.m3u8?token=1";
        assert_eq!(join(base, "seg1.ts"), "https://example.invalid/live/station/seg1.ts");
        assert_eq!(join(base, "/other/seg1.ts"), "https://example.invalid/other/seg1.ts");
        assert_eq!(join(base, "//cdn.example.invalid/a.ts"), "https://cdn.example.invalid/a.ts");
        assert_eq!(join(base, "http://example.invalid/x.aac"), "http://example.invalid/x.aac");
        assert_eq!(join("https://example.invalid", "a.ts"), "https://example.invalid/a.ts");
    }

    #[test]
    fn a_media_playlist_names_its_pieces_their_lengths_and_whether_it_ends() {
        let text = "#EXTM3U\n#EXT-X-TARGETDURATION:10\n#EXT-X-MEDIA-SEQUENCE:120\n#EXTINF:9.98,\nseg120.aac\n#EXTINF:10.0,title=\"x, y\"\nseg121.aac\n";
        let media = parse_media(text, "https://example.invalid/a/list.m3u8");
        assert_eq!(media.pieces.len(), 2);
        assert_eq!(media.pieces[1], Piece { url: "https://example.invalid/a/seg121.aac".into(), range: None, lock: None, seq: 121, seconds: 10.0 });
        assert!(!media.ended && !media.encrypted && media.init.is_none());
        let text = "#EXTM3U\n#EXT-X-MAP:URI=\"init.mp4\"\n#EXT-X-KEY:METHOD=NONE\n#EXTINF:6,\na.m4s\n#EXT-X-ENDLIST\n";
        let media = parse_media(text, "https://example.invalid/t/list.m3u8");
        assert!(media.ended && !media.encrypted);
        assert_eq!(media.init, Some(Piece { url: "https://example.invalid/t/init.mp4".into(), ..Piece::default() }));
    }

    /// How each piece of a playlist is locked, its opening one first if it has
    /// one: by the last part of the key's address, and the first block. None
    /// where some of it can't be opened.
    fn locks(lines: &str) -> Option<Vec<Option<(String, u128)>>> {
        let media = parse_media(lines, "https://example.invalid/t/list.m3u8");
        let lock = |piece: &Piece| piece.lock.as_ref().map(|lock| (lock.key.rsplit('/').next().unwrap().to_owned(), u128::from_be_bytes(lock.iv)));
        (!media.encrypted).then(|| media.init.iter().chain(&media.pieces).map(lock).collect())
    }

    #[test]
    fn a_playlist_says_how_each_of_its_pieces_is_locked() {
        // By its number, unless a first block is given; until another key.
        let block = by_chance()[0];
        let text = format!(
            "#EXT-X-MEDIA-SEQUENCE:7\n#EXTINF:6,\na.ts\n#EXT-X-KEY:METHOD=AES-128,URI=\"k1\"\n#EXTINF:6,\nb.ts\n#EXTINF:6,\nc.ts\n#EXT-X-KEY:METHOD=AES-128,URI=\"/k2\",IV=0x0{block:X}\n#EXTINF:6,\nd.ts\n#EXT-X-KEY:METHOD=NONE\n#EXTINF:6,\ne.ts\n"
        );
        let named = |key: &str, iv| Some((key.to_owned(), iv));
        assert_eq!(locks(&text), Some(vec![None, named("k1", 8), named("k1", 9), named("k2", block.into()), None]));
        assert_eq!(parse_media(&text, "https://example.invalid/t/list.m3u8").pieces[1].lock.as_ref().unwrap().key, "https://example.invalid/t/k1");
        // One of full length, in capitals and small letters.
        let block = by_chance();
        let digits: String = block.chunks(2).map(|two| format!("{:X}{:x}", two[0], two[1])).collect();
        let text = format!("#EXT-X-KEY:METHOD=AES-128,URI=\"k\",IV=0x{digits},KEYFORMAT=\"identity\"\n#EXT-X-MAP:URI=\"init.mp4\"\n#EXTINF:6,\na.m4s\n");
        assert_eq!(locks(&text), Some(vec![named("k", u128::from_be_bytes(block)); 2]));
    }

    #[test]
    fn what_only_a_drm_systems_players_can_open_is_told_apart() {
        let piece = "#EXTINF:6,\na.ts\n";
        let theirs = "#EXT-X-KEY:METHOD=SAMPLE-AES,URI=\"skd://k\",KEYFORMAT=\"com.apple.streamingkeydelivery\"\n";
        let ours = "#EXT-X-KEY:METHOD=AES-128,URI=\"k\"\n";
        assert_eq!(locks(&format!("{theirs}{piece}")), None);
        assert_eq!(locks(&format!("#EXT-X-KEY:METHOD=AES-128,URI=\"k\",KEYFORMAT=\"other\"\n{piece}")), None);
        assert_eq!(locks(&format!("#EXT-X-KEY:METHOD=SAMPLE-AES,URI=\"k\"\n{piece}")), None);
        // Two for the same pieces, and one after the other.
        assert_eq!(locks(&format!("{theirs}{ours}{piece}")), Some(vec![Some(("k".into(), 0))]));
        assert_eq!(locks(&format!("{ours}{theirs}{piece}")), Some(vec![Some(("k".into(), 0))]));
        assert_eq!(locks(&format!("{ours}{piece}#EXT-X-KEY:METHOD=SAMPLE-AES,URI=\"k\"\n{piece}")), None);
        assert_eq!(locks(&format!("{theirs}#EXT-X-KEY:METHOD=NONE\n{piece}")), Some(vec![None]));
    }

    #[test]
    fn pieces_that_are_parts_of_one_file_are_told_apart() {
        let text = "#EXT-X-MAP:URI=\"a.mp4\",BYTERANGE=\"800@0\"\n#EXTINF:6,\n#EXT-X-BYTERANGE:1000@800\na.mp4\n#EXTINF:6,\n#EXT-X-BYTERANGE:500\na.mp4\n#EXTINF:6,\nb.mp4\n#EXTINF:6,\n#EXT-X-BYTERANGE:70\nb.mp4\n#EXT-X-ENDLIST\n";
        let media = parse_media(text, "https://example.invalid/t/list.m3u8");
        assert_eq!(media.init, Some(Piece { url: "https://example.invalid/t/a.mp4".into(), range: Some((0, 800)), ..Piece::default() }));
        assert_eq!(media.pieces.iter().map(|p| p.range).collect::<Vec<_>>(), [Some((800, 1000)), Some((1800, 500)), None, Some((0, 70))]);
        assert_eq!(byte_range("x@1", 0), None);
    }

    #[test]
    fn a_master_playlist_offers_the_first_stream_that_plays_here() {
        let text = "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=320000,CODECS=\"ec-3\"\nsurround.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=64000,CODECS=\"mp4a.40.5\"\nlow.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=128000,CODECS=\"mp4a.40.2\"\nhigh.m3u8\n";
        assert_eq!(variant(text, "https://example.invalid/m/master.m3u8").as_deref(), Some("https://example.invalid/m/low.m3u8"));
        let text = "#EXTM3U\n#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"aud\",NAME=\"en\",URI=\"audio/en.m3u8\"\n#EXT-X-STREAM-INF:BANDWIDTH=900000,CODECS=\"avc1.4d401f,mp4a.40.2\",AUDIO=\"aud\"\nvideo.m3u8\n";
        assert_eq!(variant(text, "https://example.invalid/v/master.m3u8").as_deref(), Some("https://example.invalid/v/audio/en.m3u8"));
    }

    #[test]
    fn attributes_are_read_with_their_quotes() {
        let list = "METHOD=AES-128,URI=\"https://example.invalid/k?a=1,b=2\",KEYFORMATVERSIONS=1";
        assert_eq!(attribute(list, "URI").as_deref(), Some("https://example.invalid/k?a=1,b=2"));
        assert_eq!(attribute(list, "KEYFORMATVERSIONS").as_deref(), Some("1"));
        assert_eq!(attribute(list, "KEYFORMAT"), None);
    }

    /// One transport stream packet: `pid`, whether a unit starts in it,
    /// and its payload, padded out with an adaptation field.
    fn packet(pid: u16, start: bool, payload: &[u8]) -> Vec<u8> {
        let mut p = vec![0x47, (if start { 0x40 } else { 0 }) | (pid >> 8) as u8, pid as u8];
        let room = 184 - payload.len();
        if room == 0 {
            p.push(0x10);
        } else {
            p.push(0x30);
            p.push((room - 1) as u8);
            if room > 1 {
                p.push(0);
                p.extend(std::iter::repeat_n(0xff, room - 2));
            }
        }
        p.extend_from_slice(payload);
        assert_eq!(p.len(), 188);
        p
    }

    fn table(id: u8, body: &[u8]) -> Vec<u8> {
        let length = body.len() + 4;
        let mut t = vec![0, id, 0xb0 | (length >> 8) as u8, length as u8];
        t.extend_from_slice(body);
        t.extend([0, 0, 0, 0]);
        t
    }

    #[test]
    fn the_audio_is_taken_out_of_a_transport_stream() {
        // Program 1's map at PID 0x1000; its AAC at 0x101, beside an ID3
        // stream at 0x102 that is passed over.
        let pat = table(0x00, &[0, 1, 0xc1, 0, 0, 0, 1, 0xf0, 0x00]);
        let pmt = table(0x02, &[0, 1, 0xc1, 0, 0, 0xe1, 0x01, 0xf0, 0, 0x15, 0xe1, 0x02, 0xf0, 0, 0x0f, 0xe1, 0x01, 0xf0, 0]);
        let adts = [0xff, 0xf1, 0x50, 0x80, 0x01, 0x7f, 0xfc, 1, 2, 3];
        let mut pes = vec![0, 0, 1, 0xc0, 0, 0, 0x80, 0x80, 5, 0x21, 0, 1, 0, 1];
        pes.extend_from_slice(&adts);
        let mut stream = Vec::new();
        stream.extend(packet(0, true, &pat));
        stream.extend(packet(0x1000, true, &pmt));
        stream.extend(packet(0x102, true, &[0, 0, 1, 0xbd, 0, 0, 0x80, 0x80, 0, 9, 9]));
        stream.extend(packet(0x101, true, &pes));
        stream.extend(packet(0x101, false, &[4, 5, 6]));
        let Some((Pieces::Ts(mut ts), None)) = sniff(&stream, false) else { panic!("a transport stream") };
        let mut out = Vec::new();
        // Cut anywhere, as a piece may be.
        ts.feed(&stream[..300], &mut out);
        ts.feed(&stream[300..], &mut out);
        assert_eq!(ts.kind, Some(Kind::Adts));
        assert_eq!(out, [&adts[..], &[4, 5, 6]].concat());
    }

    #[test]
    fn packed_audio_loses_its_tags_and_fragments_their_spare_boxes() {
        let mut piece = vec![b'I', b'D', b'3', 4, 0, 0, 0, 0, 0, 3, 1, 2, 3];
        piece.extend([0xff, 0xf1, 0x50, 0x80]);
        assert_eq!(without_id3(&piece), [0xff, 0xf1, 0x50, 0x80]);
        assert!(matches!(sniff(&piece, false), Some((Pieces::Packed, Some(Kind::Adts)))));
        assert!(matches!(sniff(&[0xff, 0xfb, 0x90, 0x00], false), Some((Pieces::Packed, Some(Kind::Mpeg)))));
        assert!(sniff(b"<html>", false).is_none());
        let boxed = |kind: &[u8; 4], body: &[u8]| [&((8 + body.len()) as u32).to_be_bytes()[..], kind, body].concat();
        let piece = [boxed(b"styp", b"msdh"), boxed(b"moof", b"m"), boxed(b"mdat", b"audio")].concat();
        assert!(matches!(sniff(&piece, false), Some((Pieces::Mp4, Some(Kind::Mp4)))));
        assert_eq!(fragment(&piece), [boxed(b"moof", b"m"), boxed(b"mdat", b"audio")].concat());
        assert_eq!(&with_file_type(boxed(b"moov", b""))[4..8], b"ftyp");
    }

    /// A second of silence, as MP3.
    fn quiet() -> Vec<u8> {
        let mut frame = vec![0; 417];
        frame[..4].copy_from_slice(&[0xff, 0xfb, 0x90, 0x00]);
        frame.repeat(38)
    }

    /// A station on this computer: its playlist names two pieces of a second
    /// at first, and one more each time it is read, until there are `most`.
    pub(crate) fn station(most: usize) -> String {
        station_asked(most, 1, usize::MAX).0
    }

    /// The same, of so many pieces more than `named` at first, which says
    /// nothing the first time it is asked for piece `mute`. With the pieces it
    /// has been asked for.
    fn station_asked(most: usize, mut named: usize, mut mute: usize) -> (String, Arc<Mutex<Vec<usize>>>) {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/live.m3u8", listener.local_addr().unwrap());
        let pieces: Arc<Mutex<Vec<usize>>> = Arc::default();
        let asked_for = pieces.clone();
        thread::spawn(move || {
            let mut kept = Vec::new();
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
                let Some(Ok(asked)) = lines.next() else { continue };
                while lines.next().is_some_and(|line| line.is_ok_and(|line| !line.is_empty())) {}
                let body = if asked.contains("live.m3u8") {
                    named = (named + 1).min(most);
                    let pieces: String = (0..named).map(|n| format!("#EXTINF:1,\n{n}.mp3\n")).collect();
                    format!("#EXTM3U\n#EXT-X-TARGETDURATION:1\n#EXT-X-MEDIA-SEQUENCE:0\n{pieces}").into_bytes()
                } else {
                    let piece = asked.split(['/', '.']).nth(1).and_then(|n| n.parse().ok()).unwrap();
                    asked_for.lock().unwrap().push(piece);
                    if piece == mute {
                        mute = usize::MAX;
                        kept.push(stream);
                        continue;
                    }
                    quiet()
                };
                let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = stream.write_all(head.as_bytes()).and_then(|_| stream.write_all(&body));
            }
        });
        (url, pieces)
    }

    /// Sixteen letters by chance, for a key: none stands in the code, not
    /// even for a test.
    fn by_chance() -> [u8; 16] {
        use std::hash::{BuildHasher, RandomState};
        std::array::from_fn(|_| b'a' + (RandomState::new().hash_one(()) % 26) as u8)
    }

    fn locked(plain: &[u8], key: &[u8; 16], iv: u128) -> Vec<u8> {
        let mut bytes = [plain, &[0; 16]].concat();
        let length = cbc::Encryptor::<aes::Aes128>::new(&(*key).into(), &iv.to_be_bytes().into()).encrypt_padded::<Pkcs7>(&mut bytes, plain.len()).unwrap().len();
        bytes.truncate(length);
        bytes
    }

    /// Serves files by their names, and tells which it has been asked for.
    fn files(files: Vec<(&'static str, Vec<u8>)>) -> (String, Arc<Mutex<Vec<String>>>) {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/list.m3u8", listener.local_addr().unwrap());
        let asked: Arc<Mutex<Vec<String>>> = Arc::default();
        let asked_for = asked.clone();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
                let Some(Ok(line)) = lines.next() else { continue };
                while lines.next().is_some_and(|line| line.is_ok_and(|line| !line.is_empty())) {}
                let name = line.split(['/', ' ']).nth(2).unwrap().to_owned();
                let body = files.iter().find(|(file, _)| *file == name).map(|(_, body)| body.as_slice());
                let head = format!("HTTP/1.1 {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", if body.is_some() { "200 OK" } else { "404 Not Found" }, body.map_or(0, <[u8]>::len));
                // Before it is served: a test goes on as soon as it has the last.
                asked_for.lock().unwrap().push(name);
                let _ = stream.write_all(head.as_bytes()).and_then(|_| stream.write_all(body.unwrap_or(&[])));
            }
        });
        (url, asked)
    }

    #[test]
    fn locked_pieces_are_opened_with_the_keys_the_playlist_names() {
        let (one, two) = (by_chance(), by_chance());
        // The number of the first piece, and the block one is locked from.
        let (first, block) = (u128::from(by_chance()[0]), u128::from_be_bytes(by_chance()));
        // A frame that tells the pieces apart, of a length that is no
        // multiple of a block's.
        let piece = |mark: u8| {
            let mut bytes = quiet();
            bytes[100] = mark;
            bytes.push(mark);
            bytes
        };
        let list = format!(
            "#EXTM3U\n#EXT-X-TARGETDURATION:1\n#EXT-X-MEDIA-SEQUENCE:{first}\n#EXT-X-KEY:METHOD=AES-128,URI=\"one\"\n#EXTINF:1,\na\n#EXTINF:1,\nb\n#EXT-X-KEY:METHOD=AES-128,URI=\"two\",IV={block:#x}\n#EXTINF:1,\nc\n#EXT-X-KEY:METHOD=NONE\n#EXTINF:1,\nd\n#EXT-X-KEY:METHOD=AES-128,URI=\"data:text/plain,{}\",IV={first:#x}\n#EXTINF:1,\ne\n#EXT-X-ENDLIST\n",
            str::from_utf8(&one).unwrap()
        );
        let (url, asked) = files(vec![
            ("list.m3u8", list.into()),
            ("one", one.to_vec()),
            ("two", two.to_vec()),
            ("a", locked(&piece(1), &one, first)),
            ("b", locked(&piece(2), &one, first + 1)),
            ("c", locked(&piece(3), &two, block)),
            ("d", piece(4)),
            ("e", locked(&piece(5), &one, first)),
        ]);
        let mut hls = open(&url, &Arc::default());
        let mut bytes = Vec::new();
        hls.read_to_end(&mut bytes).unwrap();
        assert!(bytes == (1..=5).flat_map(piece).collect::<Vec<_>>());
        assert_eq!(asked.lock().unwrap()[..], ["list.m3u8", "one", "a", "b", "two", "c", "d", "e"], "each key once");
    }

    #[test]
    fn a_lock_that_does_not_open_is_said() {
        let (key, block) = (by_chance(), u128::from_be_bytes(by_chance()));
        let list = format!("#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=\"key\",IV={block:#x}\n#EXTINF:1,\na\n#EXT-X-ENDLIST\n");
        let why = |named: Vec<(&'static str, Vec<u8>)>| {
            let (url, _) = files([vec![("list.m3u8", list.clone().into())], named].concat());
            let response = ureq::get(&url).call().unwrap();
            match Hls::open(&url, response, 0.0, Alive::always(), Arc::default()) {
                Err(Fault::Unplayable(why)) => why,
                Err(Fault::Gone(_)) => "gone".to_owned(),
                _ => panic!("it opens"),
            }
        };
        let piece = locked(&quiet(), &key, block);
        assert_eq!(why(vec![("a", piece.clone())]), "gone");
        assert_eq!(why(vec![("a", piece.clone()), ("key", key[..15].to_vec())]), "a key of another length");
        assert_eq!(why(vec![("a", piece[..100].to_vec()), ("key", key.to_vec())]), "a piece that its key does not open");
    }

    fn open(url: &str, had: &Arc<AtomicU64>) -> Hls {
        let response = ureq::get(url).call().unwrap();
        Hls::open(url, response, 0.0, Alive::always(), had.clone()).unwrap().0
    }

    #[test]
    fn a_live_playlist_begun_again_goes_on_with_the_first_piece_not_had() {
        // It has ten, and one more each time it is read.
        let (url, asked) = station_asked(40, 9, usize::MAX);
        let had = Arc::default();
        let mut hls = open(&url, &had);
        let mut two = vec![0; 2 * quiet().len()];
        hls.read_exact(&mut two).unwrap();
        assert_eq!(asked.lock().unwrap()[..], [7, 8]);
        // Cut off, and there again soon after.
        drop(hls);
        open(&url, &had);
        assert_eq!(asked.lock().unwrap()[..], [7, 8, 9]);
        // Long after, it begins as near to its end as ever.
        for _ in 0..6 {
            ureq::get(&url).call().unwrap();
        }
        open(&url, &had);
        assert_eq!(asked.lock().unwrap()[3..], [15]);
        // Its count has begun again meanwhile.
        had.store(500, Ordering::SeqCst);
        open(&url, &had);
        assert_eq!(asked.lock().unwrap()[4..], [16]);
        // With nothing new, only the last piece comes twice.
        let (url, asked) = station_asked(10, 9, usize::MAX);
        had.store(10, Ordering::SeqCst);
        open(&url, &had);
        assert_eq!(asked.lock().unwrap()[..], [9]);
    }

    #[test]
    fn a_piece_that_does_not_come_is_asked_for_by_another_connection() {
        let (url, asked) = station_asked(4, 1, 1);
        let mut hls = open(&url, &Arc::default());
        let mut bytes = Vec::new();
        assert!(hls.read_to_end(&mut bytes).is_err());
        assert_eq!(bytes.len(), 4 * quiet().len());
        assert_eq!(asked.lock().unwrap()[..], [0, 1, 1, 2, 3]);
    }

    #[test]
    fn a_live_playlist_that_stands_still_has_failed() {
        let mut hls = open(&station(3), &Arc::default());
        let mut bytes = Vec::new();
        assert!(hls.read_to_end(&mut bytes).is_err());
        assert_eq!(bytes.len(), 3 * quiet().len(), "each piece that it had");
    }

    /// Played from a real playlist, for a check by hand: the address in
    /// `SONORA_HLS_URL` (an HLS stream made with ffmpeg and served on this
    /// computer, say) is opened and read.
    #[test]
    #[ignore]
    fn a_playlist_from_the_environment_is_joined() {
        let Ok(url) = std::env::var("SONORA_HLS_URL") else { return };
        let from: f32 = std::env::var("SONORA_HLS_FROM").ok().and_then(|s| s.parse().ok()).unwrap_or(0.0);
        let response = ureq::get(&url).call().unwrap();
        let (mut hls, extension, length, at) = Hls::open(&url, response, from, Alive::always(), Arc::default()).unwrap();
        let mut bytes = Vec::new();
        hls.by_ref().take(1 << 20).read_to_end(&mut bytes).unwrap();
        eprintln!("{extension}, {length} s, begins at {at} s, {} bytes read", bytes.len());
        assert!(!bytes.is_empty());
    }
}
