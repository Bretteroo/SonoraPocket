// SPDX-License-Identifier: AGPL-3.0-only

//! Changing a Sonos playlist, after CR300's Library.
//!
//! A song that is moved or taken out shows at once, with the wheel on the one
//! that was moved. Each change names its song by its place among the rest, so
//! the speakers are told of one at a time, in the order pressed. Once they
//! have made the last, the playlist is read again, and what is shown stays
//! until all of it is here. A change that is not made is taken back, and so
//! are those after it, whose places it would have put right. A speaker that
//! was only slow to answer may have made it all the same, so no other is
//! taken until the playlist has been read again.

use std::collections::VecDeque;

use super::*;

/// What is under way for playlists changed here.
#[derive(Default)]
pub(super) struct Changes {
    /// The change the speakers have been told of, by the token of that, and
    /// those after it.
    sent: Option<(u64, Change)>,
    waiting: VecDeque<Change>,
    again: Option<Again>,
    /// The page that shows a playlist as it may not be, until it is read
    /// again.
    doubt: Option<u64>,
}

impl Changes {
    /// This page has been read from its start, or can't be.
    pub(super) fn is_read(&mut self, page: u64) {
        self.doubt.take_if(|doubt| *doubt == page);
    }
}

struct Change {
    playlist: String,
    path: &'static str,
    body: String,
    /// What to say once it is made.
    said: String,
    /// The page that shows it, and what takes it back there.
    list: u64,
    back: Back,
}

/// Places in a playlist, counting from one.
enum Back {
    Move { from: usize, to: usize },
    Put(usize, Entry),
}

/// A playlist that is read again, and what has come of it.
struct Again {
    token: u64,
    list: u64,
    songs: Vec<Entry>,
}

impl App {
    fn playlist_at(&self, id: &str) -> Option<usize> {
        self.stack.iter().position(|s| matches!(s, Screen::List(l) if matches!(&l.kind, Kind::Browse(of) if of == id)))
    }

    /// Which song of a playlist this is, counting from one, and how many it
    /// has.
    pub(super) fn place_in_playlist(&self, id: &str, song: &Item) -> Option<(usize, usize)> {
        let Screen::List(list) = &self.stack[self.playlist_at(id)?] else { return None };
        Some((list.number_of(|i| i.id == song.id && i.title == song.title)?, list.listed().count()))
    }

    /// Move a song of a playlist up or down a place, or take it out.
    pub(super) fn change_playlist(&mut self, id: &str, song: &Item, what: LibDo) {
        let (Some(at), Some((n, songs))) = (self.playlist_at(id), self.place_in_playlist(id, song)) else {
            return self.show_toast(self.t(Key::NoticeError).to_owned());
        };
        let to = match what {
            LibDo::Up if n > 1 => n - 1,
            LibDo::Down if n < songs => n + 1,
            LibDo::Remove => n,
            _ => return,
        };
        if matches!(&self.stack[at], Screen::List(l) if self.changes.doubt == Some(l.id)) {
            // CR300 says so of a move alone.
            return if what != LibDo::Remove { self.show_toast(self.t(Key::NoticeError).to_owned()) };
        }
        let mut body = serde_json::json!({ "zone": self.browse_room(), "id": id, "index": n });
        let empty = self.t(Key::Empty).to_owned();
        let Screen::List(list) = &mut self.stack[at] else { return };
        let (page, row) = (list.id, list.heads + n - 1);
        let (path, said, back) = if what == LibDo::Remove {
            let taken = list.take_row(row);
            if songs == 1 {
                list.set_entries(Vec::new());
                (list.heads, list.shift, list.message) = (0, 0, empty);
            }
            ("/api/playlists/remove-track", strings::fill(self.t(Key::PlaylistSongRemoved), &[("title", &song.title)]), Back::Put(n, taken))
        } else {
            list.move_row(row, row + to - n);
            body["to"] = to.into();
            ("/api/playlists/move-track", String::new(), Back::Move { from: to, to: n })
        };
        self.let_go_of_read(at);
        self.changes.waiting.push_back(Change { playlist: id.to_owned(), path, body: body.to_string(), said, list: page, back });
        if self.changes.sent.is_none() {
            self.send_change();
        }
        self.dirty = true;
    }

    fn send_change(&mut self) {
        let Some(change) = self.changes.waiting.pop_front() else { return };
        let token = self.next_id;
        self.next_id += 1;
        self.requests.push(Request::PostFor { token, path: change.path.to_owned(), body: change.body.clone() });
        self.changes.sent = Some((token, change));
    }

    /// Whether changes to a playlist are still being made: what the speakers
    /// have of it is then behind what is shown.
    fn changing(&self, id: &str) -> bool {
        self.changes.sent.iter().map(|(_, change)| change).chain(&self.changes.waiting).any(|change| change.playlist == id)
    }

    pub(super) fn playlist_ahead(&self, kind: &Kind) -> bool {
        matches!(kind, Kind::Browse(id) if self.changing(id))
    }

    /// Take the answer to a change, or a page of the playlist that is read
    /// again. Any other is given back.
    pub(super) fn playlist_reply(&mut self, token: u64, result: Result<String, String>, failure: &Option<model::Failure>) -> Option<Result<String, String>> {
        if let Some((_, change)) = self.changes.sent.take_if(|(sent, _)| *sent == token) {
            self.change_answered(change, result.is_ok(), failure);
        } else if let Some(again) = self.changes.again.take_if(|again| again.token == token) {
            self.playlist_page(again, result);
        } else {
            return Some(result);
        }
        None
    }

    fn change_answered(&mut self, change: Change, made: bool, failure: &Option<model::Failure>) {
        // Where one is not made, those after it name their songs by places
        // that are no longer right, and would move or remove another. Nor is
        // any sent late, for speakers that are out of reach now.
        let (away, playlist) = (!self.reaches(), change.playlist.clone());
        let let_go = |later: &Change| away || (!made && later.playlist == playlist);
        let (gone, left): (VecDeque<_>, VecDeque<_>) = std::mem::take(&mut self.changes.waiting).into_iter().partition(let_go);
        self.changes.waiting = left;
        match made {
            false => self.change_refused(failure.clone()),
            true if gone.is_empty() => self.show_toast(change.said.clone()),
            true => self.show_notice(self.t(Key::NoticeNetwork).to_owned(), String::new()),
        }
        // The last one first.
        let not_made = Some(change).filter(|_| !made).into_iter().chain(gone);
        for change in not_made.collect::<Vec<_>>().into_iter().rev() {
            self.take_back(change);
        }
        self.send_change();
        if self.changing(&playlist) {
            return;
        }

        // What was asked for before now may show a list as it was.
        for at in 0..self.stack.len() {
            if matches!(&self.stack[at], Screen::List(l) if lib_list(&l.kind).is_some() && !self.playlist_ahead(&l.kind)) {
                self.let_go_of_read(at);
            }
        }
        self.refresh(|k| lib_list(k).is_some());
    }

    /// Show a playlist without a change that was not made.
    fn take_back(&mut self, change: Change) {
        let Some(Screen::List(list)) = self.stack.iter_mut().find(|s| matches!(s, Screen::List(l) if l.id == change.list)) else { return };
        let heads = list.heads;
        let row = |n: usize| heads + n - 1;
        match change.back {
            Back::Move { from, to } => list.move_row(row(from), row(to)),
            Back::Put(n, song) => {
                list.put_row(row(n), song);
                list.message.clear();
            }
        }
        self.changes.doubt = Some(list.id);
        let kind = list.kind.clone();
        self.lib_tail(&kind);
    }

    /// Forget what a list has asked for.
    fn let_go_of_read(&mut self, at: usize) {
        let Some(Screen::List(list)) = self.stack.get_mut(at) else { return };
        (list.fetching, list.stale) = (false, false);
        let id = list.id;
        self.pending.retain(|_, (page, _)| *page != id);
        self.changes.again.take_if(|again| again.list == id);
    }

    /// A list is to be read again. True if that is seen to here: a playlist
    /// waits for its changes, and one that is being edited is read to its end
    /// before any of it is shown.
    pub(super) fn playlist_read_here(&mut self, at: usize) -> bool {
        let Some(Screen::List(list)) = self.stack.get(at) else { return false };
        if self.playlist_ahead(&list.kind) {
            return true;
        }
        let shown = !list.loading && !list.failed && list.next.is_none() && !list.entries.iter().any(|e| e.old || e.hole);
        let edited = self.lib_edit.as_ref() == Some(&list.kind) && matches!(lib_list(&list.kind), Some(LibList::Playlist(_)));
        if !shown || !edited {
            return false;
        }
        let again = Again { token: 0, list: list.id, songs: Vec::new() };
        self.let_go_of_read(at);
        self.read_playlist(at, again);
        true
    }

    fn read_playlist(&mut self, at: usize, mut again: Again) {
        let Screen::List(ListScreen { kind: Kind::Browse(id), .. }) = &self.stack[at] else { return };
        let path = format!("/api/browse?object_id={}&zone={}&start={}&count={PAGE}", encode(id), encode(&self.browse_room()), again.songs.len());
        again.token = self.next_id;
        self.next_id += 1;
        self.requests.push(Request::Get { token: again.token, path });
        self.changes.again = Some(again);
    }

    fn playlist_page(&mut self, mut again: Again, result: Result<String, String>) {
        let Some(at) = self.stack.iter().position(|s| matches!(s, Screen::List(l) if l.id == again.list)) else { return };
        let page = result.ok().and_then(|body| serde_json::from_str::<serde_json::Value>(&body).ok()).filter(|page| page.get("error").is_none());
        // Without an answer it is read as any list is, which says what is
        // wrong if that has none either.
        let Some(page) = page else { return self.read_from_start(at) };
        let Screen::List(list) = &self.stack[at] else { return };
        let of = list.subject.as_ref().map(|i| (i.display_type.clone(), i.item_type.clone())).unwrap_or_default();
        self.browse_lines = (page.get("display_types").cloned().unwrap_or_default(), of.0, of.1);
        let page: model::Page = serde_json::from_value(page).unwrap_or_default();
        let came = page.items.len();
        again.songs.extend(page.items.into_iter().map(|song| self.item_entry(song, None, None)));
        self.browse_lines = Default::default();
        if came > 0 && again.songs.len() < page.total {
            return self.read_playlist(at, again);
        }

        let Screen::List(list) = &self.stack[at] else { return };
        let (editing, songs) = (self.lib_edit.as_ref() == Some(&list.kind), again.songs.len());
        let whole = list.subject.as_deref().filter(|_| !editing && songs > 0).and_then(|page| self.whole_row(page, songs));
        let heads = usize::from(whole.is_some());
        let mut rows: Vec<Entry> = whole.into_iter().chain(again.songs).collect();
        if songs > 0 {
            rows.extend(self.lib_tail_rows(editing));
        }
        let message = if songs > 0 { String::new() } else { self.t(Key::Empty).to_owned() };
        self.changes.is_read(again.list);
        let Screen::List(list) = &mut self.stack[at] else { return };
        (list.heads, list.shift, list.total) = (heads, heads, songs);
        list.message = message;
        // The wheel stays on its song, wherever that is now.
        list.renew(rows);
        list.to_foot();
        self.refresh(|_| false);
    }
}
