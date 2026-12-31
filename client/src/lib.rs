// SPDX-License-Identifier: AGPL-3.0-only

//! The link to a Sonora backend: its WebSocket for live state, HTTP for
//! commands and lists, and cover art decoded off the main thread.
//!
//! Everything arrives on one channel as `sonora_ui::model::Event`. A wake
//! function supplied by the host is called after each event is queued, so
//! a main loop that sleeps in `poll` can be woken.

mod commands;
pub mod host;
mod lrclib;

use std::io::Read;
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use sonora_ui::image::Image;
use sonora_ui::model::{Event, Failure, PlaybackError, Request, State, Zone, NOT_REACHED, NO_ANSWER};
use tungstenite::stream::MaybeTlsStream;
use tungstenite::Message;

/// The backend asks a speaker three times before it says that there is no
/// answer, and the longest it waits for one is half a minute each time. What
/// became of a command is for it to say: this is only for a backend that
/// says nothing at all.
const COMMAND_TIMEOUT: Duration = Duration::from_secs(120);
/// Some lists take the speakers most of a minute.
const FETCH_TIMEOUT: Duration = Duration::from_secs(65);
const ART_TIMEOUT: Duration = Duration::from_secs(15);
const ART_LIMIT: u64 = 12 * 1024 * 1024;
/// How long a connection waits for the next picture. One kept for longer may
/// be gone without a word, and a picture asked for over it would wait its
/// whole time in vain.
const LINE_KEPT: Duration = Duration::from_secs(10);
/// The backend pings every 20 seconds; this much silence means the link
/// is dead, as it is after the player has slept.
const STREAM_SILENCE: Duration = Duration::from_secs(50);
const STREAM_POLL: Duration = Duration::from_secs(2);
const RETRY_FIRST: Duration = Duration::from_millis(500);
const RETRY_MAX: Duration = Duration::from_secs(8);
/// As many as a browser has for one address: a room that is slow to answer
/// leaves some for the others.
const FETCH_THREADS: usize = 6;
/// Pictures come on threads of their own, so a list page never waits
/// behind a row of covers.
const ART_THREADS: usize = 4;
/// Thumbnails already decoded, kept for when a row comes back into view.
const ART_KEPT: usize = 160;

use commands::Commands;

type Wake = Arc<dyn Fn() + Send + Sync>;

pub struct Client {
    commands: Commands,
    fetches: Sender<Request>,
    arts: Sender<Request>,
    lyrics: Sender<(u64, sonora_ui::lyrics::Song)>,
    pub events: Receiver<Event>,
    kick: Arc<AtomicBool>,
    lines: Arc<Lines>,
}

#[derive(Clone)]
struct Out {
    events: Sender<Event>,
    wake: Wake,
}

impl Out {
    fn send(&self, event: Event) {
        if self.events.send(event).is_ok() {
            (self.wake)();
        }
    }
}

impl Client {
    /// Start talking to the backend at `base`, such as
    /// `http://127.0.0.1:50205`.
    pub fn start(base: &str, wake: impl Fn() + Send + Sync + 'static) -> Client {
        let base = base.trim_end_matches('/').to_owned();
        let (events, inbox) = channel();
        let out = Out { events, wake: Arc::new(wake) };
        let kick = Arc::new(AtomicBool::new(false));

        let commands = {
            let (base, out) = (base.clone(), out.clone());
            Commands::start(move |request| command(&base, request, &out))
        };

        let (fetches, fetch_queue) = channel::<Request>();
        let fetch_queue = Arc::new(Mutex::new(fetch_queue));
        for _ in 0..FETCH_THREADS {
            let (base, out, queue) = (base.clone(), out.clone(), fetch_queue.clone());
            thread::spawn(move || loop {
                let request = match queue.lock().unwrap().recv() {
                    Ok(request) => request,
                    Err(_) => return,
                };
                run_fetch(&base, request, &out);
            });
        }

        let (arts, art_queue) = channel::<Request>();
        let art_queue = Arc::new(Mutex::new(art_queue));
        let kept: Arc<Mutex<Vec<(String, Arc<Image>)>>> = Arc::new(Mutex::new(Vec::new()));
        let lines = Arc::new(Lines::default());
        for _ in 0..ART_THREADS {
            let (base, out, queue, kept, lines) = (base.clone(), out.clone(), art_queue.clone(), kept.clone(), lines.clone());
            thread::spawn(move || loop {
                let request = match queue.lock().unwrap().recv() {
                    Ok(request) => request,
                    Err(_) => return,
                };
                if let Request::Art { id, path, size, square } = request {
                    let image = art(&lines, &base, &path, size, square, &kept);
                    out.send(Event::Art { id, image });
                }
            });
        }

        {
            let (base, out, kick) = (base.clone(), out.clone(), kick.clone());
            thread::spawn(move || run_stream(&base, out, kick));
        }

        let (lyrics, lyrics_queue) = channel();
        {
            let out = out.clone();
            thread::spawn(move || {
                lrclib::run(lyrics_queue, |token, answer| out.send(Event::Reply { token, result: Ok(sonora_ui::lyrics::encode(&answer)) }))
            });
        }

        Client { commands, fetches, arts, lyrics, events: inbox, kick, lines }
    }

    pub fn send(&self, request: Request) {
        let _ = match request {
            Request::Post { .. } | Request::Delete { .. } | Request::Put { .. } => {
                self.commands.send(request);
                Ok(())
            }
            Request::Get { .. } | Request::PostFor { .. } | Request::PutFor { .. } | Request::DeleteFor { .. } => self.fetches.send(request),
            Request::Art { .. } => self.arts.send(request),
            Request::Lyrics { token, song } => {
                let _ = self.lyrics.send((token, song));
                Ok(())
            }
        };
    }

    /// Drop the event stream and connect again at once. Call after the
    /// machine wakes from sleep, when the old connection is dead but has
    /// not noticed. The ones that pictures came over are dead as well.
    pub fn reconnect(&self) {
        self.kick.store(true, Ordering::Relaxed);
        self.lines.let_go();
    }
}

/// Makes a connection for one request. A request that changes something needs
/// one of its own: the backend closes a connection it has heard nothing on
/// for five seconds, and what is sent over it at that very moment is lost
/// and can't be sent twice. To the backend it takes less than a millisecond.
fn agent(timeout: Duration) -> ureq::Agent {
    ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(4)).timeout(timeout).build()
}

/// The connections pictures come over, kept for the next one. Most of a
/// page's pictures are one service's, and connecting to it can take as long
/// as the picture itself.
#[derive(Default)]
struct Lines(Mutex<Option<(ureq::Agent, Instant)>>);

impl Lines {
    fn agent(&self) -> ureq::Agent {
        let mut kept = self.0.lock().unwrap();
        let agent = match kept.take() {
            Some((agent, asked)) if asked.elapsed() < LINE_KEPT => agent,
            _ => ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(4)).timeout(ART_TIMEOUT).max_idle_connections_per_host(ART_THREADS).build(),
        };
        *kept = Some((agent.clone(), Instant::now()));
        agent
    }

    fn let_go(&self) {
        *self.0.lock().unwrap() = None;
    }
}

/// What the backend said of a failed request to `path`.
fn failure(path: &str, error: ureq::Error) -> Failure {
    match error {
        ureq::Error::Status(code, response) => Failure::answer(path, code, &response.into_string().unwrap_or_default()),
        ureq::Error::Transport(transport) => {
            log(&format!("nothing came back: {transport}"));
            Failure::unanswered(path, no_answer(&transport))
        }
    }
}

/// Why nothing came back: the time for it ran out, or the backend is not
/// there. The library's own words for it, which name the address, are not
/// for the screen.
fn no_answer(error: &(dyn std::error::Error + 'static)) -> &'static str {
    let late = |e: &&(dyn std::error::Error + 'static)| e.downcast_ref::<std::io::Error>().is_some_and(|io| matches!(io.kind(), std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock));
    match std::iter::successors(Some(error), |e| e.source()).find(late) {
        Some(_) => NO_ANSWER,
        None => NOT_REACHED,
    }
}

/// The whole of an answer, or why it stopped coming.
fn read(response: ureq::Response) -> Result<String, String> {
    response.into_string().map_err(|e| no_answer(&e).to_owned())
}

/// A short reason for a failed request, from the backend's own words
/// where it gave any.
fn reason(error: ureq::Error) -> String {
    failure("", error).message
}

/// The answer to a request whose answer is wanted, as `Event::Reply`. A
/// failure is told whole first, as `Event::Failed`, and then its words.
fn answer(out: &Out, token: u64, path: &str, body: &str, sent: Result<ureq::Response, ureq::Error>) {
    let result = match sent {
        Ok(response) => read(response),
        Err(error) => {
            let failed = Failure { token: Some(token), ..failure(path, error).with_body(body) };
            let words = failed.message.clone();
            out.send(Event::Failed(failed));
            Err(words)
        }
    };
    out.send(Event::Reply { token, result });
}

/// Send a command. Its answer is of interest only if it failed, except for
/// a level and a mute, which the app shows before the speaker has taken them,
/// and for music, which may have more to come after it.
fn command(base: &str, request: Request, out: &Out) {
    let agent = agent(COMMAND_TIMEOUT);
    let (path, body, result) = match request {
        Request::Post { path, body } => {
            let request = agent.post(&format!("{base}{path}"));
            let result = if body.is_empty() { request.call() } else { request.set("Content-Type", "application/json").send_string(&body) };
            (path, body, result)
        }
        Request::Delete { path } => {
            let result = agent.delete(&format!("{base}{path}")).call();
            (path, String::new(), result)
        }
        Request::Put { path, body } => {
            let result = agent.put(&format!("{base}{path}")).set("Content-Type", "application/json").send_string(&body);
            (path, body, result)
        }
        _ => return,
    };
    let taken = result.is_ok();
    let failed = result.err().map(|error| failure(&path, error).with_body(&body));
    if ["/volume", "/mute", "/source"].iter().any(|what| path.ends_with(what)) {
        out.send(Event::Answered { path, body, taken });
    }
    if let Some(failed) = failed {
        out.send(Event::Failed(failed));
    }
}

fn run_fetch(base: &str, request: Request, out: &Out) {
    match request {
        Request::Get { token, path } => {
            let result = agent(FETCH_TIMEOUT)
                .get(&format!("{base}{path}"))
                .call()
                .map_err(reason)
                .and_then(read);
            out.send(Event::Reply { token, result });
        }
        Request::DeleteFor { token, path, body } => {
            let sent = agent(COMMAND_TIMEOUT).delete(&format!("{base}{path}")).set("Content-Type", "application/json").send_string(&body);
            answer(out, token, &path, &body, sent);
        }
        Request::PostFor { token, path, body } => {
            let request = agent(COMMAND_TIMEOUT).post(&format!("{base}{path}"));
            let sent = if body.is_empty() { request.call() } else { request.set("Content-Type", "application/json").send_string(&body) };
            answer(out, token, &path, &body, sent);
        }
        Request::PutFor { token, path, body } => {
            let sent = agent(COMMAND_TIMEOUT).put(&format!("{base}{path}")).set("Content-Type", "application/json").send_string(&body);
            answer(out, token, &path, &body, sent);
        }
        _ => {}
    }
}

/// The picture at an `/api/art` path, `size` pixels square at most. It
/// comes through the backend, which shrinks it to the size asked for, keeps
/// it, and asks a service for a larger copy of a cover it names too small.
/// A provider's picture the backend will not fetch (it fetches only the
/// ones it knows, the playing songs' among them) is fetched from the
/// provider, as Sonora's pages fetch it in the browser.
fn art(lines: &Lines, base: &str, path: &str, size: u32, square: bool, kept: &Mutex<Vec<(String, Arc<Image>)>>) -> Option<Image> {
    let key = format!("{size} {square} {path}");
    if let Some((_, image)) = kept.lock().unwrap().iter().find(|(k, _)| *k == key) {
        return Some(Image { w: image.w, h: image.h, rgba: image.rgba.clone() });
    }
    let image = match provider_url(path) {
        Some(url) => fetch_art(lines, &format!("{base}{path}"), size, square).or_else(|| fetch_art(lines, &url, size, square)),
        None => fetch_art(lines, &format!("{base}{path}"), size, square),
    }?;
    let mut kept = kept.lock().unwrap();
    kept.push((key, Arc::new(Image { w: image.w, h: image.h, rgba: image.rgba.clone() })));
    if kept.len() > ART_KEPT {
        kept.remove(0);
    }
    Some(image)
}

/// The provider's address in an `/api/art?u=...` path, when it is a
/// provider's and not a speaker's (port 1400) or the backend's own.
fn provider_url(path: &str) -> Option<String> {
    let query = path.strip_prefix("/api/art?")?;
    let u = query.split('&').find_map(|pair| pair.strip_prefix("u="))?;
    let url = percent_decode(u)?;
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))?;
    let host = rest.split(['/', '?']).next().unwrap_or("");
    (!host.ends_with(":1400") && !host.is_empty()).then_some(url)
}

fn percent_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                out.push(u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..i + 3]).ok()?, 16).ok()?);
                i += 3;
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

fn fetch_art(lines: &Lines, url: &str, size: u32, square: bool) -> Option<Image> {
    let started = Instant::now();
    let response = match lines.agent().get(url).call() {
        Ok(response) => response,
        Err(error) => {
            log(&format!("art not fetched after {:.1} s: {}", started.elapsed().as_secs_f32(), reason(error)));
            return None;
        }
    };
    let mut bytes = Vec::new();
    response.into_reader().take(ART_LIMIT).read_to_end(&mut bytes).ok()?;
    let fetched = started.elapsed().as_secs_f32();
    let image = decode_art(&bytes, size, square);
    if image.is_none() {
        log(&format!("art not decoded: {} bytes", bytes.len()));
    } else {
        log(&format!("art in {:.2} s ({fetched:.2} s fetching, {} KB): {}", started.elapsed().as_secs_f32(), bytes.len() / 1024, url.split('?').next().unwrap_or("")));
    }
    image
}

/// Say something on stderr when `SONORA_DEBUG` is set.
fn log(message: &str) {
    if std::env::var_os("SONORA_DEBUG").is_some() {
        eprintln!("client: {message}");
    }
}

/// Decode a picture and shrink it to fit a square of `size` pixels. With
/// `square`, one that is not square loses what is outside its middle.
pub fn decode_art(bytes: &[u8], size: u32, square: bool) -> Option<Image> {
    // A service's logo may be a drawing rather than a picture.
    if is_svg(bytes) {
        return draw_svg(bytes, size);
    }
    let mut decoded = image::load_from_memory(bytes).ok()?;
    let (w, h) = (decoded.width(), decoded.height());
    if square && w != h {
        let side = w.min(h);
        decoded = decoded.crop_imm((w - side) / 2, (h - side) / 2, side, side);
    }
    // While it is shrunk, a color counts by how opaque it is: what is clear
    // is often stored as black, which would darken the edges.
    if decoded.color().has_alpha() {
        let mut rgba = decoded.into_rgba8();
        for px in rgba.pixels_mut() {
            let a = u32::from(px[3]);
            for c in &mut px.0[..3] {
                *c = ((u32::from(*c) * a + 127) / 255) as u8;
            }
        }
        decoded = rgba.into();
    }
    let small = if decoded.width() > size || decoded.height() > size { decoded.thumbnail(size, size) } else { decoded };
    let rgba = small.into_rgba8();
    Some(plain(rgba.width(), rgba.height(), rgba.into_raw()))
}

/// A picture whose colors are multiplied by how opaque they are, with the
/// plain ones the screen wants. The screen reads between points, so a clear
/// one beside others takes their color: its own would show at the edge.
fn plain(w: u32, h: u32, mut rgba: Vec<u8>) -> Image {
    for px in rgba.chunks_exact_mut(4) {
        let a = px[3] as u32;
        if a > 0 && a < 255 {
            for c in 0..3 {
                px[c] = ((px[c] as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
    let (wide, high) = (w as usize, h as usize);
    for i in 0..wide * high {
        if rgba[i * 4 + 3] != 0 {
            continue;
        }
        let (x, y) = (i % wide, i / wide);
        let (mut sum, mut opaque) = ([0u32; 3], 0u32);
        for ny in y.saturating_sub(1)..(y + 2).min(high) {
            for nx in x.saturating_sub(1)..(x + 2).min(wide) {
                let beside = &rgba[(ny * wide + nx) * 4..][..4];
                let a = u32::from(beside[3]);
                (0..3).for_each(|c| sum[c] += u32::from(beside[c]) * a);
                opaque += a;
            }
        }
        if opaque > 0 {
            (0..3).for_each(|c| rgba[i * 4 + c] = (sum[c] / opaque) as u8);
        }
    }
    Image { w, h, rgba }
}

fn is_svg(bytes: &[u8]) -> bool {
    let head = &bytes[..bytes.len().min(512)];
    let text = String::from_utf8_lossy(head);
    let text = text.trim_start_matches('\u{feff}').trim_start();
    text.starts_with("<svg") || (text.starts_with("<?xml") && text.contains("<svg"))
}

/// An SVG drawn to fit `size` pixels a side, its shape kept, with its
/// transparency (a logo sits on the ground).
fn draw_svg(bytes: &[u8], size: u32) -> Option<Image> {
    let tree = resvg::usvg::Tree::from_data(bytes, &resvg::usvg::Options::default(), &resvg::usvg::Resolvers::default()).ok()?;
    let (w, h) = (tree.size().width(), tree.size().height());
    let scale = size as f32 / w.max(h);
    let (pw, ph) = (((w * scale).round() as u32).max(1), ((h * scale).round() as u32).max(1));
    let mut pixmap = resvg::tiny_skia::Pixmap::new(pw, ph)?;
    resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    // tiny-skia keeps its colors multiplied by their alpha.
    Some(plain(pw, ph, pixmap.take()))
}

/// One message from the backend's event stream, as an event for the app.
pub fn parse_message(text: &str) -> Option<Event> {
    let mut value: serde_json::Value = serde_json::from_str(text).ok()?;
    let kind = value.get("type")?.as_str()?.to_owned();
    let text_of = |value: &serde_json::Value, key: &str| value.get(key).and_then(|v| v.as_str()).unwrap_or("").to_owned();
    match kind.as_str() {
        "snapshot" => {
            let state: State = match serde_json::from_value(value.get_mut("data")?.take()) {
                Ok(state) => state,
                Err(e) => {
                    // A snapshot that does not parse leaves the app without
                    // its households; say why.
                    eprintln!("snapshot not read: {e}");
                    return None;
                }
            };
            Some(Event::Snapshot(Box::new(state)))
        }
        "zone" => {
            let zone: Zone = serde_json::from_value(value.get_mut("data")?.take()).ok()?;
            Some(Event::Zone(Box::new(zone)))
        }
        "playbackError" => {
            Some(Event::PlaybackError(PlaybackError {
                room: text_of(&value, "room"),
                title: text_of(&value, "title"),
                service: text_of(&value, "service"),
                host: text_of(&value, "host"),
                status: text_of(&value, "status"),
                service_text: text_of(&value, "service_text"),
            }))
        }
        "sceneQuiet" => Some(Event::SceneQuiet {
            key: text_of(&value, "key"),
            name: text_of(&value, "name"),
            over: value.get("over").and_then(|v| v.as_bool()).unwrap_or(false),
        }),
        "queue" | "favorites" | "playlists" | "radio" | "alarms" | "sleep" | "scenes" | "services" | "library" | "softwareUpdate" => Some(Event::Notice { kind, zone: text_of(&value, "zone") }),
        _ => None,
    }
}

fn run_stream(base: &str, out: Out, kick: Arc<AtomicBool>) {
    let url = format!("{}/ws", base.replacen("http", "ws", 1));
    let mut retry = RETRY_FIRST;
    loop {
        kick.store(false, Ordering::Relaxed);
        if let Ok((mut socket, _)) = tungstenite::connect(&url) {
            if let MaybeTlsStream::Plain(stream) = socket.get_ref() {
                let stream: &TcpStream = stream;
                let _ = stream.set_read_timeout(Some(STREAM_POLL));
            }
            out.send(Event::Online(true));
            retry = RETRY_FIRST;
            let mut heard = Instant::now();
            loop {
                if kick.load(Ordering::Relaxed) || heard.elapsed() > STREAM_SILENCE {
                    break;
                }
                match socket.read() {
                    Ok(Message::Text(text)) => {
                        heard = Instant::now();
                        if let Some(event) = parse_message(&text) {
                            out.send(event);
                        }
                    }
                    Ok(Message::Close(_)) => break,
                    Ok(_) => {
                        // A ping: the reply goes out on the next flush.
                        heard = Instant::now();
                        let _ = socket.flush();
                    }
                    Err(tungstenite::Error::Io(error)) if matches!(error.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
                    Err(_) => break,
                }
            }
            out.send(Event::Online(false));
        }
        // Wait before trying again, but not if the host just asked.
        let until = Instant::now() + retry;
        while Instant::now() < until && !kick.load(Ordering::Relaxed) {
            thread::sleep(Duration::from_millis(100));
        }
        retry = (retry * 2).min(RETRY_MAX);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_providers_picture_is_fetched_from_the_provider_and_a_speakers_from_the_backend() {
        assert_eq!(provider_url("/api/art?u=https%3A%2F%2Fimages.example.com%2Fa.jpg%3Fw%3D60&s=64").as_deref(), Some("https://images.example.com/a.jpg?w=60"));
        assert_eq!(provider_url("/api/art?u=http%3A%2F%2F10.0.0.9%3A1400%2Fgetaa%3Fs%3D1&s=64"), None);
        assert_eq!(provider_url("/api/zones/x"), None);
    }

    #[test]
    fn a_request_nobody_answers_says_so_without_the_address() {
        // One that takes the call and says nothing, and one that is gone.
        let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/api/zones/RINCON_X/volume", silent.local_addr().unwrap());
        let ask = |url: &str| failure("/api/zones/RINCON_X/volume", agent(Duration::from_millis(200)).post(url).send_string("{}").unwrap_err());
        assert_eq!(ask(&url), Failure { path: "/api/zones/RINCON_X/volume".into(), message: NO_ANSWER.into(), ..Default::default() });
        drop(silent);
        assert_eq!(ask(&url).message, NOT_REACHED);
    }

    #[test]
    fn the_app_hears_whether_a_level_a_mute_or_music_was_taken() {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", server.local_addr().unwrap());
        let speaking = thread::spawn(move || {
            for status in ["200 OK", "504 Gateway Timeout", "200 OK", "200 OK", "200 OK"] {
                let (mut stream, _) = server.accept().unwrap();
                let _ = stream.read(&mut [0; 1024]);
                std::io::Write::write_all(&mut stream, format!("HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: 27\r\n\r\n{{\"error\": \"speaker_silent\"}}").as_bytes()).unwrap();
            }
        });
        let (events, heard) = channel();
        let out = Out { events, wake: Arc::new(|| {}) };
        let ask = |path: &str| {
            command(&base, Request::Post { path: path.into(), body: "{\"level\":9}".into() }, &out);
            heard.try_iter().collect::<Vec<Event>>()
        };
        let volume = "/api/zones/RINCON_X/volume";
        assert!(matches!(&ask(volume)[..], [Event::Answered { path, body, taken: true }] if path == volume && body == "{\"level\":9}"));
        assert!(matches!(&ask(volume)[..], [Event::Answered { taken: false, .. }, Event::Failed(f)] if f.message == NO_ANSWER && f.status == 504));
        assert!(matches!(&ask("/api/zones/RINCON_X/mute")[..], [Event::Answered { taken: true, .. }]));
        assert!(matches!(&ask("/api/zones/RINCON_X/source")[..], [Event::Answered { taken: true, .. }]));
        assert!(ask("/api/zones/RINCON_X/transport/play").is_empty());
        speaking.join().unwrap();
    }

    /// Answers with `status`, and with a picture where that is 200. Returns
    /// where it is, and how many requests came over each connection to it.
    fn pictures(status: u16) -> (String, Arc<Mutex<Vec<usize>>>) {
        let mut png = Vec::new();
        image::DynamicImage::new_rgba8(2, 2).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        let body = if status == 200 { png } else { b"{}".to_vec() };
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let at = format!("http://{}", server.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(Vec::new()));
        let count = asked.clone();
        thread::spawn(move || {
            for stream in server.incoming() {
                let mut stream = stream.unwrap();
                count.lock().unwrap().push(0);
                while stream.read(&mut [0; 2048]).is_ok_and(|n| n > 0) {
                    *count.lock().unwrap().last_mut().unwrap() += 1;
                    let head = format!("HTTP/1.1 {status} Said\r\nContent-Length: {}\r\n\r\n", body.len());
                    std::io::Write::write_all(&mut stream, &[head.as_bytes(), &body].concat()).unwrap();
                }
            }
        });
        (at, asked)
    }

    #[test]
    fn pictures_share_a_connection_until_it_may_be_dead() {
        let ((backend, turned_down), (service, given)) = (pictures(404), pictures(200));
        let kept = Mutex::new(Vec::new());
        // Nobody answers this one, and it is asked for no picture itself.
        let client = Client::start("http://127.0.0.1:1", || {});
        let fetch = |n: u32| {
            let path = format!("/api/art?u={}%2F{n}.png&s=64", service.replace(':', "%3A").replace('/', "%2F"));
            assert!(art(&client.lines, &backend, &path, 64, true, &kept).is_some());
        };
        let each = |counts: &[usize]| {
            assert_eq!(*turned_down.lock().unwrap(), counts);
            assert_eq!(*given.lock().unwrap(), counts);
        };
        (0..3).for_each(fetch);
        each(&[3]);
        // The player has slept.
        client.reconnect();
        (3..5).for_each(fetch);
        each(&[3, 2]);
        // No picture was asked for in a while.
        client.lines.0.lock().unwrap().as_mut().unwrap().1 -= LINE_KEPT;
        fetch(5);
        each(&[3, 2, 1]);
    }

    #[test]
    fn a_command_is_not_lost_with_a_connection_that_closes_as_it_is_sent() {
        // The backend closes a connection that has been quiet for five
        // seconds. This one is quiet until the next command begins.
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", server.local_addr().unwrap());
        thread::spawn(move || {
            for stream in server.incoming() {
                let mut stream = stream.unwrap();
                let _ = stream.read(&mut [0; 1024]);
                std::io::Write::write_all(&mut stream, b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}").unwrap();
                let _ = stream.read(&mut [0; 1]);
            }
        });
        let (events, heard) = channel();
        let out = Out { events, wake: Arc::new(|| {}) };
        let commands = Commands::start(move |request| command(&base, request, &out));
        for level in 1..=3 {
            commands.send(Request::Post { path: "/api/zones/RINCON_X/volume".into(), body: format!("{{\"level\":{level}}}") });
            assert!(matches!(heard.recv_timeout(Duration::from_secs(5)), Ok(Event::Answered { taken: true, .. })), "level {level}");
        }
    }

    #[test]
    fn an_answer_that_stops_part_way_says_so_too() {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", server.local_addr().unwrap());
        let (done, wait) = channel::<()>();
        let speaking = thread::spawn(move || {
            let (mut stream, _) = server.accept().unwrap();
            let _ = stream.read(&mut [0; 1024]);
            std::io::Write::write_all(&mut stream, b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\nsome of it").unwrap();
            let _ = wait.recv();
        });
        let answer = agent(Duration::from_millis(300)).get(&url).call().unwrap();
        assert_eq!(read(answer), Err(NO_ANSWER.to_owned()));
        drop(done);
        speaking.join().unwrap();
    }

    #[test]
    fn stream_messages_become_events() {
        let zone = parse_message(r#"{"type":"zone","data":{"uuid":"RINCON_X","name":"Den","volume":7}}"#);
        assert!(matches!(zone, Some(Event::Zone(z)) if z.name == "Den" && z.volume == 7));
        let snapshot = parse_message(r#"{"type":"snapshot","data":{"zones":[{"uuid":"a"},{"uuid":"b"}]}}"#);
        assert!(matches!(snapshot, Some(Event::Snapshot(s)) if s.zones.len() == 2));
        let notice = parse_message(r#"{"type":"queue","zone":"RINCON_X"}"#);
        assert!(matches!(notice, Some(Event::Notice { kind, zone }) if kind == "queue" && zone == "RINCON_X"));
        let error = parse_message(r#"{"type":"playbackError","room":"Den","title":"Song","status":"ERROR_X"}"#);
        assert!(matches!(error, Some(Event::PlaybackError(e)) if e.room == "Den" && e.title == "Song" && e.status == "ERROR_X"));
        let scenes = parse_message(r#"{"type":"scenes"}"#);
        assert!(matches!(scenes, Some(Event::Notice { kind, zone }) if kind == "scenes" && zone.is_empty()));
        let quiet = parse_message(r#"{"type":"sceneQuiet","key":"sc2","name":"Evening"}"#);
        assert!(matches!(quiet, Some(Event::SceneQuiet { key, name, over: false }) if key == "sc2" && name == "Evening"));
        let over = parse_message(r#"{"type":"sceneQuiet","key":"sc2","over":true}"#);
        assert!(matches!(over, Some(Event::SceneQuiet { key, over: true, .. }) if key == "sc2"));
        for kind in ["sleep", "services", "library", "softwareUpdate"] {
            let notice = parse_message(&format!(r#"{{"type":"{kind}","household":"Sonos_X"}}"#));
            assert!(matches!(notice, Some(Event::Notice { kind: k, .. }) if k == kind), "{kind}");
        }
        assert!(parse_message(r#"{"type":"nothing we know"}"#).is_none());
        assert!(parse_message("not json").is_none());
    }

    #[test]
    fn art_is_decoded_and_shrunk() {
        let mut png = Vec::new();
        let picture = image::RgbaImage::from_fn(40, 20, |x, _| if x < 20 { image::Rgba([255, 0, 0, 255]) } else { image::Rgba([0, 0, 255, 0]) });
        image::DynamicImage::ImageRgba8(picture).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        let art = decode_art(&png, 10, false).unwrap();
        assert_eq!((art.w, art.h), (10, 5));
        assert_eq!(&art.rgba[..4], &[255, 0, 0, 255]);
        assert_eq!(art.rgba[art.rgba.len() - 1], 0, "what is clear stays so");
        // The middle of it: half red, half clear.
        let middle = decode_art(&png, 10, true).unwrap();
        assert_eq!((middle.w, middle.h), (10, 10));
        assert_eq!((&middle.rgba[..4], middle.rgba[39]), (&[255, 0, 0, 255][..], 0));
        assert!(decode_art(b"not a picture", 10, false).is_none());
    }

    #[test]
    fn the_edge_of_a_clear_picture_keeps_its_color() {
        // A gray square on what is clear and stored as black, as a service's
        // own icons are; its edges fall between the points of the small one.
        let mut png = Vec::new();
        let picture = image::RgbaImage::from_fn(60, 60, |x, y| if (13..47).contains(&x) && (13..47).contains(&y) { image::Rgba([102, 102, 102, 255]) } else { image::Rgba([0, 0, 0, 0]) });
        image::DynamicImage::ImageRgba8(picture).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 60 60"><rect fill="#666666" x="13" y="13" width="34" height="34"/></svg>"##;
        for drawn in [decode_art(&png, 10, false).unwrap(), decode_art(svg, 10, false).unwrap()] {
            let at = |x: usize, y: usize| <[u8; 4]>::try_from(&drawn.rgba[(y * 10 + x) * 4..][..4]).unwrap();
            assert_eq!(at(5, 5), [102, 102, 102, 255]);
            assert!((1..255).contains(&at(2, 5)[3]), "an edge, partly clear: {:?}", at(2, 5));
            for (x, y) in [(2, 5), (7, 5), (2, 2)] {
                assert!(at(x, y)[..3].iter().all(|c| c.abs_diff(102) <= 2), "{:?} at {x}, {y}", at(x, y));
            }
            // What the screen mixes into the edge.
            assert_eq!(at(1, 5)[3], 0);
            assert!(at(1, 5)[..3].iter().all(|c| c.abs_diff(102) <= 2), "{:?}", at(1, 5));
            assert_eq!(at(0, 0), [0, 0, 0, 0], "far from anything drawn");
        }
    }

    #[test]
    fn a_logo_with_a_doctype_is_drawn() {
        // As one service's logo comes: an XML declaration and a DOCTYPE
        // before the drawing.
        let svg = br##"<?xml version="1.0" encoding="utf-8"?>
<!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1 Basic//EN" "http://www.w3.org/Graphics/SVG/1.1/DTD/svg11-basic.dtd">
<svg version="1.1" baseProfile="basic" xmlns="http://www.w3.org/2000/svg" x="0px" y="0px" viewBox="0 0 40 40" xml:space="preserve">
<rect fill="#242424" width="40" height="40"/>
<polyline fill="#E5A10F" points="12,7 20,7 28,20 20,33 12,33 20,20 12,7 "/>
</svg>
"##;
        let image = decode_art(svg, 32, false).expect("drawn");
        assert_eq!((image.w, image.h), (32, 32));
    }
}
