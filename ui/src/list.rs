// SPDX-License-Identifier: AGPL-3.0-only

//! List screens: what each kind of list is, what its rows do, and how one
//! is drawn.

use crate::draw::{DrawList, Rect};
use crate::drum::{Drum, Mark, Row, BASELINE_SHIFT};
use crate::image::{ImageId, Images};
use crate::model::Item;
use crate::style::Style;
use crate::text::{Fonts, TextStyle};

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Rooms,
    /// What can be done from Now Playing.
    NowMenu,
    Queue,
    /// What can be done with one queue track.
    QueueRow(u32),
    Music,
    Favorites,
    Playlists,
    SavedRadio,
    LibraryRoot,
    Browse(String),
    Services,
    Service { sid: i64, item: String },
    /// How to play one item.
    ItemMenu,
    LineIn,
    Grouping,
    Settings,
    /// The four kinds of style.
    Styles,
    /// One kind's styles: dark, light, dark in motion, light in motion.
    StyleGroup(u8),
    /// The words of what plays.
    Lyrics,
    Languages,
    TimeZones,
    Sleep,
    Alarms,
    Wifi,
    Updates,
    /// The Wi-Fi connection in detail.
    WifiStatus,
    /// Asks before handing the player to its other app.
    OtherApp,
    About,
}

impl Kind {
    /// True for pages that only show facts, with nothing to choose: drawn
    /// as a plain table, with no arc.
    pub fn plain(&self) -> bool {
        matches!(self, Kind::WifiStatus)
    }

    /// True for lists whose rows come from the backend.
    pub fn fetched(&self) -> bool {
        matches!(
            self,
            Kind::Queue | Kind::Favorites | Kind::Playlists | Kind::SavedRadio | Kind::Browse(_) | Kind::Services | Kind::Service { .. } | Kind::Alarms
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    Now,
    Next,
    AtEnd,
    Replace,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    None,
    /// Agree to lyrics being looked up.
    LyricsAgree,
    /// Take the song to a moment, in seconds.
    SeekTo(f32),
    /// Step the controller's sounds to their next choice.
    Sounds,
    /// Go back without doing anything.
    Cancel,
    /// Take control of the group this room leads.
    Room(String),
    Open(Kind, String),
    /// A row of a browse list; the service id if it came from a service.
    Item(Box<Item>, Option<i64>),
    Play(Box<Item>, How),
    Jump(u32),
    RemoveTrack(u32),
    ClearQueue,
    ToggleMember(String),
    Shuffle,
    Repeat,
    Crossfade,
    Mute,
    PauseAll,
    /// Minutes, or 0 for off.
    Sleep(u32),
    Style(usize),
    Locale(usize),
    /// Join the Wi-Fi network at this place in the host's list.
    Network(usize),
    /// Minutes east of UTC.
    /// A zone of the speakers' table, or with none the speakers' own.
    TimeZone(Option<usize>),
    HomeRing(bool),
    InvertWheel,
    /// Show the frame rate.
    Debug,
    Alarm(String, bool),
    LineIn(String),
    Host(HostAction),
}

/// Things only the machine the app runs on can do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostAction {
    PowerOff,
    Restart,
    /// Panel brightness, 1 to 10.
    Brightness(u8),
    /// Seconds without input before the screen goes dark.
    DisplaySleep(u32),
    /// Look for a newer version of the app.
    CheckUpdate,
    /// Download and install the version that was found.
    InstallUpdate,
    /// Make the player's other app the one that runs, and stop.
    SwitchApp,
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub title: String,
    pub detail: String,
    pub value: String,
    pub mark: Mark,
    /// A backend path for the row's picture, or empty.
    pub art: String,
    pub action: Action,
    pub dim: bool,
    /// A style's chip before the title: its index.
    pub chip: Option<usize>,
}

impl Entry {
    pub fn new(title: impl Into<String>, action: Action) -> Entry {
        Entry { title: title.into(), detail: String::new(), value: String::new(), mark: Mark::None, art: String::new(), action, dim: false, chip: None }
    }

    pub fn opens(title: impl Into<String>, kind: Kind) -> Entry {
        let title = title.into();
        Entry { mark: Mark::Opens, ..Entry::new(title.clone(), Action::Open(kind, title)) }
    }

    pub fn detail(mut self, detail: impl Into<String>) -> Entry {
        self.detail = detail.into();
        self
    }

    pub fn value(mut self, value: impl Into<String>) -> Entry {
        self.value = value.into();
        self
    }

    pub fn mark(mut self, mark: Mark) -> Entry {
        self.mark = mark;
        self
    }

    /// Drawn dim: a note, not a choice.
    pub fn dim(mut self) -> Entry {
        self.dim = true;
        self
    }

    pub fn check(self, on: bool) -> Entry {
        self.mark(if on { Mark::Checked } else { Mark::Unchecked })
    }
}

pub struct ListScreen {
    pub id: u64,
    pub kind: Kind,
    pub title: String,
    pub entries: Vec<Entry>,
    pub drum: Drum,
    /// A fetch is out and nothing is shown yet.
    pub loading: bool,
    /// Where the next page starts, if there is one.
    pub next: Option<usize>,
    pub fetching: bool,
    pub total: usize,
    /// Shown in place of rows when the list could not be read.
    pub message: String,
    /// The item an item menu is about.
    pub subject: Option<Box<Item>>,
    /// Thumbnails are drawn (and their places kept) on this list.
    pub thumbs: bool,
}

pub const STATUS_H: f32 = 28.0;
pub const HEADING_H: f32 = 34.0;

impl ListScreen {
    pub fn new(id: u64, kind: Kind, title: String) -> ListScreen {
        let thumbs = matches!(kind, Kind::Queue | Kind::Favorites | Kind::Playlists | Kind::SavedRadio | Kind::Browse(_) | Kind::Service { .. });
        ListScreen {
            id,
            kind,
            title,
            entries: Vec::new(),
            drum: Drum::new(0),
            loading: false,
            next: None,
            fetching: false,
            total: 0,
            message: String::new(),
            subject: None,
            thumbs,
        }
    }

    pub fn focused(&self) -> Option<&Entry> {
        self.entries.get(self.drum.focus())
    }

    /// Replace the rows, keeping the focus on the same row number.
    pub fn set_entries(&mut self, entries: Vec<Entry>) {
        self.entries = entries;
        self.drum.clamp(self.entries.len());
    }

    /// Draw the list. With `prose`, the words are a paragraph at the left
    /// and the arc with its choices stands at the right.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(&self, list: &mut DrawList, fonts: &mut Fonts, style: &Style, images: &Images, art_id: impl Fn(&str) -> ImageId, w: f32, h: f32, loading_text: &str, prose: &str) {
        let mut top = STATUS_H;
        if self.kind != Kind::Rooms {
            let heading = TextStyle { size: 19.0, weight: 400, color: style.ink };
            let aside = TextStyle { size: 12.0, weight: 400, color: style.ink.alpha(0.72) };
            let count = if self.total > 0 { format!("{} / {}", (self.drum.focus() + 1).min(self.total), self.total) } else { String::new() };
            let count_w = if count.is_empty() { 0.0 } else { fonts.draw_right(list, &count, w - 16.0, top + 22.0, aside) + 12.0 };
            let title = fonts.fit(&self.title, heading, w - 30.0 - count_w);
            fonts.draw(list, &title, 14.0, top + HEADING_H / 2.0 + 19.0 * BASELINE_SHIFT, heading);
            top += HEADING_H;
        }
        if self.kind.plain() {
            // Facts, a row each: the name dim at the left, the value at the right.
            let name = TextStyle { size: 13.0, weight: 400, color: style.ink.alpha(0.6) };
            let value = TextStyle { size: 15.0, weight: 400, color: style.ink };
            let mut baseline = top + 22.0;
            for e in &self.entries {
                if baseline > h - 8.0 {
                    break;
                }
                let name_w = fonts.draw(list, &e.detail, 20.0, baseline, name) + 16.0;
                let shown = fonts.fit(&e.title, value, w - 40.0 - name_w);
                fonts.draw_right(list, &shown, w - 20.0, baseline, value);
                list.fill(Rect::new(20.0, baseline + 11.0, w - 40.0, 1.0), 0.0, style.ink.alpha(0.08));
                baseline += 32.0;
            }
            return;
        }
        let mut area = Rect::new(0.0, top, w, h - top);
        if !prose.is_empty() {
            let column = (w * 0.6).round();
            let text = TextStyle { size: 13.0, weight: 400, color: style.ink.alpha(0.86) };
            let mut baseline = top + 12.0;
            for para in prose.split('\n').filter(|p| !p.trim().is_empty()) {
                for line in fonts.wrap(para.trim(), text, column - 30.0, 20) {
                    fonts.draw(list, &line, 16.0, baseline, text);
                    baseline += 17.0;
                }
                baseline += 7.0;
            }
            area = Rect::new(column, top, w - column, h - top);
        }

        let rows: Vec<Row> = self
            .entries
            .iter()
            .map(|e| Row {
                title: &e.title,
                detail: &e.detail,
                mark: e.mark,
                value: &e.value,
                thumb: (self.thumbs).then(|| if e.art.is_empty() { None } else { Some(art_id(&e.art)).filter(|id| images.contains(*id)) }),
                dim: e.dim,
                chip: e.chip,
            })
            .collect();
        self.drum.draw(list, fonts, style, area, &rows);

        let note = if !self.message.is_empty() {
            &self.message
        } else if self.loading && self.entries.is_empty() {
            loading_text
        } else {
            ""
        };
        if !note.is_empty() {
            let text = TextStyle { size: 15.0, weight: 400, color: style.ink.alpha(0.72) };
            let lines = fonts.wrap(note, text, w - 120.0, 4);
            let mut baseline = area.y + area.h / 2.0 - (lines.len() as f32 - 1.0) * 10.0 + 5.0;
            for line in lines {
                fonts.draw(list, &line, 60.0, baseline, text);
                baseline += 20.0;
            }
        }
    }
}
