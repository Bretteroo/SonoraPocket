// SPDX-License-Identifier: AGPL-3.0-only

//! The scene editor (CR300's SceneEditor): a page whose rows are the
//! scene's name, then each group of rooms with its system, its rooms, their
//! levels and tone, what the group plays, shuffle and repeat, and when it
//! starts and stops; under the groups another group, Pause Other Rooms, a
//! test, and Save. Back leaves without saving, and ends a test still on.
//!
//! The scene is held as the backend takes it, so Save sends it as it is.

use serde_json::{json, Value};

use super::*;

/// The lengths a start delay or a play duration is chosen from, in minutes.
const SPANS: [i64; 15] = [5, 10, 15, 20, 30, 45, 60, 90, 120, 180, 240, 360, 480, 720, 1440];

/// Shuffle and repeat, as the speakers name them.
const MODES: [(&str, Key); 6] = [
    ("NORMAL", Key::SceneModeNormal),
    ("SHUFFLE_NOREPEAT", Key::SceneModeShuffleNoRepeat),
    ("REPEAT_ALL", Key::SceneModeRepeatAll),
    ("SHUFFLE", Key::SceneModeShuffle),
    ("REPEAT_ONE", Key::SceneModeRepeatOne),
    ("SHUFFLE_REPEAT_ONE", Key::SceneModeShuffleRepeatOne),
];

fn text(v: &Value, k: &str) -> String {
    v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_owned()
}

fn blank_group(household: &str) -> Value {
    json!({ "household": household, "rooms": [], "play": null, "play_mode": null, "keep_levels": true, "sleep": null, "delay": null })
}

impl App {
    /// The systems a scene can be built from, as the scene list gave them.
    fn scene_households(&self) -> Vec<Value> {
        self.scenes.get("households").and_then(|v| v.as_array()).cloned().unwrap_or_default()
    }

    fn scene_rooms_of(&self, household: &str) -> Vec<Value> {
        self.scene_households().into_iter().find(|h| text(h, "id") == household).and_then(|h| h.get("rooms").cloned()).and_then(|r| r.as_array().cloned()).unwrap_or_default()
    }

    fn scene_group(&self, g: usize) -> Option<&Value> {
        self.scene_form.as_ref()?.get("groups")?.get(g)
    }

    fn scene_group_mut(&mut self, g: usize) -> Option<&mut serde_json::Map<String, Value>> {
        self.scene_form.as_mut()?.get_mut("groups")?.get_mut(g)?.as_object_mut()
    }

    fn scene_room_mut(&mut self, g: usize, uuid: &str) -> Option<&mut serde_json::Map<String, Value>> {
        self.scene_group_mut(g)?.get_mut("rooms")?.as_array_mut()?.iter_mut().find(|r| text(r, "uuid") == uuid)?.as_object_mut()
    }

    /// Open the editor on a saved scene, or on a new one.
    pub(super) fn scene_open(&mut self, id: Option<String>) {
        let first = self.scene_households().first().map(|h| text(h, "id")).unwrap_or_default();
        let saved = id.as_ref().and_then(|id| self.scenes.get("scenes").and_then(|v| v.as_array()).and_then(|s| s.iter().find(|s| text(s, "id") == *id)).cloned());
        let mut form = saved.clone().unwrap_or_else(|| json!({ "id": "", "name": "", "groups": [], "pause_others": false }));
        let groups: Vec<Value> = form
            .get("groups")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .map(|mut g| {
                if text(&g, "household").is_empty() {
                    g["household"] = json!(first);
                }
                g
            })
            .collect();
        form["groups"] = if groups.is_empty() { json!([blank_group(&first)]) } else { json!(groups) };
        self.scene_form = Some(form);
        self.scene_tried = false;
        let title = self.scene_title();
        self.push(Kind::SceneEdit, title, None);
    }

    /// Leave the editor without saving, ending a test still on.
    pub(super) fn scene_close(&mut self) {
        if self.scene_tried {
            self.scene_end_try();
        }
        self.scene_form = None;
    }

    /// The scene as it is saved: its name trimmed and empty groups left out.
    fn scene_body(&self) -> Value {
        let mut body = self.scene_form.clone().unwrap_or_default();
        body["name"] = json!(text(&body, "name").trim());
        let groups: Vec<Value> = body.get("groups").and_then(|v| v.as_array()).cloned().unwrap_or_default().into_iter().filter(|g| g.get("rooms").and_then(|r| r.as_array()).is_some_and(|r| !r.is_empty())).collect();
        body["groups"] = json!(groups);
        body
    }

    fn scene_used(&self) -> usize {
        self.scene_form.as_ref().and_then(|f| f.get("groups")).and_then(|v| v.as_array()).into_iter().flatten().map(|g| g.get("rooms").and_then(|r| r.as_array()).map_or(0, Vec::len)).sum()
    }

    /// Which group, if any, a room is in.
    fn scene_group_of(&self, uuid: &str) -> Option<usize> {
        let groups = self.scene_form.as_ref()?.get("groups")?.as_array()?;
        groups.iter().position(|g| g.get("rooms").and_then(|r| r.as_array()).is_some_and(|r| r.iter().any(|r| text(r, "uuid") == uuid)))
    }

    /// What a group plays, by the editor's names for it.
    fn scene_play_kind(group: &Value) -> String {
        let play = group.get("play").cloned().unwrap_or_default();
        match text(&play, "kind").as_str() {
            "" => "keep".to_owned(),
            "item" => {
                let playlist = text(&play, "item_kind") == "playlist" || text(&play, "uri").to_lowercase().contains("savedqueues.rsq");
                (if playlist { "playlist" } else { "favorite" }).to_owned()
            }
            other => other.to_owned(),
        }
    }

    fn scene_span(&self, minutes: i64) -> String {
        if minutes < 60 {
            return strings::fill(self.t(Key::LengthMinutes), &[("count", &minutes.to_string())]);
        }
        let (h, m) = (minutes / 60, minutes % 60);
        let hours = strings::fill(self.t(if h == 1 { Key::LengthHoursOne } else { Key::LengthHoursOther }), &[("count", &h.to_string())]);
        if m == 0 { hours } else { format!("{hours} {}", strings::fill(self.t(Key::LengthMinutes), &[("count", &m.to_string())])) }
    }

    fn scene_mode_label(&self, mode: &str) -> String {
        MODES.iter().find(|(m, _)| *m == mode).map_or(self.t(Key::SceneModeKeep), |(_, k)| self.t(*k)).to_owned()
    }

    /// The soundbars among a group's rooms, and its system's rooms with a
    /// line-in: what its TV or line-in can come from.
    fn scene_sources(&self, g: usize, kind: &str) -> Vec<Value> {
        let Some(group) = self.scene_group(g) else { return Vec::new() };
        let mine: Vec<String> = group.get("rooms").and_then(|r| r.as_array()).into_iter().flatten().map(|r| text(r, "uuid")).collect();
        self.scene_rooms_of(&text(group, "household"))
            .into_iter()
            .filter(|r| match kind {
                "tv" => r.get("soundbar").and_then(|v| v.as_bool()).unwrap_or(false) && mine.contains(&text(r, "uuid")),
                _ => r.get("line_in").and_then(|v| v.as_bool()).unwrap_or(false),
            })
            .collect()
    }

    /// The rows of the editor and its pages.
    pub(super) fn scene_edit_rows(&self, kind: &Kind) -> Vec<Entry> {
        let t = |k| self.t(k);
        let Some(form) = &self.scene_form else { return Vec::new() };
        let households = self.scene_households();
        let groups: Vec<Value> = form.get("groups").and_then(|v| v.as_array()).cloned().unwrap_or_default();
        let change = |c: SceneChange| Action::SceneForm(c);
        match kind {
            Kind::SceneEdit => {
                let name = text(form, "name");
                let name = name.trim();
                let mut rows = vec![Entry::new(format!("{} ({})", t(Key::SceneName), if name.is_empty() { "\u{2026}" } else { name }), change(SceneChange::Name))];
                let several = groups.len() > 1;
                for (i, g) in groups.iter().enumerate() {
                    if several {
                        rows.push(Entry::head(strings::fill(t(Key::SceneGroup), &[("n", &(i + 1).to_string())])));
                    }
                    if households.len() > 1 {
                        let generation = households.iter().find(|h| text(h, "id") == text(g, "household")).map(|h| text(h, "generation")).unwrap_or_default();
                        rows.push(Entry::opens(t(Key::SystemLabel), Kind::SceneSystem(i)).value(generation));
                    }
                    let rooms: Vec<Value> = g.get("rooms").and_then(|r| r.as_array()).cloned().unwrap_or_default();
                    let names = rooms.iter().map(|r| text(r, "name")).collect::<Vec<_>>().join(", ");
                    rows.push(Entry::opens(format!("{} ({})", t(Key::SceneRooms), rooms.len()), Kind::SceneRooms(i)).with(Action::Open(Kind::SceneRooms(i), t(Key::SceneRooms).to_owned())).detail(names));
                    let keep = g.get("keep_levels").and_then(|v| v.as_bool()).unwrap_or(false);
                    if !rooms.is_empty() {
                        rows.push(Entry::new(t(Key::SceneCapture), change(SceneChange::KeepLevels(i))).value(self.on_off(keep)).lit(keep));
                        if !keep {
                            for r in &rooms {
                                let volume = r.get("volume").and_then(|v| v.as_i64()).unwrap_or(20);
                                let name = text(r, "name");
                                rows.push(slide_row(if name.is_empty() { &r["uuid"].as_str().unwrap_or("") } else { &name }, Slide::SceneLevel(i, text(r, "uuid"), "volume"), volume.to_string()));
                            }
                            rows.push(Entry::opens(t(Key::SceneTone), Kind::SceneTones(i)));
                        }
                    }
                    let play_kind = Self::scene_play_kind(g);
                    let kind_label = match play_kind.as_str() {
                        "favorite" => t(Key::ScenePlayFavorite),
                        "playlist" => t(Key::ScenePlayPlaylist),
                        "tv" => t(Key::Tv),
                        "line_in" => t(Key::LineIn),
                        "silence" => t(Key::SceneSilence),
                        _ => t(Key::ScenePlayKeep),
                    };
                    rows.push(Entry::opens(t(Key::SceneMusic), Kind::SceneMusicKind(i)).value(kind_label));
                    if play_kind == "favorite" || play_kind == "playlist" {
                        let play = g.get("play").cloned().unwrap_or_default();
                        let title = text(&play, "title");
                        let from = text(&play, "service");
                        let shown = if text(&play, "uri").is_empty() {
                            t(Key::SceneChoose).to_owned()
                        } else if !from.is_empty() && !title.is_empty() {
                            format!("{from}: {title}")
                        } else {
                            title
                        };
                        rows.push(Entry::opens(shown, Kind::SceneMusic(i)).with(Action::Open(Kind::SceneMusic(i), t(Key::SceneChooseTitle).to_owned())));
                    }
                    if play_kind == "tv" || play_kind == "line_in" {
                        let sources = self.scene_sources(i, &play_kind);
                        if sources.len() > 1 {
                            let source = text(&g["play"], "source");
                            let name = sources.iter().find(|r| text(r, "uuid") == source).map(|r| text(r, "name")).unwrap_or_default();
                            rows.push(Entry::opens(if play_kind == "tv" { t(Key::Tv) } else { t(Key::LineIn) }, Kind::SceneSource(i)).value(name));
                        }
                    }
                    let mode = text(g, "play_mode");
                    rows.push(Entry::opens(t(Key::SceneMode), Kind::SceneMode(i)).value(self.scene_mode_label(&mode)).lit(!mode.is_empty() && mode != "NORMAL"));
                    let set = |k: &str| g.get(k).and_then(|v| v.as_i64()).filter(|m| *m > 0);
                    let span = |k: &str| set(k).map_or(t(Key::Off).to_owned(), |m| self.scene_span(m));
                    rows.push(Entry::opens(t(Key::SceneDelay), Kind::SceneDelay(i)).value(span("delay")).lit(set("delay").is_some()));
                    rows.push(Entry::opens(t(Key::SceneSleep), Kind::SceneSleep(i)).value(span("sleep")).lit(set("sleep").is_some()));
                    if several {
                        rows.push(Entry::new(t(Key::SceneRemoveGroup), change(SceneChange::RemoveGroup(i))));
                    }
                }
                if several {
                    rows.push(Entry::head(""));
                }
                let all: usize = households.iter().map(|h| h.get("rooms").and_then(|r| r.as_array()).map_or(0, Vec::len)).sum();
                let used = self.scene_used();
                if used < all && groups.iter().all(|g| g.get("rooms").and_then(|r| r.as_array()).is_some_and(|r| !r.is_empty())) {
                    rows.push(Entry::new(t(Key::SceneAddGroup), change(SceneChange::AddGroup)).detail(t(Key::SceneAddGroupHint)).lead("Plus"));
                }
                rows.push(Entry::new(t(Key::ScenePauseOthers), change(SceneChange::PauseOthers)).value(self.on_off(form.get("pause_others").and_then(|v| v.as_bool()).unwrap_or(false))).lit(form.get("pause_others").and_then(|v| v.as_bool()).unwrap_or(false)));
                if self.scene_tried {
                    rows.push(Entry::new(t(Key::SceneEndTest), Action::SceneEndTry));
                } else {
                    let mut try_row = Entry::new(t(Key::SceneTry), Action::SceneTry);
                    try_row.dim = used == 0;
                    rows.push(try_row);
                }
                let named = !name.is_empty();
                let unsaveable = match (named, used > 0) {
                    (false, false) => t(Key::SceneNeedsBoth),
                    (false, true) => t(Key::SceneNeedsName),
                    (true, false) => t(Key::SceneNeedsRooms),
                    _ => "",
                };
                let chosen = groups.iter().all(|g| text(&g["play"], "kind") != "item" || !text(&g["play"], "uri").is_empty());
                let mut save = Entry::new(t(Key::Save), Action::SceneSave).detail(unsaveable).go();
                save.dim = !(named && used > 0 && chosen);
                rows.push(save);
                rows
            }
            Kind::SceneSystem(g) => {
                let now = groups.get(*g).map(|x| text(x, "household")).unwrap_or_default();
                households.iter().map(|h| Entry::new(text(h, "generation"), change(SceneChange::System(*g, text(h, "id")))).check(text(h, "id") == now)).collect()
            }
            Kind::SceneRooms(g) => {
                let Some(group) = groups.get(*g) else { return Vec::new() };
                let mine: Vec<Value> = group.get("rooms").and_then(|r| r.as_array()).cloned().unwrap_or_default();
                let offered = self.scene_rooms_of(&text(group, "household"));
                // The system's rooms, then any of the group's no longer on it.
                let missing = mine.iter().filter(|r| !offered.iter().any(|o| text(o, "uuid") == text(r, "uuid"))).cloned();
                offered
                    .iter()
                    .cloned()
                    .chain(missing)
                    .map(|room| {
                        let uuid = text(&room, "uuid");
                        let ticked = mine.iter().any(|r| text(r, "uuid") == uuid);
                        let elsewhere = !ticked && self.scene_group_of(&uuid).is_some();
                        let gone = !offered.iter().any(|o| text(o, "uuid") == uuid);
                        let name = text(&room, "name");
                        let mut row = Entry::new(if name.is_empty() { uuid.clone() } else { name }, change(SceneChange::ToggleRoom(*g, uuid.clone()))).tick(ticked);
                        if elsewhere {
                            row = row.value(strings::fill(t(Key::SceneInGroup), &[("n", &(self.scene_group_of(&uuid).unwrap_or(0) + 1).to_string())]));
                            row.dim = true;
                        } else if gone {
                            row = row.value(t(Key::SceneRoomMissing));
                        }
                        row
                    })
                    .collect()
            }
            Kind::SceneTones(g) => groups
                .get(*g)
                .and_then(|x| x.get("rooms"))
                .and_then(|r| r.as_array())
                .into_iter()
                .flatten()
                .map(|r| {
                    let name = text(r, "name");
                    let title = format!("{name} - {}", t(Key::SceneTone));
                    Entry::opens(name, Kind::SceneTone(*g, text(r, "uuid"))).with(Action::Open(Kind::SceneTone(*g, text(r, "uuid")), title))
                })
                .collect(),
            Kind::SceneTone(g, uuid) => {
                let Some(room) = groups.get(*g).and_then(|x| x.get("rooms")).and_then(|r| r.as_array()).and_then(|r| r.iter().find(|r| text(r, "uuid") == *uuid)) else { return Vec::new() };
                let tone = room.get("tone").filter(|v| v.is_object()).cloned().unwrap_or_else(|| json!({ "bass": 0, "treble": 0, "loudness": true }));
                let signed = |n: i64| if n > 0 { format!("+{n}") } else { n.to_string() };
                let level = |k: &str| tone.get(k).and_then(|v| v.as_i64()).unwrap_or(0);
                let mut rows = vec![
                    slide_row(t(Key::Bass), Slide::SceneLevel(*g, uuid.clone(), "bass"), signed(level("bass"))),
                    slide_row(t(Key::Treble), Slide::SceneLevel(*g, uuid.clone(), "treble"), signed(level("treble"))),
                    Entry::new(t(Key::Loudness), change(SceneChange::Loudness(*g, uuid.clone()))).value(self.on_off(tone.get("loudness").and_then(|v| v.as_bool()).unwrap_or(true))).lit(tone.get("loudness").and_then(|v| v.as_bool()).unwrap_or(true)),
                ];
                let household = groups.get(*g).map(|x| text(x, "household")).unwrap_or_default();
                let soundbar = self.scene_rooms_of(&household).iter().any(|r| text(r, "uuid") == *uuid && r.get("soundbar").and_then(|v| v.as_bool()).unwrap_or(false));
                if soundbar {
                    let bar = room.get("soundbar").filter(|v| v.is_object()).cloned().unwrap_or_default();
                    let on = |k: &str| bar.get(k).and_then(|v| v.as_bool()).unwrap_or(false);
                    rows.push(Entry::new(t(Key::SceneNightMode), change(SceneChange::NightMode(*g, uuid.clone()))).value(self.on_off(on("night_mode"))).lit(on("night_mode")));
                    rows.push(Entry::new(t(Key::SceneSpeech), change(SceneChange::Speech(*g, uuid.clone()))).value(self.on_off(on("speech"))).lit(on("speech")));
                }
                rows
            }
            Kind::SceneMusicKind(g) => {
                let Some(group) = groups.get(*g) else { return Vec::new() };
                let now = Self::scene_play_kind(group);
                let mut kinds = vec![("keep", t(Key::ScenePlayKeep)), ("favorite", t(Key::ScenePlayFavorite)), ("playlist", t(Key::ScenePlayPlaylist))];
                let household = text(group, "household");
                let mine: Vec<String> = group.get("rooms").and_then(|r| r.as_array()).into_iter().flatten().map(|r| text(r, "uuid")).collect();
                let rooms = self.scene_rooms_of(&household);
                if rooms.iter().any(|r| r.get("soundbar").and_then(|v| v.as_bool()).unwrap_or(false) && mine.contains(&text(r, "uuid"))) {
                    kinds.push(("tv", t(Key::Tv)));
                }
                if rooms.iter().any(|r| r.get("line_in").and_then(|v| v.as_bool()).unwrap_or(false)) {
                    kinds.push(("line_in", t(Key::LineIn)));
                }
                kinds.push(("silence", t(Key::SceneSilence)));
                kinds.into_iter().map(|(k, label)| Entry::new(label, change(SceneChange::PlayKind(*g, k.to_owned()))).check(k == now)).collect()
            }
            Kind::SceneMusic(g) => {
                let now = groups.get(*g).map(|x| text(&x["play"], "uri")).unwrap_or_default();
                self.scene_music.iter().enumerate().map(|(i, item)| {
                    let mut row = Entry::new(item.title.clone(), change(SceneChange::PlayItem(*g, i))).check(!now.is_empty() && item.uri == now);
                    (row.art, row.cut) = (item.art.clone(), Cut::Framed);
                    // Only a row that names a picture has a place for one.
                    row.stand = (!item.art.is_empty()).then_some(StandIn::Plain);
                    row
                }).collect()
            }
            Kind::SceneSource(g) => {
                let Some(group) = groups.get(*g) else { return Vec::new() };
                let kind = Self::scene_play_kind(group);
                let now = text(&group["play"], "source");
                self.scene_sources(*g, &kind).iter().map(|r| Entry::new(text(r, "name"), change(SceneChange::Source(*g, text(r, "uuid")))).check(text(r, "uuid") == now)).collect()
            }
            Kind::SceneMode(g) => {
                let now = groups.get(*g).map(|x| text(x, "play_mode")).unwrap_or_default();
                std::iter::once(("", t(Key::SceneModeKeep)))
                    .chain(MODES.iter().map(|(m, k)| (*m, t(*k))))
                    .map(|(m, label)| Entry::new(label, change(SceneChange::Mode(*g, m.to_owned()))).check(m == now))
                    .collect()
            }
            Kind::SceneDelay(g) | Kind::SceneSleep(g) => {
                let field = if matches!(kind, Kind::SceneDelay(_)) { "delay" } else { "sleep" };
                let now = groups.get(*g).and_then(|x| x.get(field)).and_then(|v| v.as_i64()).unwrap_or(0);
                let mut spans = SPANS.to_vec();
                if now > 0 && !spans.contains(&now) {
                    spans.push(now);
                    spans.sort_unstable();
                }
                let make = |m: i64| if matches!(kind, Kind::SceneDelay(_)) { SceneChange::Delay(*g, m) } else { SceneChange::Sleep(*g, m) };
                std::iter::once(Entry::new(t(Key::Off), change(make(0))).check(now == 0))
                    .chain(spans.into_iter().map(|m| Entry::new(self.scene_span(m), change(make(m))).check(m == now)))
                    .collect()
            }
            _ => Vec::new(),
        }
    }

    /// A change to the scene being edited.
    pub(super) fn scene_change(&mut self, change: SceneChange) {
        match change {
            SceneChange::Name => {
                let name = self.scene_form.as_ref().map(|f| text(f, "name")).unwrap_or_default();
                let mut entry = EntryScreen::new(self.t(Key::SceneName).to_owned(), self.t(Key::SceneName).to_owned(), self.t(Key::Ok), self.t(Key::Space), 60);
                entry.text = name;
                entry.purpose = Purpose::SceneName;
                self.stack.push(Screen::Entry(entry));
                return;
            }
            SceneChange::System(g, household) => {
                if let Some(group) = self.scene_group_mut(g) {
                    group.insert("household".into(), json!(household));
                    group.insert("rooms".into(), json!([]));
                    group.insert("play".into(), Value::Null);
                }
                self.pop();
            }
            SceneChange::ToggleRoom(g, uuid) => {
                let order: Vec<String> = self.scene_households().iter().flat_map(|h| h.get("rooms").and_then(|r| r.as_array()).cloned().unwrap_or_default()).map(|r| text(&r, "uuid")).collect();
                let name = self.scene_households().iter().flat_map(|h| h.get("rooms").and_then(|r| r.as_array()).cloned().unwrap_or_default()).find(|r| text(r, "uuid") == uuid).map(|r| text(&r, "name")).unwrap_or_default();
                let elsewhere = self.scene_group_of(&uuid).filter(|o| *o != g).is_some();
                let Some(group) = self.scene_group_mut(g) else { return };
                let rooms = group.entry("rooms").or_insert_with(|| json!([])).as_array_mut().map(std::mem::take).unwrap_or_default();
                let had = rooms.iter().any(|r| text(r, "uuid") == uuid);
                let mut rooms: Vec<Value> = if had {
                    rooms.into_iter().filter(|r| text(r, "uuid") != uuid).collect()
                } else if elsewhere {
                    rooms
                } else {
                    let mut rooms = rooms;
                    rooms.push(json!({ "uuid": uuid, "name": name, "volume": 20, "tone": null, "soundbar": null }));
                    rooms
                };
                rooms.sort_by_key(|r| order.iter().position(|o| *o == text(r, "uuid")).unwrap_or(usize::MAX));
                group.insert("rooms".into(), json!(rooms));
                // A television that has left the group no longer plays for it.
                if had && group.get("play").is_some_and(|p| text(p, "kind") == "tv" && text(p, "source") == uuid) {
                    group.insert("play".into(), Value::Null);
                }
            }
            SceneChange::KeepLevels(g) => {
                if let Some(group) = self.scene_group_mut(g) {
                    let keep = group.get("keep_levels").and_then(|v| v.as_bool()).unwrap_or(false);
                    group.insert("keep_levels".into(), json!(!keep));
                }
            }
            SceneChange::PlayKind(g, kind) => {
                let source = match kind.as_str() {
                    "tv" | "line_in" => self.scene_sources(g, &kind).first().map(|r| text(r, "uuid")).unwrap_or_default(),
                    _ => String::new(),
                };
                let play = match kind.as_str() {
                    "keep" => Value::Null,
                    "tv" | "line_in" => json!({ "kind": kind, "source": source }),
                    "silence" => json!({ "kind": "silence" }),
                    _ => json!({ "kind": "item", "uri": "", "metadata": "", "title": "", "art": "", "item_kind": kind, "service": "" }),
                };
                if let Some(group) = self.scene_group_mut(g) {
                    group.insert("play".into(), play);
                }
                self.pop();
                // A favorite or a playlist is chosen at once.
                if kind == "favorite" || kind == "playlist" {
                    let title = self.t(Key::SceneChooseTitle).to_owned();
                    self.push(Kind::SceneMusic(g), title, None);
                }
            }
            SceneChange::PlayItem(g, i) => {
                let Some(item) = self.scene_music.get(i).cloned() else { return };
                if let Some(group) = self.scene_group_mut(g) {
                    let kind = group.get("play").map(|p| text(p, "item_kind")).filter(|k| !k.is_empty()).unwrap_or_else(|| item.kind.clone());
                    group.insert("play".into(), json!({ "kind": "item", "uri": item.uri, "metadata": item.metadata, "title": item.title, "art": item.art, "item_kind": kind, "service": "" }));
                }
                self.pop();
            }
            SceneChange::Source(g, uuid) => {
                if let Some(play) = self.scene_group_mut(g).and_then(|group| group.get_mut("play")).and_then(|p| p.as_object_mut()) {
                    play.insert("source".into(), json!(uuid));
                }
                self.pop();
            }
            SceneChange::Mode(g, mode) => {
                if let Some(group) = self.scene_group_mut(g) {
                    group.insert("play_mode".into(), if mode.is_empty() { Value::Null } else { json!(mode) });
                }
                self.pop();
            }
            SceneChange::Delay(g, m) | SceneChange::Sleep(g, m) => {
                let field = if matches!(change, SceneChange::Delay(..)) { "delay" } else { "sleep" };
                if let Some(group) = self.scene_group_mut(g) {
                    group.insert(field.into(), if m > 0 { json!(m) } else { Value::Null });
                }
                self.pop();
            }
            SceneChange::Loudness(g, uuid) => {
                if let Some(room) = self.scene_room_mut(g, &uuid) {
                    let mut tone = room.get("tone").filter(|v| v.is_object()).cloned().unwrap_or_else(|| json!({ "bass": 0, "treble": 0, "loudness": true }));
                    let on = tone.get("loudness").and_then(|v| v.as_bool()).unwrap_or(true);
                    tone["loudness"] = json!(!on);
                    room.insert("tone".into(), tone);
                }
            }
            SceneChange::NightMode(g, ref uuid) | SceneChange::Speech(g, ref uuid) => {
                let key = if matches!(change, SceneChange::NightMode(..)) { "night_mode" } else { "speech" };
                if let Some(room) = self.scene_room_mut(g, uuid) {
                    let mut bar = room.get("soundbar").filter(|v| v.is_object()).cloned().unwrap_or_else(|| json!({ "night_mode": false, "speech": false }));
                    let on = bar.get(key).and_then(|v| v.as_bool()).unwrap_or(false);
                    bar[key] = json!(!on);
                    room.insert("soundbar".into(), bar);
                }
            }
            SceneChange::RemoveGroup(g) => {
                if let Some(groups) = self.scene_form.as_mut().and_then(|f| f.get_mut("groups")).and_then(|v| v.as_array_mut()) {
                    if g < groups.len() && groups.len() > 1 {
                        groups.remove(g);
                    }
                }
            }
            SceneChange::AddGroup => {
                let household = self.scene_form.as_ref().and_then(|f| f.get("groups")).and_then(|v| v.as_array()).and_then(|g| g.last()).map(|g| text(g, "household")).unwrap_or_default();
                if let Some(groups) = self.scene_form.as_mut().and_then(|f| f.get_mut("groups")).and_then(|v| v.as_array_mut()) {
                    groups.push(blank_group(&household));
                }
            }
            SceneChange::PauseOthers => {
                if let Some(form) = self.scene_form.as_mut() {
                    let on = form.get("pause_others").and_then(|v| v.as_bool()).unwrap_or(false);
                    form["pause_others"] = json!(!on);
                }
            }
        }
        self.refresh(|_| false);
    }

    /// The name typed on the keyboard.
    pub(super) fn scene_named(&mut self, name: &str) {
        if let Some(form) = self.scene_form.as_mut() {
            form["name"] = json!(name.chars().take(60).collect::<String>());
        }
        // The editor is named for the scene, as CR300's is.
        let title = self.scene_title();
        for screen in &mut self.stack {
            if let Screen::List(l) = screen {
                if l.kind == Kind::SceneEdit {
                    l.title = title.clone();
                }
            }
        }
        self.refresh(|_| false);
    }

    /// The editor's name: the scene's, or what it is doing until it has one.
    fn scene_title(&self) -> String {
        let Some(form) = &self.scene_form else { return String::new() };
        let name = text(form, "name");
        if !name.trim().is_empty() {
            return name.trim().to_owned();
        }
        self.t(if text(form, "id").is_empty() { Key::SceneAddTitle } else { Key::SceneEditTitle }).to_owned()
    }

    /// At the editor's left, what the scene will do, then (once it has a
    /// name) what the page is, dim in CR300.
    pub(crate) fn scene_side(&self) -> String {
        let Some(form) = &self.scene_form else { return String::new() };
        let summary = if self.scene_used() > 0 { self.scene_summary(form) } else { String::new() };
        let doing = if text(form, "name").trim().is_empty() { String::new() } else { self.t(if text(form, "id").is_empty() { Key::SceneAddTitle } else { Key::SceneEditTitle }).to_owned() };
        [summary, doing].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n")
    }

    /// The slider's value for a room's level in the scene, and its range.
    pub(super) fn scene_level(&self, g: usize, uuid: &str, field: &str) -> Option<(i64, i64, i64, i64)> {
        let room = self.scene_group(g)?.get("rooms")?.as_array()?.iter().find(|r| text(r, "uuid") == uuid)?;
        Some(match field {
            "volume" => (room.get("volume").and_then(|v| v.as_i64()).unwrap_or(20), 0, 100, 2),
            _ => (room.get("tone").and_then(|t| t.get(field)).and_then(|v| v.as_i64()).unwrap_or(0), -10, 10, 1),
        })
    }

    pub(super) fn scene_level_kept(&mut self, g: usize, uuid: &str, field: &str, value: i64) {
        let Some(room) = self.scene_room_mut(g, uuid) else { return };
        if field == "volume" {
            room.insert("volume".into(), json!(value));
        } else {
            let mut tone = room.get("tone").filter(|v| v.is_object()).cloned().unwrap_or_else(|| json!({ "bass": 0, "treble": 0, "loudness": true }));
            tone[field] = json!(value);
            room.insert("tone".into(), tone);
        }
    }

    /// Ask the system for its favorites, or its playlists, to choose from.
    pub(super) fn scene_music_get(&mut self, g: usize) {
        self.scene_music.clear();
        let Some(group) = self.scene_group(g).cloned() else { return };
        let zone = self.scene_rooms_of(&text(&group, "household")).first().map(|r| text(r, "uuid")).unwrap_or_default();
        let list = if Self::scene_play_kind(&group) == "playlist" { "playlists" } else { "favorites" };
        let token = self.next_id;
        self.next_id += 1;
        self.scene_music_token = Some(token);
        self.requests.push(Request::Get { token, path: format!("/api/{list}?zone={}", encode(&zone)) });
    }

    /// The favorites or playlists, those that can be started.
    pub(super) fn scene_music_reply(&mut self, body: Result<String, String>) {
        let value: Value = body.ok().and_then(|b| serde_json::from_str(&b).ok()).unwrap_or_default();
        self.scene_music = value.get("items").and_then(|v| v.as_array()).into_iter().flatten().filter_map(|i| serde_json::from_value::<Item>(i.clone()).ok()).filter(|i| !i.uri.is_empty()).collect();
        for screen in &mut self.stack {
            if let Screen::List(l) = screen {
                if matches!(l.kind, Kind::SceneMusic(_)) {
                    l.loading = false;
                }
            }
        }
        self.refresh(|_| false);
    }

    /// Set the scene as it stands, to hear it.
    pub(super) fn scene_try(&mut self) {
        if self.scene_used() == 0 {
            return;
        }
        let body = self.scene_body();
        let token = self.next_id;
        self.next_id += 1;
        self.scene_tokens.insert(token, (text(&body, "name"), false));
        self.requests.push(Request::PostFor { token, path: format!("/api/scenes/apply?page=pocket-{}", self.device.id), body: body.to_string() });
        self.scene_tried = true;
        self.refresh(|_| false);
    }

    pub(super) fn scene_end_try(&mut self) {
        let name = self.scene_form.as_ref().map(|f| text(f, "name")).unwrap_or_default();
        let token = self.next_id;
        self.next_id += 1;
        self.scene_tokens.insert(token, (name, true));
        self.requests.push(Request::PostFor { token, path: "/api/scenes/try/end".to_owned(), body: String::new() });
        self.scene_tried = false;
        self.refresh(|_| false);
    }

    /// Save the scene, if it has a name, a room, and its music chosen.
    pub(super) fn scene_save(&mut self) {
        let body = self.scene_body();
        let chosen = body.get("groups").and_then(|v| v.as_array()).into_iter().flatten().all(|g| text(&g["play"], "kind") != "item" || !text(&g["play"], "uri").is_empty());
        if text(&body, "name").is_empty() || self.scene_used() == 0 || !chosen {
            return;
        }
        let id = text(&body, "id");
        if id.is_empty() {
            self.requests.push(Request::Post { path: "/api/scenes".to_owned(), body: body.to_string() });
        } else {
            self.requests.push(Request::Put { path: format!("/api/scenes/{}", encode(&id)), body: body.to_string() });
        }
        self.scene_close();
        self.pop();
        self.refresh(|k| matches!(k, Kind::Scenes));
    }
}
