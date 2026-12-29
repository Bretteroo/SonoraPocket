// SPDX-License-Identifier: AGPL-3.0-only

//! Searching the music services: which can be, by what, and as whose account.
//!
//! A service says in its capabilities whether it can be searched, and Sonora
//! takes that back from one that has closed down or turns it away. Search All
//! Services asks all that can be, and shows each one's finds as they come.
//! (CR300's Library, and its `searchScopesOf`.)

use super::*;

/// Sonos Radio leads the services in a search of them all.
const SONOS_RADIO: i64 = 303;

/// How many finds are asked of a service in a search of them all, and how
/// many of those are shown.
const ASKED: usize = 6;
const SHOWN: usize = 5;

/// One service in a search of them all: where and as whom it is asked, and
/// the rows of what it found.
#[derive(Clone, Debug, Default)]
pub(super) struct Section {
    place: usize,
    sid: i64,
    name: String,
    system: String,
    account: String,
    pub(super) rows: Vec<Entry>,
}

pub(super) fn service_id(service: &serde_json::Value) -> i64 {
    service.get("id").and_then(|v| v.as_i64()).unwrap_or(0)
}

fn searchable(service: &serde_json::Value) -> bool {
    service.get("capabilities").and_then(|v| v.as_i64()).unwrap_or(0) & 1 == 1
}

/// The services a system lists: those in use, one entry an account, and on S1
/// TuneIn too, which is built in and needs no account, whether or not anything
/// from it has been saved.
pub(super) fn listed(system: &serde_json::Value) -> Vec<&serde_json::Value> {
    let list = |k: &str| system.get(k).and_then(|v| v.as_array()).into_iter().flatten();
    let mut all: Vec<&serde_json::Value> = list("in_use").collect();
    if system.get("generation").and_then(|v| v.as_str()) == Some("S1") && !all.iter().any(|s| service_id(s) == model::TUNEIN) {
        all.extend(list("available").find(|s| service_id(s) == model::TUNEIN));
    }
    all
}

/// The account a service is asked as, as a piece of a query.
pub(super) fn as_account(account: &str) -> String {
    if account.is_empty() { String::new() } else { format!("&account={}", encode(account)) }
}

/// The first few finds of every kind, taken in turn, so that they show what
/// kinds there are.
fn some_of_each(kinds: Vec<model::Category>) -> Vec<Item> {
    let mut kinds: Vec<_> = kinds.into_iter().map(|k| k.items.into_iter()).collect();
    let mut some = Vec::new();
    while some.len() < SHOWN {
        let before = some.len();
        some.extend(kinds.iter_mut().filter_map(Iterator::next));
        if some.len() == before {
            break;
        }
    }
    some.truncate(SHOWN);
    some
}

impl App {
    /// The account last used with a service on a system that has several.
    pub(super) fn account_chosen(&self, system: &str, sid: i64) -> Option<&String> {
        self.settings.service_accounts.get(&format!("{system}:{sid}"))
    }

    /// A service is opened as `account`, which it is asked as from now on
    /// wherever nothing says whose it is to be.
    pub(super) fn choose_account(&mut self, sid: i64, account: &str) {
        let room = self.browse_room();
        let system = self.system_of(&room).unwrap_or("").to_owned();
        if self.accounts_held(&system, sid).len() > 1 && self.account_chosen(&system, sid).is_none_or(|a| a != account) {
            self.settings.service_accounts.insert(format!("{system}:{sid}"), account.to_owned());
            self.settings_dirty = true;
        }
    }

    /// The account a service is asked as, of those a system has with it: the
    /// one last used, else the first there is a login for, else the first
    /// (Sonora's itemAccount.js).
    pub(super) fn account_among(&self, system: &str, same: &[&serde_json::Value]) -> String {
        let Some(first) = same.first() else { return String::new() };
        let chosen = self.account_chosen(system, service_id(first));
        let is = |s: &serde_json::Value, k: &str| s.get(k).and_then(|v| v.as_bool()) == Some(true);
        let picked = same.iter().find(|s| chosen == Some(&account_of_service(s)));
        let held = same.iter().find(|s| is(s, "sonora_token") || is(s, "sonora_linked"));
        account_of_service(picked.or(held).unwrap_or(first))
    }

    /// Pages of services opened before it was known whose accounts there are
    /// learn theirs now. Those still being read, or that could not be, are
    /// given back, to be read again.
    pub(super) fn learn_accounts(&mut self) -> Vec<Kind> {
        let room = self.browse_room();
        let system = self.system_of(&room).unwrap_or("").to_owned();
        let mut again = Vec::new();
        for at in 0..self.stack.len() {
            let Screen::List(list) = &self.stack[at] else { continue };
            let Some(sid) = list.kind.service() else { continue };
            let held = self.accounts_held(&system, sid);
            if held.is_empty() || held.contains(&list.account) {
                continue;
            }
            let account = self.account_here(&system, sid);
            let Screen::List(list) = &mut self.stack[at] else { continue };
            list.account = account;
            if list.fetching || self.link_needed.contains_key(&list.id) {
                list.fetching = false;
                self.pending.retain(|_, (page, _)| *page != list.id);
                again.push(list.kind.clone());
            }
        }
        again
    }

    /// Whether the service whose page is read as `account` can be searched.
    pub(super) fn can_search(&self, sid: i64, account: &str) -> bool {
        let room = self.browse_room();
        let same = self.services_held(self.system_of(&room).unwrap_or(""), sid);
        match same.iter().find(|s| account_of_service(s) == account) {
            Some(own) => searchable(own),
            // One that is not listed has not said that it can't.
            None => same.is_empty() || same.iter().any(|s| searchable(s)),
        }
    }

    /// Whether Search All Services has a service to ask on any of `systems`,
    /// or may have, on one whose services have not been read yet.
    pub(super) fn any_to_search(&self, systems: &[&model::Household]) -> bool {
        systems.iter().any(|h| self.services_at(&h.id).is_none_or(|system| listed(system).into_iter().any(searchable)))
    }

    /// The services a search of them all asks, in the order they are shown:
    /// S1's before S2's, Sonos Radio before the others, and those by name.
    /// Each is asked once a system, as the account used with it there.
    fn sections(&self, systems: &serde_json::Value) -> Vec<Section> {
        let text = |v: &serde_json::Value, k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_owned();
        let mut systems: Vec<&serde_json::Value> = systems.as_array().into_iter().flatten().collect();
        systems.sort_by_key(|h| (text(h, "generation"), text(h, "household")));
        let mut all = Vec::new();
        for system in systems {
            let services: Vec<&serde_json::Value> = listed(system).into_iter().filter(|s| searchable(s)).collect();
            let mut here: Vec<Section> = Vec::new();
            for service in &services {
                let sid = service_id(service);
                if here.iter().any(|s| s.sid == sid) {
                    continue;
                }
                let same: Vec<&serde_json::Value> = services.iter().copied().filter(|s| service_id(s) == sid).collect();
                let household = text(system, "household");
                here.push(Section { sid, name: text(service, "name"), account: self.account_among(&household, &same), system: household, ..Section::default() });
            }
            here.sort_by_key(|s| (s.sid != SONOS_RADIO, s.name.to_lowercase()));
            all.extend(here);
        }
        for (place, section) in all.iter_mut().enumerate() {
            section.place = place;
        }
        all
    }

    /// An answer to a search of all services: the list of them, each of which
    /// is then asked at once, or what one of them found.
    pub(super) fn section_answered(&mut self, section: Option<Section>, result: Result<String, String>) {
        let value: serde_json::Value = result.ok().and_then(|b| serde_json::from_str(&b).ok()).unwrap_or_default();
        match section {
            None => {
                let term = self.stack.iter().rev().find_map(|s| match s {
                    Screen::List(ListScreen { kind: Kind::SearchAll(term), .. }) => Some(encode(term)),
                    _ => None,
                });
                let Some(term) = term else { return };
                let room = self.browse_room();
                for section in self.sections(value.get("households").unwrap_or(&serde_json::Value::Null)) {
                    // Each system's services are searched through its own
                    // speakers.
                    let zone = encode(&self.system_room(&section.system).unwrap_or_else(|| room.clone()));
                    let path = format!("/api/services/{}/search?zone={zone}&term={term}&count={ASKED}{}", section.sid, as_account(&section.account));
                    let token = self.next_id;
                    self.next_id += 1;
                    self.all_tokens.insert(token, Some(section));
                    self.requests.push(Request::Get { token, path });
                }
            }
            Some(mut section) => {
                self.browse_lines = (value.get("display_types").cloned().unwrap_or_default(), String::new(), String::new());
                let found: Found = serde_json::from_value(value).unwrap_or_default();
                section.rows = some_of_each(found.categories).into_iter().map(|item| self.item_entry(item, Some(section.sid), None)).collect();
                self.browse_lines = Default::default();
                self.all_found.push(section);
                self.all_found.sort_by_key(|s| s.place);
            }
        }
        let waiting = !self.all_tokens.is_empty();
        for screen in &mut self.stack {
            if let Screen::List(ListScreen { kind: Kind::SearchAll(_), loading, .. }) = screen {
                *loading = waiting;
            }
        }
        self.refresh(|_| false);
    }

    /// The page of a search of all services: under the name of each that found
    /// something, its first few finds and a row to search it alone.
    pub(super) fn section_rows(&self, term: &str) -> Vec<Entry> {
        let mut rows = Vec::new();
        for section in self.all_found.iter().filter(|s| !s.rows.is_empty()) {
            let named = |key: Key| strings::fill(self.t(key), &[("service", &section.name)]);
            let mut head = Entry::new(section.name.clone(), Action::None).bare();
            head.dim = true;
            rows.push(head);
            let alone = Kind::SearchResults { sid: Some(section.sid), category: String::new(), term: term.to_owned() };
            let more = Entry::opens(named(Key::MoreFrom), alone.clone()).with(Action::Open(alone, named(Key::SearchService))).bare();
            rows.extend(section.rows.iter().cloned().chain([more]).map(|mut row| {
                // This player's own room plays from every system, and reads
                // what was found through the one it is from.
                if self.is_local() {
                    row.action = Action::InSystem(section.system.clone(), Box::new(row.action));
                }
                row
            }));
        }
        // The other services have yet to answer.
        if !rows.is_empty() && !self.all_tokens.is_empty() {
            rows.push(Entry::waits(self.t(Key::Loading)));
        }
        rows
    }

    /// What a service can be searched by, each kind once and in Sonora's
    /// words. "All" is not one to choose: no kind chosen is all of them.
    pub(super) fn criteria(&self, offered: Vec<model::Category>) -> Vec<(String, String)> {
        let mut kinds: Vec<(String, String)> = Vec::new();
        for kind in offered {
            if kind.id != "all" && !kinds.iter().any(|(id, _)| *id == kind.id) {
                let label = self.category_label(&kind.id, &kind.title, kind.custom);
                kinds.push((kind.id, label));
            }
        }
        kinds
    }

    /// The name of what is searched: a service, or the library.
    fn source_searched(&self, sid: Option<i64>) -> String {
        sid.map_or_else(|| self.t(Key::Library).to_owned(), |sid| self.service_name(sid))
    }

    /// The heading of a search of one source.
    pub(super) fn search_title(&self, sid: Option<i64>) -> String {
        strings::fill(self.t(Key::SearchService), &[("service", &self.source_searched(sid))])
    }

    /// The keyboard, for the words to look for in a source, under the heading
    /// of the source's own page. `label` names the kind of thing looked for,
    /// where one was chosen.
    pub(super) fn ask_for_words(&mut self, sid: Option<i64>, category: String, label: String) {
        self.search_all = false;
        let page = self.stack.iter().rev().find_map(|s| match s {
            Screen::List(l) if sid.is_some() && matches!(&l.kind, Kind::Service { sid: of, item } if Some(*of) == sid && item == "root") => Some(l.title.clone()),
            _ => None,
        });
        let title = page.unwrap_or_else(|| self.source_searched(sid));
        let prompt = if label.is_empty() { self.search_title(sid) } else { strings::fill(self.t(Key::SearchFor), &[("category", &label)]) };
        let mut entry = EntryScreen::new(title, prompt, self.t(Key::Search), self.t(Key::Space), 100);
        entry.purpose = Purpose::Search;
        self.search_target = Some((sid, category, label));
        self.stack.push(Screen::Entry(entry));
    }

    /// What was searched, for the words that nothing was found in it: the kind
    /// chosen, or all of the source.
    pub(super) fn searched(&self, sid: Option<i64>, category: &str) -> String {
        match &self.search_target {
            Some((of, id, label)) if *of == sid && id == category && !label.is_empty() => label.clone(),
            _ => self.source_searched(sid),
        }
    }
}
