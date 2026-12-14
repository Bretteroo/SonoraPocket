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
    /// A station rather than songs: its lines and rows are a station's.
    pub station: bool,
    /// A song on a station: its own lines.
    pub track_on_station: bool,
    pub extended: Value,
    pub meta: Value,
    pub favorites: Option<Vec<Item>>,
    pub radio: Option<Vec<Item>>,
    /// Answers still to come; the rows are drawn once there are none.
    pub waiting: usize,
}

/// The service id in a URI's `sid=`.
pub fn sid_of(uri: &str) -> i64 {
    let query = uri.split_once('?').map(|(_, q)| q).unwrap_or("");
    query.split('&').find_map(|p| p.strip_prefix("sid=")).and_then(|s| s.parse().ok()).unwrap_or(0)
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
            ..Default::default()
        }
    }

    pub fn of_transport(t: &Transport) -> Info {
        let station = t.source != "queue" && !t.media_uri.starts_with("x-sonos-vli:");
        let uri = if t.media_uri.is_empty() { t.track_uri.clone() } else { t.media_uri.clone() };
        Info {
            item: None,
            title: t.title.clone(),
            artist: t.artist.clone(),
            album: t.album.clone(),
            container_title: t.container_title.clone(),
            art: t.album_art_uri.clone(),
            uri,
            track_uri: t.track_uri.clone(),
            sid: sid_of(&t.media_uri),
            provider_id: provider_id(&t.track_uri),
            station,
            track_on_station: station && (!t.artist.is_empty() || !t.album.is_empty()) && !t.title.is_empty() && t.title != t.container_title,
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
        self.meta_text("semantic_type").starts_with("episode.")
    }

    /// The favorite this already is, if it is one.
    pub fn favorite(&self) -> Option<&Item> {
        let key = favorite_key(&self.uri);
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
        let lines = if self.station && !self.track_on_station {
            let name = if !self.container_title.is_empty() { self.container_title.clone() } else { self.title.clone() };
            vec![(Line::Station, name)]
        } else if self.track_on_station {
            vec![(Line::Song, self.title.clone()), (Line::Artist, self.artist.clone()), (Line::Album, self.album.clone())]
        } else if kind == "audiobook" {
            vec![(Line::Book, or(m("title"), &self.title)), (Line::Author, m("author"))]
        } else if self.episode() {
            vec![(Line::Episode, or(m("title"), &self.title)), (Line::Podcast, m("podcast"))]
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
                if self.meta.get("can_add_to_favorites") == Some(&Value::Bool(false)) {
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
}
