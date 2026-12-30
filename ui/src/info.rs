// SPDX-License-Identifier: AGPL-3.0-only

//! Info & Options: what an item is, and what can be done with it beyond
//! playing, as CR300's Info window has it (Info.jsx). The service is asked
//! for its own rows; Sonos' own (favorites, My Radio Stations, playlists)
//! come after.

use serde_json::Value;

use crate::model::{Item, Transport};

/// What the page is about, and what has been heard back so far.
#[derive(Clone, Debug, Default)]
pub struct Info {
    /// A browsed row; None for what plays in the room in hand.
    pub item: Option<Item>,
    /// The speaker that all about it is asked through, whose system it is on.
    pub zone: String,
    /// About what plays: its picture is the cover.
    pub playing: bool,
    /// What the page reads from: the item's own lines, or the transport's.
    pub title: String,
    pub artist: String,
    pub album: String,
    pub container_title: String,
    pub art: String,
    /// The URI a favorite or a station is matched by.
    pub uri: String,
    pub metadata: String,
    /// The playing track, for Add to Sonos Playlist from Now Playing.
    pub track_uri: String,
    pub sid: i64,
    pub provider_id: String,
    /// The service as the Info page this one was opened from names it, or
    /// empty.
    pub service: String,
    /// The account of the service it came from, or empty.
    pub account: String,
    /// A station rather than songs: its lines and rows are a station's.
    pub station: bool,
    /// A song on a station: its own lines.
    pub track_on_station: bool,
    /// From a queue: never a book's chapter.
    pub from_queue: bool,
    /// What plays, as the speaker has it: who reads it, and whether it
    /// calls it a book.
    pub narrator: String,
    pub book: bool,
    pub extended: Value,
    pub meta: Value,
    pub favorites: Option<Vec<Item>>,
    pub radio: Option<Vec<Item>>,
    /// Answers still to come; the rows are drawn once there are none.
    pub waiting: usize,
    /// The show on air on a station that plays, by the provider's id and
    /// its name.
    pub show_id: String,
    pub show_name: String,
    /// The service keeps playlists of the account's own (Add Song to
    /// <service> Playlist, and the same for an album or a playlist).
    pub user_playlists: bool,
}

/// The service id in a URI's `sid=`.
pub fn sid_of(uri: &str) -> i64 {
    let query = uri.split_once('?').map(|(_, q)| q).unwrap_or("");
    query.split('&').find_map(|p| p.strip_prefix("sid=")).and_then(|s| s.parse().ok()).unwrap_or(0)
}

/// The number of the account in a URI's `sn=`, or nothing.
pub fn account_of(uri: &str) -> &str {
    let query = uri.split_once('?').map(|(_, q)| q).unwrap_or("");
    query.split('&').find_map(|p| p.strip_prefix("sn=")).filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())).unwrap_or("")
}

/// The id a service knows an item by, from the URI the speakers play it
/// with (Sonora's providerIdOf). Stations count too.
pub fn provider_id(uri: &str) -> String {
    const SCHEMES: [&str; 7] = ["x-sonos-http:", "x-sonosprog-http:", "x-sonos-spotify:", "x-sonosapi-hls:", "x-sonosapi-hls-static:", "x-sonosapi-stream:", "x-sonosapi-radio:"];
    let lower = uri.to_ascii_lowercase();
    let Some(scheme) = SCHEMES.iter().find(|s| lower.starts_with(*s)) else { return String::new() };
    let rest = uri[scheme.len()..].split('?').next().unwrap_or("");
    let mut rest = rest.to_owned();
    for ext in [".mp3", ".m4a", ".mp4", ".aac", ".flac", ".ogg", ".wma", ".wav"] {
        if rest.to_ascii_lowercase().ends_with(ext) {
            rest.truncate(rest.len() - ext.len());
            break;
        }
    }
    percent_decode(&rest).unwrap_or(rest)
}

/// A favorite's key: its path with escapes in one case, and its service.
pub fn favorite_key(uri: &str) -> String {
    if uri.is_empty() {
        return String::new();
    }
    let (path, query) = uri.split_once('?').unwrap_or((uri, ""));
    let sid = query.split('&').find_map(|p| p.strip_prefix("sid=")).unwrap_or("");
    let mut lowered = String::with_capacity(path.len());
    let bytes = path.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            lowered.push('%');
            lowered.push_str(&path[i + 1..i + 3].to_ascii_lowercase());
            i += 3;
        } else {
            lowered.push(bytes[i] as char);
            i += 1;
        }
    }
    format!("{lowered}|{sid}")
}

pub(crate) fn percent_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            out.push(u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..i + 3]).ok()?, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

impl Info {
    pub fn of_item(item: &Item, zone_sid: Option<i64>) -> Info {
        let radio_uri = ["x-sonosapi-radio:", "x-sonosapi-stream:", "x-sonosapi-hls:"].iter().any(|s| item.uri.starts_with(s));
        let sid = match sid_of(&item.uri) {
            0 => item.service_id.or(zone_sid).unwrap_or(0),
            sid => sid,
        };
        let pid = provider_id(&item.uri);
        Info {
            item: Some(item.clone()),
            title: item.title.clone(),
            artist: item.artist.clone(),
            album: item.album.clone(),
            art: item.art.clone(),
            uri: item.uri.clone(),
            metadata: item.metadata.clone(),
            sid,
            provider_id: if pid.is_empty() { item.id.clone() } else { pid },
            station: radio_uri || item.item_type == "program" || item.item_type == "stream" || item.kind == "station",
            from_queue: !item.kind.is_empty() && item.item_type.is_empty(),
            ..Default::default()
        }
    }

    pub fn of_transport(t: &Transport) -> Info {
        let station = t.source != "queue" && !t.media_uri.starts_with("x-sonos-vli:");
        // What plays from the queue is a song, known by its own address and
        // not by the queue's.
        let uri = if t.source == "queue" || t.media_uri.is_empty() { t.track_uri.clone() } else { t.media_uri.clone() };
        let sid = match sid_of(&t.media_uri) {
            0 => t.service_id.unwrap_or(0),
            sid => sid,
        };
        Info {
            item: None,
            title: t.title.clone(),
            artist: t.artist.clone(),
            album: t.album.clone(),
            container_title: t.container_title.clone(),
            art: t.album_art_uri.clone(),
            uri,
            track_uri: t.track_uri.clone(),
            sid,
            provider_id: provider_id(&t.track_uri),
            station,
            track_on_station: station && (!t.artist.is_empty() || !t.album.is_empty()) && !t.title.is_empty() && t.title != t.container_title,
            from_queue: t.source == "queue",
            narrator: t.narrator.clone(),
            book: t.track_kind == "audiobook",
            show_id: t.stream_show_id.clone(),
            show_name: t.stream_show.clone(),
            ..Default::default()
        }
    }

    fn meta_text(&self, key: &str) -> String {
        self.meta.get(key).and_then(Value::as_str).unwrap_or("").to_owned()
    }

    pub fn kind(&self) -> String {
        let meta = self.meta_text("item_type");
        if !meta.is_empty() {
            return meta;
        }
        self.item.as_ref().map(|i| i.item_type.clone()).unwrap_or_default()
    }

    pub fn episode(&self) -> bool {
        let meta = self.meta_text("semantic_type");
        let said = if meta.is_empty() { self.item.as_ref().map(|i| i.semantic_type.clone()).unwrap_or_default() } else { meta };
        said.starts_with("episode.")
    }

    /// An artist, a playlist, or another collection, which is no song.
    pub fn folder(&self) -> bool {
        self.item.as_ref().is_some_and(|item| self.meta.get("is_container").and_then(Value::as_bool).unwrap_or(item.is_container))
    }

    /// An album or the like that goes into no playlist from here: it was
    /// opened from a song (Album Info), so it came with no address of its own,
    /// and on S2 such a page has neither of the rows for that.
    pub fn linked(&self) -> bool {
        self.folder() && self.item.as_ref().is_some_and(|item| item.uri.is_empty()) && self.meta.get("playlists_from_link").and_then(Value::as_bool) == Some(false)
    }

    /// Whether it can go into a playlist of its service's own. A song can,
    /// and once the service has said that it is an album or a playlist, so
    /// can the whole of that.
    pub fn listed(&self) -> bool {
        let song = !self.station && !self.episode() && !self.folder() && !matches!(self.kind().as_str(), "album" | "artist" | "playlist" | "audiobook");
        song || (matches!(self.meta_text("item_type").as_str(), "album" | "playlist") && !self.address().0.is_empty() && !self.linked())
    }

    /// Its name. One opened from another's page may come without, and has
    /// it from its service then.
    pub fn name(&self) -> String {
        if self.title.is_empty() { self.meta_text("title") } else { self.title.clone() }
    }

    /// What a station is saved as: a room's says its own name apart from the
    /// song on it.
    pub fn station_name(&self) -> String {
        if self.item.is_none() && !self.container_title.is_empty() { self.container_title.clone() } else { self.title.clone() }
    }

    /// The address and the metadata it is put in a playlist with. An item
    /// opened from another's page (Album Info) comes without them, and its
    /// service's word on it brings them; one that can't be played has none.
    pub fn address(&self) -> (String, String) {
        match &self.item {
            Some(item) if item.uri.is_empty() => (self.meta_text("uri"), self.meta_text("metadata")),
            Some(item) => (item.uri.clone(), item.metadata.clone()),
            None => (self.track_uri.clone(), String::new()),
        }
    }

    /// The same for a favorite, which an artist can be as well.
    pub fn favorite_address(&self) -> (String, String) {
        let Some(item) = &self.item else { return (self.uri.clone(), self.metadata.clone()) };
        let or = |a: String, b: String| if a.is_empty() { b } else { a };
        let (uri, metadata) = self.address();
        let kept = |key: &str, own: &String| or(self.meta_text(key), own.clone());
        (or(uri, kept("favorite_uri", &item.favorite_uri)), or(metadata, kept("favorite_metadata", &item.favorite_metadata)))
    }

    /// The picture that is saved with it.
    pub fn held_art(&self) -> String {
        match &self.item {
            Some(item) if item.uri.is_empty() => self.meta_text("art"),
            _ => self.art.clone(),
        }
    }

    /// The picture at the head of its page: its own or, where it names none,
    /// the one its service gives for it.
    pub fn picture(&self) -> String {
        if self.art.is_empty() { self.meta_text("art") } else { self.art.clone() }
    }

    /// The album, as the page of its songs has to know it to play the whole
    /// of it.
    pub fn album_page(&self) -> Option<Item> {
        let item = self.item.as_ref().filter(|item| !item.id.is_empty())?;
        let or = |key: &str, own: &String| Some(self.meta_text(key)).filter(|said| !said.is_empty()).unwrap_or_else(|| own.clone());
        Some(Item {
            title: or("title", &item.title),
            uri: or("uri", &item.uri),
            metadata: or("metadata", &item.metadata),
            artist: or("artist", &item.artist),
            art: self.picture(),
            item_type: "album".to_owned(),
            is_container: true,
            ..item.clone()
        })
    }

    /// The favorite this already is, if it is one.
    pub fn favorite(&self) -> Option<&Item> {
        let key = favorite_key(&self.favorite_address().0);
        if key.is_empty() {
            return None;
        }
        self.favorites.as_ref()?.iter().find(|f| favorite_key(&f.uri) == key)
    }

    /// The saved station this already is, among My Radio Stations.
    pub fn my_station(&self) -> Option<&Item> {
        let key = favorite_key(&self.uri);
        if key.is_empty() {
            return None;
        }
        self.radio.as_ref()?.iter().find(|f| favorite_key(&f.uri) == key)
    }

    /// The labeled lines that say what it is: (label key, value) pairs,
    /// as the caller's words name them, the empty ones left out.
    pub fn lines(&self) -> Vec<(Line, String)> {
        let kind = self.kind();
        let m = |k: &str| self.meta_text(k);
        let or = |a: String, b: &str| if a.is_empty() { b.to_owned() } else { a };
        // The browsed row's own word, where the page is about a row.
        let it = |pick: fn(&Item) -> &String| self.item.as_ref().map(|i| pick(i).as_str()).unwrap_or("");
        let said_book = self.item.is_none() && (!self.narrator.is_empty() || self.book);
        let chapter = !self.from_queue && (!m("author").is_empty() || !m("narrator").is_empty() || !it(|i| &i.author).is_empty() || said_book);
        let lines = if self.station && !self.track_on_station {
            let name = if !self.container_title.is_empty() { self.container_title.clone() } else { self.title.clone() };
            vec![(Line::Station, name)]
        } else if self.track_on_station {
            vec![(Line::Song, self.title.clone()), (Line::Artist, self.artist.clone()), (Line::Album, self.album.clone())]
        } else if kind == "audiobook" {
            vec![(Line::Book, or(m("title"), it(|i| &i.title))), (Line::Author, or(m("author"), it(|i| &i.author)))]
        } else if chapter {
            vec![
                (Line::Chapter, or(m("title"), &self.title)),
                (Line::Author, or(or(m("author"), it(|i| &i.author)), &self.artist)),
                (Line::Narrator, or(or(m("narrator"), it(|i| &i.narrator)), &self.narrator)),
            ]
        } else if self.episode() {
            vec![(Line::Episode, or(m("title"), &self.title)), (Line::Podcast, or(m("podcast"), it(|i| &i.podcast))), (Line::Provider, or(m("producer"), &self.artist))]
        } else if kind == "album" {
            vec![(Line::Album, or(m("title"), &self.title)), (Line::Artist, or(m("artist"), &self.artist))]
        } else if kind == "artist" {
            vec![(Line::Artist, or(m("title"), &self.title))]
        } else {
            let related = self.extended.pointer("/related_play/title").and_then(Value::as_str).unwrap_or("").to_owned();
            vec![(Line::Song, self.title.clone()), (Line::Artist, or(m("artist"), &self.artist)), (Line::Album, or(m("album"), &self.album)), (Line::Station, related)]
        };
        lines.into_iter().filter(|(_, v)| !v.is_empty()).collect()
    }

    /// The service's own menu rows that apply (Sonora's menuRows).
    pub fn menu_rows(&self) -> Vec<(String, String)> {
        let kind = self.kind();
        let hearted = self.meta.pointer("/properties/isHearted").and_then(Value::as_str).map(str::to_owned);
        let mut rows = Vec::new();
        for m in self.extended.get("menu").and_then(Value::as_array).into_iter().flatten() {
            let item = m.get("item").and_then(Value::as_str).unwrap_or("");
            let label = m.get("label").and_then(Value::as_str).unwrap_or("").to_owned();
            if let Some((add, for_kind)) = favorite_menu(item) {
                if hearted.as_deref() == Some("0") && !add || hearted.as_deref() == Some("1") && add {
                    continue;
                }
                let item_kind = if matches!(kind.as_str(), "album" | "artist" | "playlist") { kind.clone() } else if self.episode() { "episode".into() } else { "track".into() };
                if !for_kind.is_empty() && for_kind.to_lowercase() != item_kind && !(for_kind == "Show" && self.episode()) {
                    continue;
                }
                // Read with another account's login, there is no telling, or
                // changing, what this one keeps.
                if self.meta.get("can_add_to_favorites") == Some(&Value::Bool(false)) || self.meta.get("borrowed") == Some(&Value::Bool(true)) {
                    continue;
                }
            } else if item == "RelatedPlay" && (self.extended.get("related_play").is_none_or(Value::is_null) || matches!(kind.as_str(), "album" | "artist" | "playlist")) {
                continue;
            }
            rows.push((item.to_owned(), label));
        }
        rows
    }
}

/// `(Add|Remove)(Kind)?(To|From)Favorites`: whether it adds, and the kind.
fn favorite_menu(item: &str) -> Option<(bool, String)> {
    let (add, rest) = if let Some(r) = item.strip_prefix("Add") {
        (true, r)
    } else if let Some(r) = item.strip_prefix("Remove") {
        (false, r)
    } else {
        return None;
    };
    let rest = rest.strip_suffix("Favorites")?;
    let kind = rest.strip_suffix(if add { "To" } else { "From" })?;
    ["", "Album", "Track", "Artist", "Playlist", "Show", "Episode"].contains(&kind).then(|| (add, kind.to_owned()))
}

/// What a line of the head says it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    Station,
    Song,
    Artist,
    Album,
    Book,
    Author,
    Episode,
    Podcast,
    Chapter,
    Narrator,
    Provider,
}

/// The second line a favorite is saved with (Sonora's describeFavorite): an
/// album or a song names its artist, an artist, genre, or composer says what
/// it is, and anything left is from its service. It is kept on the speakers,
/// in English whatever language the player is in, as the Sonos app writes it.
pub fn describe_favorite(item: &Item, service: &str) -> String {
    let kind = match (item.item_type.as_str(), item.kind.as_str()) {
        ("", "") if item.is_container => "container",
        ("", "") => "track",
        ("", kind) => kind,
        (kind, _) => kind,
    };
    let starts = |heads: &[&str]| heads.iter().any(|h| item.uri.starts_with(h));
    if matches!(kind, "program" | "stream" | "station") || starts(&["x-sonosapi-radio:", "x-sonosapi-stream:", "x-sonosapi-hls:"]) {
        return format!("{service} Station").trim_start().to_owned();
    }
    if item.id.starts_with("SQ:") {
        return "Sonos Playlist".to_owned();
    }
    if !item.artist.is_empty() && matches!(kind, "album" | "track") {
        return format!("{} {}", if kind == "album" { "Album by" } else { "By" }, item.artist);
    }
    match kind {
        "artist" => return "Artist".to_owned(),
        "genre" => return "Genre".to_owned(),
        "composer" => return "Composer".to_owned(),
        _ => {}
    }
    let from = if starts(&["x-rincon-playlist:", "x-file-cifs:"]) { "Music Library" } else { service };
    if matches!(kind, "playlist" | "trackList" | "artistTrackList") {
        return format!("{from} Playlist").trim_start().to_owned();
    }
    if from.is_empty() { String::new() } else { format!("From {from}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_and_keys_are_read_from_the_uri_as_sonora_reads_them() {
        assert_eq!(provider_id("x-sonos-http:track%3a123.mp3?sid=2&sn=1"), "track:123");
        assert_eq!(provider_id("x-sonosapi-stream:s1234?sid=254"), "s1234");
        assert_eq!(provider_id("x-file-cifs://nas/a.flac"), "");
        assert_eq!(sid_of("x-sonosapi-stream:s1234?sid=254&flags=8224"), 254);
        assert_eq!(favorite_key("x-sonosapi-stream:s%3A12?sid=254&sn=0"), favorite_key("x-sonosapi-stream:s%3a12?flags=1&sid=254"));
    }

    #[test]
    fn the_lines_say_what_it_is_as_cr300s_info_window_does() {
        let playing = |f: fn(&mut Transport)| {
            let mut t = Transport { source: "queue".into(), title: "Low Tide".into(), artist: "Ada Kestrel".into(), album: "Field Notes".into(), ..Default::default() };
            f(&mut t);
            Info::of_transport(&t)
        };
        let lines = |info: &Info| info.lines().into_iter().map(|(line, value)| (line, value)).collect::<Vec<_>>();
        let s = |a: &str| a.to_owned();
        // A queue's song, with the station the service would start from it.
        let mut song = playing(|_| {});
        song.extended = serde_json::json!({"related_play": {"title": "Low Tide Radio"}});
        assert_eq!(lines(&song), [(Line::Song, s("Low Tide")), (Line::Artist, s("Ada Kestrel")), (Line::Album, s("Field Notes")), (Line::Station, s("Low Tide Radio"))]);
        // Anything not from the queue is a station: its name alone, or the
        // song it names with an artist or an album.
        let station = playing(|t| { t.source = "service_stream".into(); t.title = "Harbor FM".into(); t.artist.clear(); t.album.clear(); t.container_title = "Harbor FM".into(); });
        assert_eq!(lines(&station), [(Line::Station, s("Harbor FM"))]);
        let on_station = playing(|t| { t.source = "service_radio".into(); t.container_title = "Quiet Hours".into(); });
        assert_eq!(lines(&on_station), [(Line::Song, s("Low Tide")), (Line::Artist, s("Ada Kestrel")), (Line::Album, s("Field Notes"))]);
        // An episode in the queue: the service's words for it.
        let mut episode = playing(|t| { t.artist.clear(); t.album.clear(); });
        episode.meta = serde_json::json!({"semantic_type": "episode.podcast", "title": "Episode 12: Tides", "podcast": "The Shoreline Hour", "producer": "Pier Audio"});
        assert_eq!(lines(&episode), [(Line::Episode, s("Episode 12: Tides")), (Line::Podcast, s("The Shoreline Hour")), (Line::Provider, s("Pier Audio"))]);
        // A Connect session on S2 is a song, and a chapter where the
        // speaker says who reads it.
        let chapter = playing(|t| { t.source = "external_session".into(); t.media_uri = "x-sonos-vli:RINCON_X:1,spotify:abc".into(); t.narrator = "June Marsh".into(); });
        assert_eq!(lines(&chapter), [(Line::Chapter, s("Low Tide")), (Line::Author, s("Ada Kestrel")), (Line::Narrator, s("June Marsh"))]);
        // A browsed book: its name and who wrote it, from the row or the service.
        let row = Item { title: "The Long Shore".into(), item_type: "audiobook".into(), author: "Ada Kestrel".into(), uri: "x-rincon-cpcontainer:book1?sid=9".into(), ..Default::default() };
        assert_eq!(lines(&Info::of_item(&row, None)), [(Line::Book, s("The Long Shore")), (Line::Author, s("Ada Kestrel"))]);
    }

    #[test]
    fn a_service_favorite_row_shows_only_for_its_kind() {
        assert_eq!(favorite_menu("AddAlbumToFavorites"), Some((true, "Album".into())));
        assert_eq!(favorite_menu("RemoveFromFavorites"), Some((false, String::new())));
        assert_eq!(favorite_menu("RelatedPlay"), None);
        let info = Info {
            extended: serde_json::json!({"menu": [{"item": "AddAlbumToFavorites", "label": "Like album"}, {"item": "AddTrackToFavorites", "label": "Like song"}]}),
            ..Default::default()
        };
        assert_eq!(info.menu_rows(), [("AddTrackToFavorites".to_owned(), "Like song".to_owned())]);
    }

    #[test]
    fn a_favorite_is_described_as_the_sonos_app_describes_one() {
        let said = |item: Item, service: &str| describe_favorite(&item, service);
        let of = |item_type: &str, artist: &str, uri: &str| Item { item_type: item_type.into(), artist: artist.into(), uri: uri.into(), is_container: item_type != "track", ..Default::default() };
        assert_eq!(said(of("album", "The Gulls", "x-rincon-cpcontainer:1"), "Harbor Music"), "Album by The Gulls");
        assert_eq!(said(of("track", "The Gulls", "x-sonos-http:1"), "Harbor Music"), "By The Gulls");
        assert_eq!(said(of("album", "", "x-rincon-cpcontainer:1"), "Harbor Music"), "From Harbor Music");
        assert_eq!(said(of("program", "", "x-sonosapi-radio:1"), "Harbor Music"), "Harbor Music Station");
        assert_eq!(said(of("stream", "", "x-sonosapi-stream:1"), ""), "Station");
        assert_eq!(said(of("playlist", "", "x-rincon-cpcontainer:1"), "Harbor Music"), "Harbor Music Playlist");
        assert_eq!(said(Item { kind: "playlist".into(), id: "SQ:4".into(), is_container: true, ..Default::default() }, ""), "Sonos Playlist");
        assert_eq!(said(Item { kind: "genre".into(), uri: "x-rincon-playlist:1".into(), is_container: true, ..Default::default() }, ""), "Genre");
        assert_eq!(said(Item { kind: "container".into(), uri: "x-rincon-playlist:1".into(), is_container: true, ..Default::default() }, ""), "From Music Library");
    }
}
